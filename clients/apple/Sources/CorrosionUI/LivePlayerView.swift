import AVFoundation
import Combine
import CorrosionKit
import SwiftUI

/// Live playback with zapping. Every tune closes the previous lease first.
@MainActor @Observable
final class LivePlayerModel {
    let account: SessionModel.Account
    var channels: [Item]
    private(set) var tune: LiveTune
    let player = AVPlayer()
    var rows: [GuideRow] = [] {
        didSet {
            rowsByChannelId = Dictionary(uniqueKeysWithValues: rows.map { ($0.channel.id, $0) })
            refreshNowPlaying()
        }
    }
    private var rowsByChannelId: [String: GuideRow] = [:]
    var banner: Item?
    var hudVisible = true
    var guideOpen = false {
        didSet { if !guideOpen { showHUD() } }
    }
    /// The tvOS channel logo strip along the bottom.
    var stripOpen = false {
        didSet { if !stripOpen { showHUD() } }
    }
    var error: String?
    var tuning = false
    var paused = false
    /// True while the lease was released on backgrounding without Picture in Picture.
    private(set) var suspendedForBackground = false
    /// Optional test override so PiP lifecycle tests compile identically on iOS, tvOS, and macOS.
    var pipOverride: Bool?
    #if os(iOS)
    let pip = LivePiPController()
    var isPiPActive: Bool {
        get { pipOverride ?? pip.isActive }
        set { pipOverride = newValue }
    }
    #else
    private var simulatedPiPActive = false
    var isPiPActive: Bool {
        get { pipOverride ?? simulatedPiPActive }
        set { simulatedPiPActive = newValue }
    }
    #endif
    /// The channel the person asked for when the last tune failed. Retry targets it.
    private(set) var pendingTarget: Item?
    private var lastChannelId: String?
    /// True once the current lease was released; stop() must not close it twice.
    private var leaseClosed = false
    /// Monotonic generation claimed synchronously on `@MainActor` so rapid zaps supersede stale tunes.
    private var tuneGeneration = 0
    private var activeTuneTask: Task<Void, Never>?
    private var guideTask: Task<Void, Never>?
    private var hideTask: Task<Void, Never>?
    private var bannerTask: Task<Void, Never>?
    private var artworkTask: Task<Void, Never>?
    private var watchers: [Task<Void, Never>] = []
    /// The start report in flight, so Stopped never overtakes it.
    private var startReport: Task<Void, Never>?
    /// Serializes lease teardown so rapid zaps never close a lease twice or tune before release finishes.
    private var releaseTask: Task<Void, Never>?
    private var suspendedChannel: Item?
    private var isBackgrounded = false
    private var backgroundGraceTask: Task<Void, Never>?
    private var suspendTask: Task<Void, Never>?
    private var stopped = false
    private let nowPlaying = NowPlayingController()
    private let audio = AudioSessionMonitor()

    init(tune: LiveTune, channels: [Item], account: SessionModel.Account) {
        self.tune = tune
        self.channels = channels
        self.account = account
    }

    var channel: Item { tune.channel }
    var row: GuideRow? { rowsByChannelId[channel.id] }
    func row(for channelId: String) -> GuideRow? { rowsByChannelId[channelId] }

    func start() {
        player.allowsExternalPlayback = true
        audio.start(
            isPlaying: { [weak self] in !(self?.paused ?? true) },
            onPause: { [weak self] in self?.pauseFromAudioSystem() },
            onResume: { [weak self] in self?.resumePlayback() }
        )
        bindRemoteCommands()
        play(tune)
        guideTask?.cancel()
        guideTask = Task { await loadGuide() }
        showHUD()
    }

    private func bindRemoteCommands() {
        nowPlaying.bindLive(
            onPlay: { [weak self] in self?.resumePlayback() },
            onPause: { [weak self] in self?.pausePlayback() },
            onToggle: { [weak self] in self?.togglePause() },
            onNextChannel: { [weak self] in Task { await self?.zap(step: 1) } },
            onPreviousChannel: { [weak self] in Task { await self?.zap(step: -1) } }
        )
    }

    private func play(_ tune: LiveTune) {
        cancelWatchers()
        leaseClosed = false
        let item = Self.livePlayerItem(url: tune.url)
        player.replaceCurrentItem(with: item)
        player.play()
        paused = false
        refreshNowPlaying(fetchArtwork: true)
        startReport = Task {
            try? await account.client.reportStart(PlaybackReport(itemId: tune.channel.id, positionTicks: 0, playSessionId: tune.playSessionId, liveStreamId: tune.leaseId))
        }
        watchers.append(Task { [weak self] in
            for await _ in NotificationCenter.default.notifications(named: AVPlayerItem.failedToPlayToEndTimeNotification, object: item) {
                await self?.playbackFailed()
            }
        })
        watchers.append(Task { [weak self] in
            for await status in item.publisher(for: \.status).values where status == .failed {
                await self?.playbackFailed()
            }
        })
    }

