import AVFoundation
import CorrosionKit
import Foundation
import Testing
@testable import CorrosionUI

@Suite @MainActor struct ResumePlaybackTests {
    private static func writeSilentWav(seconds: Int) throws -> URL {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("corrosion-resume-\(UUID().uuidString).wav")
        try silentWav(seconds: seconds).write(to: url)
        return url
    }

    static func silentWav(seconds: Int, sampleRate: UInt32 = 8000) -> Data {
        let dataSize = UInt32(seconds) * sampleRate * 2
        let riffSize = 36 + dataSize
        var bytes = Data()
        func appendLE(_ value: UInt32) {
            var v = value.littleEndian
            bytes.append(Data(bytes: &v, count: 4))
        }
        func appendLE16(_ value: UInt16) {
            var v = value.littleEndian
            bytes.append(Data(bytes: &v, count: 2))
        }
        bytes.append(contentsOf: "RIFF".utf8)
        appendLE(riffSize)
        bytes.append(contentsOf: "WAVE".utf8)
        bytes.append(contentsOf: "fmt ".utf8)
        appendLE(16) // PCM chunk size
        appendLE16(1) // PCM
        appendLE16(1) // mono
        appendLE(sampleRate)
        appendLE(sampleRate * 2) // byte rate
        appendLE16(2) // block align
        appendLE16(16) // bits per sample
        bytes.append(contentsOf: "data".utf8)
        appendLE(dataSize)
        bytes.append(Data(count: Int(dataSize)))
        return bytes
    }

