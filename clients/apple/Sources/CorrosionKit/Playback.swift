import Foundation

public struct DirectPlayProfile: Codable, Hashable, Sendable {
    public var type = "Video"
    public var container: String
    public var videoCodec: String
    public var audioCodec: String

    enum CodingKeys: String, CodingKey {
        case type = "Type", container = "Container", videoCodec = "VideoCodec", audioCodec = "AudioCodec"
    }

    public init(container: String, videoCodec: String, audioCodec: String) {
        self.container = container
        self.videoCodec = videoCodec
        self.audioCodec = audioCodec
    }
}

public struct TranscodingProfile: Codable, Hashable, Sendable {
    public var type = "Video"
    public var container: String
    public var videoCodec: String
    public var audioCodec: String
    public var streamProtocol: String
    public var context = "Streaming"
    public var breakOnNonKeyFrames = true

    enum CodingKeys: String, CodingKey {
        case type = "Type", container = "Container", videoCodec = "VideoCodec", audioCodec = "AudioCodec"
        case streamProtocol = "Protocol", context = "Context", breakOnNonKeyFrames = "BreakOnNonKeyFrames"
    }

    public init(container: String, videoCodec: String, audioCodec: String, streamProtocol: String = "hls",
                context: String = "Streaming", breakOnNonKeyFrames: Bool = true) {
        self.container = container
        self.videoCodec = videoCodec
        self.audioCodec = audioCodec
        self.streamProtocol = streamProtocol
        self.context = context
        self.breakOnNonKeyFrames = breakOnNonKeyFrames
    }
}

public struct SubtitleProfile: Codable, Hashable, Sendable {
    public var format: String
    public var method: String

    enum CodingKeys: String, CodingKey {
        case format = "Format", method = "Method"
    }

    public init(format: String, method: String = "External") {
        self.format = format
        self.method = method
    }
}

/// What this device plays directly and, when connected to a Jellyfin server, how it
/// accepts HLS remux/transcode and external WebVTT subtitles. Corrosion ignores
/// `TranscodingProfiles` and `SubtitleProfiles` and checks only `DirectPlayProfiles`.
public struct DeviceProfile: Codable, Hashable, Sendable {
    public var name: String
    public var maxStreamingBitrate: Int?
    public var directPlayProfiles: [DirectPlayProfile]
    public var transcodingProfiles: [TranscodingProfile]
    public var subtitleProfiles: [SubtitleProfile]

    enum CodingKeys: String, CodingKey {
        case name = "Name", maxStreamingBitrate = "MaxStreamingBitrate"
        case directPlayProfiles = "DirectPlayProfiles", transcodingProfiles = "TranscodingProfiles"
        case subtitleProfiles = "SubtitleProfiles"
    }

    public init(name: String, maxStreamingBitrate: Int? = 120_000_000,
                directPlayProfiles: [DirectPlayProfile],
                transcodingProfiles: [TranscodingProfile] = [],
                subtitleProfiles: [SubtitleProfile] = []) {
        self.name = name
        self.maxStreamingBitrate = maxStreamingBitrate
        self.directPlayProfiles = directPlayProfiles
        self.transcodingProfiles = transcodingProfiles
        self.subtitleProfiles = subtitleProfiles
    }

    /// AVFoundation: MP4 family for direct play, HLS TS when a Jellyfin server remuxes/transcodes,
    /// and external WebVTT for text subtitles. The trailing empty audio codec admits silent files.
    public static let apple = DeviceProfile(
        name: "Corrosion Apple",
        directPlayProfiles: [
            DirectPlayProfile(container: "mp4,m4v,mov", videoCodec: "h264,hevc", audioCodec: "aac,ac3,eac3,alac,flac,mp3,")
        ],
        transcodingProfiles: [
            TranscodingProfile(container: "ts", videoCodec: "h264,hevc", audioCodec: "aac,ac3,eac3,mp3", streamProtocol: "hls")
        ],
        subtitleProfiles: [
            SubtitleProfile(format: "vtt", method: "External")
        ]
    )
}

public struct PlaybackInfoRequest: Encodable, Sendable {
    public var deviceProfile: DeviceProfile
    public var startTimeTicks: Ticks?
    public var autoOpenLiveStream: Bool
    public var enableDirectPlay: Bool
    public var enableDirectStream: Bool
    public var enableTranscoding: Bool
    public var allowVideoStreamCopy: Bool
    public var allowAudioStreamCopy: Bool
    public var maxStreamingBitrate: Int?

