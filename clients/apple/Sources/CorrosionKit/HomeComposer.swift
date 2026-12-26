import Foundation

public enum LibraryTab: String, CaseIterable, Codable, Hashable, Sendable {
    case movies, shows

    public var itemType: ItemType { self == .movies ? .movie : .series }
    public var title: String { self == .movies ? "Movies" : "Shows" }
}

public struct Shelf: Hashable, Identifiable, Sendable {
    public var id: String { title }
    public var title: String
    public var items: [Item]

    public init(title: String, items: [Item]) {
        self.title = title
        self.items = items
    }
}

/// Pure rules shared with the web UI, so every client composes Home the same way.
public enum HomeComposer {
    /// Movies and series with a backdrop and no resume position, newest first,
    /// interleaved with a shuffle that is stable for the day. At most six.
    public static func heroSlides(pool: [Item], latest: [Item], day: String, limit: Int = 6) -> [Item] {
        let eligible = pool.filter { $0.hasBackdrop && !$0.isInProgress && ($0.type == .movie || $0.type == .series) }
        let newest = latest.filter { $0.hasBackdrop && !$0.isInProgress }
        let shuffled = seededShuffle(eligible, seed: day)
        var out: [Item] = []
        var seen = Set<String>()
        var newestIndex = 0
        var shuffledIndex = 0
        func push(_ item: Item) {
            if seen.insert(item.id).inserted { out.append(item) }
        }
        // Pattern: newest, shuffled, shuffled, 2nd newest, shuffled, …
        while out.count < limit, newestIndex < newest.count || shuffledIndex < shuffled.count {
            if newestIndex < newest.count {
                push(newest[newestIndex])
                newestIndex += 1
            }
            for _ in 0..<2 where shuffledIndex < shuffled.count && out.count < limit {
                push(shuffled[shuffledIndex])
                shuffledIndex += 1
            }
            if newestIndex >= newest.count, shuffledIndex >= shuffled.count { break }
        }
        return Array(out.prefix(limit))
    }

    /// A stable 64-bit rank for `key`: FNV-1a 64 over the UTF-8 bytes, then one SplitMix64 step.
    /// Shared with the server's `SortBy=Random&Seed=` and every client.
    public static func rank(_ key: String) -> UInt64 {
        var state: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in key.utf8 {
            state ^= UInt64(byte)
            state = state &* 0x0000_0100_0000_01b3
        }
        var rng = SplitMix64(state: state)
        return rng.next()
    }

    /// Fisher-Yates with a deterministic generator seeded from a string.
    public static func seededShuffle(_ items: [Item], seed: String) -> [Item] {
        var state: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in seed.utf8 {
            state ^= UInt64(byte)
            state = state &* 0x0000_0100_0000_01b3
        }
        var rng = SplitMix64(state: state)
        var out = items
        guard out.count > 1 else { return out }
        for i in stride(from: out.count - 1, to: 0, by: -1) {
            let j = Int(rng.next() % UInt64(i + 1))
            out.swapAt(i, j)
        }
        return out
    }

    /// Today's seed, in the local calendar.
    public static func daySeed(for date: Date = Date(), calendar: Calendar = .current) -> String {
        let c = calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", c.year ?? 0, c.month ?? 0, c.day ?? 0)
    }

    /// Movies tab: resume movies. Shows tab: resume episodes, then Next Up
    /// without the very first episode of a series. Deduplicated by id and series
    /// so at most one episode per series appears (most recently played first).
    public static func upNext(tab: LibraryTab, resume: [Item], nextUp: [Item]) -> [Item] {
        var out: [Item] = []
        var seen = Set<String>()
        var seenSeries = Set<String>()
        func push(_ item: Item) {
            if let seriesId = item.seriesId, !seriesId.isEmpty {
                guard seenSeries.insert(seriesId).inserted else { return }
            }
            if seen.insert(item.id).inserted { out.append(item) }
        }
        switch tab {
        case .movies:
            resume.filter { $0.type == .movie }.forEach(push)
        case .shows:
            resume.filter { $0.type == .episode }.forEach(push)
            nextUp.filter { $0.type == .episode && !($0.parentIndexNumber == 1 && $0.indexNumber == 1) }.forEach(push)
        }
        return out
    }

    /// One shelf per genre with at least `minimum` titles, sorted by name.
    /// Titles in a shelf are ordered by `rank("<day>|<genre>|<Id>")`, so the order holds all day
    /// and a new title takes its own spot without moving the others. A title already in the first
    /// `lead` places of `featured` or of an earlier shelf moves behind the titles
    /// not yet shown, so the first cards of stacked shelves do not repeat.
    public static func genreShelves(_ items: [Item], day: String, featured: [Item] = [], lead: Int = 6, minimum: Int = 3) -> [Shelf] {
        var buckets: [String: [Item]] = [:]
        for item in items {
            for genre in item.genres where !genre.isEmpty {
                buckets[genre, default: []].append(item)
            }
        }
        var shown = Set(featured.map(\.id))
        var shelves: [Shelf] = []
        for (genre, titles) in buckets.filter({ $0.value.count >= minimum })
            .sorted(by: { $0.key.localizedCaseInsensitiveCompare($1.key) == .orderedAscending }) {
            // Each title keeps its own spot for the day: a new title slots in, the rest keep their order.
            let shuffled = titles.map { (rank("\(day)|\(genre)|\($0.id)"), $0) }
                .sorted { ($0.0, $0.1.id) < ($1.0, $1.1.id) }
                .map(\.1)
            let ordered = shuffled.filter { !shown.contains($0.id) } + shuffled.filter { shown.contains($0.id) }
            shown.formUnion(ordered.prefix(lead).map(\.id))
            shelves.append(Shelf(title: genre, items: ordered))
        }
        return shelves
    }

    /// Folders are never titles, except a series.
    public static func titles(_ items: [Item]) -> [Item] {
        items.filter { !$0.isFolder || $0.type == .series }
    }

    /// A–Z jump row labels: All, #, A…Z.
    public static let letters: [String] = ["All", "#"] + (65...90).map { String(UnicodeScalar($0)!) }
}

struct SplitMix64 {
    var state: UInt64

    mutating func next() -> UInt64 {
        state &+= 0x9e37_79b9_7f4a_7c15
        var z = state
        z = (z ^ (z >> 30)) &* 0xbf58_476d_1ce4_e5b9
        z = (z ^ (z >> 27)) &* 0x94d0_49bb_1331_11eb
        return z ^ (z >> 31)
    }
}
