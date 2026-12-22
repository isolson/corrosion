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

    /// The page a phone opens to approve this device's code, port included.
    public var connectAddress: String {
        var c = URLComponents()
        c.scheme = baseURL.scheme
        c.host = baseURL.host
        c.port = baseURL.port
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
        c.fragment = "/connect?code=\(code)&return=corrosion"
        return c.url
    }

    // MARK: Sign-in

    public func publicInfo() async throws -> PublicInfo {
        try await get("System/Info/Public")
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

    // MARK: Catalog

    public func items(type: ItemType? = nil, sortBy: String = "SortName", descending: Bool = false,
                      startIndex: Int = 0, limit: Int = 60, nameStartsWith: String? = nil, nameLessThan: String? = nil,
                      genreIds: [String] = [], favoritesOnly: Bool = false, seed: String? = nil) async throws -> ItemPage {
        var q: [String: String] = [
            "Recursive": "true", "SortBy": sortBy, "SortOrder": descending ? "Descending" : "Ascending",
            "StartIndex": String(startIndex), "Limit": String(limit),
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
        try await get("Items/Latest", query: ["IncludeItemTypes": type.rawValue, "Limit": String(limit)])
    }

    public func resume() async throws -> [Item] {
        let page: ItemPage = try await get("UserItems/Resume")
        return page.items
    }

    public func nextUp() async throws -> [Item] {
        let page: ItemPage = try await get("Shows/NextUp")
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
        let page: ItemPage = try await get("Shows/\(seriesId)/Episodes")
        return page.items
    }

    public func similar(_ id: String) async throws -> [Item] {
        let page: ItemPage = try await get("Items/\(id)/Similar", query: ["Limit": "12"])
        return page.items
    }

    public func searchHints(_ term: String, limit: Int = 36) async throws -> [Item] {
        let page: ItemPage = try await get("Search/Hints", query: ["SearchTerm": term, "Limit": String(limit)])
        return page.items
    }

    public func setPlayed(_ played: Bool, itemId: String, userId: String) async throws {
        try await sendEmpty("Users/\(userId)/PlayedItems/\(itemId)", method: played ? "POST" : "DELETE")
    }

    public func setFavorite(_ favorite: Bool, itemId: String, userId: String) async throws {
        try await sendEmpty("Users/\(userId)/FavoriteItems/\(itemId)", method: favorite ? "POST" : "DELETE")
    }

    public func refreshLibrary() async throws {
        try await sendEmpty("Library/Refresh", method: "POST")
    }

    public func refreshLiveTv() async throws {
        try await sendEmpty("LiveTv/Refresh", method: "POST")
    }

    // MARK: Artwork

    public enum ImageKind: String, Sendable { case primary = "Primary", backdrop = "Backdrop", thumb = "Thumb", logo = "Logo" }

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
        if let tag = item.backdropImageTags.first {
            return imageURL(itemId: item.id, kind: .backdrop, tag: tag, maxWidth: width)
        }
        if let parent = item.parentBackdropItemId ?? item.seriesId, let tag = item.parentBackdropImageTags.first {
            return imageURL(itemId: parent, kind: .backdrop, tag: tag, maxWidth: width)
        }
        if let tag = item.imageTags["Thumb"] {
            return imageURL(itemId: item.id, kind: .thumb, tag: tag, maxWidth: width)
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

    /// Negotiates direct play and builds the stream URL. Throws `.incompatible`
    /// when the device cannot play the file.
    public func presentation(for item: Item, profile: DeviceProfile = .apple, fromStart: Bool = false) async throws -> Presentation {
        let start: Ticks = fromStart ? 0 : item.positionTicks
        let request = PlaybackInfoRequest(deviceProfile: profile, startTimeTicks: start > 0 ? start : nil)
        let info: PlaybackInfoResponse = try await send("Items/\(item.id)/PlaybackInfo", method: "POST", body: request)
        guard info.errorCode == nil, let source = info.mediaSources.first else { throw CorrosionError.incompatible }
        let path = source.directStreamUrl ?? "/Videos/\(item.id)/stream?Static=true"
        guard let url = absolute(path, extra: token.map { ["api_key": $0] } ?? [:]) else { throw CorrosionError.invalidURL }
        // A subtitle with a DeliveryUrl is deliverable as WebVTT, sidecar or embedded text.
        let subtitles = source.mediaStreams.filter { $0.type == "Subtitle" && $0.deliveryUrl != nil }
            .compactMap { stream -> SubtitleTrack? in
                guard let delivery = stream.deliveryUrl, let url = absolute(delivery, extra: token.map { ["api_key": $0] } ?? [:]) else { return nil }
                return SubtitleTrack(id: stream.index, label: stream.label, url: url)
            }
        return Presentation(item: item, url: url, startTicks: start, playSessionId: info.playSessionId,
                            mediaSourceId: source.id, subtitles: subtitles)
    }

    /// Tunes a channel. The lease in the returned URL authorizes the playlist.
    public func tune(_ channel: Item, profile: DeviceProfile = .apple) async throws -> LiveTune {
        let request = PlaybackInfoRequest(deviceProfile: profile, startTimeTicks: nil)
        let info: PlaybackInfoResponse
        do {
            info = try await send("Items/\(channel.id)/PlaybackInfo", method: "POST", body: request)
        } catch CorrosionError.http(let code) where code == 502 || code == 504 {
            throw CorrosionError.channelUnavailable
        } catch CorrosionError.rateLimited {
            // On a tune, 429 means every provider slot is busy, not too many sign-in attempts.
            throw CorrosionError.channelUnavailable
        }
        guard let source = info.mediaSources.first, let lease = source.liveStreamId,
              let path = source.path, let url = absolute(path, extra: [:]) else {
            throw CorrosionError.channelUnavailable
        }
        return LiveTune(channel: channel, leaseId: lease, url: url, playSessionId: info.playSessionId)
    }

    public func closeLiveStream(_ leaseId: String) async throws {
        try await sendEmpty("LiveStreams/Close", method: "POST", query: ["LiveStreamId": leaseId])
    }

    public func reportStart(_ report: PlaybackReport) async throws {
        try await sendEmpty("Sessions/Playing", method: "POST", body: report)
    }

    public func reportProgress(_ report: PlaybackReport) async throws {
        try await sendEmpty("Sessions/Playing/Progress", method: "POST", body: report)
    }

    public func reportStopped(_ report: PlaybackReport) async throws {
        try await sendEmpty("Sessions/Playing/Stopped", method: "POST", body: report)
    }

    // MARK: Live TV

    public func channels() async throws -> [Item] {
        let page: ItemPage = try await get("LiveTv/Channels")
        return page.items
    }

    public func airingPrograms() async throws -> [Item] {
        let page: ItemPage = try await get("LiveTv/Programs", query: ["IsAiring": "true"])
        return page.items
    }

    public func upcomingPrograms(from date: Date, limit: Int) async throws -> [Item] {
        let page: ItemPage = try await get("LiveTv/Programs", query: ["MinStartDate": Format.rfc3339(date), "Limit": String(limit)])
        return page.items
    }

    /// Every programme on any channel that overlaps [start, end], fetched in pages.
    public func programs(overlapping start: Date, until end: Date, pageSize: Int = 1000) async throws -> [Item] {
        var out: [Item] = []
        while true {
            let page: ItemPage = try await get("LiveTv/Programs", query: [
                "MinEndDate": Format.rfc3339(start), "MaxStartDate": Format.rfc3339(end),
                "StartIndex": String(out.count), "Limit": String(pageSize),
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

    /// Resolves a server-relative path like `/Videos/x/stream?Static=true` and appends extra query items.
    func absolute(_ path: String, extra: [String: String]) -> URL? {
        guard let relative = URL(string: path, relativeTo: baseURL),
              var c = URLComponents(url: relative.absoluteURL, resolvingAgainstBaseURL: false) else { return nil }
        if !extra.isEmpty {
            c.queryItems = (c.queryItems ?? []) + extra.map { URLQueryItem(name: $0.key, value: $0.value) }
        }
        return c.url
    }

    /// Shared immutable Foundation codecs (Sendable & thread-safe when configuration is never mutated).
    private static let decoder = JSONDecoder()
    private static let encoder = JSONEncoder()

    func get<T: Decodable>(_ path: String, query: [String: String] = [:]) async throws -> T {
        try await send(path, method: "GET", query: query)
    }

    func send<T: Decodable>(_ path: String, method: String, query: [String: String] = [:], body: (some Encodable)? = Optional<Int>.none) async throws -> T {
        let data = try await raw(path, method: method, query: query, body: body)
        do {
            return try Self.decoder.decode(T.self, from: data)
        } catch {
            throw CorrosionError.decoding(String(describing: error))
        }
    }

    func sendEmpty(_ path: String, method: String, query: [String: String] = [:], body: (some Encodable)? = Optional<Int>.none) async throws {
        _ = try await raw(path, method: method, query: query, body: body)
    }

    func raw(_ path: String, method: String, query: [String: String], body: (some Encodable)?) async throws -> Data {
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
            (data, response) = try await transport.send(request)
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
}
