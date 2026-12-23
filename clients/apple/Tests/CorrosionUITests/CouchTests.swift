#if os(macOS)
import SwiftUI
import AVFoundation
import CorrosionKit
import Testing
@testable import CorrosionUI

private func gesture(_ fingers: Int, x: Double = 0, y: Double = 0, duration: Double = 0.2,
                     click: Bool = false, force: Bool = false, playing: Bool = false) -> [RemoteAction] {
    var pad = Clickpad()
    pad.sample(count: 1, center: .zero, time: 0)
    pad.sample(count: fingers, center: .zero, time: 0)
    pad.sample(count: fingers, center: CGPoint(x: x, y: y), time: duration)
    if click || force { pad.press(force: force) }
    if fingers > 1 { pad.sample(count: 1, center: CGPoint(x: 0.9, y: 0), time: duration) }
    return pad.finish(time: duration, unobstructed: playing)
}

@Suite struct ClickpadTests {
    @Test func deadZoneLockAndCoast() {
        #expect(gesture(1, x: 0.074).isEmpty)
        #expect(gesture(1, x: 0.08) == [.right])
        #expect(gesture(1, y: -0.1) == [.down])
        #expect(gesture(1, x: -0.35, duration: 0.8) == [.left, .left, .left])
        #expect(gesture(1, x: -0.35, duration: 0.1).count == 5)
        var pad = Clickpad()
        pad.sample(count: 1, center: .zero, time: 0)
        pad.sample(count: 1, center: CGPoint(x: 0.01, y: 0.05), time: 0.1)
        pad.sample(count: 1, center: CGPoint(x: 0.4, y: 0.12), time: 0.2)
        #expect(pad.finish(time: 0.3) == [.up])
    }

    @Test func secondaryGesturesNeverLeakMovement() {
        #expect(gesture(1, click: true) == [.select])
        #expect(gesture(1, click: true, playing: true) == [.playPause])
        #expect(gesture(1, x: 0.4, force: true) == [.voiceSearch])
        #expect(gesture(2) == [.back])
        #expect(gesture(2, x: -0.3) == [.guide])
        #expect(gesture(2, x: 0.3) == [.lastChannel])
        #expect(gesture(2, y: 0.3) == [.louder])
        #expect(gesture(2, y: -0.3) == [.quieter])
        #expect(gesture(2, x: 0.4, click: true) == [.playPause])
        #expect(gesture(3, click: true) == [.home])
        #expect(gesture(4, click: true) == [.pointer])
        #expect(gesture(3) == [.voiceSearch])
        #expect(gesture(4) == [.keyboard])
        #expect(gesture(4, x: 0.2).isEmpty)
        #expect(gesture(3, y: 0.1).isEmpty)
    }
}

@MainActor private final class FakeSpeech: SpeechSource {
    enum Failure: Error { case noDevice, denied }
    var failure: Failure?
    var stream: AsyncThrowingStream<String, Error>.Continuation?
    var stopped = false
    func start() async throws -> AsyncThrowingStream<String, Error> {
        if let failure { throw failure }
        stopped = false
        return AsyncThrowingStream { stream = $0 }
    }
    func stop() { stopped = true; stream?.finish() }
}

