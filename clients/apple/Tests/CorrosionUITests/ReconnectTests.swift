import AVFoundation
import CorrosionKit
import Foundation
import Network
import Testing
@testable import CorrosionUI

/// A loopback media server that can go down, hang mid-file and come back.
final class FlakyServer: @unchecked Sendable {
    enum Mode { case up, unavailable, hangAfter(Int) }

    private let lock = NSLock()
    private let queue = DispatchQueue(label: "flaky-server")
    private let listener: NWListener
    private let file: Data
    private var mode: Mode
    private var hits = 0

    var requests: Int { lock.withLock { hits } }
    func set(_ mode: Mode) { lock.withLock { self.mode = mode } }

    init(file: Data, mode: Mode) async throws {
        self.file = file
        self.mode = mode
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        listener = try NWListener(using: parameters)
        listener.newConnectionHandler = { [weak self] in self?.accept($0) }
        listener.start(queue: queue)
        for _ in 0..<400 where listener.port == nil || listener.port == .any { try await Task.sleep(for: .milliseconds(5)) }
    }

    deinit { listener.cancel() }

    var url: URL { URL(string: "http://127.0.0.1:\(listener.port!.rawValue)/a.wav")! }

    private func accept(_ connection: NWConnection) {
        connection.start(queue: queue)
        connection.receive(minimumIncompleteLength: 1, maximumLength: 16_384) { [weak self] data, _, _, _ in
            guard let self, let data else { return connection.cancel() }
            let head = String(decoding: data, as: UTF8.self)
            let mode = self.lock.withLock { self.hits += 1; return self.mode }
            var status = "206 Partial Content", body = Data(), extra = "", length = 0, hang = false
            if case .unavailable = mode {
                status = "503 Service Unavailable"
            } else {
                let range = head.lowercased().split(separator: "\r\n").first { $0.hasPrefix("range: bytes=") }?.dropFirst(13).split(separator: "-")
                let from = range?.first.flatMap { Int($0) } ?? 0
                let to = min(range.flatMap { $0.count > 1 ? Int($0[1]) : nil } ?? .max, self.file.count - 1)
                body = self.file.subdata(in: from..<(to + 1))
                length = body.count
                extra = "Content-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Range: bytes \(from)-\(to)/\(self.file.count)\r\n"
                if case .hangAfter(let limit) = mode, to >= limit {
                    body = body.prefix(max(0, limit - from))
                    hang = true
                }
            }
            let reply = Data("HTTP/1.1 \(status)\r\n\(extra)Content-Length: \(length)\r\nConnection: close\r\n\r\n".utf8) + body
            connection.send(content: reply, completion: .contentProcessed { _ in if !hang { connection.cancel() } })
        }
    }
}

@Suite(.serialized) @MainActor struct ReconnectTests {
    private func player(_ urls: [URL], from seconds: Double = 0) throws -> PlayerModel {
        let t = ScriptedTransport()
        for path in ["", "/Progress", "/Stopped"] { t.respond("POST", "/Sessions/Playing" + path, status: 204, body: "") }
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let variants = urls.enumerated().map {
            StreamVariant(id: "v\($0.offset)", label: "v\($0.offset)", bitrate: nil, url: $0.element, subtitles: [], hasVideo: false, hasAudio: true)
        }
        let model = PlayerModel(
            presentation: Presentation(
                item: Item(id: "m1", name: "Heat", type: .movie, runTimeTicks: Ticks(seconds: 60)),
                url: urls[0], startTicks: Ticks(seconds: seconds), playSessionId: "p1", mediaSourceId: "v0", subtitles: [], variants: variants
            ),
            account: try #require(session.account)
        )
        model.player.isMuted = true
        model.reconnect = ReconnectTiming(delays: [.milliseconds(100), .milliseconds(200), .milliseconds(400)],
                                          poll: .milliseconds(50), stallPolls: 10, steadyPolls: 1000)
        return model
    }

    private func wait(_ what: String, _ done: () -> Bool) async throws {
        for _ in 0..<1000 where !done() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(done(), "\(what)")
    }

    private func advancing(_ model: PlayerModel, past seconds: Double) -> Bool {
        model.player.timeControlStatus == .playing && model.player.currentTime().seconds > seconds
    }

    @Test func briefOutageResumesTheSameVariantInPlace() async throws {
        let wav = ResumePlaybackTests.silentWav(seconds: 60)
        let flaky = try await FlakyServer(file: wav, mode: .unavailable)
        let model = try player([flaky.url, flaky.url], from: 20)
        model.start(settings: PlaybackSettings())
        try await wait("first attempt") { model.reconnectAttempts == 2 }
        #expect(model.positionTicks == Ticks(seconds: 20))
        flaky.set(.up)
        try await wait("recovered") { advancing(model, past: 20) }
        #expect(model.activeVariantId == "v0" && model.error == nil)
        await model.stop()
    }

