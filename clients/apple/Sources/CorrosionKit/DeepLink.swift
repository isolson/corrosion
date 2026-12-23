import Foundation

/// Top-level app tabs that can be targeted by deep links, quick actions, and keyboard shortcuts.
public enum AppTab: String, Codable, Hashable, Sendable, CaseIterable {
    case movies
    case shows
    case live
    case search
    case settings
}

/// Typed in-app destination parsed from `corrosion://` URLs, Home Screen Quick Actions,
/// Handoff activities, CoreSpotlight results, and App Intents.
public enum DeepLink: Equatable, Hashable, Sendable {
    case tab(AppTab)
    case search(query: String?)
    case item(itemId: String)
    case play(itemId: String, positionTicks: Int64? = nil)
    case tune(channelId: String)

    public static let scheme = "corrosion"

    /// Static Home Screen Quick Action type identifiers registered in `Info.plist`.
    public enum ShortcutType {
        public static let search = "io.github.isolson.corrosion.quickaction.search"
        public static let live = "io.github.isolson.corrosion.quickaction.live"
        public static let movies = "io.github.isolson.corrosion.quickaction.movies"
        public static let shows = "io.github.isolson.corrosion.quickaction.shows"
    }

    /// Parses a `corrosion://` URL into a typed deep link.
    public init?(url: URL) {
        guard url.scheme?.lowercased() == Self.scheme else { return nil }
        let host = url.host?.lowercased() ?? ""
        let pathParts = url.pathComponents.filter { $0 != "/" && !$0.isEmpty }
        let components = URLComponents(url: url, resolvingAgainstBaseURL: false)
        let queryValue: (String) -> String? = { name in
            components?.queryItems?.first { $0.name.lowercased() == name }?.value
        }

        switch host {
        case "movies":
            self = .tab(.movies)
        case "shows":
            self = .tab(.shows)
        case "settings":
            self = .tab(.settings)
        case "search":
            let q = queryValue("q")?.trimmingCharacters(in: .whitespacesAndNewlines)
            self = .search(query: q?.isEmpty == true ? nil : q)
        case "live":
            if let channelId = pathParts.first {
                self = .tune(channelId: channelId)
            } else {
                self = .tab(.live)
            }
        case "tune":
            guard let channelId = pathParts.first else { return nil }
            self = .tune(channelId: channelId)
        case "item":
            guard let itemId = pathParts.first else { return nil }
            self = .item(itemId: itemId)
        case "play":
            guard let itemId = pathParts.first else { return nil }
            let ticks = queryValue("ticks").flatMap(Int64.init).flatMap { $0 > 0 ? $0 : nil }
            self = .play(itemId: itemId, positionTicks: ticks)
        default:
            return nil
        }
    }

    /// Maps a Home Screen Quick Action identifier to a deep link.
    public init?(shortcutType: String) {
        switch shortcutType {
        case ShortcutType.search: self = .search(query: nil)
        case ShortcutType.live: self = .tab(.live)
        case ShortcutType.movies: self = .tab(.movies)
        case ShortcutType.shows: self = .tab(.shows)
        default: return nil
        }
    }

    /// Encodes the deep link back into a canonical `corrosion://` URL.
    public var url: URL {
        var c = URLComponents()
        c.scheme = Self.scheme
        switch self {
        case .tab(let tab):
            c.host = tab.rawValue
        case .search(let query):
            c.host = "search"
            if let query, !query.isEmpty {
                c.queryItems = [URLQueryItem(name: "q", value: query)]
            }
        case .item(let itemId):
            c.host = "item"
            c.path = "/\(itemId)"
        case .play(let itemId, let positionTicks):
            c.host = "play"
            c.path = "/\(itemId)"
            if let positionTicks, positionTicks > 0 {
                c.queryItems = [URLQueryItem(name: "ticks", value: String(positionTicks))]
            }
        case .tune(let channelId):
            c.host = "tune"
            c.path = "/\(channelId)"
        }
        return c.url!
    }
}