    @Test func resumeSeekTargetWaitsForSeekableRangesAndClampsSafely() throws {
        let dur = CMTime(seconds: 120, preferredTimescale: 600)
        // Before seekableTimeRanges populates, wait instead of issuing a seek that AVPlayer can drop.
        #expect(PlayerModel.resumeSeekTarget(pendingTicks: Ticks(seconds: 45), seekableRanges: [], duration: dur) == nil)
        #expect(PlayerModel.resumeSeekTarget(pendingTicks: 0, seekableRanges: [CMTimeRange(start: .zero, duration: dur)], duration: dur) == nil)

        // Once seekable, seek accurately to the saved resume timestamp.
        let range = CMTimeRange(start: .zero, duration: dur)
        let normal = try #require(PlayerModel.resumeSeekTarget(pendingTicks: Ticks(seconds: 45), seekableRanges: [range], duration: dur))
        #expect(abs(normal.seconds - 45) < 0.01)

        // Near-EOF timestamps clamp safely short of the end so playback does not terminate immediately.
        let nearEnd = try #require(PlayerModel.resumeSeekTarget(pendingTicks: Ticks(seconds: 125), seekableRanges: [range], duration: dur))
        #expect(abs(nearEnd.seconds - 119.5) < 0.01)

        // Explicit fallback still resolves when a stream never publishes seekableTimeRanges.
        let fallback = try #require(PlayerModel.resumeSeekTarget(
            pendingTicks: Ticks(seconds: 45),
            seekableRanges: [],
            duration: dur,
            allowWithoutSeekableRanges: true
        ))
        #expect(abs(fallback.seconds - 45) < 0.01)
    }

    @Test func playerModelSeeksToResumeBeforePlayingAndNeverReportsZero() async throws {
        let wavURL = try Self.writeSilentWav(seconds: 8)
        defer { try? FileManager.default.removeItem(at: wavURL) }

        let t = ScriptedTransport()
        t.respond("POST", "/Sessions/Playing", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Progress", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)

        let resumeSeconds = 4.0
        let resumeTicks = Ticks(seconds: resumeSeconds)
        let movie = Item(
            id: "m1", name: "Heat", type: .movie,
            runTimeTicks: Ticks(seconds: 8),
            userData: UserData(playbackPositionTicks: resumeTicks, played: false, isFavorite: false)
        )
        let presentation = Presentation(
            item: movie,
            url: wavURL,
            startTicks: resumeTicks,
            playSessionId: "p1",
            mediaSourceId: "m1",
            subtitles: []
        )

        let model = PlayerModel(presentation: presentation, account: account)
        model.start(settings: PlaybackSettings())

        // Wait until the resume seek has landed and playback starts at the saved timestamp.
        let deadline = ContinuousClock.now + .seconds(5)
        while ContinuousClock.now < deadline {
            if model.player.currentTime().seconds >= resumeSeconds - 0.5 && model.playing {
                break
            }
            // Before playback lands, reported position must never regress to 0.
            #expect(model.positionTicks >= Ticks(seconds: resumeSeconds - 0.5))
            try await Task.sleep(for: .milliseconds(25))
        }

        let current = model.player.currentTime().seconds
        #expect(current >= resumeSeconds - 0.5, "expected playback to resume near \(resumeSeconds)s, got \(current)s")
        #expect(model.positionTicks >= Ticks(seconds: resumeSeconds - 0.5))
        await model.stop()
    }

    @Test func navigationPlayAwaitsPendingVodTeardownAndRefreshesStaleResumeTicks() async throws {
        let t = ScriptedTransport()
        let savedTicks = Ticks(seconds: 900)
        let lock = NSLock()
        nonisolated(unsafe) var teardownCompleted = false
        nonisolated(unsafe) var teardownFinishedBeforeItemFetch: Bool?
        t.respond("GET", "/Items/m1", body: """
            {"Id":"m1","Name":"Heat","Type":"Movie","RunTimeTicks":\(Ticks(seconds: 3600)),"UserData":{"PlaybackPositionTicks":\(savedTicks),"Played":false,"IsFavorite":false}}
            """)
        t.respond("POST", "/Items/m1/PlaybackInfo", body: """
            {"PlaySessionId":"p2","MediaSources":[{"Id":"m1","DirectStreamUrl":"/Videos/m1/stream?Static=true"}]}
            """)
        t.onRequest { key in
            if key == "GET /Items/m1" {
                lock.withLock { teardownFinishedBeforeItemFetch = teardownCompleted }
            }
        }
        defer { t.onRequest(nil) }

        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let playback = PlaybackCoordinator()

        let teardown = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(60))
            lock.withLock { teardownCompleted = true }
        }
        playback.trackPendingVodTeardown(teardown)

        // Caller passes a stale Up Next item whose cached progress is 0.
        let stale = Item(
            id: "m1", name: "Heat", type: .movie,
            runTimeTicks: Ticks(seconds: 3600),
            userData: UserData(playbackPositionTicks: 0, played: false, isFavorite: false)
        )
        let started = await Navigation.play(stale, account: account, session: session, playback: playback)
        #expect(started == true)

        #expect(lock.withLock { teardownFinishedBeforeItemFetch } == true)
        if case .video(let presentation) = playback.screen {
            #expect(presentation.startTicks == savedTicks)
        } else {
            Issue.record("Expected VOD presentation with refreshed resume ticks")
        }
    }

    @Test func seriesRouteAndDetailModelPreselectEpisodeSeason() async throws {
        let ep = Item(
            id: "e23", name: "Undertow", type: .episode,
            indexNumber: 3, parentIndexNumber: 2,
            seriesId: "s1", seriesName: "Tides", seasonId: "season-2"
        )
        let route = try #require(Route.series(for: ep))
        #expect(route == .series(Item(id: "s1", name: "Tides", type: .series), seasonId: "season-2", seasonNumber: 2))
        #expect(Route.series(for: Item(id: "m1", name: "Heat", type: .movie)) == nil)
        #expect(Route.series(for: Item(id: "s1", name: "Tides", type: .series)) == nil)

        let s1 = Item(id: "season-1", name: "Season 1", type: .season, indexNumber: 1)
        let s2 = Item(id: "season-2", name: "Season 2", type: .season, indexNumber: 2)
        #expect(DetailModel.initialSeason(in: [s1, s2], seasonId: "season-2", seasonNumber: 1)?.id == "season-2")
        #expect(DetailModel.initialSeason(in: [s1, s2], seasonId: nil, seasonNumber: 2)?.id == "season-2")
        #expect(DetailModel.initialSeason(in: [s1, s2], seasonId: nil, seasonNumber: nil)?.id == "season-1")

        let t = ScriptedTransport()
        t.respond("GET", "/Items/s1", body: #"{"Id":"s1","Name":"Tides","Type":"Series"}"#)
        t.respond("GET", "/Items/s1/Similar", body: #"{"Items":[],"TotalRecordCount":0}"#)
        t.respond("GET", "/Shows/s1/Seasons", body: """
            {"Items":[{"Id":"season-1","Name":"Season 1","Type":"Season","IndexNumber":1},{"Id":"season-2","Name":"Season 2","Type":"Season","IndexNumber":2}],"TotalRecordCount":2}
            """)
        t.respond("GET", "/Shows/s1/Episodes", body: """
            {"Items":[{"Id":"e11","Name":"Pilot","Type":"Episode","ParentIndexNumber":1,"IndexNumber":1,"ParentId":"season-1","SeriesId":"s1"},{"Id":"e23","Name":"Undertow","Type":"Episode","ParentIndexNumber":2,"IndexNumber":3,"ParentId":"season-2","SeriesId":"s1"}],"TotalRecordCount":2}
            """)
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)

        let detail = DetailModel(
            item: Item(id: "s1", name: "Tides", type: .series),
            account: account,
            preferredSeasonId: "season-2",
            preferredSeasonNumber: 2
        )
        await detail.load()
        #expect(detail.selectedSeason?.id == "season-2")
        #expect(detail.seasonEpisodes.map(\.id) == ["e23"])

        // Manual season selection persists across subsequent reloads.
        detail.selectedSeason = detail.seasons.first
        await detail.load()
        #expect(detail.selectedSeason?.id == "season-1")
        #expect(detail.seasonEpisodes.map(\.id) == ["e11"])
    }
}