    enum CodingKeys: String, CodingKey {
        case deviceProfile = "DeviceProfile", startTimeTicks = "StartTimeTicks"
        case autoOpenLiveStream = "AutoOpenLiveStream"
        case enableDirectPlay = "EnableDirectPlay", enableDirectStream = "EnableDirectStream"
        case enableTranscoding = "EnableTranscoding"
        case allowVideoStreamCopy = "AllowVideoStreamCopy", allowAudioStreamCopy = "AllowAudioStreamCopy"
        case maxStreamingBitrate = "MaxStreamingBitrate"
    }

    public init(deviceProfile: DeviceProfile, startTimeTicks: Ticks? = nil, autoOpenLiveStream: Bool = true,
                enableDirectPlay: Bool = true, enableDirectStream: Bool = true, enableTranscoding: Bool = true,
                allowVideoStreamCopy: Bool = true, allowAudioStreamCopy: Bool = true,
                maxStreamingBitrate: Int? = 120_000_000) {
        self.deviceProfile = deviceProfile
        self.startTimeTicks = startTimeTicks
        self.autoOpenLiveStream = autoOpenLiveStream
        self.enableDirectPlay = enableDirectPlay
        self.enableDirectStream = enableDirectStream
        self.enableTranscoding = enableTranscoding
        self.allowVideoStreamCopy = allowVideoStreamCopy
        self.allowAudioStreamCopy = allowAudioStreamCopy
        self.maxStreamingBitrate = maxStreamingBitrate
    }
}

public struct MediaSource: Decodable, Hashable, Sendable {
    public var id: String?
    public var name: String?
    public var bitrate: Int64?
    public var container: String?
    public var directStreamUrl: String?
    public var transcodingUrl: String?
    public var transcodingSubProtocol: String?
    public var supportsDirectPlay: Bool?
    public var supportsDirectStream: Bool?
    public var supportsTranscoding: Bool?
    public var path: String?
    public var liveStreamId: String?
    public var mediaStreams: [MediaStream]

    enum CodingKeys: String, CodingKey {
        case id = "Id", name = "Name", bitrate = "Bitrate", container = "Container", directStreamUrl = "DirectStreamUrl"
        case transcodingUrl = "TranscodingUrl", transcodingSubProtocol = "TranscodingSubProtocol"
        case supportsDirectPlay = "SupportsDirectPlay", supportsDirectStream = "SupportsDirectStream"
        case supportsTranscoding = "SupportsTranscoding"
        case path = "Path", liveStreamId = "LiveStreamId", mediaStreams = "MediaStreams"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decodeIfPresent(String.self, forKey: .id)
        name = try c.decodeIfPresent(String.self, forKey: .name)
        bitrate = try c.decodeIfPresent(Int64.self, forKey: .bitrate)
        container = try c.decodeIfPresent(String.self, forKey: .container)
        directStreamUrl = try c.decodeIfPresent(String.self, forKey: .directStreamUrl)
        transcodingUrl = try c.decodeIfPresent(String.self, forKey: .transcodingUrl)
        transcodingSubProtocol = try c.decodeIfPresent(String.self, forKey: .transcodingSubProtocol)
        supportsDirectPlay = try c.decodeIfPresent(Bool.self, forKey: .supportsDirectPlay)
        supportsDirectStream = try c.decodeIfPresent(Bool.self, forKey: .supportsDirectStream)
        supportsTranscoding = try c.decodeIfPresent(Bool.self, forKey: .supportsTranscoding)
        path = try c.decodeIfPresent(String.self, forKey: .path)
        liveStreamId = try c.decodeIfPresent(String.self, forKey: .liveStreamId)
        mediaStreams = try c.decodeIfPresent([MediaStream].self, forKey: .mediaStreams) ?? []
    }
}

public struct PlaybackInfoResponse: Decodable, Sendable {
    public var mediaSources: [MediaSource]
    public var playSessionId: String?
    public var errorCode: String?

    enum CodingKeys: String, CodingKey {
        case mediaSources = "MediaSources", playSessionId = "PlaySessionId", errorCode = "ErrorCode"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        mediaSources = try c.decodeIfPresent([MediaSource].self, forKey: .mediaSources) ?? []
        playSessionId = try c.decodeIfPresent(String.self, forKey: .playSessionId)
        errorCode = try c.decodeIfPresent(String.self, forKey: .errorCode)
    }
}

