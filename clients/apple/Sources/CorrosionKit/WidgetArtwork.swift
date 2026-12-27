import CryptoKit
import Foundation

/// Only image identifiers cross the App Group boundary. The app resolves them against its current server.
public struct WidgetArtwork: Hashable, Codable, Sendable {
    public let id: String
    public let kind: CorrosionClient.ImageKind
    public let tag: String

    public static var directory: URL? {
        #if os(iOS)
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: UpNextSnapshotStore.appGroupID)?
            .appending(path: "Library/Caches/WidgetArtwork", directoryHint: .isDirectory)
        #else
        nil
        #endif
    }

    public func file(in directory: URL, accountKey: String) -> URL {
        let key = [accountKey, id, kind.rawValue, tag].map { "\($0.utf8.count):\($0)" }.joined()
        let name = SHA256.hash(data: Data(key.utf8)).map { String(format: "%02x", $0) }.joined()
        return directory.appendingPathComponent(name + ".jpg")
    }
}

extension Item {
    var wideArtwork: WidgetArtwork? {
        if let tag = backdropImageTags.first { return WidgetArtwork(id: id, kind: .backdrop, tag: tag) }
        if let parent = parentBackdropItemId ?? seriesId, let tag = parentBackdropImageTags.first {
            return WidgetArtwork(id: parent, kind: .backdrop, tag: tag)
        }
        return imageTags["Thumb"].map { WidgetArtwork(id: id, kind: .thumb, tag: $0) }
    }
}
