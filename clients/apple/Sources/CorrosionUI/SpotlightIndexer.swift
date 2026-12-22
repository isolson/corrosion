import CorrosionKit
import Foundation
#if canImport(CoreSpotlight) && !os(tvOS)
@preconcurrency import CoreSpotlight
import UniformTypeIdentifiers
#endif

/// Indexes library titles into Apple Spotlight so users can jump straight to a movie or show from the Home Screen.
/// Scoped to one active `accountKey` at a time so switching profiles never mixes unrestricted and capped catalogs.
@MainActor
public enum SpotlightIndexer {
    public static let domainIdentifier = "io.github.isolson.corrosion.library"
    private static let prefix = "corrosion:item:"
    private static var indexedAccountKey: String?

    public static func identifier(for itemId: String) -> String {
        prefix + itemId
    }

    public static func itemId(fromIdentifier identifier: String) -> String? {
        guard identifier.hasPrefix(prefix) else { return nil }
        let id = String(identifier.dropFirst(prefix.count))
        return id.isEmpty ? nil : id
    }

    /// Indexes a batch of catalog titles (best-effort, non-blocking). Never stores tokens or server secrets.
    /// When `accountKey` changes, deletes the prior account's domain items before writing the new ones.
    public static func index(items: [Item], accountKey: String) {
        let accountChanged = indexedAccountKey != nil && indexedAccountKey != accountKey
        indexedAccountKey = accountKey
        #if canImport(CoreSpotlight) && !os(tvOS)
        guard CSSearchableIndex.isIndexingAvailable() else { return }
        let searchable: [CSSearchableItem] = items.prefix(40).map { item in
            let attrs = CSSearchableItemAttributeSet(contentType: .movie)
            attrs.title = item.displayTitle
            if let overview = item.overview, !overview.isEmpty {
                attrs.contentDescription = overview
            } else if !item.metadataLine.isEmpty {
                attrs.contentDescription = item.metadataLine
            }
            var keywords = item.genres
            if let series = item.seriesName, !series.isEmpty { keywords.append(series) }
            if !keywords.isEmpty { attrs.keywords = keywords }
            return CSSearchableItem(
                uniqueIdentifier: identifier(for: item.id),
                domainIdentifier: domainIdentifier,
                attributeSet: attrs
            )
        }
        if accountChanged {
            Task { @MainActor in
                let idx = CSSearchableIndex.default()
                try? await idx.deleteSearchableItems(withDomainIdentifiers: [domainIdentifier])
                guard indexedAccountKey == accountKey, !searchable.isEmpty else { return }
                try? await idx.indexSearchableItems(searchable)
            }
        } else if !searchable.isEmpty {
            CSSearchableIndex.default().indexSearchableItems(searchable) { _ in }
        }
        #endif
    }

    /// Removes all indexed Corrosion titles (called on sign-out, 401, and account switches).
    public static func clear() {
        indexedAccountKey = nil
        #if canImport(CoreSpotlight) && !os(tvOS)
        guard CSSearchableIndex.isIndexingAvailable() else { return }
        CSSearchableIndex.default().deleteSearchableItems(withDomainIdentifiers: [domainIdentifier]) { _ in }
        #endif
    }
}
