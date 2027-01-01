import Foundation

/// Typed access to the Corrosion server. Immutable: sign-in returns a new
/// client that carries the token.
public final class CorrosionClient: Sendable {
    public let baseURL: URL
    public let identity: ClientIdentity
    public let token: String?
    let transport: Transport

    public init(baseURL: URL, identity: ClientIdentity, token: String? = nil, transport: Transport = URLSessionTransport()) {
        self.baseURL = baseURL
        self.identity = identity
        self.token = token
        self.transport = transport
    }

    public func with(token: String) -> CorrosionClient {
        CorrosionClient(baseURL: baseURL, identity: identity, token: token, transport: transport)
    }

    public var host: String { baseURL.host ?? baseURL.absoluteString }

    /// Normalized base path (e.g. `"/jellyfin"` or `""`), with no trailing slash.
    private var basePathPrefix: String {
        let p = baseURL.path
        let trimmed = p.hasSuffix("/") ? String(p.dropLast()) : p
        return trimmed == "/" ? "" : trimmed
    }

    /// The page a phone opens to approve this device's code, port and base path included.
    public var connectAddress: String {
        var c = URLComponents()
        c.scheme = baseURL.scheme
        c.host = baseURL.host
        c.port = baseURL.port
        c.path = basePathPrefix
        c.fragment = "/connect"
        return c.string ?? "\(baseURL.absoluteString)/#/connect"
    }

    /// The approval page with `code` filled in, for a browser sheet on this device where the person
    /// signs in with a passkey. `return=corrosion` asks the page to finish at `corrosion://connected`.
    /// Nil for http: passkeys need HTTPS with a trusted certificate.
    public func approvalURL(code: String) -> URL? {
        guard baseURL.scheme?.lowercased() == "https" else { return nil }
        var c = URLComponents()
        c.scheme = "https"
        c.host = baseURL.host
        c.port = baseURL.port
        c.path = basePathPrefix
        c.fragment = "/connect?code=\(code)&return=corrosion"
        return c.url
    }

    // MARK: Sign-in

    public func publicInfo() async throws -> PublicInfo {
        try await get("System/Info/Public")
    }

    public func quickConnectEnabled() async throws -> Bool {
        try await get("QuickConnect/Enabled")
    }

    public func me() async throws -> User {
        try await get("Users/Me")
    }

    public func quickConnectInitiate() async throws -> QuickConnectStart {
        try await send("QuickConnect/Initiate", method: "POST")
    }

    public func quickConnectStatus(secret: String) async throws -> QuickConnectStatus {
        try await get("QuickConnect/Connect", query: ["secret": secret])
    }

    public func authenticateWithQuickConnect(secret: String) async throws -> AuthResult {
        try await send("Users/AuthenticateWithQuickConnect", method: "POST", body: ["Secret": secret])
    }

    public func authenticateByName(username: String, password: String) async throws -> AuthResult {
        try await send("Users/AuthenticateByName", method: "POST", body: ["Username": username, "Pw": password])
    }

    /// Starts a Corrosion passkey login ceremony. Pass nil `username` for discoverable (usernameless) passkeys.
    public func passkeyLoginStart(username: String? = nil) async throws -> PasskeyLoginStart {
        let body: [String: String] = username.map { ["Username": $0] } ?? [:]
        return try await send("auth/passkey/login", method: "POST", body: body)
    }

    /// Completes a Corrosion passkey login and exchanges it for a native bearer token.
    public func passkeyLoginFinish(_ assertion: PasskeyAssertion) async throws -> AuthResult {
        try await send("auth/passkey/finish", method: "POST", body: assertion)
    }

    // MARK: Catalog

    /// Extra item fields Jellyfin omits from list endpoints unless requested (Corrosion ignores `Fields`).
    private static let catalogFields = "Overview,Genres,DateCreated"

