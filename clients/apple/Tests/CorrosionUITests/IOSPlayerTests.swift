import CorrosionKit
import Foundation
import Testing
@testable import CorrosionUI

@Suite @MainActor struct IOSPlayerTests {
    @Test func nowPlayingMetadataFormatsMoviesEpisodesAndLiveChannels() {
        let movie = Item(id: "m1", name: "Harbor Lights", type: .movie, productionYear: 2023)
        let vod = NowPlayingMetadata.vod(item: movie, position: 120, duration: 7200, playing: true, rate: 1.25)
        #expect(vod.title == "Harbor Lights")
        #expect(vod.subtitle == "2023")
        #expect(vod.duration == 7200)
        #expect(vod.elapsed == 120)
        #expect(vod.rate == 1.25)
        #expect(!vod.isLiveStream)

        let paused = NowPlayingMetadata.vod(item: movie, position: 120, duration: 7200, playing: false, rate: 1.25)
        #expect(paused.rate == 0)

        let ep = Item(id: "e1", name: "Undertow", type: .episode, indexNumber: 3, parentIndexNumber: 2, seriesName: "Tides")
        let epMeta = NowPlayingMetadata.vod(item: ep, position: 45, duration: 2400, playing: true)
        #expect(epMeta.title == "Undertow")
        #expect(epMeta.subtitle == "Tides · S2 E3")

        let ch = Item(id: "c1", name: "News", type: .tvChannel, number: "7")
        let prog = Item(id: "p1", name: "Evening Report", type: .other)
        let liveWithProg = NowPlayingMetadata.live(channel: ch, program: prog, paused: false)
        #expect(liveWithProg.title == "Evening Report")
        #expect(liveWithProg.subtitle == "Ch 7 · News")
        #expect(liveWithProg.isLiveStream)
        #expect(liveWithProg.rate == 1)

        let liveNoProg = NowPlayingMetadata.live(channel: ch, program: nil, paused: true)
        #expect(liveNoProg.title == "News")
        #expect(liveNoProg.subtitle == "Ch 7")
        #expect(liveNoProg.rate == 0)
    }

    @Test func nowPlayingArtworkRequestHandlerRunsOffMainThread() throws {
        // Minimal valid 1x1 RGBA PNG
        let png = Data([
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
            0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
            0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
            0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41,
            0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
            0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99,
            0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
            0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ])
        let artwork = try #require(NowPlayingController.makeArtwork(from: png))
        let hasImage = DispatchQueue.global().sync {
            artwork.image(at: CGSize(width: 1, height: 1)) != nil
        }
        #expect(hasImage)
    }

