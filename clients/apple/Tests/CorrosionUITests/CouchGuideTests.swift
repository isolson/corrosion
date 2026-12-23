#if os(macOS)
import AppKit
import CorrosionKit
import SwiftUI
import Testing
@testable import CorrosionUI

/// The Apple TV guide in Mac Couch Mode: chosen only in Couch Mode, steered by the couch remote,
/// clipped, and holding at most one preview lease through every window and player transition.
@Suite(.serialized) @MainActor struct CouchGuideTests {
    struct Fixture {
        let transport: ScriptedTransport
        let session: SessionModel
        let account: SessionModel.Account
        let channels: [Item]
    }

    /// Channels (three by default) with programmes of 60, 30 and 120 minutes from an hour before now to five hours after.
    func fixture(channelCount: Int = 3) throws -> Fixture {
        let t = ScriptedTransport()
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        // Loopback only: preview players never reach an external host.
        session.complete(auth, server: URL(string: "http://127.0.0.1:9")!)
        let account = try #require(session.account)
        let lengths = (0..<channelCount).map { [60, 30, 120][$0 % 3] }
        var channels: [String] = []
        var programs: [String] = []
        let origin = GuideGrid.slotStart(Date()).addingTimeInterval(-3600)
        for (n, minutes) in lengths.enumerated() {
            let id = "c\(n + 1)"
            channels.append(#"{"Id":"\#(id)","Name":"Channel \#(n + 1)","Type":"TvChannel","Number":"\#(n + 1)"}"#)
            var start = origin
            var index = 0
            while start < origin.addingTimeInterval(6 * 3600) {
                let end = start.addingTimeInterval(Double(minutes) * 60)
                programs.append(#"{"Id":"\#(id)-p\#(index)","Name":"Show \#(index)","Type":"Program","ChannelId":"\#(id)","StartDate":"\#(Format.rfc3339(start))","EndDate":"\#(Format.rfc3339(end))"}"#)
                start = end
                index += 1
            }
            t.respond("POST", "/Items/\(id)/PlaybackInfo", body: """
            {"PlaySessionId":"lease-\(id)","MediaSources":[{"Id":"\(id)","LiveStreamId":"lease-\(id)","Path":"/Videos/\(id)/live.m3u8?LiveStreamId=lease-\(id)"}]}
            """)
        }
        t.respond("GET", "/LiveTv/Channels", body: #"{"Items":[\#(channels.joined(separator: ","))],"TotalRecordCount":\#(channels.count)}"#)
        t.respond("GET", "/LiveTv/Programs", body: #"{"Items":[\#(programs.joined(separator: ","))],"TotalRecordCount":\#(programs.count)}"#)
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        let items = try channels.map { try JSONDecoder().decode(Item.self, from: Data($0.utf8)) }
        return Fixture(transport: t, session: session, account: account, channels: items)
    }

    func host(_ view: some View, remote: CouchRemote, session: SessionModel, playback: PlaybackCoordinator) -> NSWindow {
        let root = view
            .environment(\.couch, remote)
            .environment(session)
            .environment(playback)
            .environment(NavigationRouter())
            .environment(NetworkMonitor())
            // A bare hosting view has no scene; the Live TV page loads only while the scene is active.
            .environment(\.scenePhase, .active)
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 1600, height: 900), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: root)
        window.contentView?.layoutSubtreeIfNeeded()
        return window
    }

    func tunes(_ t: ScriptedTransport) -> [String] { t.snapshotCalls().filter { $0.hasSuffix("/PlaybackInfo") } }
    func closes(_ t: ScriptedTransport) -> [String] { t.snapshotCalls().filter { $0.hasPrefix("POST /LiveStreams/Close") } }

    /// Leases the server handed out and never got back, checked after every request in order.
    func peakOpenLeases(_ t: ScriptedTransport) -> Int {
        var open = 0, peak = 0
        for call in t.snapshotCalls() {
            if call.hasSuffix("/PlaybackInfo") { open += 1 }
            if call.hasPrefix("POST /LiveStreams/Close") { open -= 1 }
            peak = max(peak, open)
        }
        return peak
    }

    /// Polls `condition`, laying the offscreen window out each time so SwiftUI applies pending updates.
    func waitUntil(_ window: NSWindow, _ condition: () -> Bool) async throws {
        for _ in 0..<300 where !condition() {
            window.contentView?.layoutSubtreeIfNeeded()
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    /// Channel blocks plus programme blocks once the grid has its programmes: 3 + 2 + 4 + 2.
    static let loadedTargets = 11

    func gridTargets(_ remote: CouchRemote) -> [FocusTarget] {
        remote.targets.allObjects.filter { $0.steer != nil && $0.window != nil && !$0.bounds.isEmpty }
    }

    /// The grid shows its programmes: every block is in place and the placeholder gaps are gone.
    func loaded(_ remote: CouchRemote) -> Bool {
        let targets = gridTargets(remote)
        return targets.count == Self.loadedTargets && !targets.contains { $0.rect.width > 1000 }
    }

    func selected(_ remote: CouchRemote) -> FocusTarget? {
        remote.targets.allObjects.first { $0.id == remote.selection }
    }

    func press(_ remote: CouchRemote, _ action: RemoteAction, window: NSWindow) async throws {
        remote.handle(action)
        for _ in 0..<8 {
            try await Task.sleep(for: .milliseconds(15))
            window.contentView?.layoutSubtreeIfNeeded()
        }
    }

    func loadedModel(_ f: Fixture) async -> LiveModel {
        let model = LiveModel(account: f.account)
        await model.refresh()
        return model
    }

    @Test func onlyCouchModeShowsTheGrid() async throws {
        #expect(LiveGuideView.showsGrid(couch: true, loaded: true, hasChannels: true))
        #expect(!LiveGuideView.showsGrid(couch: false, loaded: true, hasChannels: true), "a Mac window keeps the channel cards")
        #expect(!LiveGuideView.showsGrid(couch: true, loaded: false, hasChannels: true), "loading keeps the placeholders")
        #expect(!LiveGuideView.showsGrid(couch: true, loaded: true, hasChannels: false), "no channels keeps the empty state")

        let f = try fixture()
        let remote = CouchRemote()
        let window = host(LiveGuideView(account: f.account), remote: remote, session: f.session, playback: PlaybackCoordinator())
        defer { window.contentView = nil }
        try await waitUntil(window) { !remote.targets.allObjects.isEmpty }
        try await waitUntil(window) { remote.targets.allObjects.count >= 3 }
        #expect(gridTargets(remote).isEmpty, "windowed: channel cards, no grid")

        remote.couchLayout = true
        remote.active = true
        try await waitUntil(window) { loaded(remote) }
        #expect(gridTargets(remote).count == Self.loadedTargets, "a channel block and programme blocks for each row")
        remote.focusDefault()
        let start = try #require(selected(remote))
        #expect(start.steer != nil && start.priority == 1, "the remote starts on the top channel's current programme")

        remote.couchLayout = false
        try await waitUntil(window) { gridTargets(remote).isEmpty }
        #expect(gridTargets(remote).isEmpty, "leaving Couch Mode returns to the cards")
    }

    @Test func remoteSteersByRowsAndPagesPastEitherEdge() async throws {
        let f = try fixture()
        let model = await loadedModel(f)
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        let window = host(GuideGridView(model: model, account: f.account, previewDelay: .milliseconds(30)),
                          remote: remote, session: f.session, playback: PlaybackCoordinator())
        defer { window.contentView = nil }
        try await waitUntil(window) { loaded(remote) }
        remote.focusDefault()
        let top = try #require(selected(remote)).rect

        // Down keeps the start time: from Channel 1's first block to Channel 2's first block, the same column.
        try await press(remote, .down, window: window)
        let second = try #require(selected(remote))
        #expect(second.steer != nil)
        #expect(abs(top.midY - second.rect.midY - (GuideGridView.rowHeight + GuideGridView.gap)) < 1, "one row down")
        #expect(abs(second.rect.minX - top.minX) < 1, "same start time")

        // Channel 2 has four half-hour blocks in the window. Three rights reach the last; the fourth pages
        // forward and stays on the right edge, on the next half hour.
        var trail: [CGRect] = []
        for _ in 0..<4 {
            try await press(remote, .right, window: window)
            trail.append(try #require(selected(remote)).rect)
        }
        #expect(trail[0].minX < trail[1].minX && trail[1].minX < trail[2].minX, "right walks the row")
        #expect(trail[3] == trail[2], "past the right edge the window pages and focus stays at the edge")
        // Three lefts reach the first block of the paged window. Only because the window paged forward,
        // the fourth pages back toward now instead of leaving for the channel.
        for _ in 0..<4 { try await press(remote, .left, window: window) }
        let first = try #require(selected(remote)).rect
        #expect(first.minX > GuideGridView.channelColumn, "still on a programme after paging back, not the channel")
        #expect(abs(first.minX - top.minX) < 1, "back on the first half hour")
        try await press(remote, .left, window: window)
        let channel = try #require(selected(remote)).rect
        #expect(channel.minX < GuideGridView.channelColumn && abs(channel.width - GuideGridView.channelColumn) < 1,
                "the window never pages before now, so left of now is the channel")

        // Up from the top row leaves the grid for the controls above it.
        try await press(remote, .up, window: window)
        try await press(remote, .up, window: window)
        #expect(selected(remote)?.steer == nil, "up from the top row leaves the grid")
    }

    @Test func previewHoldsOneLeaseThroughWindowAndPlayerChanges() async throws {
        let f = try fixture()
        let t = f.transport
        let model = await loadedModel(f)
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        let playback = PlaybackCoordinator()
        let window = host(GuideGridView(model: model, account: f.account, previewDelay: .milliseconds(30)),
                          remote: remote, session: f.session, playback: playback)
        try await waitUntil(window) { loaded(remote) }
        remote.focusDefault()
        try await waitUntil(window) { tunes(t).count == 1 }
        #expect(tunes(t) == ["POST /Items/c1/PlaybackInfo"], "focus resting on Channel 1 previews it")

        try await press(remote, .down, window: window)
        try await waitUntil(window) { tunes(t).count == 2 }
        #expect(closes(t) == ["POST /LiveStreams/Close?LiveStreamId=lease-c1"], "the old preview closes before the next tune")

        // Minimized, then restored.
        NotificationCenter.default.post(name: NSWindow.didMiniaturizeNotification, object: window)
        try await waitUntil(window) { closes(t).count == 2 }
        #expect(closes(t).last == "POST /LiveStreams/Close?LiveStreamId=lease-c2")
        NotificationCenter.default.post(name: NSWindow.didDeminiaturizeNotification, object: window)
        try await waitUntil(window) { tunes(t).count == 3 }
        #expect(tunes(t).last == "POST /Items/c2/PlaybackInfo", "restoring the window previews the focused channel again")

        // The app goes to the background, then returns.
        NotificationCenter.default.post(name: NSApplication.didResignActiveNotification, object: nil)
        try await waitUntil(window) { closes(t).count == 3 }
        NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        try await waitUntil(window) { tunes(t).count == 4 }

        // A player opens over the guide, then closes.
        let other = LiveTune(channel: f.channels[2], leaseId: "player", url: URL(string: "http://127.0.0.1:9/live.m3u8")!, playSessionId: nil)
        playback.screen = .live(other, channels: f.channels)
        try await waitUntil(window) { closes(t).count == 4 }
        #expect(closes(t).last == "POST /LiveStreams/Close?LiveStreamId=lease-c2", "opening a player stops the preview")
        playback.screen = nil
        try await waitUntil(window) { tunes(t).count == 5 }

        // The window closes.
        NotificationCenter.default.post(name: NSWindow.willCloseNotification, object: window)
        try await waitUntil(window) { closes(t).count == 5 }
        window.contentView = nil
        try await Task.sleep(for: .milliseconds(100))
        #expect(tunes(t).count == 5 && closes(t).count == 5, "every preview lease is closed exactly once")
        #expect(peakOpenLeases(t) == 1, "never two preview leases at once")
    }

    @Test func selectHandsThePreviewLeaseToThePlayer() async throws {
        let f = try fixture()
        let t = f.transport
        let model = await loadedModel(f)
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        let playback = PlaybackCoordinator()
        let window = host(GuideGridView(model: model, account: f.account, previewDelay: .milliseconds(30)),
                          remote: remote, session: f.session, playback: playback)
        defer { window.contentView = nil }
        try await waitUntil(window) { loaded(remote) }
        remote.focusDefault()
        try await waitUntil(window) { tunes(t).count == 1 }
        try await Task.sleep(for: .milliseconds(50))
        remote.handle(.select)
        try await waitUntil(window) { playback.screen != nil }
        guard case .live(let tune, _) = playback.screen else {
            Issue.record("Select on the airing programme opens the live player")
            return
        }
        #expect(tune.leaseId == "lease-c1", "the player takes over the preview's lease")
        try await Task.sleep(for: .milliseconds(100))
        #expect(tunes(t).count == 1, "no second tune")
        #expect(closes(t).isEmpty, "the handed-off lease stays open for the player")
    }

    @Test func playerDrawerExpandsIntoTheFullGuideAndBack() async throws {
        let f = try fixture()
        let t = f.transport
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        let playback = PlaybackCoordinator()
        // Loopback only: the stage player never reaches a real host.
        let tune = LiveTune(channel: f.channels[1], leaseId: "player", url: URL(string: "http://127.0.0.1:9/live.m3u8")!, playSessionId: nil)
        playback.screen = .live(tune, channels: f.channels)
        let window = host(LivePlayerView(initial: tune, channels: f.channels, account: f.account).environment(\.remoteLayer, 10),
                          remote: remote, session: f.session, playback: playback)
        defer { window.contentView = nil }
        try await waitUntil(window) { remote.player != nil }
        remote.handle(.guide)
        // The playing channel's row is raised to priority 3 once the drawer has its rows.
        try await waitUntil(window) { remote.targets.allObjects.contains { $0.layerIndex == 11 && $0.priority == 3 && $0.window != nil } }
        remote.focusDefault()
        #expect(selected(remote)?.layerIndex == 11, "the drawer takes the remote")
        #expect(remote.unobstructed() == false)

        // Moving left past the drawer's edge expands the time grid, on the playing channel.
        try await press(remote, .left, window: window)
        try await waitUntil(window) { !gridTargets(remote).isEmpty && selected(remote)?.steer != nil }
        let start = try #require(selected(remote))
        #expect(start.steer != nil && start.layerIndex == 11, "the remote lands in the full guide")
        #expect(abs(start.rect.width - GuideGridView.channelColumn) < 1, "on the playing channel's block")
        #expect(remote.unobstructed() == false, "a click selects in the full guide instead of pausing")

        // The grid steers by rows here too, and never opens a preview inside the player.
        try await press(remote, .down, window: window)
        #expect(selected(remote)?.steer != nil)
        try await Task.sleep(for: .milliseconds(200))
        #expect(tunes(t).isEmpty, "no preview lease beside the player's")

        // Back returns to the drawer.
        try await press(remote, .back, window: window)
        try await waitUntil(window) { gridTargets(remote).isEmpty }
        #expect(gridTargets(remote).isEmpty, "back closes the full guide")
        #expect(remote.targets.allObjects.contains { $0.layerIndex == 11 && $0.window != nil }, "the drawer is open again")
    }

    @Test func rowsScrollInsideAClippedView() async throws {
        let f = try fixture()
        let model = await loadedModel(f)
        let remote = CouchRemote()
        remote.couchLayout = true
        let window = host(GuideGridView(model: model, account: f.account), remote: remote, session: f.session, playback: PlaybackCoordinator())
        defer { window.contentView = nil }
        try await waitUntil(window) { loaded(remote) }
        func scrollViews(_ view: NSView) -> [NSScrollView] {
            if let scroll = view as? NSScrollView { return [scroll] }
            return view.subviews.flatMap(scrollViews)
        }
        let root = try #require(window.contentView)
        let grid = scrollViews(root).filter { scroll in
            gridTargets(remote).contains { $0.isDescendant(of: scroll) }
        }
        #expect(!grid.isEmpty, "the rows live in a scroll view")
        for scroll in grid {
            #expect(scroll.contentView.clipsToBounds, "rows scrolled past the top are clipped, never drawn over the header")
        }
    }
}
#endif
