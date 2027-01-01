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
    private(set) var player = AVPlayer()
    var rows: [GuideRow] = [] {
        didSet {
            rowsByChannelId = Dictionary(uniqueKeysWithValues: rows.map { ($0.channel.id, $0) })
            cachedGroups = GuideComposer.groups(in: rows)
            refreshNowPlaying()
        }
    }
    private var rowsByChannelId: [String: GuideRow] = [:]
    @ObservationIgnored private var cachedGroups: [String] = []
    /// Cached M3U category groups for the drawer and clamshell deck.
    var groups: [String] {
        _ = rows
        return cachedGroups
    }
    var banner: Item?
    var hudVisible = true
    var guideOpen = false {
        didSet { if !guideOpen { showHUD() } }
    }
    /// The Guide drawer's category. It carries into the full guide and back.
    var drawerGroup: String?
    /// The full time grid, expanded from the Guide drawer on Apple TV and in Mac Couch Mode.
    var fullGuide: LiveModel? {
        didSet { if fullGuide == nil { showHUD() } }
    }
    /// The tvOS surf picker: the channel a swipe points at, or nil when closed.
    /// The first swipe only reveals it; later swipes step it and it snaps (tunes) once they stop.
    private(set) var surfTarget: Item?
    /// The last surf step: -1 up, 1 down, 0 for the reveal.
    private(set) var surfDirection = 0
    /// True when neither the drawer nor the full guide covers the stage.
    var overlaysClosed: Bool { !guideOpen && fullGuide == nil }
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
    private var surfTask: Task<Void, Never>?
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

    // Better Picture: a sharper feed loads in a second, hidden player and replaces the first.
    private(set) var better = BetterPicture.none
    /// The pill outlives the HUD while it reports a result.
    private(set) var betterFlash = false
    private(set) var incoming: AVPlayer?
    private(set) var outgoing: AVPlayer?
    private var incomingTune: LiveTune?
    /// The hidden picture's layer. The swap waits until it has a frame to show.
    @ObservationIgnored weak var incomingLayer: AVPlayerLayer?
    /// Closes the leases an upgrade or a cancel left behind.
    private var betterCloses: Task<Void, Never>?
    /// A pause outlasted the wait, so Play starts the change again. Holds its `silent`.
    private var heldChange: Bool?
    private var offer: LiveUpgrade?
    private var onBetter = false
    /// A remembered channel upgrades without the loading pill.
    private var betterSilent = false
    /// Claimed synchronously, so a zap, a cancel or stop() supersedes an upgrade in flight.
    private var betterGeneration = 0
    private var betterTimer: Task<Void, Never>?
    private var offerTask: Task<Void, Never>?
    private var flashTask: Task<Void, Never>?
    /// Channels whose sharper feed failed here. They no longer upgrade by themselves.
    private var betterFailed: Set<String> = []
    var betterTiming = BetterPictureTiming()
    var betterMemory = BetterPictureMemory()
    #if os(tvOS)
    var betterEnabled = true
    #else
    var betterEnabled = false
    #endif
    /// True once a hidden player shows video, nil when it failed. Tests replace it.
    var pictureReady: @MainActor (AVPlayer) -> Bool? = { player in
        guard let item = player.currentItem, item.status != .failed else { return nil }
        return item.status == .readyToPlay && player.timeControlStatus == .playing
    }

    /// Tests without a window replace the layer check.
    var frameReady: (@MainActor () -> Bool)?

    init(tune: LiveTune, channels: [Item], account: SessionModel.Account) {
        self.tune = tune
        self.channels = channels
        self.account = account
    }

    var channel: Item { tune.channel }
    var row: GuideRow? { rowsByChannelId[channel.id] }
    func row(for channelId: String) -> GuideRow? { rowsByChannelId[channelId] }

    func start() {
        guard !stopped else { return }
        player.allowsExternalPlayback = true
        audio.start(
            isPlaying: { [weak self] in !(self?.paused ?? true) },
            onPause: { [weak self] in self?.pauseFromAudioSystem() },
            onResume: { [weak self] in self?.resumePlayback() }
        )
        bindRemoteCommands()
        play(tune, freshTune: true)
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

    private func play(_ tune: LiveTune, freshTune: Bool) {
        let item = Self.livePlayerItem(url: tune.url)
        player.replaceCurrentItem(with: item)
        player.play()
        paused = false
        adopt(tune, item: item, freshTune: freshTune)
        lookForBetter(after: betterTiming.settle)
    }

    /// Reports and watches the stream that now plays.
    private func adopt(_ tune: LiveTune, item: AVPlayerItem, freshTune: Bool = false) {
        cancelWatchers()
        leaseClosed = false
        if let url = LiveSync.playlist(tune.url) {
            watchers.append(Task { [player] in await LiveSync.follow(player, item: item, url: url, freshTune: freshTune) })
        }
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

    /// When a dead stream last retuned by itself.
    private var recoveredAt: ContinuousClock.Instant?

    /// The playlist or a segment failed. The server drops a stream nobody reads (sleep, Home), so retune once
    /// by itself; if it fails again within a minute, tell the person and release the slot.
    func playbackFailed() async {
        guard !tuning, !stopped, !suspendedForBackground else { return }
        if onBetter, !paused {
            betterFailed.insert(channel.id)
            recoveredAt = .now
            await tune(to: channel, force: true)
            if error == nil { flash(.dropped, for: betterTiming.notice) }
            return
        }
        if !paused, recoveredAt.map({ $0.duration(to: .now) > .seconds(60) }) ?? true {
            recoveredAt = .now
            await tune(to: channel, force: true)
            return
        }
        endBetter()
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
        endBetter()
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
                play(fresh, freshTune: previousChannelId != target.id && currentTargetId != target.id)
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
        incoming?.pause()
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
        resumeBetter()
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
        let betterClosed = endBetter()
        cancelWatchers()
        audio.cancelPendingResume()
        nowPlaying.clear()
        player.pause()
        paused = true
        player.replaceCurrentItem(with: nil)

        let task = Task { @MainActor in
            await inFlightTune?.value
            await betterClosed?.value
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
        resumeBetter()
        refreshNowPlaying()
    }

    /// Let AVFoundation size the forward buffer from the playlist's target duration so
    /// reload backoffs and minor jitter never drain the buffer.
    static func livePlayerItem(url: URL) -> AVPlayerItem {
        AVPlayerItem(url: LiveSync.playlist(url) ?? url)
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
            guard let self, !Task.isCancelled, !paused, overlaysClosed, surfTarget == nil, error == nil else { return }
            hudVisible = false
        }
    }

    /// How long the picker rests on a stepped channel before it tunes.
    static let surfSettle: Duration = .milliseconds(1200)
    /// How long a reveal with no step stays up.
    static let surfReveal: Duration = .seconds(3)

    /// A swipe up (-1) or down (1). Reveals the picker first; steps it after that.
    func surf(step: Int) {
        guard let target = surfTarget else {
            surfTarget = pendingTarget ?? channel
            surfDirection = 0
            scheduleSurf(after: Self.surfReveal, commit: false)
            showHUD()
            return
        }
        surfTarget = GuideComposer.neighbor(of: target.id, in: channels, step: step) ?? target
        surfDirection = step
        scheduleSurf(after: Self.surfSettle, commit: true)
        showHUD()
    }

    /// Tunes the picked channel now. Select calls this; the settle timer calls it too.
    func commitSurf() async {
        guard let target = surfTarget else { return }
        cancelSurf()
        await tune(to: target)
    }

    func cancelSurf() {
        surfTask?.cancel()
        surfTask = nil
        surfTarget = nil
        surfDirection = 0
        showHUD()
    }

    private func scheduleSurf(after delay: Duration, commit: Bool) {
        surfTask?.cancel()
        surfTask = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard let self, !Task.isCancelled else { return }
            if commit { await commitSurf() } else { cancelSurf() }
        }
    }

    /// Swaps the Guide drawer for the full time grid, keeping the drawer's category.
    func expandGuide() {
        let guide = LiveModel(account: account)
        guide.channels = channels
        guide.rows = rows
        guide.group = drawerGroup
        guide.loaded = true
        fullGuide = guide
        guideOpen = false
    }

    /// Back from the full guide: the drawer again, on the category the grid ended on.
    func collapseGuide() {
        drawerGroup = fullGuide?.group
        fullGuide = nil
        guideOpen = true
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
        let betterClosed = endBetter()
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
        surfTask?.cancel()
        nowPlaying.clear()
        audio.stop()
        #if os(iOS)
        pip.detach()
        #endif
        player.pause()
        player.replaceCurrentItem(with: nil)
        // Wait for any in-flight PlaybackInfo to finish and close its now-stale lease.
        await inFlightTune?.value
        await betterClosed?.value
        await releaseLease()
    }

    // MARK: Better Picture

    /// Players from back to front. The next picture loads behind the current one.
    var pictures: [AVPlayer] { [incoming, player, outgoing].compactMap { $0 } }

    /// The pill shows with the HUD, while loading, and briefly after a result.
    var betterVisible: Bool {
        betterEnabled && better != .none && overlaysClosed && error == nil && surfTarget == nil
            && (hudVisible || better.isLoading || betterFlash)
    }

    /// Select would press the pill now.
    var betterSelected: Bool { betterVisible && hudVisible && better.pressable }

    /// Select on the stage: tune the picked channel, press the pill, or show the HUD.
    func select() async {
        guard overlaysClosed else { return }
        if surfTarget != nil {
            await commitSurf()
        } else if error != nil {
            await retry()
        } else if betterSelected {
            pressBetter()
            showHUD()
        } else {
            showHUD()
            if better == .none { lookForBetter(after: .zero) }
        }
    }

    private func pressBetter() {
        flashTask?.cancel()
        betterFlash = false
        switch better {
        case .ready:
            betterMemory.set(channel.id, true)
            if betterTimer != nil {
                // Already loading for a remembered channel: show it.
                betterSilent = false
                better = .loading
            } else {
                changePicture(silent: false)
            }
        case .loading, .slow, .returning:
            // Canceling an upgrade forgets the channel; canceling the way back keeps the sharp feed.
            betterMemory.set(channel.id, onBetter)
            cancelIncoming()
            better = restingBetter
        case .on:
            betterMemory.set(channel.id, false)
            changePicture(silent: false)
        case .none, .notice:
            break
        }
    }

    /// The pill's state when nothing loads and nothing is announced.
    private var restingBetter: BetterPicture {
        offer.map { onBetter ? .on($0.name) : .ready($0.name) } ?? .none
    }

    /// The layer may not be attached yet, or may still belong to an earlier picture.
    private func showsFrame(_ next: AVPlayer) -> Bool {
        guard let layer = incomingLayer, layer.player === next else { return false }
        return layer.isReadyForDisplay
    }

    private func resumeBetter() {
        incoming?.play()
        if let silent = heldChange {
            heldChange = nil
            changePicture(silent: silent)
        }
    }

    private func lookForBetter(after delay: Duration) {
        guard betterEnabled, !stopped else { return }
        offerTask?.cancel()
        let current = tune
        offerTask = Task { [weak self, client = account.client] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            let found = await client.liveUpgrade(for: current)
            guard let self, !Task.isCancelled, !self.stopped, !self.tuning, self.tune == current,
                  self.better == .none || self.betterFlash, let found else { return }
            self.offer = found
            if self.better == .none { self.better = .ready(found.name) }
            if !self.paused, self.betterMemory.contains(current.channel.id), !self.betterFailed.contains(current.channel.id) {
                self.changePicture(silent: true)
            }
        }
    }

    /// Loads the other feed of this channel behind the current picture, then swaps.
    private func changePicture(silent: Bool) {
        guard !tuning, !stopped, !suspendedForBackground, error == nil, let offer else { return }
        betterGeneration += 1
        let mine = betterGeneration
        let up = !onBetter
        heldChange = nil
        let current = tune
        let client = account.client
        betterSilent = silent
        if !silent { better = up ? .loading : .returning }
        betterTimer = Task { [weak self, timing = betterTiming] in
            try? await Task.sleep(for: timing.slow)
            guard let self, !Task.isCancelled, self.betterGeneration == mine else { return }
            if self.better == .loading { self.better = .slow }
            try? await Task.sleep(for: timing.limit - timing.slow)
            guard !Task.isCancelled, self.betterGeneration == mine else { return }
            if self.paused {
                // Free the second stream during a long pause.
                self.cancelIncoming()
                self.heldChange = silent
                return
            }
            self.changeFailed(.failed, up: up)
        }
        let closes = betterCloses
        Task { [weak self] in
            // A device may hold two leases, so an earlier attempt's lease goes first.
            await closes?.value
            guard self?.betterGeneration == mine else { return }
            do {
                let fresh = up ? try await client.open(offer, channel: current.channel) : try await client.openStandard(beside: current)
                guard let self, self.betterGeneration == mine else {
                    try? await client.closeLiveStream(fresh.leaseId)
                    return
                }
                let next = AVPlayer()
                next.allowsExternalPlayback = true
                next.isMuted = true
                next.replaceCurrentItem(with: Self.livePlayerItem(url: fresh.url))
                self.incomingTune = fresh
                self.incoming = next
                if !self.paused { next.play() }
                while true {
                    guard let ready = self.pictureReady(next) else { throw CorrosionError.channelUnavailable }
                    if ready, self.frameReady?() ?? self.showsFrame(next), !self.paused { break }
                    try await Task.sleep(for: .milliseconds(50))
                    guard self.betterGeneration == mine else { return }
                }
                self.swap(to: next, tune: fresh, up: up)
            } catch {
                guard let self, self.betterGeneration == mine else { return }
                var why = BetterPicture.failed
                if case CorrosionError.rateLimited = error { why = .busy }
                self.changeFailed(why, up: up)
            }
        }
    }

    private func swap(to next: AVPlayer, tune fresh: LiveTune, up: Bool) {
        betterGeneration += 1
        betterTimer?.cancel()
        betterTimer = nil
        let old = player
        let oldTune = tune
        let pendingStart = startReport
        next.volume = old.volume
        next.isMuted = old.isMuted
        old.isMuted = true
        incoming = nil
        incomingTune = nil
        outgoing = old
        player = next
        tune = fresh
        onBetter = up
        if let item = next.currentItem { adopt(fresh, item: item) }
        if up, let offer {
            if betterSilent { better = .on(offer.name) } else { flash(.on(offer.name), for: betterTiming.confirm) }
        } else {
            // The way back opened a new lease, so its offer needs a new token.
            better = .none
            lookForBetter(after: .zero)
        }
        closeLater { [self, client = account.client, fade = betterTiming.fade] in
            try? await Task.sleep(for: fade)
            old.pause()
            old.replaceCurrentItem(with: nil)
            if outgoing === old { outgoing = nil }
            await pendingStart?.value
            try? await client.reportStopped(PlaybackReport(itemId: oldTune.channel.id, positionTicks: 0, playSessionId: oldTune.playSessionId, liveStreamId: oldTune.leaseId))
            try? await client.closeLiveStream(oldTune.leaseId)
        }
    }

    private func changeFailed(_ why: BetterPicture, up: Bool) {
        let silent = betterSilent
        cancelIncoming()
        guard up else {
            // Keep the sharp picture. Giving up its lease may free no slot, if others watch it too.
            flash(why == .busy ? .busy : .stuck, for: betterTiming.notice)
            return
        }
        betterFailed.insert(channel.id)
        better = restingBetter
        if !silent { flash(why, for: betterTiming.notice) }
    }

    /// Shows a result past the HUD. A notice then gives way to the offer.
    private func flash(_ state: BetterPicture, for time: Duration) {
        guard betterEnabled else { return }
        better = state
        betterFlash = true
        flashTask?.cancel()
        flashTask = Task { [weak self] in
            try? await Task.sleep(for: time)
            guard let self, !Task.isCancelled else { return }
            self.betterFlash = false
            if case .notice = self.better { self.better = self.restingBetter }
        }
    }

    /// Drops a picture still loading and closes its lease. A lease still being opened closes on arrival.
    private func cancelIncoming() {
        betterGeneration += 1
        heldChange = nil
        betterTimer?.cancel()
        betterTimer = nil
        incoming?.pause()
        incoming?.replaceCurrentItem(with: nil)
        incoming = nil
        guard let lease = incomingTune?.leaseId else { return }
        incomingTune = nil
        closeLater { [client = account.client] in try? await client.closeLiveStream(lease) }
    }

    private func closeLater(_ close: @escaping @MainActor () async -> Void) {
        let prior = betterCloses
        betterCloses = Task {
            await close()
            await prior?.value
        }
    }

    /// The channel changes or playback ends: forget everything about its better picture.
    /// Returns the closes still under way. It leaves out a lease still being opened, which can take
    /// ten seconds and closes on arrival, so the next channel never waits for it.
    @discardableResult
    private func endBetter() -> Task<Void, Never>? {
        offerTask?.cancel()
        flashTask?.cancel()
        betterFlash = false
        better = .none
        offer = nil
        onBetter = false
        cancelIncoming()
        return betterCloses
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
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    #if !os(macOS)
    @Environment(\.scenePhase) private var scenePhase
    #endif
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass
    #endif

    enum Focus: Hashable { case stage, drawer, expand, retry }
    @FocusState private var focus: Focus?
    #if os(macOS)
    @Environment(\.couch) private var remote
    #endif
    @State private var drawerQuery = ""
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
                ZStack {
                    // Each player keeps its own layer, so a swap never shows an empty frame.
                    ForEach(model.pictures, id: \.self) { player in
                        let leaving = player === model.outgoing
                        PlayerLayerView(player: player) { layer in
                            if player === model.incoming { model.incomingLayer = layer }
                        }
                            .opacity(leaving ? 0 : 1)
                            .animation(reduceMotion ? nil : .easeInOut(duration: 0.25), value: leaving)
                    }
                }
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
            if clamshell == nil, (model.hudVisible || model.error != nil) && model.fullGuide == nil {
                hud.transition(.opacity)
            }
            if model.betterVisible { betterPill.transition(.opacity) }
            if clamshell == nil, let banner = model.banner, !model.hudVisible {
                bannerView(banner).transition(.move(edge: .top).combined(with: .opacity))
            }
            if clamshell == nil, model.guideOpen {
                LiveGuideDrawerView(
                    model: model,
                    account: account,
                    drawerQuery: $drawerQuery,
                    focus: $focus,
                    drawerWidth: drawerWidth,
                    drawerLogo: drawerLogo,
                    couchGuide: couchGuide
                )
                    #if os(macOS)
                    .environment(\.remoteLayer, 11)
                    #endif
                    .transition(.move(edge: .trailing))
            }
            #if !os(iOS)
            if let target = model.surfTarget {
                surfPicker(target).transition(.move(edge: .leading).combined(with: .opacity))
            }
            #endif
            #if os(tvOS)
            if let guide = model.fullGuide {
                fullGuide(guide).transition(.opacity)
            }
            #elseif os(macOS)
            if let guide = model.fullGuide {
                fullGuide(guide)
                    .environment(\.remoteLayer, 11)
                    .transition(.opacity)
            }
            #endif
            if let error = model.error, model.overlaysClosed {
                retryButton(error)
                    #if os(macOS)
                    .environment(\.remoteLayer, 12)
                    #endif
            }
        }
        .animation(.easeInOut(duration: 0.25), value: model.hudVisible)
        .animation(.easeInOut(duration: 0.25), value: model.betterVisible)
        .animation(.easeInOut(duration: 0.25), value: model.guideOpen)
        .animation(.easeInOut(duration: 0.25), value: model.fullGuide == nil)
        .animation(.easeInOut(duration: 0.25), value: model.surfTarget == nil)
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
        .onChange(of: model.pip.isActive) { _, _ in
            model.handleBackgroundState(isBackgrounded: scenePhase == .background)
        }
        #endif
        #if !os(macOS)
        .onChange(of: scenePhase) { _, phase in
            model.handleBackgroundState(isBackgrounded: phase == .background)
        }
        #endif
        #if os(macOS)
        .modifier(MacPlayback(player: model.player))
        .onAppear {
            remote?.player = handleRemote
            // Moving left past the Guide drawer's edge expands the full guide, as on Apple TV.
            weak let couchRemote = remote
            remote?.edge = { [model] action in
                guard action == .left, model.guideOpen, couchRemote?.couchLayout == true else { return false }
                model.expandGuide()
                return true
            }
            remote?.unobstructed = { !model.hudVisible && model.overlaysClosed && model.surfTarget == nil && model.error == nil }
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
                Button("Previous Channel") { channelKey(-1) }.keyboardShortcut(.upArrow, modifiers: [])
                Button("Next Channel") { channelKey(1) }.keyboardShortcut(.downArrow, modifiers: [])
                Button("Toggle Mute") { model.player.isMuted.toggle() }.keyboardShortcut("m", modifiers: [])
                Button("Close Live TV") { close() }.keyboardShortcut(.escape, modifiers: [])
            }
            .frame(width: 0, height: 0)
            .opacity(0.001)
            .accessibilityHidden(true)
        }
        #endif
        .onChange(of: model.guideOpen) { _, open in
            #if os(macOS)
            if !open {
                remote?.cancelInput()
                remote?.field = remote?.browsingField
            }
            // The full guide places the remote on the playing channel itself.
            if model.fullGuide == nil {
                Task { @MainActor in remote?.focusDefault() }
            }
            #endif
            if open {
                focus = .drawer
            } else {
                drawerQuery = ""
                if model.fullGuide == nil {
                    focus = restingFocus
                    model.drawerGroup = nil
                }
            }
        }
        .onChange(of: model.fullGuide == nil) { _, closed in
            if closed, !model.guideOpen { focus = restingFocus }
            #if os(macOS)
            if closed {
                remote?.cancelInput()
                remote?.field = remote?.browsingField
                Task { @MainActor in remote?.focusDefault() }
            }
            #endif
        }
        #if os(tvOS)
        .onChange(of: model.error == nil) { _, cleared in
            // An open guide keeps the remote; closing it rests on Retry.
            if model.overlaysClosed { focus = cleared ? .stage : .retry }
        }
        #endif
        .onChange(of: focus) { _, value in
            // Moving left past the drawer's edge expands it into the full guide.
            if value == .expand { model.expandGuide() }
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

    #if !os(tvOS)
    /// Up or Down on a hardware keyboard. The Mac steps the surf picker as Apple TV does; iPad zaps at once.
    private func channelKey(_ step: Int) {
        #if os(macOS)
        guard model.overlaysClosed else { return }
        model.surf(step: step)
        #else
        Task { await model.zap(step: step) }
        #endif
    }
    #endif

    #if os(macOS)
    private func handleRemote(_ action: RemoteAction) -> Bool {
        guard let remote else { return false }
        switch action {
        case .back where model.surfTarget != nil: model.cancelSurf()
        case .select where model.surfTarget != nil: Task { await model.commitSurf() }
        // Back from the full guide returns to the drawer, as Menu does on Apple TV.
        case .back where model.fullGuide != nil:
            // The full guide's search clears and closes first.
            if model.fullGuide?.clearSearch() != true { model.collapseGuide() }
        case .guide where model.fullGuide != nil: model.fullGuide = nil
        case .voiceSearch, .keyboard, .search:
            if let guide = model.fullGuide {
                guide.searching = true
                remote.attach(Bindable(guide).query)
            } else {
                model.guideOpen = true
                remote.attach($drawerQuery)
            }
            remote.input(action)
        case .back where model.guideOpen:
            if !drawerQuery.isEmpty || model.drawerGroup != nil { drawerQuery = ""; model.drawerGroup = nil }
            else { model.guideOpen = false }
        case .home, .back: remote.leave(action, playback: playback) { await model.stop() }
        case .guide: model.guideOpen.toggle()
        case .playPause: model.togglePause()
        case .louder, .quieter: model.player.adjustVolume(action)
        case .lastChannel: Task { await model.channelCommand(action) }
        case .up, .down:
            guard model.overlaysClosed, model.error == nil else { return false }
            Task { await model.channelCommand(action) }
        case .left, .right:
            // As on Apple TV, a sideways swipe opens the Guide drawer.
            guard model.overlaysClosed, model.error == nil else { return false }
            model.cancelSurf()
            model.guideOpen = true
        case .select where !model.hudVisible && model.overlaysClosed && model.error == nil: model.togglePause()
        default: return false
        }
        return true
    }
    #endif

    private func close() {
        #if os(macOS)
        remote?.leave(.back, playback: playback) { await model.stop() }
        #else
        playback.screen = nil
        dismiss()
        #endif
    }

    private var isCompactWidth: Bool {
        #if os(iOS)
        horizontalSizeClass == .compact
        #else
        false
        #endif
    }

    private var hud: some View {
        VStack(alignment: .leading, spacing: 10) {
            if isCompactWidth {
                HStack(spacing: 8) {
                    #if !os(tvOS)
                    Button { close() } label: { Image(systemName: "chevron.left") }
                        .glassPillStyle()
                        .accessibilityLabel("Close")
                    #endif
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
                channelPill(model.channel, program: model.row?.now)
            } else {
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
            }
            Spacer()
            #if !os(tvOS)
            HStack(spacing: isCompactWidth ? 8 : 12) {
                Button { Task { await model.zap(step: -1) } } label: { Image(systemName: "chevron.up") }.glassPillStyle().accessibilityLabel("Previous channel")
                Button { Task { await model.zap(step: 1) } } label: { Image(systemName: "chevron.down") }.glassPillStyle().accessibilityLabel("Next channel")
                if isCompactWidth {
                    Button { Task { await model.lastChannel() } } label: { Image(systemName: "arrow.uturn.backward") }.glassPillStyle().accessibilityLabel("Last")
                } else {
                    Button { Task { await model.lastChannel() } } label: { Label("Last", systemImage: "arrow.uturn.backward") }.glassPillStyle()
                }
                Button { model.togglePause() } label: { Image(systemName: model.paused ? "play.fill" : "pause.fill") }.glassPillStyle()
                    .remotePriority(2)
                    .accessibilityLabel(model.paused ? "Play" : "Pause")
                Spacer(minLength: 4)
                Button { model.guideOpen.toggle() } label: { Label("Guide", systemImage: "list.bullet.rectangle") }.glassPillStyle()
            }
            #endif
        }
        .padding(.horizontal, isCompactWidth ? 16 : Theme.safeInset / 2)
        .padding(.vertical, Theme.safeInset / 2)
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

    /// Beside the LIVE pill. It holds that place after the HUD fades, so it never slides.
    private var betterPill: some View {
        HStack(alignment: .top, spacing: 24) {
            BetterPicturePill(state: model.better, selected: model.betterSelected)
            livePill.hidden()
        }
        .padding(.horizontal, Theme.safeInset / 2)
        .padding(.top, Theme.safeInset / 2 - 7)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
        .allowsHitTesting(false)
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

    /// The drawer expands into the full time grid on Apple TV and in Mac Couch Mode.
    private var couchGuide: Bool {
        #if os(tvOS)
        true
        #elseif os(macOS)
        remote?.couchLayout == true
        #else
        false
        #endif
    }

    #if os(iOS)
    /// The lower half of a clamshell fold: what is on, the zap controls, and the channel list with its filters.
    private var liveDeck: some View {
        let now = Date()
        let groups = model.groups
        let activeGroup = GuideComposer.selectedGroup(model.drawerGroup, in: groups)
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
                GuideFilterBar(query: $drawerQuery, group: Bindable(model).drawerGroup, groups: groups)
            }
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 6) {
                        ForEach(visible) { row in
                            LiveDrawerRowView(row: row, current: row.channel.id == model.channel.id, now: now, logoSize: drawerLogo, client: account.client) {
                                model.guideOpen = false
                                Task { await model.tune(to: row.channel) }
                            }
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
        .onChange(of: groups) { model.drawerGroup = activeGroup }
    }
    #endif

    #if !os(iOS)
    /// The channel a swipe points at, between its neighbours. Rows slide as it steps,
    /// and the arrow on the side it moved toward lights up.
    private func surfPicker(_ target: Item) -> some View {
        let window = surfWindow(around: target)
        return VStack(alignment: .leading, spacing: 10) {
            Image(systemName: "chevron.up")
                .foregroundStyle(model.surfDirection < 0 ? Theme.text : Theme.text3)
                .frame(maxWidth: .infinity)
            ForEach(window, id: \.id) { channel in
                surfRow(channel, selected: channel.id == target.id)
            }
            Image(systemName: "chevron.down")
                .foregroundStyle(model.surfDirection > 0 ? Theme.text : Theme.text3)
                .frame(maxWidth: .infinity)
        }
        .font(.system(size: Theme.body, weight: .bold))
        .padding(20)
        .frame(width: surfWidth)
        .glass(RoundedRectangle(cornerRadius: 24))
        .animation(.spring(duration: 0.3, bounce: 0.25), value: target.id)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .padding(.leading, Theme.safeInset / 2)
        .allowsHitTesting(false)
    }

    /// Previous, target and next, without repeats when the lineup is short.
    private func surfWindow(around target: Item) -> [Item] {
        var window: [Item] = []
        for step in -1...1 {
            if let channel = step == 0 ? target : GuideComposer.neighbor(of: target.id, in: model.channels, step: step),
               !window.contains(where: { $0.id == channel.id }) {
                window.append(channel)
            }
        }
        return window
    }

    private func surfRow(_ channel: Item, selected: Bool) -> some View {
        let program = model.row(for: channel.id)?.now
        return HStack(spacing: 14) {
            ChannelLogo(channel: channel, client: account.client, size: selected ? surfLogo : surfLogo * 2 / 3)
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    if let number = channel.number {
                        Text(number).font(.system(size: Theme.caption, weight: .semibold, design: .monospaced)).foregroundStyle(Theme.text3)
                    }
                    Text(GuideGrid.displayName(channel.name))
                        .font(.system(size: selected ? Theme.body : Theme.caption, weight: .semibold)).foregroundStyle(Theme.text).lineLimit(1)
                    Spacer(minLength: 0)
                    if channel.id == model.channel.id { LiveBadge() }
                }
                Text(program?.name ?? "No guide data")
                    .font(.system(size: Theme.caption)).foregroundStyle(Theme.text2).lineLimit(1)
                if selected, let row = model.row(for: channel.id), row.now != nil {
                    ProgressBar(fraction: row.progress(at: Date()), tint: Theme.accent)
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(selected ? Theme.glassStrong : .clear, in: RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(selected ? Theme.rim : .clear, lineWidth: 1))
        .opacity(selected ? 1 : 0.55)
    }

    private var surfWidth: CGFloat {
        #if os(tvOS)
        600
        #else
        400
        #endif
    }

    private var surfLogo: CGFloat {
        #if os(tvOS)
        72
        #else
        52
        #endif
    }
    #endif

    #if os(tvOS) || os(macOS)
    /// The time grid over a dark scrim. The playing video continues behind it.
    private func fullGuide(_ guide: LiveModel) -> some View {
        ZStack {
            Color.black.opacity(0.88).ignoresSafeArea()
            GuideGridView(model: guide, account: account, startChannelId: model.channel.id) { channel in
                model.fullGuide = nil
                Task { await model.tune(to: channel) }
            }
            .focusSectionIfAvailable()
        }
    }
    #endif

    private var drawerWidth: CGFloat {
        #if os(tvOS)
        640
        #else
        360
        #endif
    }

    private var drawerLogo: CGFloat {
        #if os(tvOS)
        64
        #else
        44
        #endif
    }

    /// Where the remote rests with no guide open: the picture, or Retry while the stream is stopped.
    private var restingFocus: Focus {
        #if os(tvOS)
        model.error == nil ? .stage : .retry
        #else
        .stage
        #endif
    }

    /// A stopped stream shows only Retry; the reason is for VoiceOver.
    private func retryButton(_ reason: String) -> some View {
        Button { Task { await model.retry() } } label: { Label("Retry", systemImage: "arrow.clockwise") }
            .playPillStyle()
            #if os(tvOS)
            .focused($focus, equals: .retry)
            #endif
            .accessibilityHint(reason)
    }
}

/// Isolated Live TV Guide drawer so tvOS focus moves inside the channel list never re-evaluate `LivePlayerView` or `PlayerLayerView`.
private struct LiveGuideDrawerView: View {
    var model: LivePlayerModel
    var account: SessionModel.Account
    @Binding var drawerQuery: String
    var focus: FocusState<LivePlayerView.Focus?>.Binding
    var drawerWidth: CGFloat
    var drawerLogo: CGFloat
    var couchGuide: Bool

    var body: some View {
        let now = Date()
        let groups = model.groups
        let activeGroup = GuideComposer.selectedGroup(model.drawerGroup, in: groups)
        let visible = GuideComposer.filter(model.rows, group: activeGroup, query: drawerQuery)
        HStack(spacing: 0) {
            Spacer()
            #if os(tvOS)
            // Focus lands here when moving left off a row; it expands the full guide.
            Color.white.opacity(0.001).frame(width: 2).frame(maxHeight: .infinity)
                .focusable()
                .focused(focus, equals: .expand)
            #endif
            VStack(spacing: 0) {
                if couchGuide {
                    HStack {
                        Text("Guide").font(.system(size: Theme.shelfTitle, weight: .bold)).foregroundStyle(Theme.text)
                        Spacer()
                        Button { model.expandGuide() } label: {
                            Label("Full guide", systemImage: "arrow.up.left.and.arrow.down.right")
                        }
                        .glassPillStyle()
                    }
                    .padding(.horizontal, 24).padding(.top, 20)
                }
                if GuideFilterBar.hasContent(groups: groups) {
                    GuideFilterBar(query: $drawerQuery, group: Bindable(model).drawerGroup, groups: groups, clipped: true)
                        .padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 8)
                }
                LiveDrawerListView(
                    visible: visible,
                    currentChannelId: model.channel.id,
                    now: now,
                    logoSize: drawerLogo,
                    client: account.client
                ) { channel in
                    model.guideOpen = false
                    Task { await model.tune(to: channel) }
                }
            }
            .frame(width: drawerWidth)
            .frame(maxHeight: .infinity)
            .clipShape(RoundedRectangle(cornerRadius: 24))
            .glass(RoundedRectangle(cornerRadius: 24))
            .padding(16)
            .focused(focus, equals: .drawer)
            .focusSectionIfAvailable()
        }
        .onChange(of: groups) { model.drawerGroup = activeGroup }
        #if os(tvOS) || os(macOS)
        .onExitCommand { model.guideOpen = false }
        #endif
    }
}

/// Owns drawer list focus so swiping channels in the drawer does not re-filter `model.rows`.
private struct LiveDrawerListView: View {
    var visible: [GuideRow]
    var currentChannelId: String
    var now: Date
    var logoSize: CGFloat
    var client: CorrosionClient
    var onSelect: (Item) -> Void
    @FocusState private var drawerFocus: String?

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 6) {
                    ForEach(visible) { row in
                        LiveDrawerRowView(
                            row: row,
                            current: row.channel.id == currentChannelId,
                            now: now,
                            logoSize: logoSize,
                            client: client,
                            drawerFocus: $drawerFocus
                        ) {
                            onSelect(row.channel)
                        }
                    }
                    if visible.isEmpty {
                        Text("No channels match.").font(.system(size: Theme.body)).foregroundStyle(Theme.text2)
                            .frame(maxWidth: .infinity, alignment: .leading).padding(10)
                    }
                }
                .padding(.horizontal, 16).padding(.vertical, 8)
            }
            .onAppear {
                proxy.scrollTo(currentChannelId, anchor: .center)
                Task { @MainActor in drawerFocus = currentChannelId }
            }
        }
    }
}