    private func cancelWatchers() {
        watchers.forEach { $0.cancel() }
        watchers = []
    }

    /// The playlist or a segment failed: tell the person and release the slot.
    private func playbackFailed() async {
        guard !tuning, !stopped, !suspendedForBackground else { return }
        error = CorrosionError.channelUnavailable.message
        paused = true
        player.pause()
        refreshNowPlaying()
        await releaseLease()
    }

    private func releaseLease() async {
        if let pending = releaseTask {
            await pending.value
            return
        }
        guard !leaseClosed else { return }
        leaseClosed = true
        let activeTune = tune
        let client = account.client
        let pendingStart = startReport
        let task = Task {
            await pendingStart?.value
            try? await client.reportStopped(PlaybackReport(itemId: activeTune.channel.id, positionTicks: 0, playSessionId: activeTune.playSessionId, liveStreamId: activeTune.leaseId))
            try? await client.closeLiveStream(activeTune.leaseId)
        }
        releaseTask = task
        await task.value
        if releaseTask == task { releaseTask = nil }
    }

    func loadGuide() async {
        let client = account.client
        async let airing = try? client.airingPrograms()
        async let upcoming = try? client.upcomingPrograms(from: Date(), limit: GuideComposer.upcomingLimit(channelCount: channels.count))
        guard let airingList = await airing else { return }
        rows = GuideComposer.rows(channels: channels, airing: airingList, upcoming: await upcoming ?? [])
    }

    func zap(step: Int) async {
        let anchorId = pendingTarget?.id ?? channel.id
        guard let next = GuideComposer.neighbor(of: anchorId, in: channels, step: step) else { return }
        await tune(to: next)
    }

    func lastChannel() async {
        guard let id = lastChannelId, let target = channels.first(where: { $0.id == id }) else { return }
        await tune(to: target)
    }

    func retry() async {
        await tune(to: pendingTarget ?? channel)
    }

    func tune(to target: Item, force: Bool = false) async {
        guard !stopped, !suspendedForBackground else {
            suspendedChannel = target
            return
        }
        let currentTargetId = pendingTarget?.id ?? channel.id
        guard force || target.id != currentTargetId || error != nil else { return }

        // Claim the next generation synchronously on @MainActor.
        // Never cancel an in-flight `client.tune` HTTP call: once `PlaybackInfo` reaches the server,
        // the server allocates a lease that we must receive and close if superseded or stopped.
        tuneGeneration += 1
        let myGeneration = tuneGeneration
        let priorTune = activeTuneTask

        tuning = true
        error = nil
        pendingTarget = target
        let previousChannelId = channel.id
        let client = account.client

        let task = Task { @MainActor [weak self] in
            // Serialize behind any prior tune (and its stale-lease close) so we stay within the server lease cap.
            await priorTune?.value
            guard let self, self.tuneGeneration == myGeneration else { return }
            defer {
                if self.tuneGeneration == myGeneration {
                    self.tuning = false
                }
            }
            cancelWatchers()
            player.pause()
            player.replaceCurrentItem(with: nil)
            // Release the active slot before taking a new one; the server caps leases per device.
            await releaseLease()
            guard self.tuneGeneration == myGeneration else { return }
            do {
                // Run PlaybackInfo in an unstructured Task so caller cancellation cannot abort it
                // after the server has already allocated a LiveStreamId lease.
                let fresh = try await Task { try await client.tune(target) }.value
                // If superseded or stopped while PlaybackInfo was in flight, immediately close the stale lease.
                guard self.tuneGeneration == myGeneration else {
                    await Task { try? await client.closeLiveStream(fresh.leaseId) }.value
                    return
                }
                if previousChannelId != target.id { lastChannelId = previousChannelId }
                tune = fresh
                pendingTarget = nil
                play(fresh)
                if hudVisible { showHUD() } else { flashBanner(target) }
            } catch {
                guard self.tuneGeneration == myGeneration else { return }
                self.error = (error as? CorrosionError)?.message ?? CorrosionError.channelUnavailable.message
            }
        }
        activeTuneTask = task
        await task.value
    }

    /// System audio interruption pause: preserves interruption auto-resume intent.
    func pauseFromAudioSystem() {
        player.pause()
        paused = true
        refreshNowPlaying()
    }

    /// Explicit user pause (UI or remote command): cancels pending interruption auto-resume.
    func pausePlayback() {
        audio.cancelPendingResume()
        pauseFromAudioSystem()
    }

    func resumePlayback() {
        player.play()
        paused = false
        refreshNowPlaying()
    }

