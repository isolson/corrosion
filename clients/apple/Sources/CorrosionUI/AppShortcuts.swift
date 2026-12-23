#if canImport(AppIntents) && !os(tvOS)
import AppIntents
import CorrosionKit

/// Opens Corrosion directly to Search, optionally prefilling a spoken or typed query.
public struct SearchCorrosionIntent: AppIntent {
    public static let title: LocalizedStringResource = "Search Corrosion"
    public static let description = IntentDescription("Search your Corrosion movies, shows, and live channels.")
    public static let openAppWhenRun = true

    @Parameter(title: "Query")
    public var query: String?

    public init() {}

    public init(query: String? = nil) {
        self.query = query
    }

    @MainActor
    public func perform() async throws -> some IntentResult {
        NavigationRouter.shared.open(.search(query: query))
        return .result()
    }
}

/// Opens Corrosion directly to the Live TV guide.
public struct OpenLiveTVIntent: AppIntent {
    public static let title: LocalizedStringResource = "Open Live TV"
    public static let description = IntentDescription("Open the Live TV channel guide in Corrosion.")
    public static let openAppWhenRun = true

    public init() {}

    @MainActor
    public func perform() async throws -> some IntentResult {
        NavigationRouter.shared.open(.tab(.live))
        return .result()
    }
}

/// Opens Corrosion directly to the Movies tab.
public struct OpenMoviesIntent: AppIntent {
    public static let title: LocalizedStringResource = "Open Movies"
    public static let description = IntentDescription("Browse your Movies library in Corrosion.")
    public static let openAppWhenRun = true

    public init() {}

    @MainActor
    public func perform() async throws -> some IntentResult {
        NavigationRouter.shared.open(.tab(.movies))
        return .result()
    }
}

/// Opens Corrosion directly to the Shows tab.
public struct OpenShowsIntent: AppIntent {
    public static let title: LocalizedStringResource = "Open Shows"
    public static let description = IntentDescription("Browse your TV Shows library in Corrosion.")
    public static let openAppWhenRun = true

    public init() {}

    @MainActor
    public func perform() async throws -> some IntentResult {
        NavigationRouter.shared.open(.tab(.shows))
        return .result()
    }
}

/// Registers Corrosion's Siri & Shortcuts phrases automatically at install time.
public struct CorrosionShortcuts: AppShortcutsProvider {
    public static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: SearchCorrosionIntent(),
            phrases: [
                "Search \(.applicationName)",
                "Find something in \(.applicationName)",
            ],
            shortTitle: "Search",
            systemImageName: "magnifyingglass"
        )
        AppShortcut(
            intent: OpenLiveTVIntent(),
            phrases: [
                "Open Live TV in \(.applicationName)",
                "Watch Live TV in \(.applicationName)",
            ],
            shortTitle: "Live TV",
            systemImageName: "antenna.radiowaves.left.and.right"
        )
        AppShortcut(
            intent: OpenMoviesIntent(),
            phrases: [
                "Open Movies in \(.applicationName)",
                "Watch Movies in \(.applicationName)",
            ],
            shortTitle: "Movies",
            systemImageName: "film"
        )
        AppShortcut(
            intent: OpenShowsIntent(),
            phrases: [
                "Open Shows in \(.applicationName)",
                "Watch Shows in \(.applicationName)",
            ],
            shortTitle: "Shows",
            systemImageName: "tv"
        )
    }
}
#endif
