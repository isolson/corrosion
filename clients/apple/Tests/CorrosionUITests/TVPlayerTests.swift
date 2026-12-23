#if os(tvOS)
import AVKit
import CorrosionKit
import Foundation
import Testing
@testable import CorrosionUI

@Suite @MainActor struct TVPlayerTests {
    @Test func subtitlesMenuListsOffAndEachTrackWithTheSelectionChecked() throws {
        let english = SubtitleTrack(id: 2, label: "English", url: URL(string: "https://tv.example.com/s2.vtt")!)
        let spanish = SubtitleTrack(id: 3, label: "Spanish", url: URL(string: "https://tv.example.com/s3.vtt")!)
        let menu = TVPlayerController.Coordinator.menu(tracks: [english, spanish], selected: spanish) { _ in }
        let root = try #require(menu.first as? UIMenu)
        #expect(root.title == "Subtitles")
        let actions = root.children.compactMap { $0 as? UIAction }
        #expect(actions.map(\.title) == ["Off", "English", "Spanish"])
        #expect(actions.map(\.state) == [.off, .off, .on])
        let none = TVPlayerController.Coordinator.menu(tracks: [english], selected: nil) { _ in }
        #expect((none.first as? UIMenu)?.children.compactMap { ($0 as? UIAction)?.state } == [.on, .off])
        #expect(TVPlayerController.Coordinator.menu(tracks: [], selected: nil) { _ in }.isEmpty, "no menu without tracks")
    }

    @Test func systemSubtitlesButtonYieldsToOurMenu() {
        let english = SubtitleTrack(id: 2, label: "English", url: URL(string: "https://tv.example.com/s2.vtt")!)
        #expect(TVPlayerController.Coordinator.systemLanguages(tracks: [english]) == [""])
        #expect(TVPlayerController.Coordinator.systemLanguages(tracks: []) == nil, "the system button stays when we have no menu")
    }

    @Test func legibleSelectionCriteriaSuppressesSystemAutoSelectionWhenOurMenuHasTracks() {
        let english = SubtitleTrack(id: 2, label: "English", url: URL(string: "https://tv.example.com/s2.vtt")!)
        let criteria = PlayerModel.legibleSelectionCriteria(tracks: [english])
        #expect(criteria?.preferredLanguages == [])
        #expect(criteria?.preferredMediaCharacteristics == [])
        #expect(PlayerModel.legibleSelectionCriteria(tracks: []) == nil)
    }

    @Test func advancingToEpisodeWithoutSubtitlesClearsPreviousSubtitleState() async throws {
        let ep1 = Item(id: "e1", name: "Ep1", type: .episode, seriesId: "s1")
        let ep2 = Item(id: "e2", name: "Ep2", type: .episode, seriesId: "s1")
        let english = SubtitleTrack(id: 2, label: "English", url: URL(string: "http://tv.test/Videos/e1/e1/Subtitles/2/Stream.vtt")!)
        let t = ScriptedTransport()
        t.respond("GET", "/Users/Me", body: "{\"Id\":\"u1\",\"Name\":\"Admin\"}")
        t.respond("GET", "/Shows/s1/Episodes", body: "{\"Items\":[]}")
        t.respond("POST", "/Sessions/Playing", status: 204, body: "")
        t.respond("POST", "/Sessions/Playing/Stopped", status: 204, body: "")
        t.respond("POST", "/Items/e2/PlaybackInfo", body: """
            {"PlaySessionId":"p2","MediaSources":[{"Id":"e2","DirectStreamUrl":"/Videos/e2/stream?Static=true"}]}
            """)
        let server = URL(string: "http://tv.test")!
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":{\"Id\":\"u1\",\"Name\":\"Admin\"}}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)

        let model = PlayerModel(
            presentation: Presentation(
                item: ep1, url: URL(string: "http://tv.test/Videos/e1/stream")!,
                startTicks: 0, playSessionId: "p1", mediaSourceId: "e1", subtitles: [english]
            ),
            account: account
        )
        model.start(settings: PlaybackSettings())
        model.select(english)
        model.subtitleText = "EP1-EMB-ENG cue 1"
        #expect(model.selectedSubtitle == english)

        await model.finish()
        try await model.advance(to: ep2, settings: PlaybackSettings())
        #expect(model.presentation.subtitles.isEmpty)
        #expect(model.selectedSubtitle == nil)
        #expect(model.subtitleText == nil)
        await model.stop()
    }

    @Test func metadataFillsTheTitleLineAndInfoTab() async throws {
        let item = try JSONDecoder().decode(Item.self, from: Data("""
        {"Id":"m","Name":"Harbor Lights","Type":"Movie","ProductionYear":2023,"OfficialRating":"PG-13","Overview":"A keeper's last summer.","Genres":["Drama"]}
        """.utf8))
        let metadata = PlayerMetadata.items(for: PlayerInfo(item: item))
        func value(_ id: AVMetadataIdentifier) async throws -> String? {
            guard let entry = metadata.first(where: { $0.identifier == id }) else { return nil }
            return try await entry.load(.stringValue)
        }
        #expect(try await value(.commonIdentifierTitle) == "Harbor Lights")
        #expect(try await value(.iTunesMetadataTrackSubTitle) == "2023 · PG-13")
        #expect(try await value(.commonIdentifierDescription) == "A keeper's last summer.")
        #expect(try await value(.quickTimeMetadataGenre) == "Drama")
    }
}
#endif
