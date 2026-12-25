import AVFoundation
import CorrosionKit
import Foundation
import Testing
@testable import CorrosionUI

@Suite @MainActor struct BetterPictureTests {
    /// Channel c1 on lease-1 with a sharper feed on lease-hd. The hidden player's state is scripted.
    @MainActor final class Rig {
        let t = ScriptedTransport()
        let model: LivePlayerModel
        let defaults: UserDefaults
        /// What the hidden player reports: nil failed, false loading, true shows video.
        var ready: Bool? = false

        /// Accepts connections and never answers, so real player items stay loading and cannot fail mid-test.
        private let silent: Int32

        deinit { close(silent) }

        init(open: Int = 200, back: Int = 200) throws {
            let socket = socket(AF_INET, SOCK_STREAM, 0)
            silent = socket
            var address = sockaddr_in()
            address.sin_family = sa_family_t(AF_INET)
            address.sin_addr.s_addr = inet_addr("127.0.0.1")
            var size = socklen_t(MemoryLayout<sockaddr_in>.size)
            let port = withUnsafeMutablePointer(to: &address) {
                $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { raw in
                    guard bind(socket, raw, size) == 0, listen(socket, 64) == 0, getsockname(socket, raw, &size) == 0 else { return UInt16(0) }
                    return UInt16(bigEndian: UnsafeRawPointer(raw).load(as: sockaddr_in.self).sin_port)
                }
            }
            try #require(port != 0)
            let server = URL(string: "http://127.0.0.1:\(port)")!
            for path in ["/LiveStreams/Close", "/Sessions/Playing", "/Sessions/Playing/Stopped"] {
                t.respond("POST", path, status: 204, body: "")
            }
            t.respond("GET", "/LiveStreams/Better", body: #"{"Name":"1080p60","OpenToken":"better.lease-1"}"#)
            t.respond("POST", "/LiveStreams/Open", status: open, body: """
            {"MediaSource":{"Id":"c1","LiveStreamId":"lease-hd","Path":"/Videos/c1/live.m3u8?LiveStreamId=lease-hd"}}
            """)
            t.respond("POST", "/LiveStreams/Open", status: back, body: """
            {"MediaSource":{"Id":"c1","LiveStreamId":"lease-std","Path":"/Videos/c1/live.m3u8?LiveStreamId=lease-std"}}
            """)
            for id in ["c1", "c2"] {
                t.respond("POST", "/Items/\(id)/PlaybackInfo", body: """
                {"PlaySessionId":"new-\(id)","MediaSources":[{"Id":"\(id)","LiveStreamId":"new-\(id)","Path":"/Videos/\(id)/live.m3u8?LiveStreamId=new-\(id)"}]}
                """)
            }
            let (session, _, _) = makeSession(t)
            let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
            session.complete(auth, server: server)
            let account = try #require(session.account)
            let channels = try ["c1", "c2"].map {
                try JSONDecoder().decode(Item.self, from: Data("{\"Id\":\"\($0)\",\"Name\":\"\($0)\",\"Type\":\"TvChannel\"}".utf8))
            }
            let url = URL(string: "/Videos/c1/live.m3u8?LiveStreamId=lease-1", relativeTo: server)!.absoluteURL
            model = LivePlayerModel(tune: LiveTune(channel: channels[0], leaseId: "lease-1", url: url, playSessionId: nil), channels: channels, account: account)
            let suite = "better-\(UUID().uuidString)"
            defaults = UserDefaults(suiteName: suite)!
            model.betterEnabled = true
            model.betterMemory.defaults = defaults
            model.betterTiming = BetterPictureTiming(settle: .milliseconds(10), slow: .milliseconds(150), limit: .milliseconds(400),
                                                     confirm: .milliseconds(100), notice: .milliseconds(100), fade: .milliseconds(10))
            model.pictureReady = { [weak self] _ in self?.ready }
            model.frameReady = { true }
        }

        var closes: [String] { t.snapshotCalls().filter { $0.hasPrefix("POST /LiveStreams/Close") }.map { String($0.suffix(from: $0.index(after: $0.lastIndex(of: "=")!))) } }

        func wait(_ done: () -> Bool) async throws {
            for _ in 0..<400 where !done() { try await Task.sleep(for: .milliseconds(5)) }
            #expect(done(), "\(model.better) \(t.snapshotCalls())")
        }

        /// Shows the HUD, which finds the offer.
        func offered() async throws {
            await model.select()
            try await wait { model.better == .ready("1080p60") }
        }
    }