    public func items(type: ItemType? = nil, sortBy: String = "SortName", descending: Bool = false,
                      startIndex: Int = 0, limit: Int = 60, nameStartsWith: String? = nil, nameLessThan: String? = nil,
                      genreIds: [String] = [], favoritesOnly: Bool = false, seed: String? = nil) async throws -> ItemPage {
        var q: [String: String] = [
            "Recursive": "true", "SortBy": sortBy, "SortOrder": descending ? "Descending" : "Ascending",
            "StartIndex": String(startIndex), "Limit": String(limit), "Fields": Self.catalogFields,
        ]
        if let type { q["IncludeItemTypes"] = type.rawValue }
        if let nameStartsWith { q["NameStartsWith"] = nameStartsWith }
        if let nameLessThan { q["NameLessThan"] = nameLessThan }
        if !genreIds.isEmpty { q["GenreIds"] = genreIds.joined(separator: ",") }
        if favoritesOnly { q["IsFavorite"] = "true" }
        // With SortBy=Random, the same seed returns the same order; older servers ignore it.
        if let seed { q["Seed"] = seed }
        return try await get("Items", query: q)
    }

    public func latest(type: ItemType, limit: Int = 20) async throws -> [Item] {
        try await get("Items/Latest", query: [
            "IncludeItemTypes": type.rawValue, "Limit": String(limit), "Fields": Self.catalogFields,
        ])
    }

    public func latestTitles(limit: Int = 20) async throws -> [Item] {
        try await get("Items/Latest", query: [
            "IncludeItemTypes": "Movie,Series", "GroupItems": "true", "Limit": String(limit), "Fields": Self.catalogFields,
        ])
    }

    public func resume() async throws -> [Item] {
        let page: ItemPage = try await get("UserItems/Resume", query: ["Fields": Self.catalogFields])
        return page.items
    }

    public func nextUp() async throws -> [Item] {
        let page: ItemPage = try await get("Shows/NextUp", query: ["Fields": Self.catalogFields])
        return page.items
    }

    public func item(_ id: String) async throws -> Item {
        try await get("Items/\(id)")
    }

    public func seasons(seriesId: String) async throws -> [Item] {
        let page: ItemPage = try await get("Shows/\(seriesId)/Seasons")
        return page.items
    }

    public func episodes(seriesId: String) async throws -> [Item] {
        let page: ItemPage = try await get("Shows/\(seriesId)/Episodes", query: ["Fields": Self.catalogFields])
        return page.items
    }

    public func similar(_ id: String) async throws -> [Item] {
        let page: ItemPage = try await get("Items/\(id)/Similar", query: ["Limit": "12", "Fields": Self.catalogFields])
        return page.items
    }

    public func searchHints(_ term: String, limit: Int = 36) async throws -> [Item] {
        let page: ItemPage = try await get("Search/Hints", query: ["SearchTerm": term, "Limit": String(limit)])
        return page.items
    }

    public func setPlayed(_ played: Bool, itemId: String, userId: String) async throws {
        let method = played ? "POST" : "DELETE"
        do {
            try await sendEmpty("UserPlayedItems/\(itemId)", method: method)
        } catch CorrosionError.notFound {
            try await sendEmpty("Users/\(userId)/PlayedItems/\(itemId)", method: method)
        }
    }

    public func setFavorite(_ favorite: Bool, itemId: String, userId: String) async throws {
        let method = favorite ? "POST" : "DELETE"
        do {
            try await sendEmpty("UserFavoriteItems/\(itemId)", method: method)
        } catch CorrosionError.notFound {
            try await sendEmpty("Users/\(userId)/FavoriteItems/\(itemId)", method: method)
        }
    }

    public func refreshLibrary() async throws {
        try await sendEmpty("Library/Refresh", method: "POST")
    }

    public func refreshLiveTv() async throws {
        do {
            try await sendEmpty("LiveTv/Refresh", method: "POST")
        } catch CorrosionError.notFound {
            let tasks: [ScheduledTask] = try await get("ScheduledTasks")
            guard let guide = tasks.first(where: { $0.key?.caseInsensitiveCompare("RefreshGuide") == .orderedSame }) else {
                throw CorrosionError.notFound
            }
            try await sendEmpty("ScheduledTasks/Running/\(guide.id)", method: "POST")
        }
    }