    @Test func aStalledStreamReloadsWhereItStopped() async throws {
        let wav = ResumePlaybackTests.silentWav(seconds: 60)
        // AVPlayer gets ten seconds of media, then silence on an open connection.
        let flaky = try await FlakyServer(file: wav, mode: .hangAfter(44 + 16_000 * 10))
        let model = try player([flaky.url], from: 7)
        model.start(settings: PlaybackSettings())
        try await wait("stalled") { model.reconnectAttempts > 0 }
        let at = model.positionTicks.seconds
        #expect(at >= 7)
        flaky.set(.up)
        try await wait("recovered") { advancing(model, past: max(at, 10.5)) }
        #expect(model.error == nil)
        await model.stop()
    }

    @Test func exhaustedRetriesOfferRetryNotIncompatible() async throws {
        let wav = ResumePlaybackTests.silentWav(seconds: 60)
        let flaky = try await FlakyServer(file: wav, mode: .unavailable)
        let model = try player([flaky.url, flaky.url], from: 20)
        model.start(settings: PlaybackSettings())
        try await wait("gave up") { model.error != nil }
        #expect(model.error == CorrosionError.playbackInterrupted.message && model.canRetry)
        #expect(model.reconnectAttempts == 3 && model.activeVariantId == "v0")
        #expect(model.positionTicks == Ticks(seconds: 20))
        flaky.set(.up)
        model.play()
        #expect(model.error == nil && !model.canRetry)
        try await wait("Retry plays") { advancing(model, past: 20) }
        await model.stop()
    }

    @Test func pauseAndStopCancelTheReconnect() async throws {
        let wav = ResumePlaybackTests.silentWav(seconds: 60)
        let flaky = try await FlakyServer(file: wav, mode: .unavailable)
        for from in [0.0, 20] {
            let model = try player([flaky.url], from: from)
            model.start(settings: PlaybackSettings())
            try await wait("waiting to reconnect") { model.reconnectAttempts == 1 }
            model.pauseByUser()
            let asked = flaky.requests
            try await Task.sleep(for: .milliseconds(500))
            #expect(flaky.requests == asked && model.reconnectAttempts == 1 && model.error == nil)
            flaky.set(.up)
            model.togglePlay()
            try await wait("Play reloads") { advancing(model, past: from) }
            await model.stop()
            flaky.set(.unavailable)
        }
        let model = try player([flaky.url])
        model.start(settings: PlaybackSettings())
        try await wait("waiting to reconnect") { model.reconnectAttempts == 1 }
        // The system controls pause the player itself.
        model.player.pause()
        try await Task.sleep(for: .milliseconds(50))
        var asked = flaky.requests
        try await Task.sleep(for: .milliseconds(500))
        #expect(flaky.requests == asked)
        model.player.play()
        try await wait("waiting to reconnect") { model.reconnectAttempts >= 1 && flaky.requests > asked }
        await model.stop()
        asked = flaky.requests
        try await Task.sleep(for: .milliseconds(500))
        #expect(flaky.requests == asked)
    }

    @Test func steadyPlaybackRestoresTheAttempts() async throws {
        let wav = ResumePlaybackTests.silentWav(seconds: 60)
        let flaky = try await FlakyServer(file: wav, mode: .unavailable)
        let model = try player([flaky.url])
        model.reconnect.steadyPolls = 5
        model.start(settings: PlaybackSettings())
        try await wait("an attempt") { model.reconnectAttempts > 0 }
        flaky.set(.up)
        try await wait("steady") { model.reconnectAttempts == 0 && model.playing }
        await model.stop()
    }

    @Test func undecodableFilesFallBackAtOnce() async throws {
        let wav = ResumePlaybackTests.silentWav(seconds: 60)
        let good = try await FlakyServer(file: wav, mode: .up)
        let bad = try await FlakyServer(file: Data((0..<50_000).map { UInt8(truncatingIfNeeded: $0 &* 31) }), mode: .up)
        let model = try player([bad.url, good.url])
        model.start(settings: PlaybackSettings())
        try await wait("fallback") { model.activeVariantId == "v1" }
        #expect(model.reconnectAttempts == 0)
        try await wait("plays") { advancing(model, past: 0) }
        await model.stop()

        let only = try player([bad.url])
        only.start(settings: PlaybackSettings())
        try await wait("fails") { only.error != nil }
        #expect(only.error == CorrosionError.incompatible.message && !only.canRetry && only.reconnectAttempts == 0)
        await only.stop()
    }
}