/// One playable version returned by `PlaybackInfo`, ordered highest bitrate first.
public struct StreamVariant: Hashable, Identifiable, Sendable {
    public var id: String
    public var label: String
    public var bitrate: Int64?
    public var url: URL
    public var subtitles: [SubtitleTrack]
    public var hasVideo: Bool
    public var hasAudio: Bool

    public init(id: String, label: String, bitrate: Int64? = nil, url: URL, subtitles: [SubtitleTrack] = [],
                hasVideo: Bool = true, hasAudio: Bool = true) {
        self.id = id
        self.label = label
        self.bitrate = bitrate
        self.url = url
        self.subtitles = subtitles
        self.hasVideo = hasVideo
        self.hasAudio = hasAudio
    }
}

/// Everything the player needs for one VOD title.
public struct Presentation: Hashable, Sendable {
    public var item: Item
    public var url: URL
    public var startTicks: Ticks
    public var playSessionId: String?
    public var mediaSourceId: String?
    public var subtitles: [SubtitleTrack]
    public var variants: [StreamVariant]

    public init(item: Item, url: URL, startTicks: Ticks, playSessionId: String?, mediaSourceId: String?,
                subtitles: [SubtitleTrack], variants: [StreamVariant] = []) {
        self.item = item
        self.url = url
        self.startTicks = startTicks
        self.playSessionId = playSessionId
        self.mediaSourceId = mediaSourceId
        self.subtitles = subtitles
        self.variants = variants
    }
}

public extension Presentation {
    /// The external track whose stream language matches an ISO 639 code.
    func preferredSubtitle(language: String) -> SubtitleTrack? {
        let code = language.lowercased()
        let streams = item.mediaStreams.filter { ($0.language ?? "").lowercased() == code }
        return subtitles.first { track in streams.contains { $0.index == track.id } }
    }

    /// Next lower-bitrate variant after `currentId` that has not already failed decode.
    func nextFallback(after currentId: String?, excluding failed: Set<String>) -> StreamVariant? {
        guard variants.count > 1 else { return nil }
        let start = currentId.flatMap { id in variants.firstIndex { $0.id == id } }.map { $0 + 1 } ?? 1
        guard start < variants.count else { return nil }
        return variants[start...].first { !failed.contains($0.id) }
    }
}

public struct SubtitleTrack: Hashable, Identifiable, Sendable {
    public var id: Int
    public var label: String
    public var url: URL

    public init(id: Int, label: String, url: URL) {
        self.id = id
        self.label = label
        self.url = url
    }
}

/// A tuned Live TV channel: the lease and its HLS playlist.
public struct LiveTune: Hashable, Sendable {
    public var channel: Item
    public var leaseId: String
    public var url: URL
    public var playSessionId: String?

    public init(channel: Item, leaseId: String, url: URL, playSessionId: String?) {
        self.channel = channel
        self.leaseId = leaseId
        self.url = url
        self.playSessionId = playSessionId
    }
}

/// A sharper feed of the channel a lease plays, named for example `1080p60`.
public struct LiveUpgrade: Hashable, Sendable {
    public var name: String
    public var openToken: String
}

struct LiveUpgradeResponse: Decodable {
    var name: String?
    var openToken: String?

    enum CodingKeys: String, CodingKey { case name = "Name", openToken = "OpenToken" }
}

struct LiveOpenRequest: Encodable {
    var openToken: String

    enum CodingKeys: String, CodingKey { case openToken = "OpenToken" }
}

struct LiveOpenResponse: Decodable {
    var mediaSource: MediaSource

    enum CodingKeys: String, CodingKey { case mediaSource = "MediaSource" }
}

public struct PlaybackReport: Encodable, Hashable, Sendable {
    public var itemId: String
    public var positionTicks: Ticks
    public var playSessionId: String?
    public var mediaSourceId: String?
    public var isPaused: Bool
    public var liveStreamId: String?

    enum CodingKeys: String, CodingKey {
        case itemId = "ItemId", positionTicks = "PositionTicks", playSessionId = "PlaySessionId"
        case mediaSourceId = "MediaSourceId", isPaused = "IsPaused", liveStreamId = "LiveStreamId"
    }

