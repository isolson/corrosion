import Foundation

/// 100 ns ticks, the Jellyfin unit for positions and runtimes.
public typealias Ticks = Int64

public extension Ticks {
    static let perSecond: Ticks = 10_000_000
    var seconds: Double { Double(self) / Double(Ticks.perSecond) }
    init(seconds: Double) { self = Ticks(seconds * Double(Ticks.perSecond)) }
}

public enum ItemType: String, Codable, Sendable {
    case movie = "Movie"
    case series = "Series"
    case season = "Season"
    case episode = "Episode"
    case tvChannel = "TvChannel"
    case other

    public init(from decoder: Decoder) throws {
        let raw = try decoder.singleValueContainer().decode(String.self)
        self = ItemType(rawValue: raw) ?? .other
    }
}

public struct UserData: Codable, Hashable, Sendable {
    public var playbackPositionTicks: Ticks
    public var played: Bool
    public var isFavorite: Bool

    public init(playbackPositionTicks: Ticks = 0, played: Bool = false, isFavorite: Bool = false) {
        self.playbackPositionTicks = playbackPositionTicks
        self.played = played
        self.isFavorite = isFavorite
    }

    enum CodingKeys: String, CodingKey {
        case playbackPositionTicks = "PlaybackPositionTicks"
        case played = "Played"
        case isFavorite = "IsFavorite"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        playbackPositionTicks = try c.decodeIfPresent(Ticks.self, forKey: .playbackPositionTicks) ?? 0
        played = try c.decodeIfPresent(Bool.self, forKey: .played) ?? false
        isFavorite = try c.decodeIfPresent(Bool.self, forKey: .isFavorite) ?? false
    }
}

public struct MediaStream: Codable, Hashable, Sendable {
    public var index: Int
    public var type: String
    public var codec: String?
    public var language: String?
    public var displayTitle: String?
    public var isExternal: Bool
    public var isDefault: Bool
    public var isForced: Bool
    public var deliveryMethod: String?
    public var deliveryUrl: String?

    enum CodingKeys: String, CodingKey {
        case index = "Index"
        case type = "Type"
        case codec = "Codec"
        case language = "Language"
        case displayTitle = "DisplayTitle"
        case isExternal = "IsExternal"
        case isDefault = "IsDefault"
        case isForced = "IsForced"
        case deliveryMethod = "DeliveryMethod"
        case deliveryUrl = "DeliveryUrl"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        index = try c.decodeIfPresent(Int.self, forKey: .index) ?? 0
        type = try c.decodeIfPresent(String.self, forKey: .type) ?? ""
        codec = try c.decodeIfPresent(String.self, forKey: .codec)
        language = try c.decodeIfPresent(String.self, forKey: .language)
        displayTitle = try c.decodeIfPresent(String.self, forKey: .displayTitle)
        isExternal = try c.decodeIfPresent(Bool.self, forKey: .isExternal) ?? false
        isDefault = try c.decodeIfPresent(Bool.self, forKey: .isDefault) ?? false
        isForced = try c.decodeIfPresent(Bool.self, forKey: .isForced) ?? false
        deliveryMethod = try c.decodeIfPresent(String.self, forKey: .deliveryMethod)
        deliveryUrl = try c.decodeIfPresent(String.self, forKey: .deliveryUrl)
    }

    public init(index: Int, type: String, codec: String? = nil, language: String? = nil, displayTitle: String? = nil,
                isExternal: Bool = false, isDefault: Bool = false, isForced: Bool = false,
                deliveryMethod: String? = nil, deliveryUrl: String? = nil) {
        self.index = index
        self.type = type
        self.codec = codec
        self.language = language
        self.displayTitle = displayTitle
        self.isExternal = isExternal
        self.isDefault = isDefault
        self.isForced = isForced
        self.deliveryMethod = deliveryMethod
        self.deliveryUrl = deliveryUrl
    }

    /// Label for a subtitle menu.
    public var label: String {
        if let displayTitle, !displayTitle.isEmpty { return displayTitle }
        if let language, !language.isEmpty { return Locale.current.localizedString(forLanguageCode: language) ?? language }
        return "Track \(index)"
    }
}

/// A chapter mark from the file: where it starts and its title, when the file names it.
public struct Chapter: Decodable, Hashable, Sendable {
    public var startTicks: Ticks
    public var name: String?