    @Test func audioInterruptionAndRouteChangeDecisions() {
        #expect(AudioSessionDecision.onInterruption(
            typeRaw: AudioSessionDecision.interruptionBegan, optionsRaw: 0, wasPlayingBeforeInterruption: true
        ) == .pause)
        #expect(AudioSessionDecision.onInterruption(
            typeRaw: AudioSessionDecision.interruptionEnded, optionsRaw: AudioSessionDecision.shouldResumeOption, wasPlayingBeforeInterruption: true
        ) == .resume)
        #expect(AudioSessionDecision.onInterruption(
            typeRaw: AudioSessionDecision.interruptionEnded, optionsRaw: 0, wasPlayingBeforeInterruption: true
        ) == .none)
        #expect(AudioSessionDecision.onInterruption(
            typeRaw: AudioSessionDecision.interruptionEnded, optionsRaw: AudioSessionDecision.shouldResumeOption, wasPlayingBeforeInterruption: false
        ) == .none)
        #expect(AudioSessionDecision.shouldPauseOnRouteChange(reasonRaw: AudioSessionDecision.oldDeviceUnavailable))
        #expect(!AudioSessionDecision.shouldPauseOnRouteChange(reasonRaw: 1))
    }

    @Test func livePlayerReleasesLeaseOnBackgroundWithoutPiPAndRetunesOnReturn() async throws {
        let t = ScriptedTransport()
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        t.respond("POST", "/Items/c1/PlaybackInfo", body: """
        {"PlaySessionId":"lease-2","MediaSources":[{"Id":"c1","LiveStreamId":"lease-2","Path":"/Videos/c1/live.m3u8?LiveStreamId=lease-2"}]}
        """)
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let c1 = Item(id: "c1", name: "One", type: .tvChannel, number: "1")
        let initial = LiveTune(channel: c1, leaseId: "lease-1", url: server, playSessionId: "lease-1")
        let model = LivePlayerModel(tune: initial, channels: [c1], account: account)

        // When PiP is active, backgrounding keeps the lease open.
        #if !os(iOS)
        model.isPiPActive = true
        await model.suspendForBackground()
        #expect(!model.suspendedForBackground)
        #expect(t.calls.filter { $0.hasPrefix("POST /LiveStreams/Close") }.isEmpty)
        model.isPiPActive = false
        #endif

        // Without PiP, backgrounding closes the lease and returning re-tunes the same channel.
        await model.suspendForBackground()
        #expect(model.suspendedForBackground)
        #expect(t.calls.contains("POST /LiveStreams/Close?LiveStreamId=lease-1"))

        await model.resumeFromBackground()
        #expect(!model.suspendedForBackground)
        #expect(model.tune.leaseId == "lease-2")
        await model.stop()
        #expect(t.calls.contains("POST /LiveStreams/Close?LiveStreamId=lease-2"))
    }

    @Test func contextMenuQuickActionsMatchItemStateAndType() {
        let unwatched = Item(id: "m1", name: "Harbor", type: .movie, userData: UserData())
        #expect(ItemQuickActions.actions(for: unwatched) == [
            .play(resume: false),
            .toggleWatched(targetPlayed: true),
            .toggleFavorite(targetFavorite: true),
        ])

        let inProgress = Item(
            id: "m2", name: "Deep Field", type: .movie,
            userData: UserData(playbackPositionTicks: 500_000_000, played: false, isFavorite: true)
        )
        #expect(ItemQuickActions.actions(for: inProgress, hasInfo: true) == [
            .play(resume: true),
            .startOver,
            .moreInfo,
            .toggleWatched(targetPlayed: true),
            .toggleFavorite(targetFavorite: false),
        ])

        let series = Item(id: "s1", name: "Tides", type: .series, userData: UserData())
        #expect(ItemQuickActions.actions(for: series) == [
            .play(resume: false),
            .toggleFavorite(targetFavorite: true),
        ])

        // Partial Jellyfin SearchHints without UserData omit speculative watched/favorite toggles.
        let partialMovie = Item(id: "m2", name: "Hint Movie", type: .movie)
        #expect(ItemQuickActions.actions(for: partialMovie, hasInfo: true) == [
            .play(resume: false),
            .moreInfo,
        ])

        let ep = Item(
            id: "e1", name: "Pilot", type: .episode, seriesId: "s1",
            userData: UserData(playbackPositionTicks: 0, played: true, isFavorite: false)
        )
        #expect(ItemQuickActions.actions(for: ep, hasSeriesLink: true) == [
            .play(resume: false),
            .goToSeries(seriesId: "s1"),
            .toggleWatched(targetPlayed: false),
            .toggleFavorite(targetFavorite: true),
        ])

        let channel = Item(id: "c1", name: "News", type: .tvChannel)
        #expect(ItemQuickActions.actions(for: channel).isEmpty)
    }

    @Test func libraryModelRefreshReloadsPageZeroCleanly() async throws {
        let t = ScriptedTransport()
        t.respond("GET", "/Items", body: "{\"Items\":[{\"Id\":\"m1\",\"Name\":\"Alpha\",\"Type\":\"Movie\"}],\"TotalRecordCount\":1}")
        t.respond("GET", "/Items", body: "{\"Items\":[{\"Id\":\"m1\",\"Name\":\"Alpha\",\"Type\":\"Movie\"},{\"Id\":\"m2\",\"Name\":\"Beta\",\"Type\":\"Movie\"}],\"TotalRecordCount\":2}")
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)

        let model = LibraryModel(tab: .movies, account: account)
        await model.loadMore()
        #expect(model.items.map(\.name) == ["Alpha"])
        #expect(model.total == 1)

        await model.refresh()
        #expect(model.items.map(\.name) == ["Alpha", "Beta"])
        #expect(model.total == 2)
        #expect(model.error == nil)
    }

    @Test func spotlightIdentifierRoundTripsAndRejectsInvalidValues() {
        let id = SpotlightIndexer.identifier(for: "movie-123")
        #expect(SpotlightIndexer.itemId(fromIdentifier: id) == "movie-123")
        #expect(SpotlightIndexer.itemId(fromIdentifier: "other:movie-123") == nil)
        #expect(SpotlightIndexer.itemId(fromIdentifier: "corrosion:item:") == nil)
    }

    @Test func networkStatusAndMonitorTrackConnectivityChanges() {
        let monitor = NetworkMonitor(initialStatus: NetworkStatus(isConnected: true, isExpensive: false, isConstrained: false))
        #expect(monitor.status.offlineBanner == nil)
        #expect(monitor.status.cellularNotice == nil)

        monitor.apply(NetworkStatus(isConnected: true, isExpensive: true, isConstrained: false))
        #expect(monitor.status.offlineBanner == nil)
        #expect(monitor.status.cellularNotice == "Streaming over cellular")

        monitor.apply(NetworkStatus(isConnected: true, isExpensive: true, isConstrained: true))
        #expect(monitor.status.cellularNotice == "Streaming in Low Data Mode")

        monitor.apply(NetworkStatus(isConnected: false, isExpensive: false, isConstrained: false))
        #expect(monitor.status.offlineBanner == "No network connection")
        #expect(monitor.status.cellularNotice == nil)
    }

    @Test func secondSelectDuringASlowTuneOpensNoSecondPlayer() async throws {
        let t = ScriptedTransport()
        t.respond("POST", "/Items/c1/PlaybackInfo", body: #"{"MediaSources":[{"Id":"c1","LiveStreamId":"first","Path":"/fixture"}]}"#)
        t.delay("POST", "/Items/c1/PlaybackInfo", by: .milliseconds(80))
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data(#"{"AccessToken":"tok","User":{"Id":"u1","Name":"Ada"}}"#.utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let channel = Item(id: "c1", name: "News", type: .tvChannel, number: "7")
        let playback = PlaybackCoordinator()
        let select = { @MainActor in await Navigation.tune(channel, channels: [channel], account: account, session: session, playback: playback) }
        let first = Task { await select() }
        try await Task.sleep(for: .milliseconds(20))
        await select()
        #expect(playback.screen == nil, "The first tune is still running")
        await first.value
        await select()
        #expect(playback.screen?.id == "live-first")
        #expect(t.calls.filter { $0.contains("PlaybackInfo") }.count == 1)
    }

    @Test func navigationRouterDispatchesTabsSearchItemsAndLiveGating() async throws {
        let t = ScriptedTransport()
        t.respond("GET", "/Items/m7", body: #"{"Id":"m7","Name":"Arrival","Type":"Movie"}"#)
        t.respond("GET", "/Items/s9", body: #"{"Id":"s9","Name":"Severance","Type":"Series"}"#)
        let (session, _, _) = makeSession(t)
        let userJSON = #"{"Id":"u1","Name":"Ada","Policy":{"IsAdministrator":false,"EnableLiveTvAccess":false}}"#
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data(#"{"AccessToken":"tok","User":\#(userJSON)}"#.utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let playback = PlaybackCoordinator()
        let router = NavigationRouter()

        // Search deep link switches tab, resets stack, and queues search query.
        let initialReset = router.resetToken
        router.open(.search(query: "arrival"))
        await router.dispatchIfReady(account: account, session: session, playback: playback)
        #expect(router.selectedTab == .search)
        #expect(router.resetToken > initialReset)
        let firstSearch = router.consumePendingSearchUpdate()
        #expect(firstSearch.shouldUpdate == true)
        #expect(firstSearch.query == "arrival")
        #expect(router.consumePendingSearchUpdate().shouldUpdate == false)

        // Queryless Search Quick Action resets stack and clears previous query.
        router.open(.search(query: nil))
        await router.dispatchIfReady(account: account, session: session, playback: playback)
        let clearedSearch = router.consumePendingSearchUpdate()
        #expect(clearedSearch.shouldUpdate == true)
        #expect(clearedSearch.query == "")

        // Movie item deep link switches to Movies and queues the item.
        await router.perform(.item(itemId: "m7"), account: account, session: session, playback: playback)
        #expect(router.selectedTab == .movies)
        #expect(router.consumePendingItem(for: .movies)?.id == "m7")

        // Series item deep link switches to Shows and queues the item.
        await router.perform(.item(itemId: "s9"), account: account, session: session, playback: playback)
        #expect(router.selectedTab == .shows)
        #expect(router.consumePendingItem(for: .shows)?.id == "s9")

        // Live TV deep link respects account policy when disabled.
        await router.perform(.tab(.live), account: account, session: session, playback: playback)
        #expect(router.selectedTab == .shows)
        #expect(session.toast?.text.contains("Live TV") == true)
    }

    @Test func audioInterruptionCancelledByHeadphoneDisconnectDoesNotAutoResume() {
        var machine = AudioSessionStateMachine()
        #expect(machine.handleInterruption(typeRaw: AudioSessionDecision.interruptionBegan, optionsRaw: 0, isCurrentlyPlaying: true) == .pause)
        #expect(machine.shouldResumeAfterInterruption == true)
        // Headphones unplug mid-interruption: must clear automatic speaker resume.
        #expect(machine.handleRouteChange(reasonRaw: AudioSessionDecision.oldDeviceUnavailable) == true)
        #expect(machine.shouldResumeAfterInterruption == false)
        #expect(machine.handleInterruption(
            typeRaw: AudioSessionDecision.interruptionEnded,
            optionsRaw: AudioSessionDecision.shouldResumeOption,
            isCurrentlyPlaying: false
        ) == .none)
    }

    @Test func backgroundDuringDelayedLiveZapClosesBothLeasesAndRetunesTargetOnReturn() async throws {
        let ch1 = Item(id: "c1", name: "News", type: .tvChannel, number: "1")
        let ch2 = Item(id: "c2", name: "Sports", type: .tvChannel, number: "2")
        let t = ScriptedTransport()
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        t.delay("POST", "/Items/c2/PlaybackInfo", by: .milliseconds(120))
        t.respond("POST", "/Items/c2/PlaybackInfo", body: """
            {"PlaySessionId":"p2","MediaSources":[{"Id":"c2","LiveStreamId":"lease-b","TranscodingUrl":"/Videos/c2/live.m3u8?LiveStreamId=lease-b"}]}
            """)
        t.respond("POST", "/Items/c2/PlaybackInfo", body: """
            {"PlaySessionId":"p3","MediaSources":[{"Id":"c2","LiveStreamId":"lease-b2","TranscodingUrl":"/Videos/c2/live.m3u8?LiveStreamId=lease-b2"}]}
            """)

        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let initial = LiveTune(channel: ch1, leaseId: "lease-a", url: URL(string: "http://tv.test/Videos/c1/live.m3u8?LiveStreamId=lease-a")!, playSessionId: "p1")
        let model = LivePlayerModel(tune: initial, channels: [ch1, ch2], account: account)

        // Start zapping to ch2 (delayed PlaybackInfo), wait until PlaybackInfo is genuinely in flight,
        // then background before the reply arrives.
        let zapTask = Task { await model.tune(to: ch2) }
        for _ in 0..<40 where !t.snapshotCalls().contains(where: { $0.hasPrefix("POST /Items/c2/PlaybackInfo") }) {
            try await Task.sleep(for: .milliseconds(5))
        }
        await model.suspendForBackground()
        await zapTask.value

        #expect(model.suspendedForBackground == true)
        let closedLeases = t.snapshotCalls().filter { $0.hasPrefix("POST /LiveStreams/Close") }
        #expect(closedLeases.contains { $0.contains("LiveStreamId=lease-a") })
        #expect(closedLeases.contains { $0.contains("LiveStreamId=lease-b") })

        // Returning to foreground re-tunes the channel the user requested (ch2).
        t.delay("POST", "/Items/c2/PlaybackInfo", by: .zero)
        await model.resumeFromBackground()
        #expect(model.suspendedForBackground == false)
        #expect(model.channel.id == "c2")
        #expect(model.tune.leaseId == "lease-b2")
        await model.stop()
    }

    @Test func closingPiPWhileBackgroundedReleasesLeaseWithoutForegrounding() async throws {
        let ch1 = Item(id: "c1", name: "News", type: .tvChannel, number: "1")
        let t = ScriptedTransport()
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let initial = LiveTune(channel: ch1, leaseId: "lease-pip", url: URL(string: "http://tv.test/Videos/c1/live.m3u8?LiveStreamId=lease-pip")!, playSessionId: "p1")
        let model = LivePlayerModel(tune: initial, channels: [ch1], account: account)

        // App backgrounds while PiP is active: lease stays open.
        model.isPiPActive = true
        model.handleBackgroundState(isBackgrounded: true, grace: .milliseconds(25))
        try await Task.sleep(for: .milliseconds(60))
        #expect(model.suspendedForBackground == false)
        #expect(t.snapshotCalls().filter { $0.hasPrefix("POST /LiveStreams/Close") }.isEmpty)

        // User closes PiP from Home Screen while still backgrounded: grace expires and lease closes.
        model.isPiPActive = false
        model.handleBackgroundState(isBackgrounded: true, grace: .milliseconds(25))
        // Suspension and the subsequent lease release run in separate main-actor tasks.
        let deadline = ContinuousClock.now + .seconds(2)
        while ContinuousClock.now < deadline,
              !t.snapshotCalls().contains(where: { $0.hasPrefix("POST /LiveStreams/Close") }) {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(model.suspendedForBackground == true)
        #expect(t.snapshotCalls().filter { $0.hasPrefix("POST /LiveStreams/Close") }.count == 1)
        await model.stop()
    }

    @Test func deadStreamRetunesOnceThenShowsRetry() async throws {
        let ch1 = Item(id: "c1", name: "News", type: .tvChannel, number: "1")
        let t = ScriptedTransport()
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        t.respond("POST", "/Items/c1/PlaybackInfo", body: #"{"MediaSources":[{"Id":"c1","LiveStreamId":"lease-2","TranscodingUrl":"/Videos/c1/live.m3u8?LiveStreamId=lease-2"}],"PlaySessionId":"p2"}"#)
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let initial = LiveTune(channel: ch1, leaseId: "lease-1", url: URL(string: "http://tv.test/Videos/c1/live.m3u8?LiveStreamId=lease-1")!, playSessionId: "p1")
        let model = LivePlayerModel(tune: initial, channels: [ch1], account: account)

        await model.playbackFailed()
        #expect(model.error == nil && model.tune.leaseId == "lease-2")
        await model.playbackFailed()
        #expect(model.error == CorrosionError.channelUnavailable.message)
        // Select on the remote retries even if focus never reached the button.
        await model.select()
        #expect(model.error == nil && !model.paused)
        // A stream that dies while paused must not start playing by itself.
        model.pausePlayback()
        await model.playbackFailed()
        #expect(model.error != nil)
        await model.stop()
    }

    @Test func unauthorizedSessionClearsWidgetSnapshotBeforeNextUserSignsIn() async throws {
        let suite = "corrosion.test.session.widget.\(UUID().uuidString)"
        let widgetDefaults = UserDefaults(suiteName: suite)!
        defer { widgetDefaults.removePersistentDomain(forName: suite) }

        let t = ScriptedTransport()
        let session = SessionModel(
            credentials: MemoryCredentialStore(),
            history: MemoryServerHistory(),
            identity: ClientIdentity(clientName: "Test", deviceName: "Sim", deviceId: "d1", version: "1"),
            transport: t,
            widgetDefaults: widgetDefaults
        )
        let adminAuth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"a\",\"User\":\(me)}".utf8))
        session.complete(adminAuth, server: server)
        let adminAccount = try #require(session.account)

        let movie = Item(id: "m-adult", name: "Restricted Title", type: .movie, runTimeTicks: Ticks(seconds: 3600),
                         userData: UserData(playbackPositionTicks: 600 * 10_000_000, played: false, isFavorite: false))
        UpNextSnapshotStore.update(tab: .movies, items: [movie], accountKey: adminAccount.stored.accountKey, defaults: widgetDefaults)
        #expect(UpNextSnapshotStore.load(defaults: widgetDefaults).items.count == 1)

        t.respond("GET", "/Items", body: #"{"Items":[{"Id":"s","Name":"Show","Type":"Series"}],"TotalRecordCount":1}"#)
        await session.refreshRecentlyAdded()
        #expect(RecentlyAddedStore.load(defaults: widgetDefaults).map(\.id) == ["s"])

        // 401 ends the session and MUST wipe widget metadata immediately.
        session.report(CorrosionError.unauthorized)
        #expect(session.account == nil)
        #expect(UpNextSnapshotStore.load(defaults: widgetDefaults).items.isEmpty)
        #expect(RecentlyAddedStore.load(defaults: widgetDefaults).isEmpty)
    }

    @Test func playerModelDismissDuringAdvanceDoesNotRestartOrRetainCallback() async throws {
        let ep1 = Item(id: "e1", name: "One", type: .episode, runTimeTicks: Ticks(seconds: 1200), seriesId: "s1")
        let ep2 = Item(id: "e2", name: "Two", type: .episode, runTimeTicks: Ticks(seconds: 1200), seriesId: "s1")
        let t = ScriptedTransport()
        t.respond("POST", "/Sessions/Playing", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        t.delay("POST", "/Items/e2/PlaybackInfo", by: .milliseconds(100))
        t.respond("POST", "/Items/e2/PlaybackInfo", body: """
            {"PlaySessionId":"p2","MediaSources":[{"Id":"e2","DirectStreamUrl":"/Videos/e2/stream?Static=true"}]}
            """)

        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)

        final class TokenBox {}
        weak var weakBox: TokenBox?
        var model: PlayerModel? = PlayerModel(
            presentation: Presentation(item: ep1, url: URL(string: "http://tv.test/Videos/e1/stream")!, startTicks: 0, playSessionId: "p1", mediaSourceId: "e1", subtitles: []),
            account: account
        )
        do {
            let box = TokenBox()
            weakBox = box
            model?.start(settings: PlaybackSettings()) { _ in _ = box }
        }
        // Start advancing to ep2, then dismiss while PlaybackInfo is still in flight.
        let advanceTask = Task { try? await model?.advance(to: ep2, settings: PlaybackSettings()) }
        try await Task.sleep(for: .milliseconds(25))
        await model?.stop()
        await advanceTask.value

        // ep2 must NOT have replaced ep1 or restarted playback after teardown.
        #expect(model?.presentation.item.id == "e1")
        #expect(model?.playing == false)
        // Callback reference must be released on final stop.
        #expect(weakBox == nil)
        model = nil
    }

    @Test func handoffRejectsUnknownServerAndClampsExplicitPlaybackPosition() async throws {
        let t = ScriptedTransport()
        t.respond("GET", "/Items/m1", body: #"{"Id":"m1","Name":"Arrival","Type":"Movie","RunTimeTicks":36000000000,"UserData":{"PlaybackPositionTicks":100000000}}"#)
        t.respond("POST", "/Items/m1/PlaybackInfo", body: #"{"PlaySessionId":"p1","MediaSources":[{"Id":"m1","DirectStreamUrl":"/Videos/m1/stream?Static=true"}]}"#)

        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let playback = PlaybackCoordinator()
        let router = NavigationRouter()

        // Different server not in stored sessions -> rejected cleanly with toast.
        let foreign = HandoffPayload(itemId: "m1", title: "Arrival", serverKey: "https://other.invalid", positionTicks: 500, isPlayback: true)
        await router.perform(handoff: foreign, account: account, session: session, playback: playback)
        #expect(playback.screen == nil)
        #expect(session.toast?.text.contains("different") == true || session.toast?.text.contains("server") == true)

        // Matching server with explicit position beyond runtime -> overrides stale server resume and clamps to runtime.
        let local = HandoffPayload(
            itemId: "m1",
            title: "Arrival",
            serverKey: StoredSession.serverIdentity(for: server),
            positionTicks: 99_999_999_999,
            isPlayback: true
        )
        await router.perform(handoff: local, account: account, session: session, playback: playback)
        if case .video(let presentation) = playback.screen {
            #expect(presentation.startTicks == 36_000_000_000)
        } else {
            Issue.record("Expected video playback screen from Handoff")
        }
    }

    @Test func naturalEpisodeCompletionAllowsAutoplayAndManualAdvance() async throws {
        let ep1 = Item(id: "e1", name: "One", type: .episode, runTimeTicks: Ticks(seconds: 1200), seriesId: "s1")
        let ep2 = Item(id: "e2", name: "Two", type: .episode, runTimeTicks: Ticks(seconds: 1200), seriesId: "s1")
        let t = ScriptedTransport()
        t.respond("POST", "/Sessions/Playing", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        t.respond("POST", "/Items/e2/PlaybackInfo", body: """
            {"PlaySessionId":"p2","MediaSources":[{"Id":"e2","DirectStreamUrl":"/Videos/e2/stream?Static=true"}]}
            """)

        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)

        let model = PlayerModel(
            presentation: Presentation(item: ep1, url: URL(string: "http://tv.test/Videos/e1/stream")!, startTicks: 0, playSessionId: "p1", mediaSourceId: "e1", subtitles: []),
            account: account
        )
        model.start(settings: PlaybackSettings())
        // Natural completion reports stop without marking the player dismissed.
        await model.finish()
        #expect(model.ended == true)

        // Countdown / Play Now advances cleanly to ep2 and starts playback.
        try await model.advance(to: ep2, settings: PlaybackSettings())
        #expect(model.presentation.item.id == "e2")
        #expect(model.ended == false)
        await model.stop()
    }

    @Test func foregroundReturnWhileSuspensionAwaitsStaleTuneDoesNotCloseResumedLease() async throws {
        let ch1 = Item(id: "c1", name: "News", type: .tvChannel, number: "1")
        let ch2 = Item(id: "c2", name: "Sports", type: .tvChannel, number: "2")
        let t = ScriptedTransport()
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        t.delay("POST", "/Items/c2/PlaybackInfo", by: .milliseconds(120))
        t.respond("POST", "/Items/c2/PlaybackInfo", body: """
            {"PlaySessionId":"p2","MediaSources":[{"Id":"c2","LiveStreamId":"lease-stale","TranscodingUrl":"/Videos/c2/live.m3u8?LiveStreamId=lease-stale"}]}
            """)
        t.respond("POST", "/Items/c2/PlaybackInfo", body: """
            {"PlaySessionId":"p3","MediaSources":[{"Id":"c2","LiveStreamId":"lease-fresh","TranscodingUrl":"/Videos/c2/live.m3u8?LiveStreamId=lease-fresh"}]}
            """)

        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let initial = LiveTune(channel: ch1, leaseId: "lease-a", url: URL(string: "http://tv.test/Videos/c1/live.m3u8?LiveStreamId=lease-a")!, playSessionId: "p1")
        let model = LivePlayerModel(tune: initial, channels: [ch1, ch2], account: account)

        let zapTask = Task { await model.tune(to: ch2) }
        for _ in 0..<40 where !t.snapshotCalls().contains(where: { $0.hasPrefix("POST /Items/c2/PlaybackInfo") }) {
            try await Task.sleep(for: .milliseconds(5))
        }
        // Start suspending while lease-stale's PlaybackInfo is still in flight, then foreground immediately.
        let suspendTask = Task { await model.suspendForBackground() }
        try await Task.sleep(for: .milliseconds(15))
        t.delay("POST", "/Items/c2/PlaybackInfo", by: .zero)
        let resumeTask = Task { await model.resumeFromBackground() }
        await suspendTask.value
        await zapTask.value
        await resumeTask.value

        #expect(model.suspendedForBackground == false)
        #expect(model.tune.leaseId == "lease-fresh")
        let closes = t.snapshotCalls().filter { $0.hasPrefix("POST /LiveStreams/Close") }
        #expect(closes.contains { $0.contains("LiveStreamId=lease-stale") })
        #expect(!closes.contains { $0.contains("LiveStreamId=lease-fresh") })
        await model.stop()
    }

    @Test func deepLinkTuneAwaitsExistingLiveLeaseTeardownBeforeOpeningNewLease() async throws {
        let ch1 = Item(id: "c1", name: "News", type: .tvChannel, number: "1")
        let ch2 = Item(id: "c2", name: "Sports", type: .tvChannel, number: "2")
        let t = ScriptedTransport()
        t.delay("POST", "/LiveStreams/Close", by: .milliseconds(60))
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        t.respond("GET", "/LiveTv/Channels", body: #"{"Items":[{"Id":"c1","Name":"News","Type":"TvChannel","Number":"1"},{"Id":"c2","Name":"Sports","Type":"TvChannel","Number":"2"}],"TotalRecordCount":2}"#)
        t.respond("POST", "/Items/c2/PlaybackInfo", body: """
            {"PlaySessionId":"p2","MediaSources":[{"Id":"c2","LiveStreamId":"lease-2","TranscodingUrl":"/Videos/c2/live.m3u8?LiveStreamId=lease-2"}]}
            """)
        t.respond("POST", "/Items/c2/PlaybackInfo", body: """
            {"PlaySessionId":"p3","MediaSources":[{"Id":"c2","LiveStreamId":"lease-3","TranscodingUrl":"/Videos/c2/live.m3u8?LiveStreamId=lease-3"}]}
            """)

        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let playback = PlaybackCoordinator()
        let router = NavigationRouter()

        // Case 1: Pre-mount lease (LivePlayerView has not appeared yet) still closes BEFORE new PlaybackInfo.
        let unmounted = LiveTune(channel: ch1, leaseId: "lease-premount", url: URL(string: "http://tv.test/Videos/c1/live.m3u8?LiveStreamId=lease-premount")!, playSessionId: "p0")
        playback.presentLive(unmounted, channels: [ch1, ch2], client: account.client)
        await router.perform(.tune(channelId: "c2"), account: account, session: session, playback: playback)
        let callsAfterPremount = t.snapshotCalls()
        let premountClose = try #require(callsAfterPremount.firstIndex { $0.hasPrefix("POST /LiveStreams/Close") && $0.contains("lease-premount") })
        let tune2 = try #require(callsAfterPremount.firstIndex { $0.hasPrefix("POST /Items/c2/PlaybackInfo") })
        #expect(premountClose < tune2)

        // Case 2: Replacing an unmounted lease (lease-2) and then dismissing (lease-abandoned) closes BOTH exactly once.
        let abandoned = LiveTune(channel: ch1, leaseId: "lease-abandoned", url: URL(string: "http://tv.test/Videos/c1/live.m3u8?LiveStreamId=lease-abandoned")!, playSessionId: "p0b")
        playback.presentLive(abandoned, channels: [ch1, ch2], client: account.client)
        playback.screen = nil
        await playback.teardownActiveLive()
        let closeCalls = t.snapshotCalls().filter { $0.hasPrefix("POST /LiveStreams/Close") }
        #expect(closeCalls.filter { $0.contains("LiveStreamId=lease-2") }.count == 1)
        #expect(closeCalls.filter { $0.contains("LiveStreamId=lease-abandoned") }.count == 1)

        // Case 3: Disappearing player's async stop must FINISH closing AT THE INSTANT the next PlaybackInfo begins.
        let active = LiveTune(channel: ch1, leaseId: "lease-disappearing", url: URL(string: "http://tv.test/Videos/c1/live.m3u8?LiveStreamId=lease-disappearing")!, playSessionId: "p1")
        let liveModel = LivePlayerModel(tune: active, channels: [ch1, ch2], account: account)
        let token = playback.registerLiveTeardown { await liveModel.stop() }
        let stateLock = NSLock()
        nonisolated(unsafe) var closeCompleted = false
        nonisolated(unsafe) var closeCompletedWhenNewTuneBegan: Bool?
        t.onRequest { key in
            if key == "POST /Items/c2/PlaybackInfo" {
                stateLock.withLock {
                    closeCompletedWhenNewTuneBegan = closeCompleted
                }
            }
        }
        let disappearTask = Task { @MainActor in
            await liveModel.stop()
            stateLock.withLock { closeCompleted = true }
        }
        playback.trackPendingLiveTeardown(disappearTask, unregistering: token)
        await router.perform(.tune(channelId: "c2"), account: account, session: session, playback: playback)
        t.onRequest(nil)
        #expect(stateLock.withLock { closeCompletedWhenNewTuneBegan } == true)
        if case .live(let next, _) = playback.screen {
            #expect(next.leaseId == "lease-3")
        } else {
            Issue.record("Expected new live tune screen")
        }
    }

    @Test func accountSwitchDuringDelayedPlaybackNegotiationIgnoresStalePresentationAnd401() async throws {
        let t = ScriptedTransport()
        t.respond("GET", "/Items/m1", body: #"{"Id":"m1","Name":"Adult Movie","Type":"Movie"}"#)
        t.delay("POST", "/Items/m1/PlaybackInfo", by: .milliseconds(80))
        t.respond("POST", "/Items/m1/PlaybackInfo", status: 401, body: "")

        let (session, _, _) = makeSession(t)
        let adminAuth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"admin-tok\",\"User\":\(me)}".utf8))
        session.complete(adminAuth, server: server)
        let adminAccount = try #require(session.account)
        let playback = PlaybackCoordinator()
        let router = NavigationRouter()

        // Start playback for admin, then switch to a kid profile while PlaybackInfo is in flight.
        let playTask = Task {
            await router.perform(.play(itemId: "m1"), account: adminAccount, session: session, playback: playback)
        }
        try await Task.sleep(for: .milliseconds(20))
        let kidUser = #"{"Id":"kid","Name":"Kid","Policy":{"IsAdministrator":false,"EnableLiveTvAccess":false}}"#
        let kidAuth = try JSONDecoder().decode(AuthResult.self, from: Data(#"{"AccessToken":"kid-tok","User":\#(kidUser)}"#.utf8))
        session.complete(kidAuth, server: server)
        router.resetForAccountChange()
        await playTask.value

        // Stale 401 from admin MUST NOT log out the newly active kid account or present admin's playback.
        #expect(session.account?.user.id == "kid")
        #expect(playback.screen == nil)
    }

    @Test func coldRestoreEvictsPersistedWidgetSnapshotBelongingToAnotherAccount() async throws {
        let defaultsSuite = "corrosion.test.cold.defaults.\(UUID().uuidString)"
        let widgetSuite = "corrosion.test.cold.widget.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: defaultsSuite)!
        let widgetDefaults = UserDefaults(suiteName: widgetSuite)!
        defer {
            defaults.removePersistentDomain(forName: defaultsSuite)
            widgetDefaults.removePersistentDomain(forName: widgetSuite)
        }

        // Seed persisted widget snapshot owned by admin from a previous app launch.
        let adminStored = StoredSession(serverURL: server, token: "admin-tok", userId: "admin", userName: "Admin")
        let movie = Item(id: "m-adult", name: "Restricted", type: .movie, runTimeTicks: Ticks(seconds: 3600),
                         userData: UserData(playbackPositionTicks: 600 * 10_000_000, played: false, isFavorite: false))
        UpNextSnapshotStore.update(tab: .movies, items: [movie], accountKey: adminStored.accountKey, defaults: widgetDefaults)
        RecentlyAddedStore.save([HomeScreenEntry(item: movie, tab: .movies, accountKey: adminStored.accountKey)], defaults: widgetDefaults)
        defaults.set(adminStored.accountKey, forKey: "corrosion.cache.accountKey")
        #expect(UpNextSnapshotStore.load(defaults: widgetDefaults).items.count == 1)

        // Cold restore launches offline into a different (kid) stored session on the same server.
        let kidStored = StoredSession(serverURL: server, token: "kid-tok", userId: "kid", userName: "Kid")
        let creds = MemoryCredentialStore()
        try creds.save(kidStored)
        let t = ScriptedTransport()
        t.respond("GET", "/Users/Me", status: 599, body: "")
        let session = SessionModel(
            credentials: creds,
            history: MemoryServerHistory(),
            identity: ClientIdentity(clientName: "Test", deviceName: "Sim", deviceId: "d1", version: "1"),
            transport: t,
            defaults: defaults,
            widgetDefaults: widgetDefaults
        )
        await session.restore()
        #expect(session.account?.user.id == "kid")
        #expect(UpNextSnapshotStore.load(defaults: widgetDefaults).items.isEmpty)
        #expect(RecentlyAddedStore.load(defaults: widgetDefaults).isEmpty)
    }

    @Test func liveInterruptionPreservesAutoResumeWhileExplicitUserPauseCancelsIt() {
        var machine = AudioSessionStateMachine()
        // System interruption while playing pauses, then ended(.shouldResume) resumes.
        #expect(machine.handleInterruption(typeRaw: AudioSessionDecision.interruptionBegan, optionsRaw: 0, isCurrentlyPlaying: true) == .pause)
        #expect(machine.handleInterruption(typeRaw: AudioSessionDecision.interruptionEnded, optionsRaw: AudioSessionDecision.shouldResumeOption, isCurrentlyPlaying: false) == .resume)

        // Explicit user pause during an interruption cancels automatic resume.
        #expect(machine.handleInterruption(typeRaw: AudioSessionDecision.interruptionBegan, optionsRaw: 0, isCurrentlyPlaying: true) == .pause)
        machine.cancelPendingResume()
        #expect(machine.handleInterruption(typeRaw: AudioSessionDecision.interruptionEnded, optionsRaw: AudioSessionDecision.shouldResumeOption, isCurrentlyPlaying: false) == .none)
    }
}
