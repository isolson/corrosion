import Foundation

/// One guide row: the channel, what airs now and what comes next.
public struct GuideRow: Hashable, Identifiable, Sendable {
    public var id: String { channel.id }
    public var channel: Item
    public var now: Item?
    public var next: Item?
    /// Precomputed channel display name (country prefix stripped once, not on every render).
    public var displayName: String

    /// Pre-parsed timestamps so rendering and periodic progress ticks never re-parse RFC 3339 strings.
    let nowStart: Date?
    let nowEnd: Date?
    let nextStart: Date?

    public init(channel: Item, now: Item?, next: Item?) {
        self.channel = channel
        self.now = now
        self.next = next
        self.displayName = GuideGrid.displayName(channel.name)
        self.nowStart = Format.date(now?.startDate)
        self.nowEnd = Format.date(now?.endDate)
        self.nextStart = Format.date(next?.startDate)
    }

    init(channel: Item, now: Item?, next: Item?, nowStart: Date?, nowEnd: Date?, nextStart: Date?) {
        self.channel = channel
        self.now = now
        self.next = next
        self.displayName = GuideGrid.displayName(channel.name)
        self.nowStart = nowStart
        self.nowEnd = nowEnd
        self.nextStart = nextStart
    }

    /// Elapsed fraction of the current programme at `date`.
    public func progress(at date: Date) -> Double {
        guard let start = nowStart, let end = nowEnd, end > start else { return 0 }
        return min(1, max(0, date.timeIntervalSince(start) / end.timeIntervalSince(start)))
    }

    /// "Next · 8:30 PM · Late Edition".
    public var nextLine: String? {
        guard let next, let start = nextStart else { return nil }
        return "Next · \(Format.time(start)) · \(next.name)"
    }

    /// "8:00 – 9:00 PM".
    public var nowSpan: String? {
        guard let start = nowStart, let end = nowEnd else { return nil }
        return "\(Format.time(start)) – \(Format.time(end))"
    }
}

public enum GuideComposer {
    private struct TimedProgram {
        let item: Item
        let start: Date?
        let end: Date?
    }

    /// Channels sorted by number, each with its airing and following programme.
    /// Groups programs by `channelId` and parses timestamps once: O(C log C + A + U).
    public static func rows(channels: [Item], airing: [Item], upcoming: [Item], at date: Date = Date()) -> [GuideRow] {
        var airingByChannel: [String: [TimedProgram]] = [:]
        airingByChannel.reserveCapacity(channels.count)
        for program in airing {
            guard let chId = program.channelId else { continue }
            airingByChannel[chId, default: []].append(
                TimedProgram(item: program, start: Format.date(program.startDate), end: Format.date(program.endDate))
            )
        }

        var upcomingByChannel: [String: [TimedProgram]] = [:]
        upcomingByChannel.reserveCapacity(channels.count)
        for program in upcoming {
            guard let chId = program.channelId else { continue }
            upcomingByChannel[chId, default: []].append(
                TimedProgram(item: program, start: Format.date(program.startDate), end: Format.date(program.endDate))
            )
        }

        let sorted = channels.sorted { numeric($0.number) < numeric($1.number) }
        return sorted.map { channel in
            let current = airingByChannel[channel.id]?.first { program in
                (program.start.map { $0 <= date } ?? true) && (program.end.map { $0 > date } ?? true)
            }
            let threshold = current?.end ?? date
            var bestNext: TimedProgram?
            if let candidates = upcomingByChannel[channel.id] {
                for candidate in candidates {
                    guard candidate.item.id != current?.item.id,
                          let start = candidate.start,
                          start >= threshold else { continue }
                    if let existingStart = bestNext?.start {
                        if start < existingStart { bestNext = candidate }
                    } else {
                        bestNext = candidate
                    }
                }
            }
            return GuideRow(
                channel: channel,
                now: current?.item,
                next: bestNext?.item,
                nowStart: current?.start,
                nowEnd: current?.end,
                nextStart: bestNext?.start
            )
        }
    }

    /// Up and down wrap around the channel list.
    public static func neighbor(of channelId: String, in channels: [Item], step: Int) -> Item? {
        guard !channels.isEmpty else { return nil }
        guard let i = channels.firstIndex(where: { $0.id == channelId }) else { return channels.first }
        let n = channels.count
        return channels[((i + step) % n + n) % n]
    }

    /// Distinct M3U groups in channel order, from each channel's first non-empty tag.
    /// Empty when fewer than two groups exist, so a flat playlist shows no category pills.
    public static func groups(in rows: [GuideRow]) -> [String] {
        var seen = Set<String>()
        var groups: [String] = []
        for row in rows {
            guard let group = primaryGroup(of: row.channel), seen.insert(groupKey(group)).inserted else { continue }
            groups.append(group)
        }
        return groups.count >= 2 ? groups : []
    }

    /// Use the current pill's spelling after a refresh, or select All if the group disappeared.
    public static func selectedGroup(_ selection: String?, in groups: [String]) -> String? {
        guard let selection else { return nil }
        let key = groupKey(selection)
        return groups.first { groupKey($0) == key }
    }

    private static func groupKey(_ name: String) -> String {
        name.folding(options: .caseInsensitive, locale: nil)
    }

    /// Rows in `group` (when given) whose channel name, number, current or next programme contains `query`.
    public static func filter(_ rows: [GuideRow], group: String?, query: String) -> [GuideRow] {
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard group != nil || !needle.isEmpty else { return rows }
        let selected = group.map(groupKey)
        return rows.filter { row in
            if let selected, primaryGroup(of: row.channel).map(groupKey) != selected { return false }
            guard !needle.isEmpty else { return true }
            return [row.channel.name, row.channel.number, row.now?.name, row.next?.name]
                .contains { $0?.localizedCaseInsensitiveContains(needle) == true }
        }
    }

    static func primaryGroup(of channel: Item) -> String? {
        channel.tags?.lazy.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.first { !$0.isEmpty }
    }

    /// How many upcoming programmes to request for one "next" per channel.
    public static func upcomingLimit(channelCount: Int) -> Int {
        max(8, channelCount * 4)
    }

    static func numeric(_ number: String?) -> Double {
        Double(number ?? "") ?? .greatestFiniteMagnitude
    }
}
