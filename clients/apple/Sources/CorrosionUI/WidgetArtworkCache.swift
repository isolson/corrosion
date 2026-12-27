import CorrosionKit
import Foundation
import ImageIO

/// Only the app writes. Serialize the final publish with session changes so a late download
/// cannot recreate artwork after sign-out.
@MainActor
final class WidgetArtworkCache {
    private let directory: URL
    private let images: ArtworkCache
    private var refresh: Task<Void, Never>?

    init(directory: URL, images: ArtworkCache = .shared) {
        self.directory = directory
        self.images = images
    }

    func clear() {
        refresh?.cancel()
        try? FileManager.default.removeItem(at: directory)
    }

    @discardableResult
    func update(client: CorrosionClient, accountKey: String, recent: [HomeScreenEntry], next: [HomeScreenEntry],
                didChange: @escaping @MainActor () -> Void) -> Task<Void, Never> {
        refresh?.cancel()
        let posters = recent.prefix(8).filter { $0.accountKey == accountKey }
        let queue = next.prefix(4).filter { $0.accountKey == accountKey }
        var seen = Set<WidgetArtwork>()
        let artwork = ([posters.first?.still] + queue.map(\.still) + posters.map { $0.poster ?? $0.still })
            .compactMap { $0 }.filter { seen.insert($0).inserted }
        let task = Task(priority: .utility) { [directory, images] in
            guard !Task.isCancelled else { return }
            let files = FileManager.default
            let keep = Set(artwork.map { $0.file(in: directory, accountKey: accountKey).lastPathComponent })
            for name in (try? files.contentsOfDirectory(atPath: directory.path)) ?? [] where !keep.contains(name) {
                try? files.removeItem(at: directory.appendingPathComponent(name))
            }
            guard !artwork.isEmpty else { return }
            try? files.createDirectory(at: directory, withIntermediateDirectories: true)
            var changed = false
            for art in artwork {
                guard !Task.isCancelled else { return }
                let file = art.file(in: directory, accountKey: accountKey)
                guard !files.fileExists(atPath: file.path) else { continue }
                let url = client.imageURL(itemId: art.id, kind: art.kind, tag: art.tag, maxWidth: 512)
                guard let data = await Self.jpeg(url, images: images), !Task.isCancelled else { continue }
                do {
                    try data.write(to: file, options: .atomic)
                    changed = true
                } catch { continue }
            }
            if changed { didChange() }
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
}
