import Foundation
import Testing
@testable import CorrosionKit

@Suite struct RetryTests {
    private let retrying: [Duration] = [.milliseconds(1), .milliseconds(1), .milliseconds(1)]
    private let report = PlaybackReport(itemId: "m1", positionTicks: 5, playSessionId: nil, mediaSourceId: nil, isPaused: false)

    @Test(arguments: [0, 502, 503, 504]) func getsRecoverFromABriefRestart(status: Int) async throws {
        let t = MockTransport(retryDelays: retrying)
        t.respond("GET", "/Items/m1", status: status, body: "")
        t.respond("GET", "/Items/m1", status: status, body: "")
        t.respond("GET", "/Items/m1", body: Fixtures.item("m1", name: "Heat", type: "Movie"))
        #expect(try await CorrosionClient.mock(t).item("m1").name == "Heat")
        #expect(t.recorded.count == 3)
    }

    @Test func retriesAreBoundedAndSkipRealAnswers() async throws {
        let t = MockTransport(retryDelays: retrying)
        t.respond("GET", "/Items/m1", status: 503, body: "")
        await #expect(throws: CorrosionError.http(503)) { try await CorrosionClient.mock(t).item("m1") }
        #expect(t.recorded.count == 4)
        for status in [401, 404, 429, 500] {
            let t = MockTransport(retryDelays: retrying)
            t.respond("GET", "/Items/m1", status: status, body: "")
            await #expect(throws: CorrosionError.self) { try await CorrosionClient.mock(t).item("m1") }
            #expect(t.recorded.count == 1, "\(status)")
        }
    }

    @Test func onlySafePostsRetry() async throws {
        func count(_ call: (CorrosionClient) async throws -> Void) async -> Int {
            let t = MockTransport(retryDelays: retrying)
            for path in ["Sessions/Playing", "Sessions/Playing/Progress", "Sessions/Playing/Stopped", "Items/m1/PlaybackInfo",
                         "Users/AuthenticateByName", "QuickConnect/Initiate", "auth/passkey/login", "LiveStreams/Open"] {
                t.respond("POST", "/" + path, status: 503, body: "")
            }
            try? await call(CorrosionClient.mock(t))
            return t.recorded.count
        }
        let item = Fixtures.decode(Fixtures.item("m1", name: "Heat", type: "Movie"))
        #expect(await count { try await $0.reportStart(report) } == 4)
        #expect(await count { try await $0.reportStopped(report) } == 4)
        #expect(await count { _ = try await $0.presentation(for: item) } == 4)
        #expect(await count { try await $0.reportProgress(report) } == 1, "a late copy would rewind the position")
        #expect(await count { _ = try await $0.tune(item) } == 1, "a second tune could hold a second lease")
        #expect(await count { _ = try await $0.authenticateByName(username: "a", password: "b") } == 1)
        #expect(await count { _ = try await $0.quickConnectInitiate() } == 1)
        #expect(await count { _ = try await $0.passkeyLoginStart() } == 1)
    }

    /// The shapes AVPlayer reports for a loopback server that answers each status.
    @Test func playbackErrorsSplitNetworkFromFormat() {
        func wrapped(_ url: Int, _ media: Int) -> NSError {
            NSError(domain: NSURLErrorDomain, code: url, userInfo: [NSUnderlyingErrorKey: NSError(domain: NSOSStatusErrorDomain, code: media)])
        }
        for media in [-16848, -16849, -16850] { #expect(TransientFailure.isTransient(playback: wrapped(-1008, media))) }
        #expect(TransientFailure.isTransient(playback: URLError(.cannotConnectToHost)))
        #expect(TransientFailure.isTransient(playback: URLError(.networkConnectionLost)))
        #expect(!TransientFailure.isTransient(playback: wrapped(-1008, -16845)), "415")
        #expect(!TransientFailure.isTransient(playback: wrapped(-1100, -12938)), "404")
        #expect(!TransientFailure.isTransient(playback: NSError(domain: "AVFoundationErrorDomain", code: -11829)), "cannot open")
        #expect(!TransientFailure.isTransient(playback: nil))
    }
}