    func togglePause() {
        if player.timeControlStatus == .paused {
            resumePlayback()
        } else {
            pausePlayback()
        }
        showHUD()
    }

    private func refreshNowPlaying(fetchArtwork: Bool = false) {
        guard !stopped, !suspendedForBackground else { return }
        let meta = NowPlayingMetadata.live(channel: channel, program: row?.now, paused: paused)
        nowPlaying.update(meta)
        guard fetchArtwork else { return }
        artworkTask?.cancel()
        guard let logoURL = account.client.channelLogoURL(channel, height: 300) else { return }
        artworkTask = Task { [weak self] in
            guard let (data, _) = try? await URLSessionTransport.defaultSession.data(from: logoURL),
                  !Task.isCancelled, let self, !self.stopped, !self.suspendedForBackground else { return }
            let current = NowPlayingMetadata.live(channel: self.channel, program: self.row?.now, paused: self.paused)
            self.nowPlaying.update(current, artworkData: data)
        }
    }

    /// Reevaluates background lease suspension whenever scene phase or PiP state changes.
    /// Uses a single cancellable grace timer so closing or failing PiP while backgrounded always releases the lease.
    func handleBackgroundState(isBackgrounded: Bool, grace: Duration = .milliseconds(500)) {
        self.isBackgrounded = isBackgrounded
        backgroundGraceTask?.cancel()
        backgroundGraceTask = nil
        guard !stopped else { return }
        if !isBackgrounded {
            Task { await resumeFromBackground() }
            return
        }
        if isPiPActive || suspendedForBackground { return }
        backgroundGraceTask = Task { [weak self] in
            try? await Task.sleep(for: grace)
            guard let self, !Task.isCancelled, !self.stopped, self.isBackgrounded, !self.isPiPActive else { return }
            await self.suspendForBackground()
        }
    }

    /// Releases the Live TV tuner lease (including any in-flight tune) when backgrounded without active PiP,
    /// so backgrounded devices never hold server tuner slots. Retains an awaitable task so foreground resume
    /// or teardown waits for cleanup to finish and never races against a newly opened lease.
    func suspendForBackground() async {
        if let existing = suspendTask {
            await existing.value
            return
        }
        guard !isPiPActive, !suspendedForBackground, !stopped else { return }
        suspendedForBackground = true
        suspendedChannel = pendingTarget ?? channel
        backgroundGraceTask?.cancel()
        backgroundGraceTask = nil
        artworkTask?.cancel()
        artworkTask = nil
        // Invalidate any in-flight PlaybackInfo so a slow channel switch closes its lease on arrival.
        tuneGeneration += 1
        let inFlightTune = activeTuneTask
        activeTuneTask = nil
        pendingTarget = nil
        tuning = false
        let suspendedLeaseId = tune.leaseId
        cancelWatchers()
        audio.cancelPendingResume()
        nowPlaying.clear()
        player.pause()
        paused = true
        player.replaceCurrentItem(with: nil)

        let task = Task { @MainActor in
            await inFlightTune?.value
            if self.tune.leaseId == suspendedLeaseId {
                await self.releaseLease()
            }
        }
        suspendTask = task
        await task.value
        if suspendTask == task { suspendTask = nil }
    }

    /// Re-tunes the current channel after returning from a background suspension.
    /// Waits for any in-flight suspension cleanup first so the old cleanup can never close the new lease.
    func resumeFromBackground() async {
        await suspendTask?.value
        guard suspendedForBackground, !stopped, !isBackgrounded else { return }
        let target = suspendedChannel ?? channel
        suspendedForBackground = false
        suspendedChannel = nil
        error = nil
        bindRemoteCommands()
        await tune(to: target, force: true)
    }

    func jumpToLive() {
        if let range = player.currentItem?.seekableTimeRanges.last?.timeRangeValue {
            player.seek(to: CMTimeRangeGetEnd(range))
        }
        player.play()
        paused = false
        refreshNowPlaying()
    }

    /// Let AVFoundation size the forward buffer from the playlist's target duration so
    /// reload backoffs and minor jitter never drain the buffer.
    static func livePlayerItem(url: URL) -> AVPlayerItem {
        AVPlayerItem(url: url)
    }

    /// True when paused or more than 20 s behind the live edge (past normal HLS holdback).
    static func isBehind(paused: Bool, current: Double, liveEnd: Double) -> Bool {
        if paused { return true }
        return liveEnd.isFinite && current.isFinite && liveEnd - current > 20
    }

    /// True when paused or behind the live edge.
    var isBehind: Bool {
        if paused { return true }
        guard let range = player.currentItem?.seekableTimeRanges.last?.timeRangeValue else { return false }
        return Self.isBehind(paused: false, current: player.currentTime().seconds, liveEnd: CMTimeRangeGetEnd(range).seconds)
    }

