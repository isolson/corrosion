import AVKit
import Combine
import CorrosionKit
import SwiftUI

/// Drives one AVPlayer: resume, progress reports, subtitles, next episode.
@MainActor @Observable
final class PlayerModel {
    let account: SessionModel.Account
    private(set) var presentation: Presentation
    let player = AVPlayer()
    var subtitleText: String?
    var selectedSubtitle: SubtitleTrack?
    var activeVariantId: String?
    var statusBanner: String?
    var ended = false
    var nextEpisode: Item?
    var error: String?
    /// The clamshell deck's state. Only the deck reads these, so the rest of the player does not redraw each tick.
    var position: Double = 0
    var duration: Double = 0
    var playing = false
    var rate: Float = 1
    /// The series' episodes in order, for the deck's episode rail.
    var episodes: [Item] = []
    var audioGroup: AVMediaSelectionGroup?
    var audioOption: AVMediaSelectionOption?
    #if os(tvOS)
    private var legibleGroup: AVMediaSelectionGroup?
    #endif
    var isPiPActive = false
    /// The track the captions toggle turns back on.
    private var lastSubtitle: SubtitleTrack?

    private var cues: [SubtitleCue] = []
    private var schedule = ReportSchedule()
    private var observer: Any?
    private var watchers: [Task<Void, Never>] = []
    private var failedVariants: Set<String> = []
    private var decodeCheckTask: Task<Void, Never>?
    private var pendingResumeTicks: Ticks = 0
    private var stopped = false
    private var resumeApplied = false
    private var startReport: Task<Void, Never>?
    private var subtitleTask: Task<Void, Never>?
    private var nextEpisodeTask: Task<Void, Never>?
    private var artworkTask: Task<Void, Never>?
    private var statusObservation: NSKeyValueObservation?
    private var rateObservation: NSKeyValueObservation?
    private var stopTask: Task<Void, Never>?
    private var dismissed = false
    private let nowPlaying = NowPlayingController()
    private let audio = AudioSessionMonitor()
    private var onRemoteNextEpisode: (@MainActor (Item) -> Void)?

    init(presentation: Presentation, account: SessionModel.Account) {
        self.presentation = presentation
        self.account = account
        self.activeVariantId = presentation.variants.first?.id ?? presentation.mediaSourceId
    }

    var activeVariant: StreamVariant? {
        if let id = activeVariantId, let match = presentation.variants.first(where: { $0.id == id }) { return match }
        return presentation.variants.first
    }

    func start(settings: PlaybackSettings, onNextEpisode: (@MainActor (Item) -> Void)? = nil) {
        dismissed = false
        stopped = false
        ended = false
        // Only retain the next-episode callback for episodes; cleared on final teardown.
        onRemoteNextEpisode = presentation.item.type == .episode ? onNextEpisode : nil
        position = presentation.startTicks.seconds
        duration = presentation.item.runTimeTicks?.seconds ?? 0
        player.allowsExternalPlayback = true
        audio.start(
            isPlaying: { [weak self] in self?.playing ?? false },
            onPause: { [weak self] in self?.player.pause() },
            onResume: { [weak self] in self?.player.play() }
        )
        failedVariants = []
        activeVariantId = presentation.variants.first?.id ?? presentation.mediaSourceId
        loadVariant(url: presentation.url, mediaSourceId: presentation.mediaSourceId,
                    subtitles: presentation.subtitles, resumeTicks: presentation.startTicks,
                    initial: true)
        bindRemoteCommands()
        // The first periodic report comes 15 s after the start report.
        schedule = ReportSchedule(startedAt: Date())
        startReport = Task { await report(.start) }
        select(nil)
        if let language = settings.preferredSubtitleLanguage, let track = presentation.preferredSubtitle(language: language) {
            select(track)
        }
        observer = player.addPeriodicTimeObserver(forInterval: CMTime(seconds: 0.5, preferredTimescale: 600), queue: .main) { [weak self] time in
            Task { @MainActor in self?.tick(time) }
        }
        if presentation.item.type == .episode, let seriesId = presentation.item.seriesId {
            nextEpisodeTask?.cancel()
            nextEpisodeTask = Task { [weak self] in
                guard let self else { return }
                let episodes = (try? await account.client.episodes(seriesId: seriesId)) ?? []
                guard !Task.isCancelled else { return }
                self.episodes = episodes
                nextEpisode = EpisodeOrder.next(after: presentation.item, in: episodes)
                bindRemoteCommands(claimOwnership: false)
            }
        }
    }

