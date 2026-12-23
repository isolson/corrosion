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