/// One channel row shared by the guide drawer and the iOS clamshell deck.
private struct LiveDrawerRowView: View {
    var row: GuideRow
    var current: Bool
    var now: Date
    var logoSize: CGFloat
    var client: CorrosionClient
    var drawerFocus: FocusState<String?>.Binding? = nil
    var action: () -> Void

    var body: some View {
        let button = Button(action: action) {
            HStack(spacing: 14) {
                ChannelLogo(channel: row.channel, client: client, size: logoSize)
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        if let number = row.channel.number {
                            Text(number).font(.system(size: Theme.caption, weight: .semibold, design: .monospaced)).foregroundStyle(.tertiary)
                        }
                        Text(row.displayName).font(.system(size: Theme.body, weight: .semibold)).lineLimit(1)
                        Spacer(minLength: 0)
                        if current { LiveBadge() }
                    }
                    Text(row.now?.name ?? "No guide data").font(.system(size: Theme.caption)).foregroundStyle(.secondary).lineLimit(1)
                    ProgressBar(fraction: row.now == nil ? 0 : row.progress(at: now), tint: Theme.accent)
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            #if !os(tvOS)
            .foregroundStyle(Theme.text)
            .background(current ? Theme.glassStrong : .clear, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(current ? Theme.rim : .clear, lineWidth: 1))
            #endif
        }
        #if os(tvOS)
        // Flat rows like the full guide: white when focused, no lift past the panel edge.
        Group {
            if let drawerFocus {
                button
                    .buttonStyle(GridCellStyle(live: current))
                    .focused(drawerFocus, equals: row.channel.id)
            } else {
                button.buttonStyle(GridCellStyle(live: current))
            }
        }
        .id(row.channel.id)
        #else
        button
            .cardStyle()
            .remotePriority(current ? 3 : 1)
            .id(row.channel.id)
        #endif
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
        guard model.overlaysClosed else { return .ignored }
        action()
        return .handled
    }