    func selectVariant(_ variant: StreamVariant) {
        guard !stopped, variant.id != activeVariantId else { return }
        let at = positionTicks
        statusBanner = "Switched to \(variant.label)"
        loadVariant(url: variant.url, mediaSourceId: variant.id, subtitles: variant.subtitles,
                    resumeTicks: at, initial: false, shouldPlay: player.timeControlStatus != .paused)
    }

    func fallbackOrFail(reason: String) async {
        guard !stopped else { return }
        if let cur = activeVariantId { failedVariants.insert(cur) }
        if let next = presentation.nextFallback(after: activeVariantId, excluding: failedVariants) {
            let at = positionTicks
            statusBanner = "Switched to \(next.label) (\(reason))"
            loadVariant(url: next.url, mediaSourceId: next.id, subtitles: next.subtitles,
                        resumeTicks: at, initial: false)
        } else {
            await stop()
            error = CorrosionError.incompatible.message
        }
    }

    private func loadVariant(url: URL, mediaSourceId: String?, subtitles: [SubtitleTrack],
                             resumeTicks: Ticks, initial: Bool, shouldPlay: Bool = true) {
        decodeCheckTask?.cancel()
        decodeCheckTask = nil
        watchers.forEach { $0.cancel() }
        watchers = []
        activeVariantId = initial ? (presentation.variants.first?.id ?? mediaSourceId) : mediaSourceId
        presentation.url = url
        presentation.mediaSourceId = mediaSourceId
        presentation.subtitles = subtitles
        pendingResumeTicks = resumeTicks
        resumeApplied = resumeTicks == 0
        error = nil
        audioGroup = nil
        audioOption = nil
        #if os(tvOS)
        legibleGroup = nil
        player.setMediaSelectionCriteria(
            Self.legibleSelectionCriteria(tracks: subtitles),
            forMediaCharacteristic: .legible
        )
        #endif
        let item = AVPlayerItem(url: url)
        #if os(tvOS)
        item.externalMetadata = PlayerMetadata.items(for: PlayerInfo(item: presentation.item))
        #endif
        player.replaceCurrentItem(with: item)
        if shouldPlay { player.play() } else { player.pause() }
        refreshNowPlaying()
        loadArtwork(for: item)
        if !initial {
            let prevLabel = selectedSubtitle?.label
            lastSubtitle = nil
            select(subtitles.first { $0.label == prevLabel })
        }
        // A local item can become ready before the async iterator requests its next value.
        // Buffer status changes so a paused switch still applies its pending seek.
        let (statuses, changes) = AsyncStream<AVPlayerItem.Status>.makeStream()
        let subscription = item.publisher(for: \.status).sink { changes.yield($0) }
        watchers.append(Task { [weak self] in
            defer { subscription.cancel() }
            for await status in statuses {
                guard let self, !self.stopped, self.player.currentItem === item else { return }
                switch status {
                case .readyToPlay:
                    self.applyResumeIfNeeded()
                    if item.duration.seconds.isFinite, item.duration.seconds > 0 { self.duration = item.duration.seconds }
                    self.refreshNowPlaying()
                    #if os(tvOS)
                    await self.deselectEmbeddedSubtitles(item)
                    #endif
                    await self.loadAudio(item)
                    if self.player.currentItem === item { self.scheduleDecodeCheck(for: item) }
                case .failed:
                    await self.fallbackOrFail(reason: "compatibility")
                default: break
                }
            }
        })
        watchers.append(Task { [weak self] in
            for await _ in NotificationCenter.default.notifications(named: AVPlayerItem.didPlayToEndTimeNotification, object: item) {
                guard let self, !self.stopped, self.player.currentItem === item else { return }
                await self.finish()
            }
        })
        watchers.append(Task { [weak self] in
            for await _ in NotificationCenter.default.notifications(named: AVPlayerItem.failedToPlayToEndTimeNotification, object: item) {
                guard let self, !self.stopped, self.player.currentItem === item else { return }
                await self.fallbackOrFail(reason: "compatibility")
            }
        })
        watchers.append(Task { [weak self] in
            // A seek by the person: report at once so resume follows them.
            for await _ in NotificationCenter.default.notifications(named: AVPlayerItem.timeJumpedNotification, object: item) {
                guard let self, !self.stopped, self.resumeApplied else { continue }
                self.refreshNowPlaying()
                await self.report(.progress, force: true)
            }
        })
        // Plain KVO: the async publisher can drop a quick play-then-pause and leave the deck on Pause.
        // Guard against `!stopped` so a queued callback never republishes Now Playing after teardown.
        statusObservation = player.observe(\.timeControlStatus, options: [.initial, .new]) { [weak self] player, _ in
            DispatchQueue.main.async {
                guard let self, !self.stopped else { return }
                self.playing = player.timeControlStatus != .paused
                #if os(tvOS)
                self.clearEmbeddedSubtitlesIfNeeded()
                #endif
                self.refreshNowPlaying()
            }
        }
        // Observe native AVPlayerViewController speed changes so Now Playing and the deck stay accurate.
        rateObservation = player.observe(\.rate, options: [.new]) { [weak self] player, _ in
            DispatchQueue.main.async {
                guard let self, !self.stopped else { return }
                if player.rate > 0, player.rate != self.rate {
                    self.rate = player.rate
                }
                self.refreshNowPlaying()
            }
        }
        watchers.append(Task { [weak self] in
            guard let player = self?.player else { return }
            for await status in player.publisher(for: \.timeControlStatus).values where status == .paused {
                guard let self, !self.stopped, self.resumeApplied else { continue }
                await self.report(.progress, force: true)
            }
        })
    }

