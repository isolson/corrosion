import CoreGraphics
import CorrosionKit
import Foundation
import ImageIO
import SwiftUI

/// Box holding a decoded `CGImage` so it can live in `NSCache` (which requires reference types).
final class CachedCGImage: NSObject, @unchecked Sendable {
    let image: CGImage
    let cost: Int

    init(_ image: CGImage) {
        self.image = image
        self.cost = max(1, image.bytesPerRow * image.height)
    }
}

/// Bounded in-memory decoded image cache + coalesced off-main-actor fetcher/decoder.
/// Uses ImageIO with `kCGImageSourceShouldCacheImmediately` so JPEG/PNG decompression
/// happens off `@MainActor`, preventing 60 fps scroll hitches and blank tile flashes.
public final class ArtworkCache: @unchecked Sendable {
    public static let shared = ArtworkCache()

    public static func makeImageSession(memoryCapacity: Int = 8 << 20, diskCapacity: Int = 256 << 20) -> URLSession {
        let config = URLSessionConfiguration.default
        let cacheDir = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?
            .appendingPathComponent("CorrosionArtworkCache", isDirectory: true)
        config.urlCache = URLCache(memoryCapacity: memoryCapacity, diskCapacity: diskCapacity, directory: cacheDir)
        config.httpMaximumConnectionsPerHost = 8
        config.requestCachePolicy = .returnCacheDataElseLoad
        config.timeoutIntervalForRequest = 20
        return URLSession(configuration: config)
    }

    private final class InFlightEntry: @unchecked Sendable {
        var task: Task<CGImage?, Never>?
        var waiters: Set<UUID>

        init(waiter: UUID) {
            self.waiters = [waiter]
        }
    }

    private let cache = NSCache<NSURL, CachedCGImage>()
    private let lock = NSLock()
    private var inFlight: [URL: InFlightEntry] = [:]
    private let fetcher: @Sendable (URL) async -> Data?
    /// Bounded decode queue prevents disk-cache decode bursts from saturating Swift's cooperative pool during fast scrolls.
    private static let decodeQueue: OperationQueue = {
        let q = OperationQueue()
        q.name = "io.github.isolson.corrosion.artwork-decode"
        q.maxConcurrentOperationCount = 4
        q.qualityOfService = .userInitiated
        return q
    }()

    private var _hits: Int = 0
    private var _misses: Int = 0
    private var _coalesced: Int = 0

    public var hits: Int { lock.withLock { _hits } }
    public var misses: Int { lock.withLock { _misses } }
    public var coalesced: Int { lock.withLock { _coalesced } }

    public init(
        countLimit: Int = 400,
        totalCostLimit: Int = {
            #if os(macOS) || os(tvOS)
            return 128 << 20
            #else
            return 64 << 20
            #endif
        }(),
        session: URLSession? = nil,
        fetcher: (@Sendable (URL) async -> Data?)? = nil
    ) {
        cache.countLimit = countLimit
        cache.totalCostLimit = totalCostLimit
        if let fetcher {
            self.fetcher = fetcher
        } else {
            let activeSession = session ?? Self.makeImageSession()
            self.fetcher = { url in
                var request = URLRequest(url: url)
                request.cachePolicy = .returnCacheDataElseLoad
                guard let (data, response) = try? await activeSession.data(for: request),
                      let http = response as? HTTPURLResponse,
                      (200..<300).contains(http.statusCode) else {
                    return nil
                }
                return data
            }
        }
    }

    /// Synchronous RAM cache check — lets SwiftUI render cached posters on frame 0 with zero flash.
    public func cachedImage(for url: URL) -> CGImage? {
        if let entry = cache.object(forKey: url as NSURL) {
            lock.withLock { _hits += 1 }
            return entry.image
        }
        return nil
    }