    func showHUD() {
        hudVisible = true
        hideTask?.cancel()
        hideTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(3))
            guard let self, !Task.isCancelled, !paused, !guideOpen, !stripOpen, error == nil else { return }
            hudVisible = false
        }
    }

    private func flashBanner(_ channel: Item) {
        banner = channel
        bannerTask?.cancel()
        bannerTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(2400))
            if !Task.isCancelled { self?.banner = nil }
        }
    }

    func stop() async {
        stopped = true
        backgroundGraceTask?.cancel()
        backgroundGraceTask = nil
        await suspendTask?.value
        tuneGeneration += 1
        let inFlightTune = activeTuneTask
        activeTuneTask = nil
        guideTask?.cancel()
        guideTask = nil
        cancelWatchers()
        hideTask?.cancel()
        bannerTask?.cancel()
        artworkTask?.cancel()
        artworkTask = nil
        nowPlaying.clear()
        audio.stop()
        #if os(iOS)
        pip.detach()
        #endif
        player.pause()
        player.replaceCurrentItem(with: nil)
        // Wait for any in-flight PlaybackInfo to finish and close its now-stale lease.
        await inFlightTune?.value
        await releaseLease()
    }
}

struct LivePlayerView: View {
    var initial: LiveTune
    var channels: [Item]
    var account: SessionModel.Account
    @State private var model: LivePlayerModel
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    @Environment(NetworkMonitor.self) private var network
    @Environment(\.dismiss) private var dismiss
    #if os(iOS)
    @Environment(\.scenePhase) private var scenePhase
    #endif

    enum Focus: Hashable { case stage, drawer }
    @FocusState private var focus: Focus?
    @FocusState private var stripFocus: String?
    @State private var drawerQuery = ""
    @State private var drawerGroup: String?
    @State private var clamshell: Clamshell?
    @State private var teardownToken: UUID?