    enum CodingKeys: String, CodingKey { case startTicks = "StartPositionTicks", name = "Name" }

    public init(startTicks: Ticks, name: String? = nil) {
        self.startTicks = startTicks
        self.name = name
    }

    /// "Chapter 3" when the file gives no title.
    public func title(index: Int) -> String {
        if let name, !name.isEmpty { return name }
        return "Chapter \(index + 1)"
    }

    /// The chapter playing at `seconds`: the last one that starts at or before it.
    public static func current(at seconds: Double, in chapters: [Chapter]) -> Int? {
        chapters.lastIndex { $0.startTicks.seconds <= seconds }
    }
}

/// A movie, series, season, episode or Live TV channel as the server sends it.
public struct Item: Decodable, Hashable, Identifiable, Sendable {
    public var id: String
    public var name: String
    public var type: ItemType
    public var overview: String?
    public var productionYear: Int?
    public var officialRating: String?
    public var runTimeTicks: Ticks?
    public var genres: [String]
    public var indexNumber: Int?
    public var parentIndexNumber: Int?
    public var parentId: String?
    public var seriesId: String?
    public var seriesName: String?
    public var seasonId: String?
    public var imageTags: [String: String]
    public var backdropImageTags: [String]
    public var parentBackdropItemId: String?
    public var parentBackdropImageTags: [String]
    public var imageBlurHashes: [String: [String: String]]
    public var userData: UserData?
    public var mediaStreams: [MediaStream]
    public var chapters: [Chapter]
    public var isFolder: Bool
    public var dateCreated: String?
    /// Live TV only.
    public var number: String?
    public var channelId: String?
    public var startDate: String?
    public var endDate: String?
    /// M3U `group-title` values for a channel; nil when the server omits them.
    public var tags: [String]?