    /// Fetches and decodes off `@MainActor`, coalescing duplicate concurrent requests for the same URL.
    /// Cancels the underlying fetch/decode if all foreground callers disappear (for example during rapid tvOS scrolling).
    public func image(for url: URL) async -> CGImage? {
        if let entry = cache.object(forKey: url as NSURL) {
            lock.withLock { _hits += 1 }
            return entry.image
        }

        let waiterId = UUID()
        let (entry, task): (InFlightEntry, Task<CGImage?, Never>) = lock.withLock {
            if let existing = inFlight[url], let existingTask = existing.task {
                existing.waiters.insert(waiterId)
                _coalesced += 1
                return (existing, existingTask)
            }
            _misses += 1
            let fetcher = self.fetcher
            let cache = self.cache
            let lock = self.lock
            let newEntry = InFlightEntry(waiter: waiterId)
            let created = Task.detached(priority: .userInitiated) { [weak self] () -> CGImage? in
                defer {
                    lock.withLock {
                        if self?.inFlight[url] === newEntry {
                            self?.inFlight.removeValue(forKey: url)
                        }
                    }
                }
                guard !Task.isCancelled, let data = await fetcher(url), !Task.isCancelled else {
                    return nil
                }
                let cap = Self.maxPixelSize(for: url)
                let decoded = await Self.decodeBounded(data, maxPixelSize: cap)
                guard let decoded, !Task.isCancelled else { return nil }
                let boxed = CachedCGImage(decoded)
                cache.setObject(boxed, forKey: url as NSURL, cost: boxed.cost)
                return decoded
            }
            newEntry.task = created
            inFlight[url] = newEntry
            return (newEntry, created)
        }

        return await withTaskCancellationHandler {
            let result = await task.value
            lock.withLock { _ = entry.waiters.remove(waiterId) }
            return result
        } onCancel: {
            let shouldCancel = lock.withLock { () -> Bool in
                guard entry.waiters.remove(waiterId) != nil,
                      entry.waiters.isEmpty,
                      inFlight[url] === entry else {
                    return false
                }
                inFlight.removeValue(forKey: url)
                return true
            }
            if shouldCancel { task.cancel() }
        }
    }

    /// Warms upcoming artwork (for example the next hero slide) at low priority without blocking foreground loads.
    public func prefetch(_ urls: [URL]) {
        for url in urls where cache.object(forKey: url as NSURL) == nil {
            Task.detached(priority: .utility) { [weak self] in
                _ = await self?.image(for: url)
            }
        }
    }

    public func clear() {
        cache.removeAllObjects()
        lock.withLock {
            inFlight.values.forEach { $0.task?.cancel() }
            inFlight.removeAll()
            _hits = 0
            _misses = 0
            _coalesced = 0
        }
    }

    /// Runs ImageIO decompression on the bounded decode queue so rapid scrolling never floods the cooperative pool.
    private static func decodeBounded(_ data: Data, maxPixelSize: Int) async -> CGImage? {
        await withCheckedContinuation { continuation in
            decodeQueue.addOperation {
                continuation.resume(returning: Self.decodeOffMain(data, maxPixelSize: maxPixelSize))
            }
        }
    }

    /// Reads any requested `maxWidth` / `maxHeight` bound from the URL (capped at 1920 px)
    /// so oversized 4K+ assets from third-party servers never evict the entire RAM cache.
    static func maxPixelSize(for url: URL) -> Int {
        guard let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems else {
            return 1920
        }
        var bound = 0
        for item in items {
            let name = item.name.lowercased()
            if (name == "maxwidth" || name == "maxheight" || name == "width" || name == "height"),
               let value = item.value.flatMap(Int.init), value > bound {
                bound = value
            }
        }
        return bound > 0 ? min(bound, 1920) : 1920
    }