    init(initial: LiveTune, channels: [Item], account: SessionModel.Account) {
        self.initial = initial
        self.channels = channels
        self.account = account
        _model = State(initialValue: LivePlayerModel(tune: initial, channels: channels, account: account))
    }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            // One tree in both postures, so folding never rebuilds the picture.
            // In a clamshell the picture takes the upper half and the deck the lower; nothing sits on the fold.
            VStack(spacing: 0) {
                #if os(iOS)
                PlayerLayerView(player: model.player) { layer in
                    model.pip.attach(to: layer)
                }
                .frame(height: clamshell?.band.minY)
                #else
                PlayerLayerView(player: model.player)
                    .frame(height: clamshell?.band.minY)
                #endif
                #if os(iOS)
                if let clamshell {
                    Color.black.frame(height: clamshell.band.height)
                    liveDeck
                        .frame(maxHeight: .infinity)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                }
                #endif
            }
            .ignoresSafeArea()
            // The deck carries the HUD, the banner and the guide while folded.
            if clamshell == nil, model.hudVisible || model.error != nil {
                hud.transition(.opacity)
            }
            if clamshell == nil, let banner = model.banner, !model.hudVisible {
                bannerView(banner).transition(.move(edge: .top).combined(with: .opacity))
            }
            if clamshell == nil, model.guideOpen {
                guideDrawer.transition(.move(edge: .trailing))
            }
            #if os(tvOS)
            if model.stripOpen {
                channelStrip.transition(.move(edge: .bottom).combined(with: .opacity))
            }
            #endif
            if let error = model.error {
                errorCard(error)
            }
        }
        .animation(.easeInOut(duration: 0.25), value: model.hudVisible)
        .animation(.easeInOut(duration: 0.25), value: model.guideOpen)
        .animation(.easeInOut(duration: 0.25), value: model.stripOpen)
        .animation(.easeInOut(duration: 0.2), value: model.banner)
        .haptic(.selection, trigger: model.channel.id)
        #if os(iOS)
        .statusBarHidden(clamshell == nil)
        .persistentSystemOverlays(clamshell == nil ? .hidden : .automatic)
        .readClamshell($clamshell)
        .animation(.easeInOut(duration: 0.25), value: clamshell)
        .onChange(of: clamshell) { _, folded in
            if folded != nil { model.guideOpen = false }
        }
        .onChange(of: scenePhase) { _, phase in
            model.handleBackgroundState(isBackgrounded: phase == .background)
        }
        .onChange(of: model.pip.isActive) { _, _ in
            model.handleBackgroundState(isBackgrounded: scenePhase == .background)
        }
        #endif
        .task {
            #if os(iOS)
            if let notice = network.status.cellularNotice {
                session.toast = Toast(notice)
            }
            #endif
            let liveModel = model
            teardownToken = playback.registerLiveTeardown {
                await liveModel.stop()
            }
            playback.claimLiveLease(initial.leaseId)
            model.start()
        }
        #if !os(tvOS)
        .background {
            // Hardware keyboard shortcuts for iPadOS and macOS Live TV.
            VStack {
                Button("Play/Pause") { model.togglePause() }.keyboardShortcut(.space, modifiers: [])
                Button("Previous Channel") { Task { await model.zap(step: -1) } }.keyboardShortcut(.upArrow, modifiers: [])
                Button("Next Channel") { Task { await model.zap(step: 1) } }.keyboardShortcut(.downArrow, modifiers: [])
                Button("Toggle Mute") { model.player.isMuted.toggle() }.keyboardShortcut("m", modifiers: [])
                Button("Close Live TV") { close() }.keyboardShortcut(.escape, modifiers: [])
            }
            .frame(width: 0, height: 0)
            .opacity(0.001)
            .accessibilityHidden(true)
        }
        #endif
        .onChange(of: model.stripOpen) { _, open in
            if open {
                // Land on the playing channel once the strip has scrolled to it.
                Task { @MainActor in stripFocus = model.channel.id }
            } else {
                focus = .stage
            }
        }
        .onChange(of: model.guideOpen) { _, open in
            focus = open ? .drawer : .stage
            if !open {
                drawerQuery = ""
                drawerGroup = nil
            }
        }
        .onDisappear {
            let token = teardownToken
            teardownToken = nil
            let model = model
            let playback = playback
            let stopTask = Task { @MainActor in
                await model.stop()
                playback.generation += 1
            }
            playback.trackPendingLiveTeardown(stopTask, unregistering: token)
        }
        .contentShape(Rectangle())
        .modifier(StageInput(model: model, focus: $focus, close: close, stageBottom: clamshell?.band.minY))
    }

    private func close() {
        playback.screen = nil
        dismiss()
    }

    private var hud: some View {
        VStack {
            HStack(alignment: .top) {
                #if !os(tvOS)
                Button { close() } label: { Image(systemName: "chevron.left") }
                    .glassPillStyle()
                    .accessibilityLabel("Close")
                #endif
                channelPill(model.channel, program: model.row?.now)
                Spacer()
                #if os(iOS)
                if model.pip.isPossible {
                    Button { model.pip.toggle() } label: {
                        Image(systemName: model.pip.isActive ? "pip.exit" : "pip.enter")
                    }
                    .glassPillStyle()
                    .accessibilityLabel(model.pip.isActive ? "Exit Picture in Picture" : "Picture in Picture")
                }
                AirPlayButton()
                    .frame(width: 44, height: 44)
                    .glass(Circle())
                    .accessibilityLabel("AirPlay")
                #endif
                livePill
            }
            Spacer()
            #if os(tvOS)
            Text("Up or down to change channel · Right for channels · Select for the Guide · Left for the last channel")
                .font(.system(size: Theme.caption, weight: .medium)).foregroundStyle(Theme.text2)
                .padding(.horizontal, 20).padding(.vertical, 12).glass()
            #else
            HStack(spacing: 12) {
                Button { Task { await model.zap(step: -1) } } label: { Image(systemName: "chevron.up") }.glassPillStyle().accessibilityLabel("Previous channel")
                Button { Task { await model.zap(step: 1) } } label: { Image(systemName: "chevron.down") }.glassPillStyle().accessibilityLabel("Next channel")
                Button { Task { await model.lastChannel() } } label: { Label("Last", systemImage: "arrow.uturn.backward") }.glassPillStyle()
                Button { model.togglePause() } label: { Image(systemName: model.paused ? "play.fill" : "pause.fill") }.glassPillStyle()
                    .accessibilityLabel(model.paused ? "Play" : "Pause")
                Spacer()
                Button { model.guideOpen.toggle() } label: { Label("Guide", systemImage: "list.bullet.rectangle") }.glassPillStyle()
            }
            #endif
        }
        .padding(Theme.safeInset / 2)
        .background(
            VStack {
                LinearGradient(colors: [.black.opacity(0.7), .clear], startPoint: .top, endPoint: .bottom).frame(height: 180)
                Spacer()
                LinearGradient(colors: [.clear, .black.opacity(0.7)], startPoint: .top, endPoint: .bottom).frame(height: 180)
            }
            .ignoresSafeArea()
            .allowsHitTesting(false)
        )
    }

    /// Re-evaluated every second so the behind-live state tracks the player.
    private var livePill: some View {
        TimelineView(.periodic(from: .now, by: 1)) { _ in
            let behind = model.isBehind
            Group {
                #if os(tvOS)
                liveLabel(behind: behind).padding(.horizontal, 20).padding(.vertical, 12).glass()
                #else
                Button { model.jumpToLive() } label: { liveLabel(behind: behind) }
                    .glassPillStyle()
                    .disabled(!behind)
                #endif
            }
        }
    }

    private func liveLabel(behind: Bool) -> some View {
        HStack(spacing: 6) {
            Circle().fill(behind ? Theme.text3 : Color.red).frame(width: 8, height: 8)
            Text(behind ? "Go live" : "LIVE").font(.system(size: Theme.caption, weight: .bold))
        }
        .foregroundStyle(Theme.text)
    }

    private func channelPill(_ channel: Item, program: Item?) -> some View {
        HStack(spacing: 12) {
            ChannelLogo(channel: channel, client: account.client, size: 44)
            VStack(alignment: .leading, spacing: 2) {
                Text(channel.name).font(.system(size: Theme.body, weight: .semibold)).foregroundStyle(Theme.text)
                Text([channel.number.map { "Ch \($0)" }, program?.name].compactMap { $0 }.joined(separator: " · "))
                    .font(.system(size: Theme.caption)).foregroundStyle(Theme.text2).lineLimit(1)
                if let row = model.row(for: channel.id), row.now != nil {
                    TimelineView(.periodic(from: .now, by: 30)) { context in
                        ProgressBar(fraction: row.progress(at: context.date), tint: Theme.accent).frame(width: 200)
                    }
                }
            }
        }
        .padding(10)
        .glass(RoundedRectangle(cornerRadius: 16))
    }

    private func bannerView(_ channel: Item) -> some View {
        VStack {
            channelPill(channel, program: model.row(for: channel.id)?.now)
                .padding(.top, Theme.safeInset / 2)
            Spacer()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Theme.safeInset / 2)
    }

    private var guideDrawer: some View {
        let now = Date()
        let groups = GuideComposer.groups(in: model.rows)
        let activeGroup = GuideComposer.selectedGroup(drawerGroup, in: groups)
        let visible = GuideComposer.filter(model.rows, group: activeGroup, query: drawerQuery)
        return HStack {
            Spacer()
            VStack(spacing: 0) {
                if GuideFilterBar.hasContent(groups: groups) {
                    GuideFilterBar(query: $drawerQuery, group: $drawerGroup, groups: groups)
                        .padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 8)
                }
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(spacing: 6) {
                            ForEach(visible) { row in
                                drawerRow(row, now: now)
                            }
                            if visible.isEmpty {
                                Text("No channels match.").font(.system(size: Theme.body)).foregroundStyle(Theme.text2)
                                    .frame(maxWidth: .infinity, alignment: .leading).padding(10)
                            }
                        }
                        .padding(.horizontal, 16).padding(.vertical, 8)
                    }
                    .onAppear { proxy.scrollTo(model.channel.id, anchor: .center) }
                }
            }
            .frame(width: drawerWidth)
            .glass(RoundedRectangle(cornerRadius: 24))
            .padding(16)
            .focused($focus, equals: .drawer)
            .focusSectionIfAvailable()
        }
        .onChange(of: groups) { drawerGroup = activeGroup }
        #if os(tvOS) || os(macOS)
        .onExitCommand { model.guideOpen = false }
        #endif
    }

    /// One channel in the drawer. The playing channel sits raised with a LIVE chip.
    private func drawerRow(_ row: GuideRow, now: Date) -> some View {
        let current = row.channel.id == model.channel.id
        return Button {
            model.guideOpen = false
            Task { await model.tune(to: row.channel) }
        } label: {
            HStack(spacing: 12) {
                ChannelLogo(channel: row.channel, client: account.client, size: 44)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        if let number = row.channel.number {
                            Text(number).font(.system(size: Theme.caption, weight: .semibold, design: .monospaced)).foregroundStyle(Theme.text3)
                        }
                        Text(row.channel.name).font(.system(size: Theme.body, weight: .semibold)).foregroundStyle(Theme.text).lineLimit(1)
                    }
                    Text(row.now?.name ?? "No guide data").font(.system(size: Theme.caption)).foregroundStyle(Theme.text2).lineLimit(1)
                    if row.now != nil { ProgressBar(fraction: row.progress(at: now), tint: Theme.accent) }
                }
                Spacer(minLength: 0)
                if current { LiveBadge() }
            }
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(current ? Theme.glassStrong : .clear, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(current ? Theme.rim : .clear, lineWidth: 1))
        }
        .cardStyle()
        .id(row.channel.id)
    }

    #if os(iOS)
    /// The lower half of a clamshell fold: what is on, the zap controls, and the channel list with its filters.
    private var liveDeck: some View {
        let now = Date()
        let groups = GuideComposer.groups(in: model.rows)
        let activeGroup = GuideComposer.selectedGroup(drawerGroup, in: groups)
        let visible = GuideComposer.filter(model.rows, group: activeGroup, query: drawerQuery)
        return VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center, spacing: 10) {
                Button { close() } label: { Image(systemName: "chevron.left") }
                    .glassPillStyle()
                    .accessibilityLabel("Close")
                channelPill(model.channel, program: model.row?.now)
                Spacer(minLength: 0)
            }
            ScrollView(.horizontal) {
                HStack(spacing: 10) {
                    Button { Task { await model.zap(step: -1) } } label: { Image(systemName: "chevron.up") }.glassPillStyle().accessibilityLabel("Previous channel")
                    Button { Task { await model.zap(step: 1) } } label: { Image(systemName: "chevron.down") }.glassPillStyle().accessibilityLabel("Next channel")
                    Button { Task { await model.lastChannel() } } label: { Label("Last", systemImage: "arrow.uturn.backward") }.glassPillStyle()
                    Button { model.togglePause() } label: { Image(systemName: model.paused ? "play.fill" : "pause.fill") }.glassPillStyle()
                        .accessibilityLabel(model.paused ? "Play" : "Pause")
                    livePill
                    AirPlayButton().frame(width: 44, height: 44).accessibilityLabel("AirPlay")
                }
                .padding(.vertical, 4)
            }
            .scrollIndicators(.hidden)
            .scrollClipDisabled()
            if GuideFilterBar.hasContent(groups: groups) {
                GuideFilterBar(query: $drawerQuery, group: $drawerGroup, groups: groups)
            }
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 6) {
                        ForEach(visible) { row in
                            drawerRow(row, now: now)
                        }
                        if visible.isEmpty {
                            Text("No channels match.").font(.system(size: Theme.body)).foregroundStyle(Theme.text2)
                                .frame(maxWidth: .infinity, alignment: .leading).padding(10)
                        }
                    }
                    .padding(.bottom, 28)
                }
                .scrollIndicators(.hidden)
                .onAppear { proxy.scrollTo(model.channel.id, anchor: .center) }
            }
        }
        .padding(.horizontal, Theme.safeInset)
        .padding(.top, 16)
        .background(Theme.canvas)
        .onChange(of: groups) { drawerGroup = activeGroup }
    }
    #endif

    #if os(tvOS)
    /// Channel logos along the bottom: left and right browse, Select tunes, Menu closes.
    private var channelStrip: some View {
        VStack {
            Spacer()
            ScrollViewReader { proxy in
                ScrollView(.horizontal) {
                    LazyHStack(spacing: 20) {
                        ForEach(model.channels) { channel in
                            Button {
                                model.stripOpen = false
                                Task { await model.tune(to: channel) }
                            } label: {
                                stripTile(channel)
                            }
                            .cardStyle()
                            .focused($stripFocus, equals: channel.id)
                            .id(channel.id)
                        }
                    }
                    .padding(.horizontal, Theme.safeInset)
                    .padding(.vertical, 28)
                }
                .scrollIndicators(.hidden)
                .scrollClipDisabled()
                .onAppear { proxy.scrollTo(model.channel.id, anchor: .center) }
            }
            .background(
                LinearGradient(colors: [.clear, .black.opacity(0.85)], startPoint: .top, endPoint: .bottom)
                    .ignoresSafeArea()
                    .allowsHitTesting(false)
            )
            .focusSectionIfAvailable()
        }
    }

    private func stripTile(_ channel: Item) -> some View {
        let current = channel.id == model.channel.id
        return VStack(spacing: 8) {
            ZStack(alignment: .topTrailing) {
                ChannelLogo(channel: channel, client: account.client, size: 96)
                if current { LiveBadge().offset(x: 18, y: -10) }
            }
            Text([channel.number, GuideGrid.displayName(channel.name)].compactMap { $0 }.joined(separator: " "))
                .font(.system(size: Theme.caption, weight: .semibold)).foregroundStyle(Theme.text).lineLimit(1)
            Text(model.row(for: channel.id)?.now?.name ?? " ")
                .font(.system(size: Theme.caption - 2)).foregroundStyle(Theme.text2).lineLimit(1)
        }
        .frame(width: 210)
        .padding(.vertical, 14)
    }
    #endif

    private var drawerWidth: CGFloat {
        #if os(tvOS)
        560
        #else
        360
        #endif
    }

    private func errorCard(_ text: String) -> some View {
        VStack(spacing: 16) {
            Text(text).font(.system(size: Theme.shelfTitle, weight: .semibold)).foregroundStyle(Theme.text).multilineTextAlignment(.center)
            HStack {
                Button { Task { await model.retry() } } label: { Label("Retry", systemImage: "arrow.clockwise") }.glassPillStyle()
                Button { close() } label: { Label("Close", systemImage: "xmark") }.playPillStyle()
            }
        }
        .padding(28)
        .glass(RoundedRectangle(cornerRadius: 24))
        .frame(maxWidth: 520)
    }
}