    /// Detects audio-only playback (zero presentationSize on a video stream) and falls back automatically.
    private func scheduleDecodeCheck(for item: AVPlayerItem) {
        decodeCheckTask?.cancel()
        guard activeVariant?.hasVideo ?? true else { return }
        decodeCheckTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled, let self, self.player.currentItem === item, !self.stopped else { return }
            if item.presentationSize == .zero && self.player.timeControlStatus == .playing {
                await self.fallbackOrFail(reason: "video compatibility")
            }
        }
    }

    private func refreshNowPlaying() {
        guard !stopped else { return }
        let meta = NowPlayingMetadata.vod(item: presentation.item, position: position, duration: duration, playing: playing, rate: rate)
        nowPlaying.update(meta)
    }

    private func loadArtwork(for item: AVPlayerItem) {
        artworkTask?.cancel()
        guard let artURL = account.client.posterURL(presentation.item, width: 600) else { return }
        artworkTask = Task { [weak self, weak item] in
            guard let (data, _) = try? await URLSessionTransport.defaultSession.data(from: artURL),
                  !Task.isCancelled, let self, !self.stopped, let item, self.player.currentItem === item else { return }
            #if os(tvOS)
            item.externalMetadata.append(PlayerMetadata.artwork(data))
            #endif
            let current = NowPlayingMetadata.vod(
                item: self.presentation.item, position: self.position, duration: self.duration,
                playing: self.playing, rate: self.rate
            )
            self.nowPlaying.update(current, artworkData: data)
        }
    }

    private func bindRemoteCommands(claimOwnership: Bool = true) {
        let nextHandler: (@MainActor () -> Void)?
        if let next = nextEpisode, let cb = onRemoteNextEpisode {
            nextHandler = { cb(next) }
        } else {
            nextHandler = nil
        }
        nowPlaying.bindVOD(
            onPlay: { [weak self] in self?.player.play() },
            onPause: { [weak self] in self?.pauseByUser() },
            onToggle: { [weak self] in self?.togglePlay() },
            onSkip: { [weak self] delta in self?.skip(by: delta) },
            onSeek: { [weak self] seconds in self?.seek(to: seconds) },
            onNextEpisode: nextHandler,
            claimOwnership: claimOwnership
        )
    }

    /// Seeks once the item can seek; an early seek is dropped by some streams.
    private func applyResumeIfNeeded() {
        guard !resumeApplied else { return }
        resumeApplied = true
        player.seek(to: CMTime(seconds: pendingResumeTicks.seconds, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .positiveInfinity)
    }

    var positionTicks: Ticks {
        let seconds = player.currentTime().seconds
        return seconds.isFinite && resumeApplied ? Ticks(seconds: seconds) : pendingResumeTicks
    }

    private func tick(_ time: CMTime) {
        guard !stopped else { return }
        if time.seconds.isFinite, resumeApplied, time.seconds != position { position = time.seconds }
        #if os(tvOS)
        clearEmbeddedSubtitlesIfNeeded()
        #endif
        if !cues.isEmpty {
            let nextText = WebVTT.text(at: time.seconds, in: cues)
            if nextText != subtitleText {
                subtitleText = nextText
            }
        }
        if schedule.shouldReport(at: Date()) {
            Task { await report(.progress) }
        }
    }

    enum ReportKind { case start, progress, stopped }

    private func report(_ kind: ReportKind, force: Bool = false, position: Ticks? = nil) async {
        if stopped, case .progress = kind { return }
        if force { _ = schedule.shouldReport(at: Date(), force: true) }
        let report = PlaybackReport(itemId: presentation.item.id, positionTicks: position ?? positionTicks,
                                    playSessionId: presentation.playSessionId, mediaSourceId: presentation.mediaSourceId,
                                    isPaused: player.timeControlStatus == .paused)
        do {
            switch kind {
            case .start: try await account.client.reportStart(report)
            case .progress: try await account.client.reportProgress(report)
            case .stopped: try await account.client.reportStopped(report)
            }
        } catch {
            // Progress is best effort; the next tick retries.
        }
    }

    #if os(tvOS)
    /// Overrides system legible criteria (including Closed Captions + SDH) while our menu owns subtitles.
    static func legibleSelectionCriteria(tracks: [SubtitleTrack]) -> AVPlayerMediaSelectionCriteria? {
        tracks.isEmpty ? nil : AVPlayerMediaSelectionCriteria(preferredLanguages: [], preferredMediaCharacteristics: [])
    }

    /// `SubtitleLayer` draws the cues, so an auto-selected embedded track would draw them twice.
    /// Keep the legible group deselected even when Closed Captions + SDH or AVKit re-selects one.
    private func deselectEmbeddedSubtitles(_ item: AVPlayerItem) async {
        guard !presentation.subtitles.isEmpty,
              let group = try? await item.asset.loadMediaSelectionGroup(for: .legible),
              !stopped, player.currentItem === item else { return }
        legibleGroup = group
        item.select(nil, in: group)
    }

    private func clearEmbeddedSubtitlesIfNeeded() {
        guard !presentation.subtitles.isEmpty,
              let group = legibleGroup,
              let item = player.currentItem,
              item.currentMediaSelection.selectedMediaOption(in: group) != nil else { return }
        item.select(nil, in: group)
    }
    #endif

    func select(_ track: SubtitleTrack?) {
        subtitleTask?.cancel()
        subtitleTask = nil
        selectedSubtitle = track
        if let track { lastSubtitle = track }
        cues = []
        if subtitleText != nil { subtitleText = nil }
        guard let track else { return }
        subtitleTask = Task { [weak self] in
            guard let (data, _) = try? await URLSessionTransport.defaultSession.data(from: track.url),
                  !Task.isCancelled,
                  let text = String(data: data, encoding: .utf8) else { return }
            let parsed = await Task.detached(priority: .userInitiated) { WebVTT.parse(text) }.value
            guard !Task.isCancelled else { return }
            self?.cues = parsed
        }
    }

    /// Captions on or off in one tap: back to the last track, else the preferred language, else the first.
    func toggleCaptions(language: String?) {
        if selectedSubtitle != nil {
            select(nil)
        } else {
            select(lastSubtitle ?? language.flatMap { presentation.preferredSubtitle(language: $0) } ?? presentation.subtitles.first)
        }
    }

    func pauseByUser() {
        audio.cancelPendingResume()
        player.pause()
    }

    func togglePlay() {
        if playing {
            pauseByUser()
        } else {
            player.play()
        }
    }

    func skip(by seconds: Double) {
        seek(to: position + seconds)
    }

    func seek(to seconds: Double) {
        let target = min(max(0, seconds), duration > 0 ? duration : seconds)
        position = target
        player.seek(to: CMTime(seconds: target, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
        refreshNowPlaying()
    }

    /// The speed survives pause and play through `defaultRate`.
    func setRate(_ value: Float) {
        rate = value
        player.defaultRate = value
        if player.timeControlStatus != .paused { player.rate = value }
        refreshNowPlaying()
    }

    /// Lists the file's audio tracks when it has more than one.
    private func loadAudio(_ item: AVPlayerItem) async {
        guard let group = try? await item.asset.loadMediaSelectionGroup(for: .audible), group.options.count > 1,
              player.currentItem === item else { return }
        audioGroup = group
        audioOption = item.currentMediaSelection.selectedMediaOption(in: group)
    }

    func selectAudio(_ option: AVMediaSelectionOption) {
        guard let audioGroup else { return }
        player.currentItem?.select(option, in: audioGroup)
        audioOption = option
    }

    /// Natural end of the current item. Keeps the player eligible for autoplay / Play Now
    /// while releasing the current media item and reporting completion.
    func finish() async {
        guard !ended else { return }
        ended = true
        let total = presentation.item.runTimeTicks ?? positionTicks
        await stop(position: total, dismissing: false)
    }

    /// Reports the stop once and releases the player. Pass `dismissing: false` for natural
    /// episode completion or episode transitions so autoplay / Play Now can still advance.
    func stop(position: Ticks? = nil, dismissing: Bool = true) async {
        if dismissing {
            dismissed = true
            onRemoteNextEpisode = nil
        }
        if let pending = stopTask {
            await pending.value
            return
        }
        guard !stopped else { return }
        stopped = true
        let final = position ?? positionTicks
        player.pause()
        if let observer { player.removeTimeObserver(observer) }
        observer = nil
        subtitleTask?.cancel()
        subtitleTask = nil
        nextEpisodeTask?.cancel()
        nextEpisodeTask = nil
        artworkTask?.cancel()
        artworkTask = nil
        decodeCheckTask?.cancel()
        decodeCheckTask = nil
        watchers.forEach { $0.cancel() }
        watchers = []
        #if os(tvOS)
        legibleGroup = nil
        #endif
        statusObservation?.invalidate()
        statusObservation = nil
        rateObservation?.invalidate()
        rateObservation = nil
        playing = false
        nowPlaying.clear()
        audio.stop()
        let task = Task { @MainActor in
            await startReport?.value
            await report(.stopped, position: final)
            player.replaceCurrentItem(with: nil)
        }
        stopTask = task
        await task.value
        if stopTask == task { stopTask = nil }
    }

    /// Switches to the next episode in the same player. Serializes the previous episode's
    /// teardown first, and aborts cleanly if final dismissal occurs at any point.
    func advance(to item: Item, settings: PlaybackSettings) async throws {
        guard !dismissed else { return }
        let nextCallback = onRemoteNextEpisode
        await stop(position: presentation.item.runTimeTicks, dismissing: false)
        guard !dismissed else {
            onRemoteNextEpisode = nil
            return
        }
        let nextPresentation = try await account.client.presentation(for: item, fromStart: true)
        guard !dismissed else {
            onRemoteNextEpisode = nil
            return
        }
        presentation = nextPresentation
        nextEpisode = nil
        lastSubtitle = nil
        start(settings: settings, onNextEpisode: nextCallback)
    }
}

struct VideoPlayerView: View {
    var presentation: Presentation
    var account: SessionModel.Account
    @State private var model: PlayerModel
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    @Environment(NetworkMonitor.self) private var network
    @Environment(\.dismiss) private var dismiss
    #if os(macOS)
    @Environment(\.couch) private var remote
    @State private var hud = true
    @State private var hideID = UUID()
    #endif
    @State private var countdown: Int?
    @State private var clamshell: Clamshell?

    init(presentation: Presentation, account: SessionModel.Account) {
        self.presentation = presentation
        self.account = account
        _model = State(initialValue: PlayerModel(presentation: presentation, account: account))
    }

    var body: some View {
        ZStack(alignment: .bottom) {
            Color.black.ignoresSafeArea()
            #if os(tvOS)
            TVPlayerController(model: model)
                .ignoresSafeArea()
            #elseif os(iOS)
            // One tree in both postures, so folding never rebuilds the system player.
            // Uses AVPlayerViewController for automatic Picture in Picture and native iOS controls.
            VStack(spacing: 0) {
                IOSVideoPlayerController(model: model, showsControls: clamshell == nil)
                    .frame(height: clamshell?.band.minY)
                if let clamshell {
                    Color.black.frame(height: clamshell.band.height)
                    VideoDeck(model: model, subtitleLanguage: session.settings.preferredSubtitleLanguage, client: account.client) { episode in
                        play(episode)
                    }
                    .frame(maxHeight: .infinity)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .ignoresSafeArea()
            controls
            #else
            if remote?.active == true {
                PlayerLayerView(player: model.player).ignoresSafeArea()
                SubtitleLayer(model: model)
                if hud && countdown == nil && model.error == nil { couchHUD }
            } else {
                VideoPlayer(player: model.player) { SubtitleLayer(model: model) }.ignoresSafeArea()
                controls
            }
            #endif
            if let countdown, let next = model.nextEpisode {
                upNextCard(countdown: countdown, next: next)
            }
            if let error = model.error {
                errorCard(error)
            }
        }
        #if os(iOS)
        .statusBarHidden(clamshell == nil)
        .persistentSystemOverlays(clamshell == nil ? .hidden : .automatic)
        .readClamshell($clamshell)
        .animation(.easeInOut(duration: 0.25), value: clamshell)
        #endif
        .task {
            #if os(iOS)
            if let notice = network.status.cellularNotice {
                session.toast = Toast(notice)
            }
            #endif
            model.start(settings: session.settings) { next in play(next) }
        }
        .userActivity(Handoff.playItemActivityType, element: model.presentation.item) { item, activity in
            let payload = HandoffPayload(
                itemId: item.id,
                title: item.displayTitle,
                serverKey: StoredSession.serverIdentity(for: account.stored.serverURL),
                positionTicks: model.positionTicks,
                isPlayback: true
            )
            activity.title = item.displayTitle
            activity.isEligibleForHandoff = true
            activity.isEligibleForSearch = false
            activity.userInfo = payload.userInfo
            activity.needsSave = true
        }
        #if !os(tvOS)
        .background {
            // Hardware keyboard shortcuts for iPadOS and macOS playback.
            VStack {
                Button("Play/Pause") { model.togglePlay() }.keyboardShortcut(.space, modifiers: [])
                Button("Skip Back 10 Seconds") { model.skip(by: -10) }.keyboardShortcut(.leftArrow, modifiers: [])
                Button("Skip Forward 10 Seconds") { model.skip(by: 10) }.keyboardShortcut(.rightArrow, modifiers: [])
                Button("Toggle Subtitles") { model.toggleCaptions(language: session.settings.preferredSubtitleLanguage) }.keyboardShortcut("c", modifiers: [])
                Button("Toggle Mute") { model.player.isMuted.toggle() }.keyboardShortcut("m", modifiers: [])
                Button("Close Player") { close() }.keyboardShortcut(.escape, modifiers: [])
            }
            .frame(width: 0, height: 0)
            .opacity(0.001)
            .accessibilityHidden(true)
        }
        #endif
        .onChange(of: model.ended) { _, ended in
            guard ended else { return }
            if session.settings.autoplayNextEpisode, model.nextEpisode != nil {
                countdown = 5
            } else {
                close()
            }
        }
        .task(id: countdown) {
            guard let value = countdown else { return }
            if value == 0 {
                if let next = model.nextEpisode {
                    // Launch advancement outside `.task(id: countdown)` so clearing `countdown`
                    // never cancels the in-flight `PlaybackInfo` request.
                    play(next)
                }
                return
            }
            try? await Task.sleep(for: .seconds(1))
            if countdown == value { countdown = value - 1 }
        }
        .onDisappear {
            let model = model
            let playback = playback
            Task {
                await model.stop()
                playback.generation += 1
            }
        }
        #if os(macOS)
        .frame(minWidth: 960, minHeight: 540)
        .modifier(MacPlayback(player: model.player))
        .onAppear {
            remote?.unobstructed = { !hud && countdown == nil && model.error == nil }
            remote?.player = handleRemote
        }
        .task(id: hideID) {
            try? await Task.sleep(for: .seconds(3))
            if !Task.isCancelled && model.playing { hud = false }
        }
        .onChange(of: model.playing) { _, _ in showHUD() }
        #endif
    }

    #if os(macOS)
    private func showHUD() {
        hud = true
        hideID = UUID()
    }

    private func handleRemote(_ action: RemoteAction) -> Bool {
        switch action {
        case .back, .home, .voiceSearch, .keyboard, .search:
            countdown = nil
            remote?.leave(action, playback: playback) { await model.stop() }
        case .louder, .quieter: model.player.adjustVolume(action)
        case .playPause: model.togglePlay(); showHUD()
        case .select where !hud && countdown == nil && model.error == nil: model.togglePlay(); showHUD()
        case .left, .right:
            guard countdown == nil && model.error == nil else { return false }
            let interval: Double = remote?.scrubberFocused == true ? 1 : 10
            model.skip(by: action == .left ? -interval : interval)
            showHUD()
        case .up, .down:
            showHUD()
            return false
        default: return false
        }
        return true
    }

    private var couchHUD: some View {
        VStack(spacing: 14) {
            Text(model.presentation.item.displayTitle).font(.title.bold())
            Button { model.togglePlay(); showHUD() } label: {
                VStack {
                    ProgressView(value: min(model.position, model.duration), total: max(1, model.duration))
                    let step = remote?.scrubberFocused == true ? "1s" : "10s"
                    Text("\(Int(model.position) / 60):" + String(format: "%02d", Int(model.position) % 60) + "   ·   ← \(step)   \(step) →")
                }.padding(10)
            }.cardStyle().remotePriority(4)
            Button { model.togglePlay(); showHUD() } label: {
                Label(model.playing ? "Pause" : "Play", systemImage: model.playing ? "pause.fill" : "play.fill")
            }.playPillStyle().remotePriority(5)
            if !model.presentation.subtitles.isEmpty {
                Button {
                    let tracks = model.presentation.subtitles
                    let next = (tracks.firstIndex { $0.id == model.selectedSubtitle?.id } ?? -1) + 1
                    model.select(next < tracks.count ? tracks[next] : nil)
                    showHUD()
                } label: { Text(model.selectedSubtitle?.label ?? "Subtitles off") }.glassPillStyle()
            }
            Button("Close", action: close).glassPillStyle()
        }
        .font(.title2).padding(24).frame(maxWidth: 760)
        .background(.black.opacity(0.85), in: .rect(cornerRadius: 24)).padding(32)
    }
    #endif

    private func close() {
        playback.screen = nil
        #if !os(macOS)
        dismiss()
        #endif
    }

    private func advance(to episode: Item) async {
        do { try await model.advance(to: episode, settings: session.settings) } catch { session.report(error); close() }
    }

    private func play(_ episode: Item) {
        countdown = nil
        Task { await advance(to: episode) }
    }

    /// Close and subtitle controls above the system player, pointer and touch platforms only.
    private var controls: some View {
        VStack {
            HStack {
                Button { close() } label: { Image(systemName: "xmark") }.glassPillStyle().accessibilityLabel("Close")
                Spacer()
                if model.presentation.variants.count > 1 {
                    Menu {
                        ForEach(model.presentation.variants) { variant in
                            Button(variant.label) { model.selectVariant(variant) }
                        }
                    } label: {
                        Label(model.activeVariant?.label ?? "Quality", systemImage: "square.stack.3d.up")
                    }
                    .glassPillStyle()
                }
                // In a clamshell the deck carries the captions and AirPlay controls.
                if clamshell == nil {
                    if !model.presentation.subtitles.isEmpty {
                        Menu {
                            Button("Off") { model.select(nil) }
                            ForEach(model.presentation.subtitles) { track in
                                Button(track.label) { model.select(track) }
                            }
                        } label: {
                            Label(model.selectedSubtitle?.label ?? "Subtitles", systemImage: "captions.bubble")
                        }
                        .glassPillStyle()
                    }
                    #if os(iOS)
                    AirPlayButton()
                        .frame(width: 44, height: 44)
                        .glass(Circle())
                        .accessibilityLabel("AirPlay")
                    #endif
                }
            }
            .padding(Theme.safeInset / 2)
            Spacer()
        }
    }

    private func upNextCard(countdown: Int, next: Item) -> some View {
        let info = VStack(alignment: .leading, spacing: 2) {
            Text("Up next in \(countdown)")
                .font(.system(size: Theme.caption, weight: .semibold))
                .foregroundStyle(Theme.text2)
                .lineLimit(1)
            Text([next.episodeCode, next.name].compactMap { $0 }.joined(separator: " · "))
                .font(.system(size: Theme.body, weight: .semibold))
                .foregroundStyle(Theme.text)
                .lineLimit(2)
        }
        return Group {
            #if !os(tvOS)
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 16) {
                    info.fixedSize(horizontal: true, vertical: false)
                    Button { self.countdown = 0 } label: { Label("Play now", systemImage: "play.fill") }.playPillStyle()
                    Button { self.countdown = nil; close() } label: { Label("Cancel", systemImage: "xmark") }.glassPillStyle()
                }
                VStack(alignment: .leading, spacing: 12) {
                    info
                    HStack(spacing: 12) {
                        Button { self.countdown = 0 } label: { Label("Play now", systemImage: "play.fill") }.playPillStyle()
                        Button { self.countdown = nil; close() } label: { Label("Cancel", systemImage: "xmark") }.glassPillStyle()
                    }
                }
            }
            #else
            HStack(spacing: 16) {
                info
                Text("Press Menu to stop").font(.system(size: Theme.caption)).foregroundStyle(Theme.text3)
            }
            #endif
        }
        .padding(20)
        .glass(RoundedRectangle(cornerRadius: 20))
        .padding(Theme.safeInset)
    }

    private func errorCard(_ text: String) -> some View {
        VStack(spacing: 16) {
            Text("Can't play this title").font(.system(size: Theme.shelfTitle, weight: .semibold)).foregroundStyle(Theme.text)
            Text(text).font(.system(size: Theme.body)).foregroundStyle(Theme.text2).multilineTextAlignment(.center)
            Button { close() } label: { Label("Close", systemImage: "xmark") }.playPillStyle()
        }
        .padding(28)
        .glass(RoundedRectangle(cornerRadius: 24))
        .frame(maxWidth: 520)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.black.opacity(0.6))
    }
}

/// Shown instead of a player when the server answers `NoCompatibleStream`.
struct UnplayableView: View {
    #if os(macOS)
    @Environment(\.couch) private var remote
    #endif
    var item: Item
    @Environment(PlaybackCoordinator.self) private var playback
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ZStack {
            Theme.canvas.ignoresSafeArea()
            VStack(spacing: 16) {
                BrandMark(crossedOut: true).frame(width: 64, height: 64)
                Text("Can't play this title on this device.").font(.system(size: Theme.shelfTitle, weight: .semibold)).foregroundStyle(Theme.text)
                Text("\(item.displayTitle) uses a format this device can't decode. Try another device, or convert the file on the server.")
                    .font(.system(size: Theme.body)).foregroundStyle(Theme.text2).multilineTextAlignment(.center)
                Button {
                    playback.screen = nil
                    #if !os(macOS)
                    dismiss()
                    #endif
                } label: {
                    Label("Close", systemImage: "xmark")
                }
                .playPillStyle()
            }
            .padding(28)
            .frame(maxWidth: 560)
            .glass(RoundedRectangle(cornerRadius: 24))
        }
        #if os(macOS)
        .onAppear {
            remote?.player = { action in
                guard [.back, .home, .search, .voiceSearch, .keyboard].contains(action) else { return false }
                remote?.leave(action, playback: playback) {}
                return true
            }
        }
        #elseif os(tvOS)
        .onExitCommand {
            playback.screen = nil
            dismiss()
        }
        #endif
    }
}

/// The active cue, drawn over the video. Display only.
struct SubtitleLayer: View {
    var model: PlayerModel

    var body: some View {
        VStack {
            Spacer()
            if let text = model.subtitleText {
                Text(text)
                    .font(.system(size: Theme.body * 1.5, weight: .medium))
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.white)
                    .padding(.horizontal, 16).padding(.vertical, 8)
                    .background(Color.black.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))
                    .padding(.bottom, 96)
                    .accessibilityLabel("Subtitle: \(text)")
            }
        }
        .allowsHitTesting(false)
    }
}
