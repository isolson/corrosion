import Foundation

public struct SearchGroup: Hashable, Identifiable, Sendable {
    public var id: String { title }
    public var title: String
    public var items: [Item]
}

/// Groups hints the way the web Search tab does: Top Result, Movies, TV Shows, Episodes, Live TV.
public enum SearchGrouper {
    public static func groups(for query: String, hints: [Item]) -> [SearchGroup] {
        guard !hints.isEmpty else { return [] }
        var out: [SearchGroup] = []
        if let top = topResult(for: query, hints: hints) {
            out.append(SearchGroup(title: "Top Result", items: [top]))
        }
        let sections: [(String, ItemType)] = [("Movies", .movie), ("TV Shows", .series), ("Episodes", .episode), ("Live TV", .tvChannel)]
        for (title, type) in sections {
            let items = hints.filter { $0.type == type }
            if !items.isEmpty { out.append(SearchGroup(title: title, items: items)) }
        }
        return out
    }

    /// Exact name, then prefix, then the first movie or series, then the first hit.
    public static func topResult(for query: String, hints: [Item]) -> Item? {
        let q = fold(query)
        guard !q.isEmpty else { return hints.first }
        return hints.first { fold($0.name) == q }
            ?? hints.first { fold($0.name).hasPrefix(q) }
            ?? hints.first { $0.type == .movie || $0.type == .series }
            ?? hints.first
    }

    static func fold(_ s: String) -> String {
        s.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil).trimmingCharacters(in: .whitespaces)
    }
}