/// Remote, keyboard and touch input for the live stage, one block per platform.
struct StageInput: ViewModifier {
    var model: LivePlayerModel
    var focus: FocusState<LivePlayerView.Focus?>.Binding
    var close: () -> Void
    /// In a clamshell, the bottom of the picture in window coordinates. Swipes below it belong to the deck.
    var stageBottom: CGFloat? = nil

    #if os(macOS)
    private func playerShortcut(_ action: () -> Void) -> KeyPress.Result {
        guard !model.guideOpen else { return .ignored }
        action()
        return .handled
    }
    #endif

    func body(content: Content) -> some View {
        #if os(tvOS)
        content
            .focusable()
            .focused(focus, equals: .stage)
            .onAppear { focus.wrappedValue = .stage }
            .onMoveCommand { direction in
                guard !model.guideOpen, !model.stripOpen else { return }
                switch direction {
                case .up: Task { await model.zap(step: -1) }
                case .down: Task { await model.zap(step: 1) }
                case .left: Task { await model.lastChannel() }
                case .right: if model.error == nil { model.stripOpen = true }
                @unknown default: model.showHUD()
                }
            }
            .onTapGesture {
                if model.error == nil, !model.stripOpen { model.guideOpen.toggle() }
            }
            .onPlayPauseCommand { model.togglePause() }
            .onExitCommand {
                if model.stripOpen {
                    model.stripOpen = false
                } else if model.guideOpen {
                    model.guideOpen = false
                } else {
                    close()
                }
            }
        #elseif os(macOS)
        content
            .focusable()
            .focused(focus, equals: .stage)
            .onAppear { focus.wrappedValue = .stage }
            .onKeyPress(.upArrow) { playerShortcut { Task { await model.zap(step: -1) } } }
            .onKeyPress(.downArrow) { playerShortcut { Task { await model.zap(step: 1) } } }
            .onKeyPress(.space) { playerShortcut { model.togglePause() } }
            .onKeyPress(.escape) {
                if model.guideOpen { model.guideOpen = false } else { close() }
                return .handled
            }
            .onKeyPress(characters: .init(charactersIn: "gG")) { _ in
                playerShortcut { model.guideOpen = true }
            }
            .onKeyPress(characters: .init(charactersIn: "lL")) { _ in
                playerShortcut { Task { await model.lastChannel() } }
            }
            .onContinuousHover { _ in model.showHUD() }
        #else
        content
            .onTapGesture { model.showHUD() }
            .gesture(
                DragGesture(minimumDistance: 56, coordinateSpace: .global).onEnded { value in
                    if let stageBottom, value.startLocation.y >= stageBottom { return }
                    let dx = value.translation.width, dy = value.translation.height
                    if abs(dy) > abs(dx) {
                        Task { await model.zap(step: dy < 0 ? 1 : -1) }
                    } else if stageBottom != nil {
                        // Folded, the channel list already sits in the deck.
                    } else if dx < 0 {
                        model.guideOpen = true
                    } else if model.guideOpen {
                        model.guideOpen = false
                    }
                }
            )
        #endif
    }
}