    enum CodingKeys: String, CodingKey {
        case id = "Id", name = "Name", type = "Type", overview = "Overview", productionYear = "ProductionYear"
        case officialRating = "OfficialRating", runTimeTicks = "RunTimeTicks", genres = "Genres"
        case indexNumber = "IndexNumber", parentIndexNumber = "ParentIndexNumber", parentId = "ParentId"
        case seriesId = "SeriesId", seriesName = "SeriesName", seasonId = "SeasonId"
        case imageTags = "ImageTags", backdropImageTags = "BackdropImageTags"
        case parentBackdropItemId = "ParentBackdropItemId", parentBackdropImageTags = "ParentBackdropImageTags"
        case imageBlurHashes = "ImageBlurHashes", userData = "UserData", mediaStreams = "MediaStreams"
        case chapters = "Chapters", isFolder = "IsFolder", dateCreated = "DateCreated"
        case number = "Number", channelId = "ChannelId", startDate = "StartDate", endDate = "EndDate"
        case tags = "Tags", itemId = "ItemId"
        // Jellyfin SearchHint flat fields.
        case primaryImageTag = "PrimaryImageTag", thumbImageTag = "ThumbImageTag"
        case backdropImageTag = "BackdropImageTag", backdropImageItemId = "BackdropImageItemId"
        case series = "Series"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        // Search hints carry ItemId beside Id.
        id = try c.decodeIfPresent(String.self, forKey: .id) ?? c.decode(String.self, forKey: .itemId)
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? "Untitled"
        type = try c.decodeIfPresent(ItemType.self, forKey: .type) ?? .other
        overview = try c.decodeIfPresent(String.self, forKey: .overview)
        productionYear = try c.decodeIfPresent(Int.self, forKey: .productionYear)
        officialRating = try c.decodeIfPresent(String.self, forKey: .officialRating)
        runTimeTicks = try c.decodeIfPresent(Ticks.self, forKey: .runTimeTicks)
        genres = try c.decodeIfPresent([String].self, forKey: .genres) ?? []
        indexNumber = try c.decodeIfPresent(Int.self, forKey: .indexNumber)
        parentIndexNumber = try c.decodeIfPresent(Int.self, forKey: .parentIndexNumber)
        parentId = try c.decodeIfPresent(String.self, forKey: .parentId)
        seriesId = try c.decodeIfPresent(String.self, forKey: .seriesId)
        seriesName = try c.decodeIfPresent(String.self, forKey: .seriesName)
            ?? c.decodeIfPresent(String.self, forKey: .series)
        seasonId = try c.decodeIfPresent(String.self, forKey: .seasonId)
        var tagsMap = (try c.decodeIfPresent([String: String?].self, forKey: .imageTags) ?? [:]).compactMapValues { $0 }
        if tagsMap["Primary"] == nil, let primary = try c.decodeIfPresent(String.self, forKey: .primaryImageTag), !primary.isEmpty {
            tagsMap["Primary"] = primary
        }
        if tagsMap["Thumb"] == nil, let thumb = try c.decodeIfPresent(String.self, forKey: .thumbImageTag), !thumb.isEmpty {
            tagsMap["Thumb"] = thumb
        }
        imageTags = tagsMap
        var backdrops = try c.decodeIfPresent([String].self, forKey: .backdropImageTags) ?? []
        var pBackdropId = try c.decodeIfPresent(String.self, forKey: .parentBackdropItemId)
        var pBackdrops = try c.decodeIfPresent([String].self, forKey: .parentBackdropImageTags) ?? []
        if backdrops.isEmpty && pBackdrops.isEmpty,
           let hintBackdrop = try c.decodeIfPresent(String.self, forKey: .backdropImageTag), !hintBackdrop.isEmpty {
            let hintBackdropItem = try c.decodeIfPresent(String.self, forKey: .backdropImageItemId)
            if let hintBackdropItem, !hintBackdropItem.isEmpty, hintBackdropItem != id {
                pBackdropId = pBackdropId ?? hintBackdropItem
                pBackdrops = [hintBackdrop]
            } else {
                backdrops = [hintBackdrop]
            }
        }
        backdropImageTags = backdrops
        parentBackdropItemId = pBackdropId
        parentBackdropImageTags = pBackdrops
        let rawHashes = try c.decodeIfPresent([String: [String: String?]?].self, forKey: .imageBlurHashes) ?? [:]
        imageBlurHashes = rawHashes.compactMapValues { $0?.compactMapValues { $0 } }
        userData = try c.decodeIfPresent(UserData.self, forKey: .userData)
        mediaStreams = try c.decodeIfPresent([MediaStream].self, forKey: .mediaStreams) ?? []
        chapters = try c.decodeIfPresent([Chapter].self, forKey: .chapters) ?? []
        isFolder = try c.decodeIfPresent(Bool.self, forKey: .isFolder) ?? false
        dateCreated = try c.decodeIfPresent(String.self, forKey: .dateCreated)
        number = try c.decodeIfPresent(String.self, forKey: .number)
        channelId = try c.decodeIfPresent(String.self, forKey: .channelId)
        startDate = try c.decodeIfPresent(String.self, forKey: .startDate)
        endDate = try c.decodeIfPresent(String.self, forKey: .endDate)
        tags = try c.decodeIfPresent([String].self, forKey: .tags)
    }

    public init(id: String, name: String, type: ItemType, overview: String? = nil, productionYear: Int? = nil,
                officialRating: String? = nil, runTimeTicks: Ticks? = nil, genres: [String] = [],
                indexNumber: Int? = nil, parentIndexNumber: Int? = nil, parentId: String? = nil,
                seriesId: String? = nil, seriesName: String? = nil, seasonId: String? = nil,
                imageTags: [String: String] = [:], backdropImageTags: [String] = [],
                parentBackdropItemId: String? = nil, parentBackdropImageTags: [String] = [],
                imageBlurHashes: [String: [String: String]] = [:], userData: UserData? = nil,
                mediaStreams: [MediaStream] = [], chapters: [Chapter] = [], isFolder: Bool = false, dateCreated: String? = nil,
                number: String? = nil, channelId: String? = nil, startDate: String? = nil, endDate: String? = nil,
                tags: [String]? = nil) {
        self.id = id
        self.name = name
        self.type = type
        self.overview = overview
        self.productionYear = productionYear
        self.officialRating = officialRating
        self.runTimeTicks = runTimeTicks
        self.genres = genres
        self.indexNumber = indexNumber
        self.parentIndexNumber = parentIndexNumber
        self.parentId = parentId
        self.seriesId = seriesId
        self.seriesName = seriesName
        self.seasonId = seasonId
        self.imageTags = imageTags
        self.backdropImageTags = backdropImageTags
        self.parentBackdropItemId = parentBackdropItemId
        self.parentBackdropImageTags = parentBackdropImageTags
        self.imageBlurHashes = imageBlurHashes
        self.userData = userData
        self.mediaStreams = mediaStreams
        self.chapters = chapters
        self.isFolder = isFolder
        self.dateCreated = dateCreated
        self.number = number
        self.channelId = channelId
        self.startDate = startDate
        self.endDate = endDate
        self.tags = tags
    }

