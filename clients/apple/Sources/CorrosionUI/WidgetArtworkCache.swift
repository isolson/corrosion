import CorrosionKit
import Foundation
import ImageIO
import os

/// Only the app writes. Serialize disk mutations on a background actor gated by a generation
/// counter so a late download cannot recreate artwork after sign-out without blocking `@MainActor`.
@MainActor
final class WidgetArtworkCache {
    private let store: Store
    private let images: ArtworkCache
    private var refresh: Task<Void, Never>?
    private var pendingClear: Task<Void, Never>?
    private var clearGeneration: UInt64 = 0

    init(directory: URL, images: ArtworkCache = .shared) {
        self.store = Store(directory: directory)
        self.images = images
    }

    @discardableResult
    func clear() -> Task<Void, Never> {
        clearGeneration &+= 1
        _ = store.advanceGeneration()
        refresh?.cancel()
        refresh = nil
        let previous = pendingClear
        let task = Task.detached(priority: .utility) { [store, previous] in
            await previous?.value
            await store.clear()
        }
        pendingClear = task
        return task
    }

    @discardableResult
    func update(client: CorrosionClient, accountKey: String, recent: [HomeScreenEntry], next: [HomeScreenEntry],
                didChange: @escaping @MainActor () -> Void) -> Task<Void, Never> {
        let generation = store.advanceGeneration()
        let clearGeneration = self.clearGeneration
        refresh?.cancel()
        let posters = recent.prefix(8).filter { $0.accountKey == accountKey }
        let queue = next.prefix(4).filter { $0.accountKey == accountKey }
        var seen = Set<WidgetArtwork>()
        let artwork = ([posters.first?.still] + queue.map(\.still) + posters.map { $0.poster ?? $0.still })
            .compactMap { $0 }.filter { seen.insert($0).inserted }
        let clearBefore = pendingClear
        let task = Task.detached(priority: .utility) { [weak self, store, images, clearBefore] in
            await clearBefore?.value
            guard !Task.isCancelled, store.isCurrent(generation) else { return }
            let missing = await store.prepare(artwork: artwork, accountKey: accountKey, generation: generation)
            for (art, file) in missing {
                guard !Task.isCancelled, store.isCurrent(generation) else { return }
                let url = client.imageURL(itemId: art.id, kind: art.kind, tag: art.tag, maxWidth: 512)
                guard let data = await Self.jpeg(url, images: images), !Task.isCancelled else { continue }
                await store.write(data, to: file, generation: generation)
            }
            guard !Task.isCancelled, await store.consumePendingReload(generation: generation) else { return }
            await MainActor.run { [weak self] in
                guard let self, self.clearGeneration == clearGeneration else { return }
                didChange()
            }
        }
        refresh = task
        return task
    }

    @concurrent
    private static func jpeg(_ url: URL, images: ArtworkCache) async -> Data? {
        guard let image = await images.image(for: url), !Task.isCancelled else { return nil }
        let data = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(data, "public.jpeg" as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(dest, image, [kCGImageDestinationLossyCompressionQuality: 0.82] as CFDictionary)
        return CGImageDestinationFinalize(dest) ? data as Data : nil
    }

    private actor Store {
        private let directory: URL
        private let currentGeneration = OSAllocatedUnfairLock(initialState: UInt64(0))
        private var pendingReload = false

        init(directory: URL) {
            self.directory = directory
        }

        nonisolated func advanceGeneration() -> UInt64 {
            currentGeneration.withLock {
                $0 &+= 1
                return $0
            }
        }

        nonisolated func isCurrent(_ generation: UInt64) -> Bool {
            currentGeneration.withLock { $0 == generation }
        }

        func clear() {
            try? FileManager.default.removeItem(at: directory)
            pendingReload = false
        }

        func prepare(artwork: [WidgetArtwork], accountKey: String, generation: UInt64) -> [(WidgetArtwork, URL)] {
            guard isCurrent(generation), !Task.isCancelled else { return [] }
            let files = FileManager.default
            let targets = artwork.map { ($0, $0.file(in: directory, accountKey: accountKey)) }
            let keep = Set(targets.map { $0.1.lastPathComponent })
            for name in (try? files.contentsOfDirectory(atPath: directory.path)) ?? [] where !keep.contains(name) {
                try? files.removeItem(at: directory.appendingPathComponent(name))
            }
            guard !targets.isEmpty else { return [] }
            try? files.createDirectory(at: directory, withIntermediateDirectories: true)
            return targets.filter { !files.fileExists(atPath: $0.1.path) }
        }

        func write(_ data: Data, to file: URL, generation: UInt64) {
            guard isCurrent(generation), !Task.isCancelled else { return }
            do {
                try data.write(to: file, options: .atomic)
                pendingReload = true
            } catch {}
        }

        func consumePendingReload(generation: UInt64) -> Bool {
            guard isCurrent(generation), !Task.isCancelled, pendingReload else { return false }
            pendingReload = false
            return true
        }
    }
}