/// AVPlayerLayer host without system controls, for the custom Live TV HUD.
#if os(macOS)
struct PlayerLayerView: NSViewRepresentable {
    var player: AVPlayer

    func makeNSView(context: Context) -> PlayerHostView {
        let view = PlayerHostView()
        view.playerLayer.player = player
        return view
    }

    func updateNSView(_ nsView: PlayerHostView, context: Context) {
        nsView.playerLayer.player = player
    }
}

final class PlayerHostView: NSView {
    let playerLayer = AVPlayerLayer()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        playerLayer.videoGravity = .resizeAspect
        layer?.addSublayer(playerLayer)
    }

    required init?(coder: NSCoder) { fatalError("unused") }

    override func layout() {
        super.layout()
        playerLayer.frame = bounds
    }
}
#else
struct PlayerLayerView: UIViewRepresentable {
    var player: AVPlayer
    var onLayer: ((AVPlayerLayer) -> Void)? = nil

    func makeUIView(context: Context) -> PlayerHostView {
        let view = PlayerHostView()
        view.playerLayer.player = player
        onLayer?(view.playerLayer)
        return view
    }

    func updateUIView(_ uiView: PlayerHostView, context: Context) {
        uiView.playerLayer.player = player
        onLayer?(uiView.playerLayer)
    }
}

final class PlayerHostView: UIView {
    override class var layerClass: AnyClass { AVPlayerLayer.self }
    var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
}
#endif