    public var positionTicks: Ticks { userData?.playbackPositionTicks ?? 0 }
    public var isInProgress: Bool { positionTicks > 0 }
    public var played: Bool { userData?.played ?? false }
    public var isFavorite: Bool { userData?.isFavorite ?? false }
    public var hasBackdrop: Bool { !backdropImageTags.isEmpty || !parentBackdropImageTags.isEmpty }
    public var hasLogo: Bool { imageTags["Logo"] != nil }

    /// Fraction watched, 0 when unknown.
    public var progress: Double {
        guard let runTimeTicks, runTimeTicks > 0 else { return 0 }
        return min(1, max(0, Double(positionTicks) / Double(runTimeTicks)))
    }

    /// "S2 E3" for an episode.
    public var episodeCode: String? {
        guard type == .episode else { return nil }
        switch (parentIndexNumber, indexNumber) {
        case let (s?, e?): return "S\(s) E\(e)"
        case let (nil, e?): return "E\(e)"
        default: return nil
        }
    }

    /// The hero and detail metadata line: "2023 · PG-13 · 1 h 58 min · Drama, Romance".
    public var metadataLine: String {
        var parts: [String] = []
        if let productionYear { parts.append(String(productionYear)) }
        if let officialRating, !officialRating.isEmpty { parts.append(officialRating) }
        if let runTimeTicks, runTimeTicks >= 60 * Ticks.perSecond { parts.append(Format.runtime(runTimeTicks)) }
        if !genres.isEmpty { parts.append(genres.prefix(3).joined(separator: ", ")) }
        return parts.joined(separator: " · ")
    }

    /// Caption under a wide row: an episode's runtime, the metadata line for anything else.
    /// Runtimes under a minute (a series reports 0) are left out.
    public var rowCaption: String? {
        if type == .episode {
            guard let runTimeTicks, runTimeTicks >= 60 * Ticks.perSecond else { return nil }
            return Format.runtime(runTimeTicks)
        }
        return metadataLine.isEmpty ? nil : metadataLine
    }

    /// Context line under an Up Next card.
    public var upNextCaption: String {
        let left = runTimeTicks.map { Format.minutesLeft(total: $0, position: positionTicks) }
        switch (episodeCode, left, isInProgress) {
        case let (code?, left?, true): return "\(code) · \(left)"
        case let (code?, _, false): return code
        case let (nil, left?, true): return "Resume · \(left)"
        default: return "Up next"
        }
    }

    public var displayTitle: String {
        if type == .episode, let seriesName { return seriesName }
        return name
    }
}

public struct ItemPage: Decodable, Sendable {
    public var items: [Item]
    public var totalRecordCount: Int

    enum CodingKeys: String, CodingKey {
        case items = "Items", searchHints = "SearchHints", totalRecordCount = "TotalRecordCount"
    }

    public init(items: [Item], totalRecordCount: Int) {
        self.items = items
        self.totalRecordCount = totalRecordCount
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        items = try c.decodeIfPresent([Item].self, forKey: .items)
            ?? c.decodeIfPresent([Item].self, forKey: .searchHints) ?? []
        totalRecordCount = try c.decodeIfPresent(Int.self, forKey: .totalRecordCount) ?? items.count
    }
}

public enum Format {
    /// "1 h 58 min", "47 min".
    public static func runtime(_ ticks: Ticks) -> String {
        let minutes = Int((ticks.seconds / 60).rounded())
        let (h, m) = (minutes / 60, minutes % 60)
        if h == 0 { return "\(m) min" }
        return m == 0 ? "\(h) h" : "\(h) h \(m) min"
    }

    public static func minutesLeft(total: Ticks, position: Ticks) -> String {
        let left = max(0, Int(((total - position).seconds / 60).rounded()))
        return "\(left) min left"
    }

