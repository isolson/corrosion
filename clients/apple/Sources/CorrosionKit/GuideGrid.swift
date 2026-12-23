import Foundation

/// One block in a guide grid row, clipped to the window. `program` is nil for a gap without guide data.
public struct GuideGridCell: Hashable, Identifiable, Sendable {
    public var id: String
    public var program: Item?
    public var start: Date
    public var end: Date
    /// The programme started before the window; the grid shows it cut at the left edge.
    public var continued: Bool
    /// Pre-parsed programme boundaries and start-time label so tvOS focus moves never re-parse or re-format dates.
    public var programStart: Date?
    public var programEnd: Date?
    public var startLabel: String?

    public init(id: String, program: Item?, start: Date, end: Date, continued: Bool,
                programStart: Date? = nil, programEnd: Date? = nil, startLabel: String? = nil) {
        self.id = id
        self.program = program
        self.start = start
        self.end = end
        self.continued = continued
        self.programStart = programStart
        self.programEnd = programEnd
        self.startLabel = startLabel
    }

    public var minutes: Double { end.timeIntervalSince(start) / 60 }

    /// On now at `date`.
    public func isAiring(at date: Date) -> Bool {
        guard program != nil else { return false }
        let s = programStart ?? Format.date(program?.startDate) ?? start
        let e = programEnd ?? Format.date(program?.endDate) ?? end
        return s <= date && date < e
    }
}

public struct GuideGridRow: Hashable, Identifiable, Sendable {
    public var id: String { channel.id }
    public var channel: Item
    /// Precomputed channel display name (country prefix stripped once, not on every focus move).
    public var displayName: String
    public var cells: [GuideGridCell]

    public init(channel: Item, cells: [GuideGridCell], displayName: String? = nil) {
        self.channel = channel
        self.displayName = displayName ?? GuideGrid.displayName(channel.name)
        self.cells = cells
    }
}

/// The classic time grid: channels down, half-hour slots across.
public enum GuideGrid {
    public static let slot: TimeInterval = 30 * 60

    /// The half hour at or before `date`.
    public static func slotStart(_ date: Date) -> Date {
        Date(timeIntervalSince1970: (date.timeIntervalSince1970 / slot).rounded(.down) * slot)
    }

    /// `count` slot starts from `start`.
    public static func slots(from start: Date, count: Int) -> [Date] {
        (0..<max(0, count)).map { start.addingTimeInterval(Double($0) * slot) }
    }

    /// One row per channel in the given order. Programmes are clipped to [start, end);
    /// overlaps are cut at the earlier programme's end; holes become gap cells,
    /// so every row covers the whole window and focus can move along it.
    public static func rows(channels: [Item], programs: [Item], from start: Date, to end: Date) -> [GuideGridRow] {
        var byChannel: [String: [(item: Item, start: Date, end: Date)]] = [:]
        for program in programs {
            guard let channelId = program.channelId,
                  let s = Format.date(program.startDate), let e = Format.date(program.endDate),
                  e > start, s < end, e > s else { continue }
            byChannel[channelId, default: []].append((program, s, e))
        }
        return channels.map { channel in
            let timed = (byChannel[channel.id] ?? []).sorted { ($0.start, $0.end) < ($1.start, $1.end) }
            var cells: [GuideGridCell] = []
            var cursor = start
            func gap(until stop: Date) {
                guard stop > cursor else { return }
                cells.append(GuideGridCell(id: "\(channel.id)|gap|\(Int(cursor.timeIntervalSince1970))", program: nil,
                                      start: cursor, end: stop, continued: false))
                cursor = stop
            }
            for entry in timed {
                let s = max(entry.start, cursor)
                let e = min(entry.end, end)
                guard e > s else { continue }
                gap(until: s)
                cells.append(GuideGridCell(id: "\(channel.id)|\(entry.item.id)|\(Int(s.timeIntervalSince1970))", program: entry.item,
                                      start: s, end: e, continued: entry.start < s,
                                      programStart: entry.start, programEnd: entry.end,
                                      startLabel: Format.time(entry.start)))
                cursor = e
            }
            gap(until: end)
            return GuideGridRow(channel: channel, cells: cells, displayName: displayName(channel.name))
        }
    }

    /// The cell in `row` that covers `date`, else the last cell.
    public static func cell(in row: GuideGridRow, at date: Date) -> GuideGridCell? {
        row.cells.first { $0.start <= date && date < $0.end } ?? row.cells.last
    }

    /// "ESPN" for "US: ESPN". Drops a leading two- or three-letter country tag
    /// followed by ":" or "|", which IPTV playlists put on every channel.
    public static func displayName(_ name: String) -> String {
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        guard let match = trimmed.firstMatch(of: /^[A-Z]{2,3}\s*[:|]\s*/) else { return trimmed }
        let rest = trimmed[match.range.upperBound...]
        return rest.isEmpty ? trimmed : String(rest)
    }
}