    // MARK: Artwork

    public enum ImageKind: String, Codable, Sendable { case primary = "Primary", backdrop = "Backdrop", thumb = "Thumb", logo = "Logo" }

    public func imageURL(itemId: String, kind: ImageKind, tag: String?, maxWidth: Int? = nil, maxHeight: Int? = nil, format: String? = nil) -> URL {
        let resolvedFormat = format ?? (kind == .logo ? "png" : "jpg")
        var q: [String: String] = ["format": resolvedFormat]
        if let tag { q["tag"] = tag }
        if let maxWidth { q["maxWidth"] = String(maxWidth) }
        if let maxHeight { q["maxHeight"] = String(maxHeight) }
        return url("Items/\(itemId)/Images/\(kind.rawValue)", query: q)
    }

    /// Poster art: the item's Primary image.
    public func posterURL(_ item: Item, width: Int = 480) -> URL? {
        guard let tag = item.imageTags["Primary"] else { return nil }
        return imageURL(itemId: item.id, kind: .primary, tag: tag, maxWidth: width)
    }

    /// Wide art: own backdrop, else the series backdrop, else the Primary image.
    public func backdropURL(_ item: Item, width: Int = 1920) -> URL? {
        if let art = item.wideArtwork {
            return imageURL(itemId: art.id, kind: art.kind, tag: art.tag, maxWidth: width)
        }
        return posterURL(item, width: width)
    }

    public func logoURL(_ item: Item, height: Int = 240) -> URL? {
        guard let tag = item.imageTags["Logo"] else { return nil }
        return imageURL(itemId: item.id, kind: .logo, tag: tag, maxHeight: height, format: "png")
    }

    public func channelLogoURL(_ channel: Item, height: Int = 160) -> URL? {
        guard let tag = channel.imageTags["Primary"] else { return nil }
        return imageURL(itemId: channel.id, kind: .primary, tag: tag, maxHeight: height, format: "png")
    }

    // MARK: Playback

    /// Negotiates playback and builds stream URLs for playable variants. Uses direct play when supported
    /// (Corrosion's `DirectStreamUrl` or Jellyfin's `SupportsDirectPlay`), falls back to
    /// Jellyfin's HLS `TranscodingUrl` when offered, and throws `.incompatible` otherwise.
    public func presentation(for item: Item, profile: DeviceProfile = .apple, fromStart: Bool = false) async throws -> Presentation {
        let start: Ticks = fromStart ? 0 : item.positionTicks
        let request = PlaybackInfoRequest(deviceProfile: profile, startTimeTicks: start > 0 ? start : nil)
        let info: PlaybackInfoResponse = try await send("Items/\(item.id)/PlaybackInfo", method: "POST", body: request, retry: true)
        guard info.errorCode == nil, !info.mediaSources.isEmpty else { throw CorrosionError.incompatible }
        let extra = token.map { ["api_key": $0] } ?? [:]
        var variants: [StreamVariant] = []
        for (idx, source) in info.mediaSources.enumerated() {
            let directAllowed: Bool = {
                if source.supportsDirectPlay == true || source.supportsDirectStream == true { return true }
                if source.supportsDirectPlay == false || source.supportsDirectStream == false { return false }
                return true // Both omitted (Corrosion direct-play response).
            }()
            let path: String
            if let direct = source.directStreamUrl, !direct.isEmpty, directAllowed {
                path = direct
            } else if source.supportsDirectPlay == true {
                var q = "Static=true&MediaSourceId=\(source.id ?? item.id)&DeviceId=\(identity.deviceId)"
                if let playSessionId = info.playSessionId, !playSessionId.isEmpty {
                    q += "&PlaySessionId=\(playSessionId)"
                }
                path = "/Videos/\(item.id)/stream?\(q)"
            } else if let transcode = source.transcodingUrl, !transcode.isEmpty {
                path = transcode
            } else {
                continue
            }
            guard let url = absolute(path, extra: extra) else { continue }
            let subs = source.mediaStreams.filter { $0.type == "Subtitle" && !($0.deliveryUrl ?? "").isEmpty }
                .compactMap { stream -> SubtitleTrack? in
                    guard let delivery = stream.deliveryUrl, let url = absolute(delivery, extra: extra) else { return nil }
                    return SubtitleTrack(id: stream.index, label: stream.label, url: url)
                }
            let sid = source.id ?? item.id
            let base = idx == 0 ? "Original" : (source.name ?? "Fallback")
            let label = source.bitrate.map { "\(base) · \(String(format: "%.1f", Double($0) / 1_000_000)) Mbps" } ?? base
            let hasVideo = source.mediaStreams.isEmpty || source.mediaStreams.contains { $0.type == "Video" }
            let hasAudio = source.mediaStreams.contains { $0.type == "Audio" }
            variants.append(StreamVariant(id: sid, label: label, bitrate: source.bitrate, url: url, subtitles: subs,
                                          hasVideo: hasVideo, hasAudio: hasAudio))
        }
        // Missing bitrates follow known ones; ties keep server order.
        variants.sort {
            guard let lhs = $0.bitrate else { return false }
            guard let rhs = $1.bitrate else { return true }
            return lhs > rhs
        }
        guard let first = variants.first else { throw CorrosionError.incompatible }
        return Presentation(item: item, url: first.url, startTicks: start, playSessionId: info.playSessionId,
                            mediaSourceId: info.mediaSources.first { ($0.id ?? item.id) == first.id }?.id, subtitles: first.subtitles, variants: variants)
    }