    /// Forces full bitmap decompression off `@MainActor` via ImageIO, downsampling oversized images
    /// to `maxPixelSize` without retaining the unscaled source buffer (Apple ImageIO best practice).
    static func decodeOffMain(_ data: Data, maxPixelSize: Int? = nil) -> CGImage? {
        let sourceOptions: [CFString: Any] = [kCGImageSourceShouldCache: false]
        guard let source = CGImageSourceCreateWithData(data as CFData, sourceOptions as CFDictionary) else { return nil }
        if let maxPixelSize, maxPixelSize > 0,
           let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
           let width = props[kCGImagePropertyPixelWidth] as? Int,
           let height = props[kCGImagePropertyPixelHeight] as? Int,
           max(width, height) > maxPixelSize {
            let thumbOptions: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceShouldCacheImmediately: true,
                kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
            ]
            if let thumb = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOptions as CFDictionary) {
                return thumb
            }
        }
        let options: [CFString: Any] = [
            kCGImageSourceShouldCache: true,
            kCGImageSourceShouldCacheImmediately: true,
        ]
        return CGImageSourceCreateImageAtIndex(source, 0, options as CFDictionary)
    }
}

/// Bounded `NSCache` for decoded BlurHash placeholders with off-main-actor decoding.
public final class BlurHashImageCache: @unchecked Sendable {
    public static let shared = BlurHashImageCache()

    private let cache = NSCache<NSString, CachedCGImage>()
    private let lock = NSLock()
    private var _hits: Int = 0
    private var _misses: Int = 0

    public var hits: Int { lock.withLock { _hits } }
    public var misses: Int { lock.withLock { _misses } }

    public init(countLimit: Int = 512, totalCostLimit: Int = 4 << 20) {
        cache.countLimit = countLimit
        cache.totalCostLimit = totalCostLimit
    }

    private func key(for hash: String, wide: Bool) -> NSString {
        (wide ? "W:\(hash)" : "P:\(hash)") as NSString
    }

    public func cachedImage(for hash: String, wide: Bool) -> CGImage? {
        if let entry = cache.object(forKey: key(for: hash, wide: wide)) {
            lock.withLock { _hits += 1 }
            return entry.image
        }
        return nil
    }

    /// Decodes a BlurHash off `@MainActor` and stores the resulting `CGImage` in the bounded cache.
    public func image(for hash: String, wide: Bool) async -> CGImage? {
        if let hit = cachedImage(for: hash, wide: wide) {
            return hit
        }
        let cacheKey = key(for: hash, wide: wide)
        let decoded: CGImage? = await Task.detached(priority: .userInitiated) {
            BlurHashImage.cgImage(hash, wide: wide)
        }.value
        guard let decoded else { return nil }
        let boxed = CachedCGImage(decoded)
        cache.setObject(boxed, forKey: cacheKey, cost: boxed.cost)
        lock.withLock { _misses += 1 }
        return decoded
    }

    public func clear() {
        cache.removeAllObjects()
        lock.withLock {
            _hits = 0
            _misses = 0
        }
    }
}

/// Remote artwork over a cached off-main-actor BlurHash placeholder. Falls back to a lettered tile.
struct ArtworkImage: View {
    var url: URL?
    var blurHash: String?
    var fallbackTitle: String
    var aspect: CGFloat

    @State private var loaded: CGImage?
    @State private var loadedURL: URL?
    @State private var placeholder: CGImage?
    @State private var placeholderHash: String?

