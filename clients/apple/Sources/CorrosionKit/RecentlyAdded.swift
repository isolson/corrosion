import Foundation

extension CorrosionClient {
    /// Ask the server for one ordered list, independent of the last library tab visited.
    public func recentlyAdded(accountKey: String) async throws -> [HomeScreenEntry] {
        let page: ItemPage = try await get("Items", query: [
            "Recursive": "true", "IncludeItemTypes": "Movie,Series", "SortBy": "DateCreated",
            "SortOrder": "Descending", "Limit": "8",
        ])
        var seen = Set<String>()
        let entries = page.items.compactMap { item -> HomeScreenEntry? in
            guard item.type == .movie || item.type == .series, seen.insert(item.id).inserted else { return nil }
            var entry = HomeScreenEntry(item: item, tab: item.type == .movie ? .movies : .shows, accountKey: accountKey)
            entry.progress = 0
            #if os(tvOS)
            // TVServices fetches public artwork without the app's authenticated transport.
            if baseURL.user == nil, baseURL.password == nil, baseURL.fragment == nil {
                entry.posterURL = posterURL(item)
            }
            #endif
            return entry
        }
        return Array(entries.prefix(8))
    }
}

public enum RecentlyAddedStore {
    public static let widgetKind = "CorrosionRecentlyAddedWidget"
    private static let storageName = "corrosion.recentlyAdded.v1"

    private static func store(_ defaults: UserDefaults?) -> UserDefaults? {
        #if os(iOS) || os(tvOS)
        defaults ?? UpNextSnapshotStore.sharedDefaults()
        #else
        defaults
        #endif
    }

    public static func load(defaults: UserDefaults? = nil) -> [HomeScreenEntry] {
        guard let data = store(defaults)?.data(forKey: storageName) else { return [] }
        return (try? JSONDecoder().decode([HomeScreenEntry].self, from: data)) ?? []
    }

    public static func save(_ entries: [HomeScreenEntry], defaults: UserDefaults? = nil) {
        store(defaults)?.set(try? JSONEncoder().encode(entries), forKey: storageName)
    }

    public static func clear(defaults: UserDefaults? = nil) {
        store(defaults)?.removeObject(forKey: storageName)
    }
}