    public init(itemId: String, positionTicks: Ticks, playSessionId: String? = nil, mediaSourceId: String? = nil,
                isPaused: Bool = false, liveStreamId: String? = nil) {
        self.itemId = itemId
        self.positionTicks = positionTicks
        self.playSessionId = playSessionId
        self.mediaSourceId = mediaSourceId
        self.isPaused = isPaused
        self.liveStreamId = liveStreamId
    }
}

/// Decides when a periodic progress report is due. Pure, so it is testable.
public struct ReportSchedule: Sendable {
    public var interval: TimeInterval
    public private(set) var lastReport: Date?

    public init(interval: TimeInterval = 15, startedAt: Date? = nil) {
        self.interval = interval
        lastReport = startedAt
    }

    public mutating func shouldReport(at now: Date, force: Bool = false) -> Bool {
        if force || lastReport.map({ now.timeIntervalSince($0) >= interval }) ?? true {
            lastReport = now
            return true
        }
        return false
    }
}

/// Picks the next episode after `current` in series order.
public enum EpisodeOrder {
    public static func sorted(_ episodes: [Item]) -> [Item] {
        episodes.sorted { a, b in
            let sa = a.parentIndexNumber ?? Int.max, sb = b.parentIndexNumber ?? Int.max
            if sa != sb { return sa < sb }
            let ea = a.indexNumber ?? Int.max, eb = b.indexNumber ?? Int.max
            if ea != eb { return ea < eb }
            return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
        }
    }

    public static func next(after current: Item, in episodes: [Item]) -> Item? {
        let ordered = sorted(episodes.filter { $0.type == .episode })
        guard let i = ordered.firstIndex(where: { $0.id == current.id }) else { return nil }
        let candidate = ordered.dropFirst(i + 1).first
        // Never loop back or jump series.
        guard let candidate, candidate.id != current.id, candidate.seriesId == current.seriesId else { return nil }
        return candidate
    }

    /// Which episode "Play" on a series starts: resume, else Next Up, else the
    /// first regular episode. Specials (season 0) only when nothing else exists.
    public static func entryPoint(seriesId: String, resume: [Item], nextUp: [Item], episodes: [Item]) -> Item? {
        let ordered = sorted(episodes)
        return resume.first { $0.seriesId == seriesId }
            ?? nextUp.first { $0.seriesId == seriesId }
            ?? ordered.first { ($0.parentIndexNumber ?? 1) >= 1 }
            ?? ordered.first
    }
}

/// When the next episode's card comes up over the credits, and how long it counts down.
public enum UpNextCue {
    /// Lead before the end when the file has no credits chapter.
    public static let lead: Double = 20
    public static let countdown: Double = 15

    /// The start of a credits chapter in the last quarter, else `lead` seconds before the end.
    public static func start(duration: Double, chapters: [Chapter]) -> Double? {
        guard duration.isFinite, duration > 0 else { return nil }
        let credits = chapters.first { chapter in
            let name = chapter.name?.lowercased() ?? ""
            let at = chapter.startTicks.seconds
            // The last quarter keeps "Opening Credits" out.
            return (name.contains("credit") || name.contains("outro")) && at >= duration * 0.75 && at < duration - 5
        }
        return credits?.startTicks.seconds ?? max(0, duration - lead)
    }

    /// Seconds to count down from `position`: `countdown`, cut short by the end of the episode.
    public static func seconds(position: Double, duration: Double) -> Double {
        max(1, min(countdown, duration - position))
    }
}

/// What the system player shows for a title: the line above the timeline and the Info tab.
public struct PlayerInfo: Equatable, Sendable {
    public var title: String
    /// "S2 E3 · Undertow" for an episode, "2023 · PG-13" for anything else.
    public var subtitle: String?
    public var description: String?
    public var rating: String?
    public var genre: String?

    public init(item: Item) {
        title = item.displayTitle
        let parts: [String] = item.type == .episode
            ? [item.episodeCode, item.name].compactMap { $0 }
            : [item.productionYear.map(String.init), item.officialRating].compactMap { $0 }.filter { !$0.isEmpty }
        subtitle = parts.isEmpty ? nil : parts.joined(separator: " · ")
        description = item.overview.flatMap { $0.isEmpty ? nil : $0 }
        rating = item.officialRating.flatMap { $0.isEmpty ? nil : $0 }
        genre = item.genres.isEmpty ? nil : item.genres.prefix(3).joined(separator: ", ")
    }
}