    /// Tunes a channel. Corrosion returns a lease-authorized `/Videos/{id}/live.m3u8` in `TranscodingUrl`
    /// and `Path`; Jellyfin returns an HLS `TranscodingUrl` when direct play/stream are disabled.
    public func tune(_ channel: Item, profile: DeviceProfile = .apple) async throws -> LiveTune {
        let request = PlaybackInfoRequest(
            deviceProfile: profile, startTimeTicks: nil, autoOpenLiveStream: true,
            enableDirectPlay: false, enableDirectStream: false, enableTranscoding: true
        )
        let info: PlaybackInfoResponse
        do {
            info = try await send("Items/\(channel.id)/PlaybackInfo", method: "POST", body: request)
        } catch CorrosionError.http(let code) where code == 502 || code == 504 {
            throw CorrosionError.channelUnavailable
        } catch CorrosionError.rateLimited {
            // On a tune, 429 means every provider slot is busy, not too many sign-in attempts.
            throw CorrosionError.channelUnavailable
        }
        guard let source = info.mediaSources.first else { throw CorrosionError.channelUnavailable }
        return try await liveTune(channel, source: source, playSessionId: info.playSessionId)
    }

    /// The sharper feed the server offers beside this lease, or nil. Jellyfin servers offer none.
    public func liveUpgrade(for tune: LiveTune) async -> LiveUpgrade? {
        let reply: LiveUpgradeResponse? = try? await send("LiveStreams/Better", method: "GET", query: ["LiveStreamId": tune.leaseId])
        guard let name = reply?.name, let token = reply?.openToken else { return nil }
        return LiveUpgrade(name: name, openToken: token)
    }

    /// Opens the sharper feed on its own lease. The first lease keeps playing.
    /// Throws `rateLimited` when every provider slot is busy.
    public func open(_ upgrade: LiveUpgrade, channel: Item) async throws -> LiveTune {
        try await open(token: upgrade.openToken, channel: channel)
    }

    /// Opens the channel's standard feed again beside its sharper one, under the same rules as `open`.
    public func openStandard(beside better: LiveTune) async throws -> LiveTune {
        try await open(token: "standard.\(better.leaseId)", channel: better.channel)
    }

    private func open(token: String, channel: Item) async throws -> LiveTune {
        let reply: LiveOpenResponse = try await send("LiveStreams/Open", method: "POST", body: LiveOpenRequest(openToken: token))
        return try await liveTune(channel, source: reply.mediaSource, playSessionId: nil)
    }

