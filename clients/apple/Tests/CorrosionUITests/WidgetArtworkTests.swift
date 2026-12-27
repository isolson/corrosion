import CorrosionKit
import Foundation
import os
import Testing
@testable import CorrosionUI

@Suite @MainActor struct WidgetArtworkTests {
    private let client = CorrosionClient(baseURL: URL(string: "https://library.invalid")!,
        identity: ClientIdentity(clientName: "Test", deviceName: "Test", deviceId: "test", version: "1"),
        transport: ScriptedTransport())
    private let onePixelPNG = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP4z8DwHwAFAAH/VscvDQAAAABJRU5ErkJggg==")!

    @Test func cachesOnlyCurrentArtworkAndClearsOnTransition() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let png = onePixelPNG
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
        let cleared = cache.clear()
        await pending.value
        await cleared.value
        #expect(!FileManager.default.fileExists(atPath: directory.path))
    }

    @Test func cancellingAfterPartialWritePreservesPendingReload() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let png = onePixelPNG
        let fetchCount = OSAllocatedUnfairLock(initialState: 0)
        let (secondFetchStarted, markSecondFetchStarted) = AsyncStream<Void>.makeStream()
        let (releaseSecondFetch, openSecondFetch) = AsyncStream<Void>.makeStream()
        let images = ArtworkCache { _ in
            let count = fetchCount.withLock {
                $0 += 1
                return $0
            }
            if count == 2 {
                markSecondFetchStarted.yield()
                markSecondFetchStarted.finish()
                for await _ in releaseSecondFetch {}
            }
            return png
        }
        let cache = WidgetArtworkCache(directory: directory, images: images)
        defer { cache.clear() }
        let movie = Item(id: "movie-1", name: "Movie", type: .movie, imageTags: ["Primary": "p"], backdropImageTags: ["b"])
        let entry = HomeScreenEntry(item: movie, tab: .movies, accountKey: "adult", recent: true)
        let still = try #require(entry.still).file(in: directory, accountKey: "adult")
        var changes = 0

        let first = cache.update(client: client, accountKey: "adult", recent: [entry], next: [entry]) { changes += 1 }
        for await _ in secondFetchStarted {}
        // First artwork (`still`) is already written to disk while `first` is blocked on the second artwork.
        #expect(FileManager.default.fileExists(atPath: still.path))
        #expect(changes == 0)

        // Supersede `first` with an update that only needs `still` (which already exists on disk).
        let second = cache.update(client: client, accountKey: "adult", recent: [], next: [entry]) { changes += 1 }
        openSecondFetch.finish()
        await first.value
        await second.value
        #expect(changes == 1)
    }

    @Test func clearDropsPendingReloadAndBlocksLateWrite() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let png = onePixelPNG
        let fetchCount = OSAllocatedUnfairLock(initialState: 0)
        let (secondFetchStarted, markSecondFetchStarted) = AsyncStream<Void>.makeStream()
        let (releaseSecondFetch, openSecondFetch) = AsyncStream<Void>.makeStream()
        let images = ArtworkCache { _ in
            let count = fetchCount.withLock {
                $0 += 1
                return $0
            }
            if count == 2 {
                markSecondFetchStarted.yield()
                markSecondFetchStarted.finish()
                for await _ in releaseSecondFetch {}
            }
            return png
        }
        let cache = WidgetArtworkCache(directory: directory, images: images)
        defer { cache.clear() }
        let movie = Item(id: "movie-2", name: "Movie", type: .movie, imageTags: ["Primary": "p"], backdropImageTags: ["b"])
        let entry = HomeScreenEntry(item: movie, tab: .movies, accountKey: "adult", recent: true)
        var changes = 0

        let first = cache.update(client: client, accountKey: "adult", recent: [entry], next: [entry]) { changes += 1 }
        for await _ in secondFetchStarted {}

        // Sign-out clears disk cache immediately without waiting for the blocked fetch.
        await cache.clear().value
        #expect(!FileManager.default.fileExists(atPath: directory.path))

        // Unblock the late download and verify it neither recreates files nor triggers didChange.
        openSecondFetch.finish()
        await first.value
        #expect(!FileManager.default.fileExists(atPath: directory.path))

        // A subsequent empty update must not inherit the cleared pendingReload flag.
        await cache.update(client: client, accountKey: "adult", recent: [], next: []) { changes += 1 }.value
        #expect(changes == 0)
    }
}