@Suite @MainActor struct CouchTests {
    private func signedIn(_ transport: ScriptedTransport) throws -> SessionModel {
        let (session, _, _) = makeSession(transport)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"fixture\",\"User\":\(me)}".utf8))
        session.complete(auth, server: URL(string: "http://127.0.0.1:1")!)
        return session
    }

    @Test func speechDrivesSearchAndBackCancels() async throws {
        let transport = ScriptedTransport()
        transport.respond("GET", "/Search/Hints", body: #"{"Items":[{"Id":"film","Name":"Blade Runner","Type":"Movie"}],"TotalRecordCount":1}"#)
        let session = try signedIn(transport)
        let speech = FakeSpeech()
        let remote = CouchRemote(speech: speech)
        remote.active = true
        remote.handle(.voiceSearch)
        let view = SearchView(account: try #require(session.account))
            .environment(\.couch, remote).environment(session).environment(PlaybackCoordinator()).environment(NavigationRouter())
        let host = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 1280, height: 800), styleMask: [.titled], backing: .buffered, defer: false)
        window.contentView = host
        defer { window.contentView = nil }
        // Wait on conditions, not wall-clock sleeps, so a busy host only makes the test slower.
        func waitUntil(_ condition: () -> Bool) async throws {
            for _ in 0..<500 where !condition() {
                host.layoutSubtreeIfNeeded()
                try await Task.sleep(for: .milliseconds(10))
            }
        }
        func hints() -> [String] { transport.snapshotCalls().filter { $0.hasPrefix("GET /Search/Hints") } }
        host.layoutSubtreeIfNeeded()
        try await waitUntil { speech.stream != nil }
        let output = try #require(speech.stream)
        output.yield("Blade")
        try await waitUntil { hints().count == 1 }
        #expect(hints() == ["GET /Search/Hints?Limit=36&SearchTerm=Blade"], "the first transcript searches once")
        output.yield("Blade Runner")
        output.finish()
        try await waitUntil { hints().count == 2 && !remote.listening }
        try await waitUntil { remote.targets.allObjects.contains { $0.priority == 2 && $0.id == remote.selection } }
        let requests = hints()
        #expect(requests.count == 2)
        #expect(requests.last?.contains("SearchTerm=Blade%20Runner") == true)
        #expect(remote.targets.allObjects.contains { $0.priority == 2 && $0.id == remote.selection })
        remote.handle(.voiceSearch)
        try await Task.sleep(for: .milliseconds(30))
        remote.handle(.back)
        #expect(speech.stopped && !remote.listening)
        speech.stream?.yield("stale")
        #expect(remote.field?.wrappedValue == "Blade Runner")
    }

    @Test func focusMovesAndActivatesOnlyTheFrontLayer() async throws {
        let remote = CouchRemote()
        remote.active = true
        var presses: [String] = []
        let view = VStack {
            Button("Underneath") { presses.append("under") }.glassPillStyle()
            HStack {
                Button("First") { presses.append("first") }.playPillStyle().remotePriority(1)
                Button("Second") { presses.append("second") }.glassPillStyle()
            }.environment(\.remoteLayer, 11)
        }.environment(\.couch, remote)
        let host = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 800, height: 500), styleMask: [.titled], backing: .buffered, defer: false)
        window.contentView = host
        defer { window.contentView = nil }
        host.layoutSubtreeIfNeeded()
        try await Task.sleep(for: .milliseconds(60))
        #expect(remote.selection != nil)
        remote.send(gesture(1, click: true))
        remote.send(gesture(1, x: 0.1))
        remote.send(gesture(1, y: 0.1))
        remote.send(gesture(1, click: true))
        #expect(presses == ["first", "second"])
    }

    @Test func homeDuringInitialTuneClosesTheLateLease() async throws {
        let transport = ScriptedTransport()
        let session = try signedIn(transport)
        let account = try #require(session.account)
        let channel = try JSONDecoder().decode(Item.self, from: Data(#"{"Id":"a","Name":"One","Type":"TvChannel"}"#.utf8))
        transport.respond("POST", "/Items/a/PlaybackInfo", body: #"{"MediaSources":[{"Id":"a","LiveStreamId":"late","Path":"/fixture"}]}"#)
        transport.delay("POST", "/Items/a/PlaybackInfo", by: .milliseconds(80))
        let playback = PlaybackCoordinator()
        let remote = CouchRemote()
        remote.playback = playback
        let tune = Task { await Navigation.tune(channel, channels: [channel], account: account, session: session, playback: playback) }
        await Task.yield()
        try await Task.sleep(for: .milliseconds(10))
        remote.send(gesture(3, click: true))
        await tune.value
        #expect(playback.screen == nil)
        #expect(transport.calls.last == "POST /LiveStreams/Close?LiveStreamId=late")
    }

    @Test func missingMicAndDenialOpenKeyboard() async throws {
        for failure in [FakeSpeech.Failure.noDevice, .denied] {
            let speech = FakeSpeech()
            speech.failure = failure
            let remote = CouchRemote(speech: speech)
            var query = ""
            remote.attach(Binding(get: { query }, set: { query = $0 }))
            remote.input(.voiceSearch)
            try await Task.sleep(for: .milliseconds(20))
            #expect(remote.keyboard && !remote.hint.isEmpty)
            remote.handle(.right)
            remote.handle(.select)
            #expect(query == "B")
            remote.key = 37
            remote.handle(.select)
            #expect(query.isEmpty)
            remote.handle(.back)
            #expect(!remote.keyboard)
        }
    }

    @Test func externalVolumeAndPlayerVolumeAreExclusive() {
        #expect(CouchRemote.externalVolume(.louder, playerVolume: false) == "up")
        #expect(CouchRemote.externalVolume(.quieter, playerVolume: false) == "down")
        #expect(CouchRemote.externalVolume(.louder, playerVolume: true) == nil)
        #expect(CouchRemote.externalVolume(.quieter, playerVolume: true) == nil)
        #expect(CouchRemote.externalVolume(.home, playerVolume: false) == nil)
    }

    @Test func externalDisplayNotificationsFollowSettingAndCouchState() throws {
        let suite = "couch-ext-test-" + UUID().uuidString
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }

        var posted: [(String, String?)] = []
        let remote = CouchRemote(defaults: defaults) { name, object in
            posted.append((name.rawValue, object))
        }

        remote.handle(.louder)
        remote.handle(.quieter)
        remote.notifyPlaybackStarted() // inactive: ignored
        remote.active = true
        remote.notifyCouchActive()
        remote.notifyPlaybackStarted()
        remote.handle(.home)
        remote.requestTVWake()
        remote.requestTVStandby()
        remote.queryTVPower()

        #expect(posted.map(\.0) == [
            "io.github.isolson.corrosion.volumeGesture",
            "io.github.isolson.corrosion.volumeGesture",
            "io.github.isolson.corrosion.tvWake",
            "io.github.isolson.corrosion.tvWake",
            "io.github.isolson.corrosion.tvWake",
            "io.github.isolson.corrosion.tvWake",
            "io.github.isolson.corrosion.tvStandby",
            "io.github.isolson.corrosion.tvPowerQuery",
        ])
        #expect(posted.map(\.1) == ["up", "down", nil, nil, nil, nil, nil, nil])

        posted.removeAll()
        defaults.set(true, forKey: "trackpadVolume")
        remote.handle(.louder)
        remote.handle(.home)
        remote.notifyCouchActive()
        remote.notifyPlaybackStarted()
        remote.requestTVWake()
        remote.requestTVStandby()
        remote.queryTVPower()
        #expect(posted.isEmpty)
    }

    @Test func externalTVPowerStatusParsesRepliesAndObservesCenter() async throws {
        let suite = "couch-status-test-" + UUID().uuidString
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }

        let remote = CouchRemote(defaults: defaults)
        #expect(remote.externalTVStatus == nil)

        remote.receiveTVPowerStatus("standby")
        #expect(remote.externalTVStatus == .standby)
        remote.receiveTVPowerStatus("waking")
        #expect(remote.externalTVStatus == .waking)
        remote.receiveTVPowerStatus("entering-standby")
        #expect(remote.externalTVStatus == .enteringStandby)
        remote.receiveTVPowerStatus("unknown")
        #expect(remote.externalTVStatus == .unknown)
        remote.receiveTVPowerStatus("invalid")
        #expect(remote.externalTVStatus == .unknown)

        remote.startObservingExternalDisplay()
        defer { remote.stopObservingExternalDisplay() }
        DistributedNotificationCenter.default().postNotificationName(
            ExternalDisplayNotification.tvPowerStatus,
            object: "on",
            userInfo: nil,
            deliverImmediately: true
        )
        for _ in 0..<50 where remote.externalTVStatus != .on {
            try await Task.sleep(for: .milliseconds(20))
        }
        #expect(remote.externalTVStatus == .on)

        defaults.set(true, forKey: "trackpadVolume")
        remote.receiveTVPowerStatus("standby")
        #expect(remote.externalTVStatus == nil)
    }

    @Test func playerVolumeRequiresAnOptIn() throws {
        let name = "couch-test-" + UUID().uuidString
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        let player = AVPlayer()
        player.volume = 0.5
        player.adjustVolume(.quieter, defaults: defaults)
        #expect(player.volume == 0.5)
        defaults.set(true, forKey: "trackpadVolume")
        player.adjustVolume(.quieter, defaults: defaults)
        #expect(player.volume < 0.5)
        player.adjustVolume(.louder, defaults: defaults)
        #expect(player.volume == 0.5)
    }

    @Test func wakeOnlyWhilePlaying() {
        var events: [String] = []
        let wake = DisplayWake(acquire: { events.append("play"); return 42 }, release: { events.append("release \($0)") })
        wake.update(.waitingToPlayAtSpecifiedRate)
        wake.update(.playing)
        wake.update(.playing)
        wake.update(.paused)
        wake.update(.playing)
        wake.stop()
        wake.update(.playing)
        wake.stop()
        wake.stop()
        #expect(events == Array(repeating: ["play", "release 42"], count: 3).flatMap { $0 })
    }

    @Test func zapRecallAndExitWaitForClose() async throws {
        for exit in [gesture(2), gesture(3, click: true)] {
            let transport = ScriptedTransport()
            let session = try signedIn(transport)
            let account = try #require(session.account)
            let channels = try ["a", "b"].map { id in
                try JSONDecoder().decode(Item.self, from: Data("{\"Id\":\"\(id)\",\"Name\":\"\(id)\",\"Type\":\"TvChannel\"}".utf8))
            }
            for channel in channels {
                transport.respond("POST", "/Items/\(channel.id)/PlaybackInfo", body: """
                {"MediaSources":[{"Id":"\(channel.id)","LiveStreamId":"new-\(channel.id)","Path":"/fixture"}]}
                """)
            }
            transport.respond("POST", "/LiveStreams/Close", status: 204, body: "")
            transport.delay("POST", "/LiveStreams/Close", by: .milliseconds(40))
            let initial = LiveTune(channel: channels[0], leaseId: "original", url: server, playSessionId: nil)
            let model = LivePlayerModel(tune: initial, channels: channels, account: account)
            model.hudVisible = false
            model.guideOpen = true
            await model.channelCommand(.down)
            #expect(transport.calls.isEmpty)
            model.guideOpen = false
            model.hudVisible = false
            // A swipe reveals the surf picker, the next steps it, and nothing tunes until it snaps.
            let swipe = try #require(gesture(1, y: -0.1).first)
            await model.channelCommand(swipe)
            #expect(model.surfTarget?.id == "a")
            await model.channelCommand(swipe)
            #expect(model.surfTarget?.id == "b")
            #expect(transport.calls.isEmpty)
            await model.commitSurf()
            #expect(model.channel.id == "b")
            await model.channelCommand(try #require(gesture(2, x: 0.15).first))
            #expect(model.channel.id == "a")
            let playback = PlaybackCoordinator()
            playback.screen = .live(initial, channels: channels)
            let remote = CouchRemote()
            remote.page = .live
            remote.leave(try #require(exit.first), playback: playback) { await model.stop() }
            #expect(playback.screen != nil)
            for _ in 0..<100 where remote.exiting { try await Task.sleep(for: .milliseconds(5)) }
            #expect(playback.screen == nil)
            #expect(remote.page == (exit == [.home] ? .movies : .live))
            let calls = transport.calls.filter { $0.contains("PlaybackInfo") || $0.contains("/LiveStreams/Close") }
            #expect(calls.count == 5)
            #expect(zip(calls, ["original", "/b/", "new-b", "/a/", "new-a"]).allSatisfy { $0.contains($1) })
        }
    }

    @Test func macShellKeepsVisitedTabsAliveAndDefersHiddenReloads() async throws {
        let transport = ScriptedTransport()
        transport.respond("GET", "/Items", body: #"{"Items":[{"Id":"m1","Name":"Heat","Type":"Movie"}],"TotalRecordCount":1}"#)
        transport.respond("GET", "/Items/Latest", body: #"[]"#)
        transport.respond("GET", "/UserItems/Resume", body: #"{"Items":[],"TotalRecordCount":0}"#)
        transport.respond("GET", "/Shows/NextUp", body: #"{"Items":[],"TotalRecordCount":0}"#)
        transport.respond("GET", "/LiveTv/Channels", body: #"{"Items":[],"TotalRecordCount":0}"#)
        transport.respond("GET", "/LiveTv/Programs", body: #"{"Items":[],"TotalRecordCount":0}"#)
        let session = try signedIn(transport)
        let account = try #require(session.account)
        let playback = PlaybackCoordinator()
        let view = MacShell(account: account)
            .environment(session)
            .environment(playback)
            .environment(NavigationRouter())
        let host = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 1280, height: 800), styleMask: [.titled], backing: .buffered, defer: false)
        window.contentView = host
        defer { window.contentView = nil }
        host.layoutSubtreeIfNeeded()

        func waitUntil(_ condition: () -> Bool) async throws {
            for _ in 0..<60 where !condition() {
                try await Task.sleep(for: .milliseconds(15))
            }
            #expect(condition())
        }

        func hasActiveContent() -> Bool {
            host.layoutSubtreeIfNeeded()
            return host.subviewsRecursive().compactMap { $0 as? FocusTarget }.contains { $0.priority >= 0 && $0.enabled }
        }
        try await waitUntil { hasActiveContent() }
        let movieCallsInitial = transport.snapshotCalls().filter { $0.contains("IncludeItemTypes=Movie") }.count
        let tabTargets = host.subviewsRecursive()
            .compactMap { $0 as? FocusTarget }
            .filter { $0.priority == -1 }
            .sorted { $0.rect.minX < $1.rect.minX }
        let moviesTab = try #require(tabTargets.first)
        let showsTab = try #require(tabTargets.dropFirst().first)
        let remote = try #require(moviesTab.remote)
        #expect(remote.page == .movies)

        // Leave Shows while its initial load is still in flight.
        transport.delay("GET", "/Items", by: .seconds(5))
        showsTab.trigger()
        host.layoutSubtreeIfNeeded()
        #expect(remote.page == .shows)
        func showPrimaryCalls() -> Int {
            transport.snapshotCalls().filter { $0.contains("IncludeItemTypes=Series") && $0.contains("SortBy=DateCreated") }.count
        }
        try await waitUntil { showPrimaryCalls() == 1 }

        moviesTab.trigger()
        host.layoutSubtreeIfNeeded()
        #expect(remote.page == .movies)
        try await Task.sleep(for: .milliseconds(60))
        let movieCallsAfterReturn = transport.snapshotCalls().filter { $0.contains("IncludeItemTypes=Movie") }.count
        #expect(movieCallsAfterReturn == movieCallsInitial)

        // Returning to Shows retries the cancelled load without a generation bump.
        transport.delay("GET", "/Items", by: .zero)
        showsTab.trigger()
        host.layoutSubtreeIfNeeded()
        try await waitUntil { showPrimaryCalls() == 2 }
        try await waitUntil { hasActiveContent() }
        moviesTab.trigger()
        host.layoutSubtreeIfNeeded()
        try await Task.sleep(for: .milliseconds(60))
        let showCallsBefore = transport.snapshotCalls().filter { $0.contains("IncludeItemTypes=Series") }.count

        // Bumping playback.generation reloads only the active Movies tab; Shows stays quiet until revisited.
        playback.generation += 1
        try await waitUntil {
            transport.snapshotCalls().filter { $0.contains("IncludeItemTypes=Movie") }.count > movieCallsAfterReturn
        }
        #expect(transport.snapshotCalls().filter { $0.contains("IncludeItemTypes=Series") }.count == showCallsBefore)

        // Returning to Shows refreshes it once for the bumped generation.
        showsTab.trigger()
        host.layoutSubtreeIfNeeded()
        #expect(remote.page == .shows)
        try await waitUntil {
            transport.snapshotCalls().filter { $0.contains("IncludeItemTypes=Series") }.count > showCallsBefore
        }

        // Home reset atomically resets visited tabs to [.movies] and switches back to Movies.
        remote.navigate(.movies, reset: true)
        #expect(remote.page == .movies)
        #expect(remote.visited == [.movies])
    }
}

private extension NSView {
    func subviewsRecursive() -> [NSView] {
        subviews + subviews.flatMap { $0.subviewsRecursive() }
    }
}
#endif