    private func liveTune(_ channel: Item, source: MediaSource, playSessionId: String?) async throws -> LiveTune {
        guard let lease = source.liveStreamId else { throw CorrosionError.channelUnavailable }
        let tokenExtra = token.map { ["api_key": $0] } ?? [:]
        let resolved: URL?
        if let transcode = source.transcodingUrl, !transcode.isEmpty {
            let extra = transcode.contains("/live.m3u8") ? [:] : tokenExtra
            resolved = absolute(transcode, extra: extra)
        } else if let path = source.path, path.hasPrefix("/") {
            resolved = absolute(path, extra: [:])
        } else if let direct = source.directStreamUrl, !direct.isEmpty {
            let extra = direct.contains("LiveStreamId=") ? [:] : tokenExtra
            resolved = absolute(direct, extra: extra)
        } else {
            resolved = nil
        }
        guard let url = resolved else {
            // Release the allocated server lease before throwing so a failed URL resolution never leaks a slot.
            await Task { try? await self.closeLiveStream(lease) }.value
            throw CorrosionError.channelUnavailable
        }
        return LiveTune(channel: channel, leaseId: lease, url: url, playSessionId: playSessionId)
    }

    public func closeLiveStream(_ leaseId: String) async throws {
        try await sendEmpty("LiveStreams/Close", method: "POST", query: ["LiveStreamId": leaseId])
    }

    public func reportStart(_ report: PlaybackReport) async throws {
        try await sendEmpty("Sessions/Playing", method: "POST", body: report, retry: true)
    }

    /// Never retried: a late copy would overwrite a newer position, and the next report comes in 15 s.
    public func reportProgress(_ report: PlaybackReport) async throws {
        try await sendEmpty("Sessions/Playing/Progress", method: "POST", body: report)
    }

    public func reportStopped(_ report: PlaybackReport) async throws {
        try await sendEmpty("Sessions/Playing/Stopped", method: "POST", body: report, retry: true)
    }

    // MARK: Live TV

    public func channels() async throws -> [Item] {
        let page: ItemPage = try await get("LiveTv/Channels")
        return page.items
    }

    public func airingPrograms() async throws -> [Item] {
        let page: ItemPage = try await get("LiveTv/Programs", query: ["IsAiring": "true", "Fields": "Overview"])
        return page.items
    }

    public func upcomingPrograms(from date: Date, limit: Int) async throws -> [Item] {
        let page: ItemPage = try await get("LiveTv/Programs", query: [
            "MinStartDate": Format.rfc3339(date), "Limit": String(limit), "Fields": "Overview",
        ])
        return page.items
    }

    /// Every programme on any channel that overlaps [start, end], fetched in pages.
    public func programs(overlapping start: Date, until end: Date, pageSize: Int = 1000) async throws -> [Item] {
        var out: [Item] = []
        while true {
            let page: ItemPage = try await get("LiveTv/Programs", query: [
                "MinEndDate": Format.rfc3339(start), "MaxStartDate": Format.rfc3339(end),
                "StartIndex": String(out.count), "Limit": String(pageSize), "Fields": "Overview",
            ])
            out += page.items
            if page.items.isEmpty || out.count >= page.totalRecordCount { return out }
        }
    }

    // MARK: Transport

    func url(_ path: String, query: [String: String]) -> URL {
        var c = URLComponents(url: baseURL, resolvingAgainstBaseURL: false)!
        c.path = (c.path.hasSuffix("/") ? c.path : c.path + "/") + path
        if !query.isEmpty {
            c.queryItems = query.sorted { $0.key < $1.key }.map { URLQueryItem(name: $0.key, value: $0.value) }
        }
        return c.url!
    }