    @Test func secondClickLoadsBehindThePictureThenSwaps() async throws {
        let rig = try Rig()
        let model = rig.model
        model.hudVisible = false
        await model.select()
        #expect(model.hudVisible, "the first click only shows the HUD")
        try await rig.wait { model.better == .ready("1080p60") }
        #expect(model.betterSelected)
        #expect(!rig.t.snapshotCalls().contains("POST /LiveStreams/Open"))

        let first = model.player
        await model.select()
        #expect(model.better == .loading)
        try await rig.wait { model.incoming != nil }
        #expect(model.player === first && rig.closes.isEmpty, "the first picture keeps playing")
        #expect(model.pictures.map(ObjectIdentifier.init) == [model.incoming!, first].map(ObjectIdentifier.init))
        #expect(model.incoming?.isMuted == true)
        model.hudVisible = false
        #expect(model.betterVisible && !model.betterSelected, "the pill stays as a status")

        rig.ready = true
        try await rig.wait { model.player !== first }
        #expect(model.better == .on("1080p60") && model.betterVisible)
        #expect(model.tune.leaseId == "lease-hd" && !model.player.isMuted && first.isMuted)
        #expect(model.betterMemory.contains("c1"))
        try await rig.wait { rig.closes == ["lease-1"] && model.outgoing == nil }
        try await rig.wait { !model.betterVisible }
        await model.stop()
        #expect(rig.closes == ["lease-1", "lease-hd"], "each lease closes once")
    }

    @Test func slowFeedSaysSoThenGivesUpOnTheSamePicture() async throws {
        let rig = try Rig()
        let model = rig.model
        try await rig.offered()
        let first = model.player
        await model.select()
        try await rig.wait { model.better == .slow }
        try await rig.wait { model.better == .failed }
        #expect(model.player === first && model.error == nil && model.tune.leaseId == "lease-1")
        try await rig.wait { model.better == .ready("1080p60") && rig.closes == ["lease-hd"] }
        await model.stop()
    }

    @Test func busySlotsAndBrokenFeedsSayWhy() async throws {
        let busy = try Rig(open: 429)
        try await busy.offered()
        await busy.model.select()
        try await busy.wait { busy.model.better == .busy }
        await busy.model.stop()

        let broken = try Rig()
        broken.ready = nil
        try await broken.offered()
        await broken.model.select()
        try await broken.wait { broken.model.better == .failed && broken.closes == ["lease-hd"] }
        await broken.model.stop()
    }

    @Test func clickWhileLoadingCancelsAndForgets() async throws {
        let rig = try Rig()
        let model = rig.model
        try await rig.offered()
        await model.select()
        try await rig.wait { model.incoming != nil }
        await model.select()
        #expect(model.better == .ready("1080p60") && model.incoming == nil)
        #expect(!model.betterMemory.contains("c1"))
        try await rig.wait { rig.closes == ["lease-hd"] }
        await model.stop()
    }

    @Test func zapDuringTheOpenClosesTheLateLease() async throws {
        let rig = try Rig()
        let model = rig.model
        rig.t.delay("POST", "/LiveStreams/Open", by: .milliseconds(150))
        try await rig.offered()
        await model.select()
        try await rig.wait { rig.t.snapshotCalls().contains("POST /LiveStreams/Open") }
        await model.zap(step: 1)
        #expect(model.channel.id == "c2" && model.incoming == nil && !model.better.isLoading)
        try await rig.wait { rig.closes.sorted() == ["lease-1", "lease-hd"] }
        await model.stop()
    }

    @Test func pauseHoldsTheSwapUntilPlay() async throws {
        let rig = try Rig()
        let model = rig.model
        try await rig.offered()
        let first = model.player
        await model.select()
        try await rig.wait { model.incoming != nil }
        model.pausePlayback()
        rig.ready = true
        try await Task.sleep(for: .milliseconds(500)) // past the limit
        #expect(model.player === first && model.better.isLoading)
        #expect(rig.closes == ["lease-hd"], "a long pause frees the second stream")
        model.resumePlayback()
        try await rig.wait { model.player !== first }
        await model.stop()
    }