    /// "1:02:03" or "12:03" for a player clock.
    public static func clock(_ seconds: Double) -> String {
        let s = max(0, Int(seconds.rounded()))
        let (h, m, sec) = (s / 3600, s % 3600 / 60, s % 60)
        return h > 0 ? String(format: "%d:%02d:%02d", h, m, sec) : String(format: "%d:%02d", m, sec)
    }

    private static let formatterLock = NSLock()
    nonisolated(unsafe) private static let iso: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f
    }()
    nonisolated(unsafe) private static let isoPlain: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime]
        return f
    }()

    /// Fast, thread-safe RFC 3339 parser (`YYYY-MM-DDTHH:MM:SS[.fff](Z|±HH:MM)`), falling back
    /// to a locked `ISO8601DateFormatter` for exotic variants.
    public static func date(_ raw: String?) -> Date? {
        guard let raw, !raw.isEmpty else { return nil }
        if let fast = parseRFC3339Fast(raw) { return fast }
        return formatterLock.withLock {
            iso.date(from: raw) ?? isoPlain.date(from: raw)
        }
    }

    public static func rfc3339(_ date: Date) -> String {
        formatterLock.withLock {
            isoPlain.string(from: date)
        }
    }

    /// "8:30 PM" in the user's locale.
    public static func time(_ date: Date) -> String {
        date.formatted(date: .omitted, time: .shortened)
    }

    private static func parseRFC3339Fast(_ raw: String) -> Date? {
        raw.utf8.withContiguousStorageIfAvailable { buf -> Date? in
            let n = buf.count
            // Minimum valid: "YYYY-MM-DDTHH:MM:SSZ" (20 bytes)
            guard n >= 20 else { return nil }
            @inline(__always) func digit(_ i: Int) -> Int? {
                let c = buf[i]
                return (c >= 48 && c <= 57) ? Int(c - 48) : nil
            }
            @inline(__always) func num2(_ i: Int) -> Int? {
                guard let a = digit(i), let b = digit(i + 1) else { return nil }
                return a * 10 + b
            }
            guard buf[4] == 45, buf[7] == 45, (buf[10] == 84 || buf[10] == 116 || buf[10] == 32),
                  buf[13] == 58, buf[16] == 58,
                  let y1 = num2(0), let y2 = num2(2),
                  let month = num2(5), let day = num2(8),
                  let hour = num2(11), let minute = num2(14), let second = num2(17) else {
                return nil
            }
            let year = y1 * 100 + y2
            guard (1...12).contains(month), (1...31).contains(day),
                  (0...23).contains(hour), (0...59).contains(minute), (0...60).contains(second) else {
                return nil
            }
            var idx = 19
            var frac = 0.0
            if idx < n, buf[idx] == 46 {
                idx += 1
                var scale = 0.1
                var digits = 0
                while idx < n, let d = digit(idx) {
                    frac += Double(d) * scale
                    scale *= 0.1
                    digits += 1
                    idx += 1
                }
                guard digits > 0 else { return nil }
            }
            var tzOffset = 0
            guard idx < n else { return nil }
            let tz = buf[idx]
            if tz == 90 || tz == 122 { // 'Z' / 'z'
                guard idx + 1 == n else { return nil }
            } else if tz == 43 || tz == 45 { // '+' / '-'
                let sign = tz == 43 ? 1 : -1
                guard idx + 6 == n, buf[idx + 3] == 58,
                      let tzH = num2(idx + 1), let tzM = num2(idx + 4),
                      tzH <= 23, tzM <= 59 else { return nil }
                tzOffset = sign * (tzH * 3600 + tzM * 60)
            } else {
                return nil
            }
            // Howard Hinnant's civil-from-days algorithm (exact proleptic Gregorian days since 1970-01-01).
            let y = year - (month <= 2 ? 1 : 0)
            let era = (y >= 0 ? y : y - 399) / 400
            let yoe = y - era * 400
            let doy = (153 * (month + (month > 2 ? -3 : 9)) + 2) / 5 + day - 1
            let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
            let days = era * 146_097 + doe - 719_468
            let secs = Double(days) * 86_400.0 + Double(hour * 3600 + minute * 60 + second - tzOffset) + frac
            return Date(timeIntervalSince1970: secs)
        } ?? nil
    }
}
