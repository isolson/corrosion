import CorrosionKit
import Foundation
import Testing
@testable import CorrosionUI

@Suite @MainActor struct WidgetArtworkTests {
    private let client = CorrosionClient(baseURL: URL(string: "https://library.invalid")!,
        identity: ClientIdentity(clientName: "Test", deviceName: "Test", deviceId: "test", version: "1"),
        transport: ScriptedTransport())

    @Test func cachesOnlyCurrentArtworkAndClearsOnTransition() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let png = try #require(Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP4z8DwHwAFAAH/VscvDQAAAABJRU5ErkJggg=="))
        let images = ArtworkCache { _ in png }
        let cache = WidgetArtworkCache(directory: directory, images: images)
        defer { cache.clear() }
        let movie = Item(id: "../movie", name: "Movie", type: .movie, imageTags: ["Primary": "p"], backdropImageTags: ["b"])
        let entry = HomeScreenEntry(item: movie, tab: .movies, accountKey: "adult", recent: true)
        let poster = try #require(entry.poster)
        let file = poster.file(in: directory, accountKey: "adult")
        #expect(file.deletingLastPathComponent().path == directory.path)
        #expect(file != poster.file(in: directory, accountKey: "child"))
        var changes = 0
        for _ in 0..<2 {
            await cache.update(client: client, accountKey: "adult", recent: [entry], next: [entry]) { changes += 1 }.value
        }
        #expect(changes == 1)
        #expect(images.misses == 2)
        #expect(images.hits == 0)
        #expect(try Data(contentsOf: file).starts(with: [0xff, 0xd8]))
        let still = try #require(entry.still).file(in: directory, accountKey: "adult")
        await cache.update(client: client, accountKey: "adult", recent: [], next: [entry]) {}.value
        #expect(!FileManager.default.fileExists(atPath: file.path))
        #expect(FileManager.default.fileExists(atPath: still.path))
        await cache.update(client: client, accountKey: "child", recent: [entry], next: []) {}.value
        #expect(!FileManager.default.fileExists(atPath: still.path))
        let pending = cache.update(client: client, accountKey: "adult", recent: [entry], next: []) {}
        cache.clear()
        await pending.value
        #expect(!FileManager.default.fileExists(atPath: directory.path))
    }
}
