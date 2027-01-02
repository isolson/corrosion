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

    /// Channels (three by default) with programmes of 60, 30 and 120 minutes from an hour before now to five hours after,
    /// in the playlist groups Sports, News, Sports, …
    func fixture(channelCount: Int = 3, admin: Bool = false) throws -> Fixture {
        let t = ScriptedTransport()
        let (session, _, _) = makeSession(t)
        let user = admin ? me.replacingOccurrences(of: "\"IsAdministrator\":false", with: "\"IsAdministrator\":true") : me
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(user)}".utf8))
        // Loopback only: preview players never reach an external host.
        session.complete(auth, server: URL(string: "http://127.0.0.1:9")!)
        let account = try #require(session.account)
        let lengths = (0..<channelCount).map { [60, 30, 120][$0 % 3] }
        var channels: [String] = []
        for n in lengths.indices {
            let id = "c\(n + 1)"
            let group = n % 2 == 0 ? "Sports" : "News"
            channels.append(#"{"Id":"\#(id)","Name":"Channel \#(n + 1)","Type":"TvChannel","Number":"\#(n + 1)","Tags":["\#(group)"]}"#)
            t.respond("POST", "/Items/\(id)/PlaybackInfo", body: """
            {"PlaySessionId":"lease-\(id)","MediaSources":[{"Id":"\(id)","LiveStreamId":"lease-\(id)","Path":"/Videos/\(id)/live.m3u8?LiveStreamId=lease-\(id)"}]}
            """)
        }
        t.respond("GET", "/LiveTv/Channels", body: #"{"Items":[\#(channels.joined(separator: ","))],"TotalRecordCount":\#(channels.count)}"#)
        t.respond("GET", "/LiveTv/Programs", body: programsBody(lengths: lengths, around: Date()))
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        let items = try channels.map { try JSONDecoder().decode(Item.self, from: Data($0.utf8)) }
        return Fixture(transport: t, session: session, account: account, channels: items)
    }

    func programsBody(lengths: [Int], around now: Date) -> String {
        var programs: [String] = []
        let origin = GuideGrid.slotStart(now).addingTimeInterval(-3600)
        for (n, minutes) in lengths.enumerated() {
            let id = "c\(n + 1)"
            var start = origin
            while start < origin.addingTimeInterval(6 * 3600) {
                let end = start.addingTimeInterval(Double(minutes) * 60)
                programs.append(#"{"Id":"\#(id)-\#(Int(start.timeIntervalSince1970))","Name":"Show","Type":"Program","ChannelId":"\#(id)","StartDate":"\#(Format.rfc3339(start))","EndDate":"\#(Format.rfc3339(end))"}"#)
                start = end
            }
        }
        return #"{"Items":[\#(programs.joined(separator: ","))],"TotalRecordCount":\#(programs.count)}"#
    }

    /// Moves the guide's clock, and the listings the server now has, by `interval`.
    func pass(_ interval: TimeInterval, _ f: Fixture, _ model: LiveModel) async throws {
        f.transport.respond("GET", "/LiveTv/Programs", body: programsBody(lengths: [60, 30, 120], around: Date().addingTimeInterval(interval)))
        // The transport repeats its last reply once; this request uses up the old listings.
        _ = try await f.account.client.airingPrograms()
        model.clock = { Date().addingTimeInterval(interval) }
    }

    /// The window of the last programme request that had one.
    func lastWindow(_ t: ScriptedTransport) -> (from: String?, until: String?) {
        let call = t.snapshotCalls().last { $0.hasPrefix("GET /LiveTv/Programs") && $0.contains("MinEndDate") && $0.contains("MaxStartDate") }
        let items = URLComponents(string: String(call?.dropFirst(4) ?? ""))?.queryItems
        return (items?.first { $0.name == "MinEndDate" }?.value, items?.first { $0.name == "MaxStartDate" }?.value)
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

    /// The guide's targets on screen: row blocks, category pills and the search field all steer.
    func guideTargets(_ remote: CouchRemote) -> [FocusTarget] {
        remote.targets.allObjects.filter { $0.steer != nil && $0.window != nil && !$0.bounds.isEmpty }
    }

    /// The row blocks, told from the header pills by their height.
    func gridTargets(_ remote: CouchRemote) -> [FocusTarget] {
        guideTargets(remote).filter { abs($0.rect.height - GuideGridView.rowHeight) < 1 }
    }

    /// The category pills and the search field under the programme info.
    func headerTargets(_ remote: CouchRemote) -> [FocusTarget] {
        guideTargets(remote).filter { abs($0.rect.height - GuideGridView.rowHeight) >= 1 }
    }

    func isRow(_ target: FocusTarget?) -> Bool {
        target.map { $0.steer != nil && abs($0.rect.height - GuideGridView.rowHeight) < 1 } ?? false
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

        // Up from the top row reaches the selected category, under the programme info. Down returns to the rows.
        try await press(remote, .up, window: window)
        try await press(remote, .up, window: window)
        let pill = try #require(selected(remote))
        #expect(!isRow(pill) && pill.steer != nil, "up from the top row lands on a category pill")
        #expect(pill.rect.minX > Theme.safeInset + GuideGridView.previewSize.width, "the pills sit beside the preview")
        try await press(remote, .down, window: window)
        #expect(isRow(selected(remote)), "down from the pills enters the rows")
    }

    @Test func headerHoldsOnlyThePreviewInfoAndCategories() async throws {
        // An administrator, who used to get a Refresh channels button and a filter field in their own row.
        let f = try fixture(admin: true)
        let model = await loadedModel(f)
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        let window = host(GuideGridView(model: model, account: f.account), remote: remote, session: f.session, playback: PlaybackCoordinator())
        defer { window.contentView = nil }
        try await waitUntil(window) { loaded(remote) }
        let header = headerTargets(remote)
        #expect(header.count == 3, "All, Sports and News; no filter field until search opens")
        let live = remote.targets.allObjects.filter { $0.window != nil && !$0.bounds.isEmpty }
        #expect(live.count == Self.loadedTargets + 3, "no Refresh channels button or other control above the grid")
        let topRow = try #require(gridTargets(remote).map(\.rect.maxY).max())
        for pill in header {
            #expect(pill.rect.minX > Theme.safeInset + GuideGridView.previewSize.width, "beside the preview")
            #expect(pill.rect.minY > topRow, "above the time axis, in the header")
        }
    }

    /// A pointer click at `point` in window coordinates.
    func click(_ window: NSWindow, at point: CGPoint) {
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            if let event = NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                              windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1) {
                window.sendEvent(event)
            }
        }
    }

    /// The search field: the leftmost pill under the programme info.
    func searchField(_ remote: CouchRemote) -> FocusTarget? {
        headerTargets(remote).min { $0.rect.minX < $1.rect.minX }
    }

    @Test func clearButtonShowsOnlyWithATermAndKeepsTheFieldOpen() async throws {
        let f = try fixture()
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        remote.page = .live
        let window = host(LiveGuideView(account: f.account), remote: remote, session: f.session, playback: PlaybackCoordinator())
        defer { window.contentView = nil }
        try await waitUntil(window) { loaded(remote) }
        remote.focusDefault()

        // Open the field with a term, then Done on the couch keyboard: the field stays because it holds a term.
        try await press(remote, .search, window: window)
        remote.field?.wrappedValue = "Channel 2"
        remote.cancelInput()
        try await waitUntil(window) { gridTargets(remote).count == 5 && headerTargets(remote).count == 4 }
        #expect(headerTargets(remote).count == 4, "the field shows its term")
        #expect(!remote.keyboard)

        // The trailing end of the field holds the ×: a click there clears the term and keeps the field open.
        _ = NSApplication.shared
        // SwiftUI handles pointer clicks only in an ordered-in window.
        window.makeKeyAndOrderFront(nil)
        defer { window.orderOut(nil) }
        try await Task.sleep(for: .milliseconds(200))
        window.contentView?.layoutSubtreeIfNeeded()
        let field = try #require(searchField(remote)).rect
        click(window, at: CGPoint(x: field.maxX - 14, y: field.midY))
        try await waitUntil(window) { gridTargets(remote).count == Self.loadedTargets }
        #expect(remote.field?.wrappedValue == "", "the × clears the term")
        #expect(gridTargets(remote).count == Self.loadedTargets, "every channel is back")
        #expect(!remote.keyboard, "the × does not open the keyboard")
        try await Task.sleep(for: .milliseconds(100))
        window.contentView?.layoutSubtreeIfNeeded()
        #expect(headerTargets(remote).count == 4, "the cleared field stays open")

        // With no term there is no ×: the same spot is the field itself, which opens the keyboard.
        let empty = try #require(searchField(remote)).rect
        click(window, at: CGPoint(x: empty.maxX - 14, y: empty.midY))
        try await waitUntil(window) { remote.keyboard }
        #expect(remote.keyboard, "without a term the field's end opens the keyboard, not a ×")
    }

    @Test func searchOpensInThePillsRowAndFiltersInPlace() async throws {
        let f = try fixture()
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        remote.page = .live
        let window = host(LiveGuideView(account: f.account), remote: remote, session: f.session, playback: PlaybackCoordinator())
        defer { window.contentView = nil }
        try await waitUntil(window) { loaded(remote) }
        remote.focusDefault()
        try await press(remote, .down, window: window)
        let before = try #require(selected(remote)).rect

        // `/`, the remote's search and voice search all send `.search` here; Live TV stays selected.
        try await press(remote, .search, window: window)
        #expect(remote.page == .live, "search filters the guide instead of opening the Search page")
        #expect(remote.keyboard)
        try await waitUntil(window) { headerTargets(remote).count == 4 }
        #expect(headerTargets(remote).count == 4, "the search field opens in the pills row")
        remote.field?.wrappedValue = "Channel 2"
        try await waitUntil(window) { gridTargets(remote).count == 5 }
        #expect(gridTargets(remote).count == 5, "only Channel 2's row is left: its channel and four half hours")

        // Back clears the term and keeps the keyboard; the next Back closes the field and returns to the rows.
        try await press(remote, .back, window: window)
        #expect(remote.field?.wrappedValue == "" && remote.keyboard, "first Back clears the term")
        try await waitUntil(window) { loaded(remote) }
        #expect(gridTargets(remote).count == Self.loadedTargets)
        try await press(remote, .back, window: window)
        #expect(!remote.keyboard, "second Back closes the field")
        try await waitUntil(window) { headerTargets(remote).count == 3 }
        #expect(headerTargets(remote).count == 3, "the empty field hides")
        #expect(remote.page == .live)
        let after = try #require(selected(remote))
        #expect(isRow(after) && after.rect == before, "focus is back on the block it left")

        // Up from the top row with the field closed reaches the selected category, not the field.
        try await press(remote, .up, window: window)
        try await press(remote, .up, window: window)
        #expect(selected(remote).map { !isRow($0) && $0.steer != nil } == true)
        #expect(headerTargets(remote).count == 3)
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

        // Restore the same channel while the minimized window's Close is still pending.
        t.delay("POST", "/LiveStreams/Close", by: .milliseconds(400))
        NotificationCenter.default.post(name: NSWindow.didMiniaturizeNotification, object: window)
        try await waitUntil(window) { closes(t).count == 2 }
        #expect(closes(t).last == "POST /LiveStreams/Close?LiveStreamId=lease-c2")
        NotificationCenter.default.post(name: NSWindow.didDeminiaturizeNotification, object: window)
        try await Task.sleep(for: .milliseconds(100))
        #expect(tunes(t).count == 2, "the next tune waits for Close")
        try await waitUntil(window) { tunes(t).count == 3 }
        t.delay("POST", "/LiveStreams/Close", by: .zero)
        #expect(tunes(t).last == "POST /Items/c2/PlaybackInfo", "restoring the window previews the focused channel again")

        // Another app takes focus: the preview keeps playing.
        NotificationCenter.default.post(name: NSApplication.didResignActiveNotification, object: nil)
        try await Task.sleep(for: .milliseconds(150))
        #expect(closes(t).count == 2, "switching apps keeps the preview")
        NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        try await Task.sleep(for: .milliseconds(150))
        #expect(tunes(t).count == 3, "coming back does not retune")

        // The app hides, then unhides.
        NotificationCenter.default.post(name: NSApplication.didHideNotification, object: nil)
        try await waitUntil(window) { closes(t).count == 3 }
        #expect(closes(t).last == "POST /LiveStreams/Close?LiveStreamId=lease-c2", "hiding the app stops the preview")
        NotificationCenter.default.post(name: NSApplication.didUnhideNotification, object: nil)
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
        remote.attach(.constant("Library search"))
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

        // G dismisses the full guide even while its search keyboard is open.
        try await press(remote, .left, window: window)
        try await waitUntil(window) { !gridTargets(remote).isEmpty }
        try #require(!gridTargets(remote).isEmpty)
        try await press(remote, .search, window: window)
        try #require(remote.keyboard)
        try await press(remote, .guide, window: window)
        try await waitUntil(window) { gridTargets(remote).isEmpty }
        #expect(gridTargets(remote).isEmpty)
        #expect(remote.field?.wrappedValue == "Library search")
        #expect(!remote.keyboard, "player navigation no longer goes to the guide keyboard")
    }

    @Test func guideReturnsToNowAfterANightAway() async throws {
        let f = try fixture()
        let model = await loadedModel(f)
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        // The tick never fires here: only coming back can move the window.
        let window = host(GuideGridView(model: model, account: f.account, tick: .seconds(3600)),
                          remote: remote, session: f.session, playback: PlaybackCoordinator())
        defer { window.contentView = nil }
        try await waitUntil(window) { loaded(remote) }
        remote.focusDefault()
        try await press(remote, .down, window: window)
        let before = try #require(selected(remote)).rect

        NotificationCenter.default.post(name: NSWindow.didMiniaturizeNotification, object: window)
        try await Task.sleep(for: .milliseconds(50))
        let night: TimeInterval = 20 * 3600
        try await pass(night, f, model)
        NotificationCenter.default.post(name: NSWindow.didDeminiaturizeNotification, object: window)
        let today = GuideGrid.slotStart(Date().addingTimeInterval(night))
        try await waitUntil(window) { lastWindow(f.transport).from == Format.rfc3339(today) && loaded(remote) }
        #expect(lastWindow(f.transport).from == Format.rfc3339(today), "the grid asks for listings from now")
        #expect(lastWindow(f.transport).until == Format.rfc3339(today.addingTimeInterval(6 * 3600)))
        #expect(loaded(remote), "current programmes fill the grid")
        try await waitUntil(window) { selected(remote)?.rect == before }
        #expect(selected(remote)?.rect == before, "the remote is on the same channel's programme on now")
    }

    @Test func openGuideFollowsTheClock() async throws {
        let f = try fixture()
        let model = await loadedModel(f)
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        let window = host(GuideGridView(model: model, account: f.account, tick: .milliseconds(30)),
                          remote: remote, session: f.session, playback: PlaybackCoordinator())
        defer { window.contentView = nil }
        try await waitUntil(window) { loaded(remote) }
        remote.focusDefault()
        try await press(remote, .down, window: window)
        let before = try #require(selected(remote)).rect

        let day: TimeInterval = 24 * 3600
        try await pass(day, f, model)
        let today = GuideGrid.slotStart(Date().addingTimeInterval(day))
        try await waitUntil(window) { lastWindow(f.transport).from == Format.rfc3339(today) && loaded(remote) }
        #expect(lastWindow(f.transport).from == Format.rfc3339(today))
        #expect(loaded(remote), "a guide left open shows current programmes")
        try await waitUntil(window) { selected(remote)?.rect == before }
        #expect(selected(remote)?.rect == before, "focus stays on the channel")
    }

    @Test func playerGuideKeepsTheChannelWhenListingsRecoverAfterASuspend() async throws {
        let f = try fixture()
        let model = await loadedModel(f)
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        var picked: String?
        let guide = GuideGridView(model: model, account: f.account, startChannelId: "c2",
                                  previewDelay: .milliseconds(10), tick: .seconds(3600)) { picked = $0.id }
        let window = host(guide, remote: remote, session: f.session, playback: PlaybackCoordinator())
        defer { window.contentView = nil }
        try await waitUntil(window) { loaded(remote) && selected(remote) != nil }
        try await press(remote, .right, window: window)
        let before = try #require(selected(remote)).rect
        try #require(abs(before.width - GuideGridView.channelColumn) > 1)

        // Only waking the window and the prompt retry can load today's programmes before the next tick.
        NotificationCenter.default.post(name: NSWindow.didMiniaturizeNotification, object: window)
        try await Task.sleep(for: .milliseconds(50))
        f.transport.respond("GET", "/LiveTv/Programs", status: 503)
        f.transport.delay("GET", "/LiveTv/Programs", by: .milliseconds(100))
        try await pass(20 * 3600, f, model)
        NotificationCenter.default.post(name: NSWindow.didDeminiaturizeNotification, object: window)
        let start = Format.rfc3339(GuideGrid.slotStart(model.clock()))
        try await waitUntil(window) { model.gridPrograms.contains { $0.startDate == start } && loaded(remote) }
        try #require(model.gridPrograms.contains { $0.startDate == start })
        try #require(loaded(remote))
        try await waitUntil(window) { selected(remote)?.rect == before }
        #expect(selected(remote)?.rect == before)
        try await press(remote, .select, window: window)
        #expect(picked == "c2", "Select still tunes the channel the viewer was browsing")
        #expect(tunes(f.transport).isEmpty, "the in-player guide never opens a preview")
    }

    @Test func aWindowPagedAheadStaysUntilItPasses() async throws {
        let f = try fixture()
        let model = await loadedModel(f)
        let remote = CouchRemote()
        remote.active = true
        remote.couchLayout = true
        let start = GuideGrid.slotStart(Date())
        let window = host(GuideGridView(model: model, account: f.account, tick: .milliseconds(30)),
                          remote: remote, session: f.session, playback: PlaybackCoordinator())
        defer { window.contentView = nil }
        try await waitUntil(window) { loaded(remote) }
        remote.focusDefault()
        // Channel 2 has half-hour blocks: three rights reach the edge, two more page an hour ahead.
        try await press(remote, .down, window: window)
        for _ in 0..<5 { try await press(remote, .right, window: window) }
        let ahead = try #require(selected(remote)).rect

        // Half an hour later the window still starts after now.
        try await pass(1800, f, model)
        let kept = Format.rfc3339(start.addingTimeInterval(7 * 3600))
        try await waitUntil(window) { lastWindow(f.transport).until == kept }
        try await Task.sleep(for: .milliseconds(150))
        #expect(lastWindow(f.transport).until == kept, "the grid still loads the window paged to")
        #expect(selected(remote)?.rect == ahead, "focus has not moved")

        // Two hours later it has passed.
        try await pass(7200, f, model)
        let now = Format.rfc3339(start.addingTimeInterval(8 * 3600))
        try await waitUntil(window) { lastWindow(f.transport).until == now }
        #expect(lastWindow(f.transport).until == now, "a window in the past moves to now")
    }

    @Test func aCancelledGridLoadDoesNotBlockTheNext() async throws {
        let f = try fixture()
        let model = LiveModel(account: f.account)
        let start = GuideGrid.slotStart(Date())
        f.transport.delay("GET", "/LiveTv/Programs", by: .milliseconds(200))
        let old = Task { await model.ensureGrid(from: start.addingTimeInterval(-72000), to: start.addingTimeInterval(-64800)) }
        try await Task.sleep(for: .milliseconds(30))
        old.cancel()
        await model.ensureGrid(from: start, to: start.addingTimeInterval(7200))
        #expect(!model.gridPrograms.isEmpty)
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