    @Test func rememberedChannelUpgradesWithoutAWord() async throws {
        let rig = try Rig()
        let model = rig.model
        model.betterMemory.set("c1", true)
        model.hudVisible = false
        let first = model.player
        await model.select()
        model.hudVisible = false
        try await rig.wait { model.incoming != nil }
        #expect(model.better == .ready("1080p60") && !model.betterVisible)
        rig.ready = true
        try await rig.wait { model.player !== first }
        #expect(model.better == .on("1080p60") && !model.betterVisible)

        // Going back forgets the channel.
        model.showHUD()
        let sharp = model.player
        await model.select()
        #expect(model.better == .returning && !model.betterMemory.contains("c1"))
        try await rig.wait { model.player !== sharp }
        #expect(model.tune.leaseId == "lease-std")
        await model.stop()
    }

    @Test func theSwapWaitsForAFrameToShow() async throws {
        let rig = try Rig()
        let model = rig.model
        let stale = AVPlayerLayer(player: model.player)
        model.frameReady = nil
        try await rig.offered()
        let first = model.player
        await model.select()
        try await rig.wait { model.incoming != nil }
        model.incomingLayer = stale
        rig.ready = true
        try await rig.wait { model.better == .failed }
        #expect(model.player === first, "neither no layer nor an earlier one counts as a frame")
        await model.stop()
    }

    @Test func aFailedWayBackKeepsTheSharpPicture() async throws {
        let rig = try Rig()
        let model = rig.model
        rig.ready = true
        try await rig.offered()
        await model.select()
        try await rig.wait { model.better == .on("1080p60") && model.outgoing == nil }
        let sharp = model.player
        rig.ready = nil
        model.showHUD()
        await model.select()
        try await rig.wait { model.better == .stuck }
        #expect(model.player === sharp && model.tune.leaseId == "lease-hd" && model.error == nil)
        try await rig.wait { model.better == .on("1080p60") }
        await model.stop()
    }

    @Test func theWayBackWithoutASpareStreamKeepsTheSharpPicture() async throws {
        let rig = try Rig(back: 429)
        let model = rig.model
        rig.ready = true
        try await rig.offered()
        await model.select()
        try await rig.wait { model.better == .on("1080p60") && model.outgoing == nil }
        model.showHUD()
        await model.select()
        try await rig.wait { model.better == .busy }
        try await rig.wait { model.better == .on("1080p60") }
        #expect(model.tune.leaseId == "lease-hd" && model.error == nil && rig.closes == ["lease-1"])
        await model.stop()
    }

    @Test func aDroppedSharpFeedFallsBackToTheStandardPicture() async throws {
        let rig = try Rig()
        let model = rig.model
        rig.ready = true
        try await rig.offered()
        await model.select()
        try await rig.wait { model.better == .on("1080p60") }
        let item = try #require(model.player.currentItem)
        // The failure watcher may still be starting, so repeat the signal.
        for _ in 0..<200 where model.tune.leaseId == "lease-hd" {
            NotificationCenter.default.post(name: AVPlayerItem.failedToPlayToEndTimeNotification, object: item)
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(model.tune.leaseId == "new-c1" && model.error == nil)
        try await rig.wait { model.better == .dropped }
        // The standard picture failing straight after shows Retry, not another restart.
        await model.playbackFailed()
        #expect(model.error != nil)
        await model.stop()
    }

    @Test func aSharpFeedThatDiesWhilePausedStaysStopped() async throws {
        let rig = try Rig()
        let model = rig.model
        rig.ready = true
        try await rig.offered()
        await model.select()
        try await rig.wait { model.better == .on("1080p60") && model.outgoing == nil }
        model.pausePlayback()
        await model.playbackFailed()
        #expect(model.error != nil && model.paused && model.tune.leaseId == "lease-hd")
        await model.stop()
    }

    @Test func offWhereTheAppHasNoPill() async throws {
        let rig = try Rig()
        rig.model.betterEnabled = false
        await rig.model.select()
        try await Task.sleep(for: .milliseconds(50))
        #expect(rig.model.better == .none && !rig.model.betterVisible)
        #expect(!rig.t.snapshotCalls().contains { $0.contains("/LiveStreams/Better") })
        await rig.model.stop()
    }
}