    private func openGuide() {
        guard model.error == nil else { return }
        model.cancelSurf()
        model.guideOpen = true
    }
    #endif

    func body(content: Content) -> some View {
        #if os(tvOS)
        content
            // Retry takes the remote while the stream is stopped.
            .focusable(model.error == nil)
            .focused(focus, equals: .stage)
            .onAppear { focus.wrappedValue = .stage }
            // Siri Remote swipes and D-pad presses (clickpad ring, older remotes) both arrive here.
            .onMoveCommand { direction in
                guard model.overlaysClosed, model.error == nil else { return }
                switch direction {
                case .up: model.surf(step: -1)
                case .down: model.surf(step: 1)
                case .left, .right:
                    model.cancelSurf()
                    model.guideOpen = true
                @unknown default: model.showHUD()
                }
            }
            .onTapGesture {
                Task { await model.select() }
            }
            .onLongPressGesture {
                if model.overlaysClosed, model.surfTarget == nil { Task { await model.lastChannel() } }
            }
            .onPlayPauseCommand { model.togglePause() }
            .onExitCommand {
                if model.surfTarget != nil {
                    model.cancelSurf()
                } else if model.fullGuide != nil {
                    model.collapseGuide()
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
            // Up and Down drive the surf picker as on Apple TV: the first press reveals it, later ones
            // step it, and it tunes 1.2 s after the last press or at once on Return.
            .onKeyPress(.upArrow) { playerShortcut { model.surf(step: -1) } }
            .onKeyPress(.downArrow) { playerShortcut { model.surf(step: 1) } }
            .onKeyPress(.return) {
                guard model.surfTarget != nil else { return .ignored }
                Task { await model.commitSurf() }
                return .handled
            }
            .onKeyPress(.leftArrow) { playerShortcut { openGuide() } }
            .onKeyPress(.rightArrow) { playerShortcut { openGuide() } }
            .onKeyPress(.space) { playerShortcut { model.togglePause() } }
            .onKeyPress(.escape) {
                if model.surfTarget != nil {
                    model.cancelSurf()
                } else if model.fullGuide != nil {
                    model.collapseGuide()
                } else if model.guideOpen {
                    model.guideOpen = false
                } else {
                    close()
                }
                return .handled
            }
            .onKeyPress(characters: .init(charactersIn: "gG")) { _ in
                playerShortcut { openGuide() }
            }
            .onKeyPress(characters: .init(charactersIn: "lL")) { _ in
                playerShortcut { Task { await model.lastChannel() } }
            }
            .onContinuousHover { phase in if case .active = phase { model.showHUD() } }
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
    var onLayer: ((AVPlayerLayer) -> Void)? = nil

    func makeNSView(context: Context) -> PlayerHostView {
        let view = PlayerHostView()
        view.playerLayer.player = player
        onLayer?(view.playerLayer)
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