    /// Resolves a server-relative path like `/Videos/x/stream?Static=true` against `baseURL`
    /// (preserving any reverse-proxy subpath) and appends extra query items that are not already set.
    func absolute(_ path: String, extra: [String: String]) -> URL? {
        let target: URLComponents?
        if path.hasPrefix("http://") || path.hasPrefix("https://") {
            target = URLComponents(string: path)
        } else {
            let prefix = basePathPrefix
            let joined: String
            if prefix.isEmpty {
                joined = path.hasPrefix("/") ? path : "/" + path
            } else if path.hasPrefix(prefix + "/") || path == prefix {
                joined = path
            } else {
                joined = prefix + (path.hasPrefix("/") ? path : "/" + path)
            }
            target = URL(string: joined, relativeTo: baseURL).flatMap {
                URLComponents(url: $0.absoluteURL, resolvingAgainstBaseURL: false)
            }
        }
        guard var c = target else { return nil }
        if !extra.isEmpty, isSameOrigin(c) {
            let existing = Set((c.queryItems ?? []).map { $0.name.lowercased() })
            let added = extra.sorted { $0.key < $1.key }
                .filter { !existing.contains($0.key.lowercased()) }
                .map { URLQueryItem(name: $0.key, value: $0.value) }
            if !added.isEmpty {
                c.queryItems = (c.queryItems ?? []) + added
            }
        }
        return c.url
    }

    private func isSameOrigin(_ target: URLComponents) -> Bool {
        guard let base = URLComponents(url: baseURL, resolvingAgainstBaseURL: false) else { return false }
        let baseScheme = base.scheme?.lowercased()
        let targetScheme = target.scheme?.lowercased()
        guard baseScheme == targetScheme,
              base.host?.lowercased() == target.host?.lowercased() else {
            return false
        }
        func effectivePort(_ comps: URLComponents) -> Int? {
            if let port = comps.port { return port }
            switch comps.scheme?.lowercased() {
            case "https": return 443
            case "http": return 80
            default: return nil
            }
        }
        return effectivePort(base) == effectivePort(target)
    }

    /// Shared immutable Foundation codecs (Sendable & thread-safe when configuration is never mutated).
    private static let decoder = JSONDecoder()
    private static let encoder = JSONEncoder()

    func get<T: Decodable>(_ path: String, query: [String: String] = [:]) async throws -> T {
        try await send(path, method: "GET", query: query)
    }

    func send<T: Decodable>(_ path: String, method: String, query: [String: String] = [:], body: (some Encodable)? = Optional<Int>.none,
                            retry: Bool = false) async throws -> T {
        let data = try await raw(path, method: method, query: query, body: body, retry: retry)
        do {
            return try Self.decoder.decode(T.self, from: data)
        } catch {
            throw CorrosionError.decoding(String(describing: error))
        }
    }

    func sendEmpty(_ path: String, method: String, query: [String: String] = [:], body: (some Encodable)? = Optional<Int>.none,
                            retry: Bool = false) async throws {
        _ = try await raw(path, method: method, query: query, body: body, retry: retry)
    }

    /// GET and requests marked `retry` go out again after a dropped connection or a 502, 503 or 504.
    func raw(_ path: String, method: String, query: [String: String], body: (some Encodable)?, retry: Bool) async throws -> Data {
        var request = URLRequest(url: url(path, query: query))
        request.httpMethod = method
        request.setValue(identity.authorizationHeader(token: token), forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        if let body {
            request.httpBody = try Self.encoder.encode(body)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let (data, response): (Data, HTTPURLResponse)
        do {
            (data, response) = try await send(request, delays: retry || method == "GET" ? transport.retryDelays : [])
        } catch let error as CorrosionError {
            throw error
        } catch {
            throw CorrosionError.transport(error.localizedDescription)
        }
        switch response.statusCode {
        case 200..<300: return data
        case 401: throw CorrosionError.unauthorized
        case 403: throw CorrosionError.forbidden
        case 404: throw CorrosionError.notFound
        case 429: throw CorrosionError.rateLimited
        default: throw CorrosionError.http(response.statusCode)
        }
    }

    private func send(_ request: URLRequest, delays: [Duration]) async throws -> (Data, HTTPURLResponse) {
        for delay in delays {
            do {
                let reply = try await transport.send(request)
                guard TransientFailure.isTransient(status: reply.1.statusCode) else { return reply }
            } catch {
                guard TransientFailure.isTransient(request: error) else { throw error }
            }
            try await Task.sleep(for: delay)
        }
        return try await transport.send(request)
    }
}
