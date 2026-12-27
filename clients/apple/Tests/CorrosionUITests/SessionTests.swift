import CorrosionKit
import Foundation
import Testing
@testable import CorrosionUI

/// Scripted replies keyed by "METHOD /path"; the last reply repeats.
final class ScriptedTransport: Transport, @unchecked Sendable {
    private let lock = NSLock()
    private var replies: [String: [(Int, String)]] = [:]
    private var delays: [String: Duration] = [:]
    private(set) var calls: [String] = []
    private var requestHook: (@Sendable (String) -> Void)?

    func onRequest(_ hook: (@Sendable (String) -> Void)?) {
        lock.withLock { requestHook = hook }
    }

    /// Thread-safe snapshot of recorded requests for polling assertions.
    func snapshotCalls() -> [String] {
        lock.withLock { calls }
    }

    /// Holds every reply to "METHOD /path" for `duration`, to model a request still in flight.
    func delay(_ method: String, _ path: String, by duration: Duration) {
        lock.withLock { delays["\(method) \(path)"] = duration }
    }

    func respond(_ method: String, _ path: String, status: Int = 200, body: String = "{}") {
        lock.withLock { replies["\(method) \(path)", default: []].append((status, body)) }
    }

    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let key = "\(request.httpMethod ?? "GET") \(request.url?.path ?? "")"
        let (status, body, hook): (Int, String, (@Sendable (String) -> Void)?) = lock.withLock {
            let full = key + (request.url?.query.map { "?\($0)" } ?? "")
            calls.append(full)
            guard var queue = replies[key], !queue.isEmpty else { return (599, "unscripted \(key)", requestHook) }
            let first = queue.removeFirst()
            replies[key] = queue.isEmpty ? [first] : queue
            return (first.0, first.1, requestHook)
        }
        hook?(key)
        if let delay = lock.withLock({ delays[key] }) { try await Task.sleep(for: delay) }
        if status == 599 { throw URLError(.cannotConnectToHost) }
        return (Data(body.utf8), HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!)
    }
}

@MainActor
func makeSession(_ transport: ScriptedTransport, stored: [StoredSession] = []) -> (SessionModel, MemoryCredentialStore, MemoryServerHistory) {
    let store = MemoryCredentialStore()
    for s in stored { try? store.save(s) }
    let history = MemoryServerHistory()
    let defaults = UserDefaults(suiteName: "corrosion-tests-\(UUID().uuidString)")!
    let session = SessionModel(credentials: store, history: history,
                               identity: ClientIdentity(clientName: "Corrosion tvOS", deviceName: "Test", deviceId: "d", version: "0"),
                               transport: transport, defaults: defaults)
    return (session, store, history)
}

let server = URL(string: "https://tv.example.com")!
let me = "{\"Id\":\"u1\",\"Name\":\"house\",\"Policy\":{\"IsAdministrator\":false,\"EnableLiveTvAccess\":true}}"

@Suite @MainActor struct SessionTests {
    @Test func restoreValidatesTheStoredSession() async throws {
        let t = ScriptedTransport()
        t.respond("GET", "/Users/Me", body: me)
        let (session, _, _) = makeSession(t, stored: [StoredSession(serverURL: server, token: "tok", userId: "u1", userName: "house")])
        await session.restore()
        let account = try #require(session.account)
        #expect(account.user.name == "house")
        #expect(account.user.policy.enableLiveTvAccess == true)
        #expect(account.client.token == "tok")
    }

    @Test func restoreDropsARevokedSession() async {
        let t = ScriptedTransport()
        t.respond("GET", "/Users/Me", status: 401)
        let (session, store, _) = makeSession(t, stored: [StoredSession(serverURL: server, token: "old", userId: "u1", userName: "house")])
        await session.restore()
        #expect(session.account == nil)
        #expect(store.load().isEmpty, "a 401 removes the stored session")
        if case .signedOut = session.state {} else { Issue.record("expected signedOut") }
    }

    @Test func restoreKeepsTheSessionWhenOffline() async {
        let t = ScriptedTransport() // nothing scripted: every call fails like a dead network
        let (session, store, _) = makeSession(t, stored: [StoredSession(serverURL: server, token: "tok", userId: "u1", userName: "house")])
        await session.restore()
        #expect(session.account?.user.name == "house")
        #expect(store.load().count == 1)
        #expect(session.toast?.text == "You're offline.")
    }

    @Test func completeSavesCredentialAndHistory() throws {
        let (session, store, history) = makeSession(ScriptedTransport())
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"new\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        #expect(store.load().first?.token == "new")
        #expect(history.recentServers() == [server])
        #expect(history.lastUserName(for: server) == "house")
        #expect(session.account?.client.token == "new")
        session.signOut()
        #expect(store.load().isEmpty)
        #expect(history.recentServers().isEmpty, "sign out forgets the server")
        #expect(history.lastUserName(for: server) == nil, "sign out forgets the user name")
    }

