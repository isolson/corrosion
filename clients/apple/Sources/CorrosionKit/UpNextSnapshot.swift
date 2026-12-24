import Foundation

/// Display metadata shared with WidgetKit and TVServices.
public struct HomeScreenEntry: Codable, Equatable, Hashable, Identifiable, Sendable {
    public var id: String
    public var tab: LibraryTab
    public var title: String
    public var subtitle: String?
    public var progress: Double
    public var posterURL: URL?
    public var detailURL: URL { DeepLink.item(itemId: id).url }
    /// Non-secret account scope (`serverIdentity|userId`) so different profiles on the same server stay isolated.
    public var accountKey: String

    public init(id: String, tab: LibraryTab, title: String, subtitle: String?, progress: Double, accountKey: String) {
        self.id = id
        self.tab = tab
        self.title = title
        self.subtitle = subtitle
        self.progress = min(max(progress, 0), 1)
        self.accountKey = accountKey
    }

    public init(item: Item, tab: LibraryTab, accountKey: String) {
        let primary = item.seriesName ?? item.name
        let detail: String?
        if item.type == .episode {
            detail = [item.episodeCode, item.name].compactMap { $0 }.joined(separator: " · ")
        } else {
            detail = item.metadataLine.isEmpty ? nil : item.metadataLine
        }
        self.init(
            id: item.id,
            tab: tab,
            title: primary,
            subtitle: detail,
            progress: item.progress,
            accountKey: accountKey
        )
    }

    /// Canonical deep link that resumes playback when tapped in a widget.
    public var playURL: URL {
        DeepLink.play(itemId: id).url
    }
}

/// Persisted snapshot read by the Up Next widget timeline provider.
public struct UpNextSnapshot: Codable, Equatable, Sendable {
    public var updatedAt: Date
    public var items: [HomeScreenEntry]

    public init(updatedAt: Date = Date(), items: [HomeScreenEntry] = []) {
        self.updatedAt = updatedAt
        self.items = items
    }
}

/// App Group shared store between the iOS app and `CorrosionWidget`.
/// Production writes run on iOS only (where the widget exists); unit tests inject a dedicated `UserDefaults`.
public enum UpNextSnapshotStore {
    public static let appGroupID = "group.io.github.isolson.corrosion"
    private static let key = "corrosion.widget.upNext.v2"
    private static let maxEntries = 8

    public static func sharedDefaults() -> UserDefaults? {
        UserDefaults(suiteName: appGroupID)
    }

    public static func load(defaults: UserDefaults? = nil) -> UpNextSnapshot {
        guard let store = defaults ?? sharedDefaults(),
              let data = store.data(forKey: key),
              let snapshot = try? JSONDecoder().decode(UpNextSnapshot.self, from: data) else {
            return UpNextSnapshot()
        }
        return snapshot
    }

    public static func save(_ snapshot: UpNextSnapshot, defaults: UserDefaults? = nil) {
        #if !os(iOS)
        guard defaults != nil else { return }
        #endif
        guard let store = defaults ?? sharedDefaults() else { return }
        if let data = try? JSONEncoder().encode(snapshot) {
            store.set(data, forKey: key)
        }
    }

    /// Updates the entries for `tab` while preserving entries from the other tab only for the exact same account.
    @discardableResult
    public static func update(
        tab: LibraryTab,
        items: [Item],
        accountKey: String,
        now: Date = Date(),
        defaults: UserDefaults? = nil
    ) -> UpNextSnapshot {
        #if !os(iOS)
        guard defaults != nil else { return UpNextSnapshot(updatedAt: now, items: []) }
        #endif
        let existing = load(defaults: defaults)
        let keptOtherTab = existing.items.filter { $0.accountKey == accountKey && $0.tab != tab }
        let fresh = items.map { HomeScreenEntry(item: $0, tab: tab, accountKey: accountKey) }
        var seen = Set<String>()
        let merged = (fresh + keptOtherTab).filter { seen.insert($0.id).inserted }
        let snapshot = UpNextSnapshot(updatedAt: now, items: Array(merged.prefix(maxEntries)))
        save(snapshot, defaults: defaults)
        return snapshot
    }

    public static func clear(defaults: UserDefaults? = nil) {
        #if !os(iOS)
        guard defaults != nil else { return }
        #endif
        guard let store = defaults ?? sharedDefaults() else { return }
        store.removeObject(forKey: key)
    }
}
