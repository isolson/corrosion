import CorrosionKit
import Foundation
import Testing
@testable import CorrosionUI

@Suite @MainActor struct GuidePreviewTests {
    func setUp() throws -> (ScriptedTransport, SessionModel.Account, Item, Item) {
        let t = ScriptedTransport()
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        for n in 1...3 {
            t.respond("POST", "/Items/c\(n)/PlaybackInfo", body: """
            {"PlaySessionId":"lease-\(n)","MediaSources":[{"Id":"c\(n)","LiveStreamId":"lease-\(n)","Path":"/Videos/c\(n)/live.m3u8?LiveStreamId=lease-\(n)"}]}
            """)
        }
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let c1 = try JSONDecoder().decode(Item.self, from: Data("{\"Id\":\"c1\",\"Name\":\"One\",\"Type\":\"TvChannel\",\"Number\":\"1\"}".utf8))
        let c2 = try JSONDecoder().decode(Item.self, from: Data("{\"Id\":\"c2\",\"Name\":\"Two\",\"Type\":\"TvChannel\",\"Number\":\"2\"}".utf8))
        return (t, account, c1, c2)
    }

    func tunes(_ t: ScriptedTransport) -> [String] { t.calls.filter { $0.hasSuffix("/PlaybackInfo") } }
    func closes(_ t: ScriptedTransport) -> [String] { t.calls.filter { $0.hasPrefix("POST /LiveStreams/Close") } }

    @Test func scrollingPastChannelsTunesOnlyWhereFocusRests() async throws {
        let (t, account, c1, c2) = try setUp()
        let preview = GuidePreview(account: account, delay: .milliseconds(200))
        preview.focus(c1)
        preview.focus(c2)
        for _ in 0..<400 where preview.tune == nil {
            try await Task.sleep(for: .milliseconds(5))
        }
        try await Task.sleep(for: .milliseconds(300)) // past the delay c1 would have used
        #expect(tunes(t) == ["POST /Items/c2/PlaybackInfo"], "the channel focus passed over is never tuned")
        #expect(preview.tune?.leaseId == "lease-2")
        await preview.stop()
        #expect(closes(t) == ["POST /LiveStreams/Close?LiveStreamId=lease-2"])
    }

    @Test func eachTuneClosesThePreviousLeaseFirstAndStopClosesOnce() async throws {
        let (t, account, c1, c2) = try setUp()
        let preview = GuidePreview(account: account, delay: .milliseconds(1))
        await preview.tune(to: c1)
        #expect(preview.player.currentItem?.preferredForwardBufferDuration == 0)
        await preview.tune(to: c2)
        let close1 = try #require(t.calls.firstIndex { $0 == "POST /LiveStreams/Close?LiveStreamId=lease-1" })
        let tune2 = try #require(t.calls.firstIndex { $0 == "POST /Items/c2/PlaybackInfo" })
        #expect(close1 < tune2, "the old lease closes before the next tune")
        await preview.stop()
        await preview.stop()
        #expect(closes(t) == ["POST /LiveStreams/Close?LiveStreamId=lease-1", "POST /LiveStreams/Close?LiveStreamId=lease-2"],
                "each lease closes once")
        #expect(preview.tune == nil)
    }

    @Test func aTuneSupersededInFlightClosesItsLeaseWhenItArrives() async throws {
        let (t, account, c1, c2) = try setUp()
        t.delay("POST", "/Items/c1/PlaybackInfo", by: .milliseconds(300))
        let preview = GuidePreview(account: account, delay: .milliseconds(1))
        let first = Task { await preview.tune(to: c1) }
        // Supersede only once c1's PlaybackInfo has reached the transport, however busy the host is.
        for _ in 0..<200 where !t.calls.contains("POST /Items/c1/PlaybackInfo") {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(t.calls.contains("POST /Items/c1/PlaybackInfo"))
        await preview.tune(to: c2)
        await first.value
        #expect(preview.tune?.leaseId == "lease-2")
        let close1 = try #require(t.calls.firstIndex { $0 == "POST /LiveStreams/Close?LiveStreamId=lease-1" },
                                  "the server allocated lease-1, so it must be closed")
        let tune2 = try #require(t.calls.firstIndex { $0 == "POST /Items/c2/PlaybackInfo" })
        #expect(close1 < tune2, "the stale lease closes before the next tune")
        await preview.stop()
        #expect(closes(t) == ["POST /LiveStreams/Close?LiveStreamId=lease-1", "POST /LiveStreams/Close?LiveStreamId=lease-2"])
    }

    @Test func handOffGivesTheLeaseAwayWithoutClosingIt() async throws {
        let (t, account, c1, _) = try setUp()
        let preview = GuidePreview(account: account, delay: .milliseconds(1))
        await preview.tune(to: c1)
        let handed = await preview.handOff()
        #expect(handed?.leaseId == "lease-1")
        await preview.stop()
        #expect(closes(t).isEmpty, "the full-screen player owns the lease now")
        #expect(tunes(t).count == 1, "no second tune for full screen")
    }

    @Test func stopDuringTheDelayTunesNothing() async throws {
        let (t, account, c1, _) = try setUp()
        let preview = GuidePreview(account: account, delay: .milliseconds(80))
        preview.focus(c1)
        await preview.stop()
        try await Task.sleep(for: .milliseconds(250))
        #expect(tunes(t).isEmpty)
        #expect(closes(t).isEmpty)
    }

    @Test func aFailedTuneHoldsNoLease() async throws {
        let (t, account, _, _) = try setUp()
        let dead = try JSONDecoder().decode(Item.self, from: Data("{\"Id\":\"c9\",\"Name\":\"Dead\",\"Type\":\"TvChannel\"}".utf8))
        let preview = GuidePreview(account: account, delay: .milliseconds(1))
        await preview.tune(to: dead)
        #expect(preview.failed)
        #expect(preview.tune == nil)
        await preview.stop()
        #expect(closes(t).isEmpty)
    }
}

/// The big-screen guide's search, on Apple TV and in Mac Couch Mode: Back clears the term, then closes the field,
/// then clears the category, then leaves.
@Suite @MainActor struct GuideSearchTests {
    @Test func backClearsTheTermThenClosesTheFieldThenTheCategory() throws {
        let (session, _, _) = makeSession(ScriptedTransport())
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: URL(string: "http://127.0.0.1:9")!)
        let model = LiveModel(account: try #require(session.account))
        model.searching = true
        model.query = "news"
        model.group = "Sports"
        #expect(model.backStep() && model.query.isEmpty && model.searching, "first Back clears the term, the field stays")
        #expect(model.backStep() && !model.searching, "second Back closes the field")
        #expect(model.group == "Sports", "the category survives the search")
        #expect(model.backStep() && model.group == nil, "then Back clears the category")
        #expect(!model.backStep(), "then Back leaves Live TV")
    }
}