    @Test func unauthorizedReportEndsTheSession() throws {
        let (session, store, history) = makeSession(ScriptedTransport())
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        session.report(CorrosionError.unauthorized)
        #expect(session.account == nil)
        #expect(store.load().isEmpty)
        #expect(history.recentServers() == [server], "an expired session keeps the server for sign-in")
        #expect(session.toast?.isError == true)
        session.report(CorrosionError.channelUnavailable)
        #expect(session.toast?.text == "Channel unavailable right now.")
    }

    @Test func quickConnectPollsUntilApprovedThenSignsIn() async throws {
        let t = ScriptedTransport()
        t.respond("POST", "/QuickConnect/Initiate", body: "{\"Code\":\"424242\",\"Secret\":\"s\"}")
        t.respond("GET", "/QuickConnect/Connect", body: "{\"Secret\":\"s\",\"Code\":\"424242\",\"Authenticated\":false}")
        t.respond("GET", "/QuickConnect/Connect", body: "{\"Secret\":\"s\",\"Code\":\"424242\",\"Authenticated\":true}")
        t.respond("POST", "/Users/AuthenticateWithQuickConnect", body: "{\"AccessToken\":\"tv\",\"User\":\(me)}")
        let (session, store, _) = makeSession(t)
        let model = SignInModel(session: session, pollInterval: .milliseconds(10))
        model.serverText = "tv.example.com"
        model.startQuickConnect()
        for _ in 0..<200 where session.account == nil {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(session.account?.client.token == "tv")
        #expect(store.load().first?.userName == "house")
        #expect(t.calls.filter { $0.hasPrefix("GET /QuickConnect/Connect") }.count == 2)
        #expect(model.phase == .idle)
    }

    @Test func quickConnectShowsTheCodeAndCancels() async throws {
        let t = ScriptedTransport()
        t.respond("POST", "/QuickConnect/Initiate", body: "{\"Code\":\"424242\",\"Secret\":\"s\"}")
        t.respond("GET", "/QuickConnect/Connect", body: "{\"Secret\":\"s\",\"Code\":\"424242\",\"Authenticated\":false}")
        let (session, _, _) = makeSession(t)
        let model = SignInModel(session: session, pollInterval: .milliseconds(10))
        model.serverText = "tv.example.com"
        model.startQuickConnect()
        for _ in 0..<200 where model.phase == .busy {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(model.phase == .waiting(code: "424242"))
        #expect(model.server?.host == "tv.example.com")
        model.cancel()
        #expect(model.phase == .idle)
        #expect(session.account == nil)
    }

    @Test func passkeySignInOpensTheApprovalPageForTheCode() async throws {
        let t = ScriptedTransport()
        t.respond("POST", "/QuickConnect/Initiate", body: "{\"Code\":\"424242\",\"Secret\":\"s\"}")
        t.respond("GET", "/QuickConnect/Connect", body: "{\"Secret\":\"s\",\"Code\":\"424242\",\"Authenticated\":false}")
        t.respond("GET", "/QuickConnect/Connect", body: "{\"Secret\":\"s\",\"Code\":\"424242\",\"Authenticated\":true}")
        t.respond("POST", "/Users/AuthenticateWithQuickConnect", body: "{\"AccessToken\":\"tv\",\"User\":\(me)}")
        let (session, _, _) = makeSession(t)
        let model = SignInModel(session: session, pollInterval: .milliseconds(50))
        model.serverText = "https://tv.example.com"
        #expect(model.passkeyURL == nil)
        model.startQuickConnect(viaPasskey: true)
        for _ in 0..<200 where model.phase == .busy {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(model.passkeyURL?.absoluteString == "https://tv.example.com#/connect?code=424242&return=corrosion")
        for _ in 0..<200 where session.account == nil {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(session.account?.client.token == "tv", "the app signs in through its own polling")
        #expect(model.passkeyURL == nil, "the sheet closes once signed in")
        #expect(!model.viaPasskey)
    }

    @Test func passkeySignInNeedsHTTPS() {
        let t = ScriptedTransport()
        let (session, _, _) = makeSession(t)
        let model = SignInModel(session: session)
        model.serverText = "http://10.0.0.5:8097"
        model.startQuickConnect(viaPasskey: true)
        #expect(model.error == "Passkeys need an https:// server address. Connect with a code instead.")
        #expect(model.phase == .idle)
        #expect(t.calls.isEmpty)
    }

    @Test func expiredSecretEndsPollingWithAClearMessage() async throws {
        let t = ScriptedTransport()
        t.respond("POST", "/QuickConnect/Initiate", body: "{\"Code\":\"424242\",\"Secret\":\"s\"}")
        t.respond("GET", "/QuickConnect/Connect", status: 404)
        let (session, _, _) = makeSession(t)
        let model = SignInModel(session: session, pollInterval: .milliseconds(10))
        model.serverText = "tv.example.com"
        model.startQuickConnect()
        for _ in 0..<200 where model.error == nil {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(model.error == "That code expired. Start again.")
        #expect(model.phase == .idle)
    }

    @Test func invalidServerIsRejectedBeforeAnyRequest() {
        let t = ScriptedTransport()
        let (session, _, _) = makeSession(t)
        let model = SignInModel(session: session)
        model.serverText = "ftp://nope"
        model.startQuickConnect()
        #expect(model.error == CorrosionError.invalidURL.message)
        #expect(t.calls.isEmpty)
    }

    @Test func probeDistinguishesCorrosionAndJellyfinServers() async {
        let t = ScriptedTransport()
        t.respond("GET", "/System/Info/Public", body: "{\"ServerName\":\"My Jellyfin\",\"Version\":\"10.10.6\",\"ProductName\":\"Jellyfin Server\"}")
        t.respond("GET", "/QuickConnect/Enabled", body: "true")
        let (session, _, _) = makeSession(t)
        let model = SignInModel(session: session)
        model.serverText = "jf.example.com"
        await model.probeServer()
        #expect(model.isJellyfin)
        #expect(model.probe?.serverName == "My Jellyfin")
        #expect(model.probe?.quickConnectEnabled == true)
        #expect(model.probe?.nativePasskeyApple == false)

        let t2 = ScriptedTransport()
        t2.respond("GET", "/System/Info/Public", body: "{\"ServerName\":\"Corrosion\",\"Version\":\"10.11.0\",\"BootstrapAvailable\":false,\"SetupCodeActive\":false,\"NativePasskeyApple\":true}")
        t2.respond("GET", "/QuickConnect/Enabled", body: "true")
        let (s2, _, _) = makeSession(t2)
        let m2 = SignInModel(session: s2)
        m2.serverText = "tv.example.com"
        await m2.probeServer()
        #expect(!m2.isJellyfin)
        #expect(m2.probe?.nativePasskeyApple == true)
    }

    @Test func nativePasskeySignsInDirectlyAndFallsBackToWebSheetWhenUnavailable() async throws {
        @MainActor final class StubPerformer: PasskeyPerformer {
            let outcome: NativePasskeyOutcome
            init(_ outcome: NativePasskeyOutcome) { self.outcome = outcome }
            func assert(start: PasskeyLoginStart) async -> NativePasskeyOutcome { outcome }
        }
        let assertion = PasskeyAssertion(
            flow: "f1",
            credential: .init(id: "cid", rawId: "cid", response: .init(authenticatorData: "ad", clientDataJSON: "cd", signature: "sig", userHandle: "uh"))
        )
        let t = ScriptedTransport()
        t.respond("GET", "/System/Info/Public", body: "{\"ServerName\":\"Corrosion\",\"Version\":\"10.11.0\",\"BootstrapAvailable\":false,\"NativePasskeyApple\":true}")
        t.respond("GET", "/QuickConnect/Enabled", body: "true")
        t.respond("POST", "/auth/passkey/login", body: "{\"flow\":\"f1\",\"options\":{\"publicKey\":{\"challenge\":\"ch\",\"rpId\":\"tv.example.com\"}}}")
        t.respond("POST", "/auth/passkey/finish", body: "{\"AccessToken\":\"pk-tok\",\"User\":\(me)}")
        let (session, _, _) = makeSession(t)
        let model = SignInModel(session: session, passkeyPerformer: StubPerformer(.assertion(assertion)))
        model.serverText = "https://tv.example.com"
        await model.probeServer()
        model.signInWithPasskey()
        for _ in 0..<200 where session.account == nil {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(session.account?.client.token == "pk-tok")
        #expect(t.calls.contains("POST /auth/passkey/finish"))

        // When the OS rejects domain association (.unavailable), fall back to the Quick Connect web sheet.
        let t2 = ScriptedTransport()
        t2.respond("GET", "/System/Info/Public", body: "{\"ServerName\":\"Corrosion\",\"Version\":\"10.11.0\",\"BootstrapAvailable\":false,\"NativePasskeyApple\":true}")
        t2.respond("GET", "/QuickConnect/Enabled", body: "true")
        t2.respond("POST", "/auth/passkey/login", body: "{\"flow\":\"f2\",\"options\":{\"publicKey\":{\"challenge\":\"ch\",\"rpId\":\"tv.example.com\"}}}")
        t2.respond("POST", "/QuickConnect/Initiate", body: "{\"Code\":\"999111\",\"Secret\":\"sec\"}")
        t2.respond("GET", "/QuickConnect/Connect", body: "{\"Secret\":\"sec\",\"Code\":\"999111\",\"Authenticated\":false}")
        let (s2, _, _) = makeSession(t2)
        let m2 = SignInModel(session: s2, pollInterval: .seconds(5), passkeyPerformer: StubPerformer(.unavailable))
        m2.serverText = "https://tv.example.com"
        await m2.probeServer()
        m2.signInWithPasskey()
        for _ in 0..<200 where m2.passkeyURL == nil {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(m2.passkeyURL?.absoluteString == "https://tv.example.com#/connect?code=999111&return=corrosion")
        m2.cancel()
    }
}

@Suite @MainActor struct LiveZapTests {
    @Test func zappingClosesTheOldLeaseBeforeTuningTheNext() async throws {
        let t = ScriptedTransport()
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        t.respond("GET", "/LiveTv/Programs", body: "{\"Items\":[]}")
        t.respond("POST", "/Items/c2/PlaybackInfo", body: """
        {"PlaySessionId":"lease-2","MediaSources":[{"Id":"c2","LiveStreamId":"lease-2","Path":"/Videos/c2/live.m3u8?LiveStreamId=lease-2"}]}
        """)
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let c1 = try JSONDecoder().decode(Item.self, from: Data("{\"Id\":\"c1\",\"Name\":\"One\",\"Type\":\"TvChannel\",\"Number\":\"1\"}".utf8))
        let c2 = try JSONDecoder().decode(Item.self, from: Data("{\"Id\":\"c2\",\"Name\":\"Two\",\"Type\":\"TvChannel\",\"Number\":\"2\"}".utf8))
        let initial = LiveTune(channel: c1, leaseId: "lease-1", url: URL(string: "https://tv.example.com/Videos/c1/live.m3u8?LiveStreamId=lease-1")!, playSessionId: "lease-1")
        let model = LivePlayerModel(tune: initial, channels: [c1, c2], account: account)
        model.hudVisible = false

        await model.zap(step: 1)
        #expect(model.channel.id == "c2")
        #expect(model.banner?.id == "c2")
        let close = try #require(t.calls.firstIndex { $0.hasPrefix("POST /LiveStreams/Close?LiveStreamId=lease-1") })
        let tune = try #require(t.calls.firstIndex { $0.hasPrefix("POST /Items/c2/PlaybackInfo") })
        #expect(close < tune, "the old lease is released before the new tune")
        let stoppedIndex = try #require(t.calls.firstIndex { $0.hasPrefix("POST /Sessions/Playing/Stopped") })
        #expect(stoppedIndex < tune)

        // The wrap-around target c1 has no script, so this zap fails like a dead upstream.
        await model.zap(step: 1)
        #expect(model.error != nil)
        #expect(model.pendingTarget?.id == "c1", "Retry targets the channel the person asked for")
        #expect(model.channel.id == "c2")

        await model.stop()
        let closes = t.calls.filter { $0.hasPrefix("POST /LiveStreams/Close") }
        #expect(closes == ["POST /LiveStreams/Close?LiveStreamId=lease-1", "POST /LiveStreams/Close?LiveStreamId=lease-2"], "each lease closes once, never twice")
        #expect(t.calls.filter { $0.hasPrefix("POST /Sessions/Playing/Stopped") }.count == 2)
    }

    @Test func surfRevealsFirstThenStepsAndSnapsOnCommit() async throws {
        let t = ScriptedTransport()
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        t.respond("POST", "/Items/c2/PlaybackInfo", body: """
        {"PlaySessionId":"lease-2","MediaSources":[{"Id":"c2","LiveStreamId":"lease-2","Path":"/Videos/c2/live.m3u8?LiveStreamId=lease-2"}]}
        """)
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let c1 = Item(id: "c1", name: "One", type: .tvChannel, number: "1")
        let c2 = Item(id: "c2", name: "Two", type: .tvChannel, number: "2")
        let c3 = Item(id: "c3", name: "Three", type: .tvChannel, number: "3")
        let model = LivePlayerModel(tune: LiveTune(channel: c1, leaseId: "lease-1", url: server, playSessionId: "lease-1"), channels: [c1, c2, c3], account: account)

        model.surf(step: -1)
        #expect(model.surfTarget?.id == "c1", "the first swipe only reveals the picker")
        #expect(model.surfDirection == 0)
        model.surf(step: -1)
        #expect(model.surfTarget?.id == "c3", "up steps to the previous row and wraps")
        #expect(model.surfDirection == -1)
        model.surf(step: -1)
        #expect(model.surfTarget?.id == "c2", "every swipe counts, however quick")
        #expect(!t.calls.contains { $0.contains("PlaybackInfo") }, "nothing tunes until the picker snaps")

        await model.commitSurf()
        #expect(model.surfTarget == nil)
        #expect(model.channel.id == "c2")
        await model.stop()
    }

    @Test func surfRevealWithoutAStepNeverTunes() throws {
        let account = try makeDelayedAccount(DelayedTransport(delay: .zero))
        let c1 = Item(id: "c1", name: "One", type: .tvChannel, number: "1")
        let c2 = Item(id: "c2", name: "Two", type: .tvChannel, number: "2")
        let model = LivePlayerModel(tune: LiveTune(channel: c1, leaseId: "l1", url: server, playSessionId: nil), channels: [c1, c2], account: account)
        model.surf(step: 1)
        #expect(model.surfTarget?.id == "c1")
        model.cancelSurf()
        #expect(model.surfTarget == nil)
        #expect(model.channel.id == "c1")
    }

    @Test func guideDrawerExpandsToFullGuideAndBack() throws {
        let account = try makeDelayedAccount(DelayedTransport(delay: .zero))
        let c1 = Item(id: "c1", name: "One", type: .tvChannel, number: "1")
        let c2 = Item(id: "c2", name: "Two", type: .tvChannel, number: "2")
        let model = LivePlayerModel(tune: LiveTune(channel: c1, leaseId: "l1", url: server, playSessionId: nil), channels: [c1, c2], account: account)
        #expect(model.overlaysClosed)
        model.guideOpen = true
        model.drawerGroup = "Sports"
        model.expandGuide()
        let guide = try #require(model.fullGuide)
        #expect(!model.guideOpen, "the full guide replaces the drawer")
        #expect(!model.overlaysClosed)
        #expect(guide.channels.map(\.id) == ["c1", "c2"])
        #expect(guide.group == "Sports", "the drawer's category carries over")
        #expect(guide.loaded)
        guide.group = "News"
        model.collapseGuide()
        #expect(model.fullGuide == nil)
        #expect(model.guideOpen, "Menu returns to the drawer")
        #expect(model.drawerGroup == "News")
    }

    @Test func gatewayFailureShowsChannelUnavailable() async throws {
        let t = ScriptedTransport()
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        t.respond("POST", "/Items/c2/PlaybackInfo", status: 504, body: "")
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let c1 = try JSONDecoder().decode(Item.self, from: Data("{\"Id\":\"c1\",\"Name\":\"One\",\"Type\":\"TvChannel\"}".utf8))
        let c2 = try JSONDecoder().decode(Item.self, from: Data("{\"Id\":\"c2\",\"Name\":\"Two\",\"Type\":\"TvChannel\"}".utf8))
        let model = LivePlayerModel(tune: LiveTune(channel: c1, leaseId: "l1", url: server, playSessionId: nil), channels: [c1, c2], account: account)
        await model.tune(to: c2)
        #expect(model.error == "Channel unavailable right now.")
        #expect(model.channel.id == "c1")
    }

    @Test func rapidZapCancelsStaleTuneAndClosesStaleLeases() async throws {
        let t = DelayedTransport(delay: .milliseconds(50))
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        t.respond("POST", "/Items/c2/PlaybackInfo", body: """
        {"PlaySessionId":"lease-2","MediaSources":[{"Id":"c2","LiveStreamId":"lease-2","Path":"/Videos/c2/live.m3u8?LiveStreamId=lease-2"}]}
        """)
        t.respond("POST", "/Items/c3/PlaybackInfo", body: """
        {"PlaySessionId":"lease-3","MediaSources":[{"Id":"c3","LiveStreamId":"lease-3","Path":"/Videos/c3/live.m3u8?LiveStreamId=lease-3"}]}
        """)
        let account = try makeDelayedAccount(t)
        let c1 = Item(id: "c1", name: "One", type: .tvChannel, number: "1")
        let c2 = Item(id: "c2", name: "Two", type: .tvChannel, number: "2")
        let c3 = Item(id: "c3", name: "Three", type: .tvChannel, number: "3")
        let initial = LiveTune(channel: c1, leaseId: "lease-1", url: server, playSessionId: "lease-1")
        let model = LivePlayerModel(tune: initial, channels: [c1, c2, c3], account: account)

        // Fire first zap (c1 -> c2) and wait until c2's PlaybackInfo is actually in flight on the server.
        let firstZap = Task { await model.zap(step: 1) }
        for _ in 0..<200 where !t.recordedCalls.contains("POST /Items/c2/PlaybackInfo") {
            try await Task.sleep(for: .milliseconds(2))
        }
        #expect(t.recordedCalls.contains("POST /Items/c2/PlaybackInfo"), "c2 PlaybackInfo must be in flight")

        // Second zap (c2 -> c3) arrives while c2's PlaybackInfo is mid-flight.
        let secondZap = Task { await model.zap(step: 1) }
        await firstZap.value
        await secondZap.value

        #expect(model.channel.id == "c3")
        #expect(model.tune.leaseId == "lease-3")
        await model.stop()

        let issued = t.recordedCalls.filter { $0.hasSuffix("/PlaybackInfo") }
        #expect(issued == ["POST /Items/c2/PlaybackInfo", "POST /Items/c3/PlaybackInfo"])
        let closedIds = Set(t.recordedCalls.filter { $0.hasPrefix("POST /LiveStreams/Close") })
        // Every allocated lease (lease-1, in-flight stale lease-2, and final lease-3) MUST be closed.
        #expect(closedIds == [
            "POST /LiveStreams/Close?LiveStreamId=lease-1",
            "POST /LiveStreams/Close?LiveStreamId=lease-2",
            "POST /LiveStreams/Close?LiveStreamId=lease-3",
        ])
    }

    @Test func stopMidTuneClosesInFlightLease() async throws {
        let t = DelayedTransport(delay: .milliseconds(50))
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        t.respond("POST", "/Items/c2/PlaybackInfo", body: """
        {"PlaySessionId":"lease-2","MediaSources":[{"Id":"c2","LiveStreamId":"lease-2","Path":"/Videos/c2/live.m3u8?LiveStreamId=lease-2"}]}
        """)
        let account = try makeDelayedAccount(t)
        let c1 = Item(id: "c1", name: "One", type: .tvChannel, number: "1")
        let c2 = Item(id: "c2", name: "Two", type: .tvChannel, number: "2")
        let initial = LiveTune(channel: c1, leaseId: "lease-1", url: server, playSessionId: "lease-1")
        let model = LivePlayerModel(tune: initial, channels: [c1, c2], account: account)

        let zapTask = Task { await model.zap(step: 1) }
        for _ in 0..<200 where !t.recordedCalls.contains("POST /Items/c2/PlaybackInfo") {
            try await Task.sleep(for: .milliseconds(2))
        }
        #expect(t.recordedCalls.contains("POST /Items/c2/PlaybackInfo"))

        await model.stop()
        await zapTask.value

        let closedIds = Set(t.recordedCalls.filter { $0.hasPrefix("POST /LiveStreams/Close") })
        #expect(closedIds == [
            "POST /LiveStreams/Close?LiveStreamId=lease-1",
            "POST /LiveStreams/Close?LiveStreamId=lease-2",
        ])
    }

    @Test func livePlayerLeavesForwardBufferAutomaticAndTracksBehindLiveEdge() {
        let item = LivePlayerModel.livePlayerItem(url: server)
        #expect(item.preferredForwardBufferDuration == 0, "automatic buffering absorbs HLS reload backoffs")
        #expect(!LivePlayerModel.isBehind(paused: false, current: 85, liveEnd: 100), "normal 15 s HLS holdback stays LIVE")
        #expect(LivePlayerModel.isBehind(paused: false, current: 75, liveEnd: 100), "falling past holdback shows Go live")
        #expect(LivePlayerModel.isBehind(paused: true, current: 100, liveEnd: 100), "paused always shows Go live")
    }
}

/// Transport with configurable delay and concurrency tracking for fanout & zap tests.
final class DelayedTransport: Transport, @unchecked Sendable {
    private let lock = NSLock()
    private let delay: Duration
    private var replies: [String: [(Int, String)]] = [:]
    private var inFlight = 0
    private(set) var maxInFlight = 0
    private(set) var calls: [String] = []

    var recordedCalls: [String] { lock.withLock { calls } }

    init(delay: Duration) { self.delay = delay }

    func respond(_ method: String, _ path: String, status: Int = 200, body: String = "{}") {
        lock.withLock { replies["\(method) \(path)", default: []].append((status, body)) }
    }

    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let key = "\(request.httpMethod ?? "GET") \(request.url?.path ?? "")"
        let (status, body): (Int, String) = lock.withLock {
            inFlight += 1
            if inFlight > maxInFlight { maxInFlight = inFlight }
            calls.append(key + (request.url?.query.map { "?\($0)" } ?? ""))
            guard var queue = replies[key], !queue.isEmpty else { return (200, "{\"Items\":[]}") }
            let first = queue.removeFirst()
            replies[key] = queue.isEmpty ? [first] : queue
            return first
        }
        defer { lock.withLock { inFlight -= 1 } }
        try await Task.sleep(for: delay)
        return (Data(body.utf8), HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!)
    }
}

@MainActor
private func makeDelayedAccount(_ t: DelayedTransport, liveTv: Bool = true) throws -> SessionModel.Account {
    let store = MemoryCredentialStore()
    let history = MemoryServerHistory()
    let defaults = UserDefaults(suiteName: "corrosion-perf-\(UUID().uuidString)")!
    let session = SessionModel(credentials: store, history: history,
                               identity: ClientIdentity(clientName: "Corrosion tvOS", deviceName: "Test", deviceId: "d", version: "0"),
                               transport: t, defaults: defaults)
    let userJSON = "{\"Id\":\"u1\",\"Name\":\"house\",\"Policy\":{\"IsAdministrator\":false,\"EnableLiveTvAccess\":\(liveTv)}}"
    let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(userJSON)}".utf8))
    session.complete(auth, server: server)
    return try #require(session.account)
}

@Suite @MainActor struct PerformanceUITests {
    @Test func homeModelFansOutConcurrentlyAndSkipsNextUpOnMovies() async throws {
        let t = DelayedTransport(delay: .milliseconds(40))
        t.respond("GET", "/Items", body: "{\"Items\":[{\"Id\":\"m1\",\"Name\":\"Alpha\",\"Type\":\"Movie\",\"BackdropImageTags\":[\"b1\"]}],\"TotalRecordCount\":1}")
        t.respond("GET", "/Items/Latest", body: #"[{"Id":"s1","Name":"New Show","Type":"Series","IsFolder":true,"BackdropImageTags":["b2"]}]"#)
        t.respond("GET", "/UserItems/Resume", body: "{\"Items\":[]}")
        t.respond("GET", "/Shows/NextUp", body: "{\"Items\":[]}")
        let account = try makeDelayedAccount(t)

        let moviesModel = HomeModel(tab: .movies, account: account)
        await moviesModel.load()
        #expect(moviesModel.phase == .ready)
        #expect(moviesModel.hero.first?.id == "s1")
        let latest = try #require(t.calls.first { $0.hasPrefix("GET /Items/Latest?") }?.removingPercentEncoding)
        #expect(latest.contains("IncludeItemTypes=Movie,Series"))
        #expect(latest.contains("GroupItems=true"))
        // 4 concurrent calls on Movies (primary, pool, latest, resume) — NextUp MUST be skipped!
        #expect(t.maxInFlight >= 3)
        #expect(!t.calls.contains(where: { $0.hasPrefix("GET /Shows/NextUp") }))

        let tShows = DelayedTransport(delay: .milliseconds(40))
        tShows.respond("GET", "/Items", body: "{\"Items\":[],\"TotalRecordCount\":0}")
        tShows.respond("GET", "/Items/Latest", body: "[]")
        tShows.respond("GET", "/UserItems/Resume", body: "{\"Items\":[]}")
        tShows.respond("GET", "/Shows/NextUp", body: "{\"Items\":[]}")
        let showsAccount = try makeDelayedAccount(tShows)
        let showsModel = HomeModel(tab: .shows, account: showsAccount)
        await showsModel.load()
        #expect(tShows.maxInFlight >= 4)
        #expect(tShows.calls.contains(where: { $0.hasPrefix("GET /Shows/NextUp") }))
    }

    @Test func detailModelFansOutSeriesInSingleRoundTrip() async throws {
        let t = DelayedTransport(delay: .milliseconds(40))
        t.respond("GET", "/Items/s1", body: "{\"Id\":\"s1\",\"Name\":\"Show\",\"Type\":\"Series\"}")
        t.respond("GET", "/Shows/s1/Seasons", body: "{\"Items\":[{\"Id\":\"sea1\",\"Name\":\"Season 1\",\"Type\":\"Season\",\"IndexNumber\":1}]}")
        t.respond("GET", "/Shows/s1/Episodes", body: "{\"Items\":[{\"Id\":\"ep1\",\"Name\":\"Pilot\",\"Type\":\"Episode\",\"ParentId\":\"sea1\",\"ParentIndexNumber\":1,\"IndexNumber\":1}]}")
        t.respond("GET", "/Items/s1/Similar", body: "{\"Items\":[]}")
        let account = try makeDelayedAccount(t)
        let model = DetailModel(item: Item(id: "s1", name: "Show", type: .series), account: account)
        await model.load()
        #expect(model.loaded)
        #expect(model.seasonEpisodes.count == 1)
        // All 4 requests (item, seasons, episodes, similar) fanned out concurrently in 1 RTT!
        #expect(t.maxInFlight >= 4)
    }

    @Test func searchModelSkipsLiveTvWhenDisabled() async throws {
        let t = DelayedTransport(delay: .milliseconds(10))
        t.respond("GET", "/LiveTv/Channels", body: "{\"Items\":[{\"Id\":\"c1\",\"Name\":\"News\",\"Type\":\"TvChannel\"}]}")
        let account = try makeDelayedAccount(t, liveTv: false)
        let model = SearchModel(account: account)
        await model.loadChannels()
        #expect(model.channels.isEmpty)
        #expect(!t.calls.contains(where: { $0.hasPrefix("GET /LiveTv/Channels") }))
    }

    @Test func genreShelvesKeepTheirOrderAfterPlayback() async throws {
        let t = DelayedTransport(delay: .milliseconds(1))
        let movies = (1...20).map { "{\"Id\":\"m\($0)\",\"Name\":\"Movie \($0)\",\"Type\":\"Movie\",\"Genres\":[\"Action\"]}" }
        t.respond("GET", "/Items", body: "{\"Items\":[\(movies.joined(separator: ","))],\"TotalRecordCount\":20}")
        let account = try makeDelayedAccount(t)
        let model = HomeModel(tab: .movies, account: account)
        await model.load()
        let before = model.genres.map { $0.items.map(\.id) }
        // Watch the first title in the Action row: it comes back in Up Next.
        let watched = try #require(model.genres.first?.items.first)
        t.respond("GET", "/UserItems/Resume", body: "{\"Items\":[{\"Id\":\"\(watched.id)\",\"Name\":\"\(watched.name)\",\"Type\":\"Movie\",\"Genres\":[\"Action\"]}]}")
        await model.load()
        #expect(model.upNext.map(\.id) == [watched.id])
        #expect(model.genres.map { $0.items.map(\.id) } == before, "the watched title keeps its spot in its genre row")
    }

    @Test func searchCancelledByTypingShowsNoError() async throws {
        let t = DelayedTransport(delay: .milliseconds(200))
        let account = try makeDelayedAccount(t)
        let model = SearchModel(account: account)
        model.query = "news"
        let typing = Task { await model.search() }
        try await Task.sleep(for: .milliseconds(20))
        typing.cancel()
        await typing.value
        #expect(model.error == nil, "a search cancelled by the next keystroke is not a failure")
        #expect(!model.searched)
    }

    @Test func blurHashAndArtworkCachesCoalesceAndHitRam() async throws {
        let bhCache = BlurHashImageCache(countLimit: 2)
        let h1 = "LEHV6nWB2yk8pyo0adR*.7kCMdnj"
        let h2 = "LGF5]+Yk^6#M@-5c,1J5@[or[Q6."
        let h3 = "L6PZfSi_.AyE_3t7t7R**0o#DgR4"
        let img1 = await bhCache.image(for: h1, wide: true)
        #expect(img1 != nil)
        #expect(bhCache.misses == 1)
        // Synchronous fast-path RAM hit on repeat access
        #expect(bhCache.cachedImage(for: h1, wide: true) != nil)
        #expect(bhCache.hits == 1)
        _ = await bhCache.image(for: h2, wide: true)
        _ = await bhCache.image(for: h3, wide: true)
        #expect(bhCache.misses == 3)

        // Create a valid 1x1 PNG once for ArtworkCache coalescing + hit-rate test
        let pngBase64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP4z8DwHwAFAAH/VscvDQAAAABJRU5ErkJggg=="
        let pngData = try #require(Data(base64Encoded: pngBase64))
        let fetchCount = NSLockBox(0)
        let artCache = ArtworkCache(countLimit: 10, totalCostLimit: 1 << 20) { _ in
            try? await Task.sleep(for: .milliseconds(25))
            fetchCount.increment()
            return pngData
        }
        let url = URL(string: "https://tv.example.com/Items/m1/Images/Primary?format=jpg&maxWidth=480&tag=t1")!
        // 5 concurrent callers for the same URL must coalesce into 1 network fetch!
        async let r1 = artCache.image(for: url)
        async let r2 = artCache.image(for: url)
        async let r3 = artCache.image(for: url)
        async let r4 = artCache.image(for: url)
        async let r5 = artCache.image(for: url)
        let results = await [r1, r2, r3, r4, r5]
        #expect(results.allSatisfy { $0 != nil })
        #expect(fetchCount.value == 1)
        #expect(artCache.coalesced == 4)
        // Subsequent synchronous cache lookup hits RAM immediately
        #expect(artCache.cachedImage(for: url) != nil)
        #expect(artCache.hits >= 1)
    }
}

private final class NSLockBox: @unchecked Sendable {
    private let lock = NSLock()
    private var _value: Int
    init(_ value: Int) { _value = value }
    var value: Int { lock.withLock { _value } }
    func increment() { lock.withLock { _value += 1 } }
}