    var body: some View {
        let wide = aspect > 1
        // Synchronous RAM cache checks avoid blank flashes when scrolling back over cached posters.
        let activeImage = (loadedURL == url ? loaded : nil) ?? url.flatMap { ArtworkCache.shared.cachedImage(for: $0) }
        let activePlaceholder = (placeholderHash == blurHash ? placeholder : nil)
            ?? blurHash.flatMap { BlurHashImageCache.shared.cachedImage(for: $0, wide: wide) }

        ZStack {
            Theme.surface
            if activeImage == nil {
                if let activePlaceholder {
                    Image(decorative: activePlaceholder, scale: 1)
                        .resizable()
                        .interpolation(.medium)
                } else if url == nil {
                    Text(String(fallbackTitle.prefix(1)).uppercased())
                        .font(Theme.display(Theme.shelfTitle * 1.6))
                        .foregroundStyle(Theme.text3)
                }
            }
            if let activeImage {
                Image(decorative: activeImage, scale: 1)
                    .resizable()
                    .scaledToFill()
                    .transition(.opacity)
            }
        }
        .aspectRatio(aspect, contentMode: .fit)
        .clipped()
        .task(id: blurHash) {
            guard let blurHash else {
                if placeholder != nil || placeholderHash != nil {
                    placeholder = nil
                    placeholderHash = nil
                }
                return
            }
            // Skip BlurHash decoding and state writes when the full artwork is already in RAM.
            if (loadedURL == url && loaded != nil) || url.flatMap({ ArtworkCache.shared.cachedImage(for: $0) }) != nil {
                return
            }
            if placeholderHash == blurHash, placeholder != nil { return }
            if let hit = BlurHashImageCache.shared.cachedImage(for: blurHash, wide: wide) {
                placeholder = hit
                placeholderHash = blurHash
                return
            }
            let decoded = await BlurHashImageCache.shared.image(for: blurHash, wide: wide)
            guard !Task.isCancelled, loadedURL != url || loaded == nil else { return }
            placeholder = decoded
            placeholderHash = blurHash
        }
        .task(id: url) {
            guard let url else {
                if loaded != nil || loadedURL != nil {
                    loaded = nil
                    loadedURL = nil
                }
                return
            }
            if loadedURL == url, loaded != nil { return }
            if let hit = ArtworkCache.shared.cachedImage(for: url) {
                loaded = hit
                loadedURL = url
                return
            }
            let decoded = await ArtworkCache.shared.image(for: url)
            guard !Task.isCancelled else { return }
            withAnimation(.easeOut(duration: 0.2)) {
                loaded = decoded
                loadedURL = url
            }
        }
    }
}

/// Cached remote transparent logo / channel badge backed by `ArtworkCache` (no stock `AsyncImage` re-decode).
struct RemoteLogoImage<Placeholder: View>: View {
    var url: URL
    var contentMode: ContentMode = .fit
    @ViewBuilder var placeholder: () -> Placeholder

    @State private var loaded: CGImage?
    @State private var loadedURL: URL?

    var body: some View {
        let activeImage = (loadedURL == url ? loaded : nil) ?? ArtworkCache.shared.cachedImage(for: url)
        Group {
            if let activeImage {
                Image(decorative: activeImage, scale: 1)
                    .resizable()
                    .aspectRatio(contentMode: contentMode)
            } else {
                placeholder()
            }
        }
        .task(id: url) {
            if loadedURL == url, loaded != nil { return }
            if let hit = ArtworkCache.shared.cachedImage(for: url) {
                loaded = hit
                loadedURL = url
                return
            }
            let decoded = await ArtworkCache.shared.image(for: url)
            guard !Task.isCancelled else { return }
            loaded = decoded
            loadedURL = url
        }
    }
}

enum BlurHashImage {
    static let colorSpace = CGColorSpaceCreateDeviceRGB()

    static func cgImage(_ hash: String, wide: Bool) -> CGImage? {
        let (w, h) = wide ? (20, 12) : (12, 18)
        guard let pixels = BlurHash.decode(hash, width: w, height: h) else { return nil }
        let data = Data(pixels.rgba) as CFData
        guard let provider = CGDataProvider(data: data) else { return nil }
        return CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4,
                       space: colorSpace,
                       bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                       provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }
}

extension Item {
    /// BlurHash for the image the card shows.
    func blurHash(kind: CorrosionClient.ImageKind) -> String? {
        let tag: String? = switch kind {
        case .backdrop: backdropImageTags.first ?? parentBackdropImageTags.first
        default: imageTags[kind.rawValue]
        }
        guard let tag else { return nil }
        return imageBlurHashes[kind.rawValue]?[tag]
    }
}
