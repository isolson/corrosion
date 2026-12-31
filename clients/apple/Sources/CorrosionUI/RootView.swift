import CorrosionKit
import SwiftUI
#if canImport(CoreSpotlight) && !os(tvOS)
import CoreSpotlight
#endif

/// What is playing full screen, if anything.
@MainActor @Observable
public final class PlaybackCoordinator {
    public enum Screen: Identifiable {
        case video(Presentation)
        case live(LiveTune, channels: [Item])
        case unplayable(Item)

        public var id: String {
            switch self {
            case .video(let p): return "video-\(p.item.id)"
            case .live(let t, _): return "live-\(t.leaseId)"
            case .unplayable(let item): return "unplayable-\(item.id)"
            }
        }
    }

    public var screen: Screen? {
        didSet {
            // If an unmounted Live TV presentation is dismissed or replaced before LivePlayerView
            // claims ownership, close its lease immediately and keep that close awaitable.
            guard let orphan = unmountedLiveLease else { return }
            if case .live(let current, _) = screen, current.leaseId == orphan.leaseId { return }
            unmountedLiveLease = nil
            let closeTask = Task<Void, Never> { @MainActor in
                _ = try? await orphan.client.closeLiveStream(orphan.leaseId)
            }
            trackPendingLiveTeardown(closeTask, unregistering: nil)
        }
    }
    // Keep the first tune serialized too. A second Select during a slow tune would swap one live
    // player for another. An abandoned PlaybackInfo reply still owns a server slot until its
    // lease has been explicitly closed.
    private var presenting = false
    private(set) var cancelled = false
    func beginPresentation() -> Bool {
        guard !presenting, screen == nil else { return false }
        presenting = true
        cancelled = false
        return true
    }
    func cancelPresentation() { if presenting { cancelled = true } }
    func endPresentation() { presenting = false }
    /// Bumped when playback ends so lists refresh resume state.
    public var generation = 0
    private var liveTeardowns: [UUID: @MainActor () async -> Void] = [:]
    /// Tracks a newly negotiated Live TV lease before `LivePlayerView` mounts and claims ownership.
    private var unmountedLiveLease: (leaseId: String, client: CorrosionClient)?
    /// Tracks an in-flight `onDisappear` teardown so a rapid re-tune awaits completion.
    private var pendingLiveTeardowns: [Task<Void, Never>] = []
    /// Tracks an in-flight VOD `onDisappear` stop so immediate replay sees the saved resume position.
    private var pendingVodTeardowns: [Task<Void, Never>] = []

    public init() {}

    /// Presents a newly tuned Live TV stream while immediately recording its lease so any
    /// teardown triggered before `LivePlayerView` appears still closes the lease.
    /// If a different unclaimed pre-mount lease already existed, close it immediately.
    public func presentLive(_ tune: LiveTune, channels: [Item], client: CorrosionClient) {
        if let previous = unmountedLiveLease, previous.leaseId != tune.leaseId {
            let closeTask = Task<Void, Never> { @MainActor in
                _ = try? await previous.client.closeLiveStream(previous.leaseId)
            }
            trackPendingLiveTeardown(closeTask, unregistering: nil)
        }
        unmountedLiveLease = (tune.leaseId, client)
        screen = .live(tune, channels: channels)
    }

    /// Transfers lease ownership from the pre-mount slot to the mounted `LivePlayerView`.
    public func claimLiveLease(_ leaseId: String) {
        if unmountedLiveLease?.leaseId == leaseId {
            unmountedLiveLease = nil
        }
    }

    /// Registers an awaitable Live TV teardown callback (active live player or tvOS guide preview)
    /// so inbound deep-link tunes always close the prior lease before opening a new one.
    @discardableResult
    public func registerLiveTeardown(_ handler: @escaping @MainActor () async -> Void) -> UUID {
        let id = UUID()
        liveTeardowns[id] = handler
        return id
    }

    public func unregisterLiveTeardown(_ id: UUID) {
        liveTeardowns.removeValue(forKey: id)
    }

    /// Keeps an asynchronous `onDisappear` teardown awaitable until its lease-close completes,
    /// then removes its registration.
    public func trackPendingLiveTeardown(_ task: Task<Void, Never>, unregistering id: UUID?) {
        pendingLiveTeardowns.append(task)
        Task { @MainActor in
            await task.value
            if let id { liveTeardowns.removeValue(forKey: id) }
            pendingLiveTeardowns.removeAll { $0 == task }
        }
    }

    /// Keeps an asynchronous VOD `onDisappear` stop awaitable so immediate replay waits for
    /// `/Sessions/Playing/Stopped` to commit the latest position on the server.
    public func trackPendingVodTeardown(_ task: Task<Void, Never>) {
        pendingVodTeardowns.append(task)
        Task { @MainActor in
            await task.value
            pendingVodTeardowns.removeAll { $0 == task }
        }
    }

    public func awaitPendingVodTeardown() async {
        let pending = pendingVodTeardowns
        for task in pending {
            await task.value
        }
    }

    /// Awaits teardown of any in-flight dismissal, active Live TV player, tvOS guide preview,
    /// or pre-mount negotiated lease before opening a new lease.
    public func teardownActiveLive() async {
        let pending = pendingLiveTeardowns
        for task in pending {
            await task.value
        }
        let handlers = Array(liveTeardowns.values)
        for handler in handlers {
            await handler()
        }
        if let unmounted = unmountedLiveLease {
            unmountedLiveLease = nil
            await Task { try? await unmounted.client.closeLiveStream(unmounted.leaseId) }.value
        }
        if case .live = screen {
            screen = nil
        }
    }
}

/// The app shell. Signed out shows sign-in; signed in shows the platform's tabs.
public struct RootView: View {
    @State private var session: SessionModel
    @State private var playback = PlaybackCoordinator()
    @State private var router: NavigationRouter
    @State private var network: NetworkMonitor
    @State private var wasBackgrounded = false
    @Environment(\.scenePhase) private var scenePhase
    private let externalInbox: NavigationRouter?

    public init(
        session: SessionModel = SessionModel(),
        router: NavigationRouter? = nil,
        network: NetworkMonitor = NetworkMonitor()
    ) {
        _session = State(initialValue: session)
        // Each window owns a scene-local router so multi-window macOS tabs stay independent;
        // external intents/Quick Actions arrive via NavigationRouter.shared and drain into the active scene.
        _router = State(initialValue: router ?? NavigationRouter())
        _network = State(initialValue: network)
        self.externalInbox = router == nil ? NavigationRouter.shared : nil
    }

    public var body: some View {
        ZStack(alignment: .bottom) {
            Theme.canvas.ignoresSafeArea()
            switch session.state {
            case .loading:
                ProgressView().tint(Theme.text2)
            case .signedOut:
                SignInView(session: session)
            case .signedIn(let account):
                #if os(macOS)
                MacShell(account: account)
                    .id(account.stored.accountKey)
                #else
                MainTabs(account: account)
                    .id(account.stored.accountKey)
                    .task(id: scenePhase == .active ? account.stored.accountKey : nil) {
                        if scenePhase == .active { await session.refreshRecentlyAdded() }
                    }
                #endif
            }
            ToastOverlay()
        }
        .overlay(alignment: .top) {
            OfflineBannerOverlay()
        }
        // Inside the environment modifiers: the presenter and the player read all shared objects.
        .playerPresentation()
        .environment(session)
        .environment(playback)
        .environment(router)
        .environment(network)
        .preferredColorScheme(.dark)
        .tint(Theme.text)
        .task {
            network.start()
            if let externalInbox { router.drain(from: externalInbox) }
            await session.restore()
            if let account = session.account {
                await router.dispatchIfReady(account: account, session: session, playback: playback)
            }
        }
        .onDisappear { network.stop() }
        .onOpenURL { url in
            router.open(url: url)
        }
        .onContinueUserActivity(Handoff.viewItemActivityType) { activity in
            if let payload = HandoffPayload(userInfo: activity.userInfo, activityType: activity.activityType) {
                router.open(handoff: payload)
            }
        }
        .onContinueUserActivity(Handoff.playItemActivityType) { activity in
            if let payload = HandoffPayload(userInfo: activity.userInfo, activityType: activity.activityType) {
                router.open(handoff: payload)
            }
        }
        #if canImport(CoreSpotlight) && !os(tvOS)
        .onContinueUserActivity(CSSearchableItemActionType) { activity in
            if let uniqueID = activity.userInfo?[CSSearchableItemActivityIdentifier] as? String,
               let itemId = SpotlightIndexer.itemId(fromIdentifier: uniqueID) {
                router.open(.item(itemId: itemId))
            }
        }
        #endif
        .onChange(of: externalInbox?.pendingDeepLink) { _, _ in
            guard scenePhase == .active, let externalInbox else { return }
            router.drain(from: externalInbox)
        }
        .onChange(of: externalInbox?.pendingHandoff) { _, _ in
            guard scenePhase == .active, let externalInbox else { return }
            router.drain(from: externalInbox)
        }
        .onChange(of: scenePhase) { oldPhase, phase in
            let shouldRefresh = Self.shouldRefreshOnForeground(
                wasBackgrounded: &wasBackgrounded,
                oldPhase: oldPhase,
                newPhase: phase,
                isSignedIn: session.account != nil,
                isPlaying: playback.screen != nil
            )
            guard phase == .active else { return }
            if let externalInbox { router.drain(from: externalInbox) }
            if shouldRefresh {
                playback.generation += 1
            }
        }
        .onChange(of: router.hasPendingDispatch) { _, pending in
            guard pending, let account = session.account else { return }
            Task { await router.dispatchIfReady(account: account, session: session, playback: playback) }
        }
        .onChange(of: session.account?.stored.accountKey) { oldKey, newKey in
            if oldKey != nil, oldKey != newKey {
                playback.screen = nil
                router.resetForAccountChange()
            }
            guard router.hasPendingDispatch, let account = session.account else { return }
            Task { await router.dispatchIfReady(account: account, session: session, playback: playback) }
        }
        .onChange(of: network.status.isConnected) { wasConnected, isConnected in
            guard !wasConnected, isConnected, session.account != nil else { return }
            if session.toast?.text == "You're offline." { session.toast = nil }
            playback.generation += 1
        }
    }

    static func shouldRefreshOnForeground(
        wasBackgrounded: inout Bool,
        oldPhase: ScenePhase,
        newPhase: ScenePhase,
        isSignedIn: Bool,
        isPlaying: Bool
    ) -> Bool {
        if oldPhase == .background || newPhase == .background {
            wasBackgrounded = true
        }
        guard newPhase == .active else { return false }
        let returningFromBackground = wasBackgrounded
        wasBackgrounded = false
        return returningFromBackground && isSignedIn && !isPlaying
    }
}

/// Scoped toast overlay so toast changes never re-evaluate `RootView` or wrap the entire app in an animation.
private struct ToastOverlay: View {
    @Environment(SessionModel.self) private var session

    var body: some View {
        @Bindable var session = session
        ToastView(toast: $session.toast)
            .animation(.easeInOut(duration: 0.22), value: session.toast)
    }
}

/// Scoped connectivity overlay so offline banner transitions stay isolated from the main content tree.
private struct OfflineBannerOverlay: View {
    @Environment(NetworkMonitor.self) private var network

    var body: some View {
        Group {
            if let offline = network.status.offlineBanner {
                OfflineBanner(text: offline)
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .animation(.easeInOut(duration: 0.22), value: network.status.isConnected)
    }
}

private struct OfflineBanner: View {
    var text: String

    var body: some View {
        Label(text, systemImage: "wifi.slash")
            .themeFont(Theme.caption, weight: .semibold, relativeTo: .caption)
            .foregroundStyle(Theme.text)
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .glass(Capsule())
            .padding(.top, 8)
            .accessibilityAddTraits(.isHeader)
    }
}

struct MainTabs: View {
    var account: SessionModel.Account
    @Environment(SessionModel.self) private var session
    @Environment(NavigationRouter.self) private var router

    @State private var settingsOpen = false

    var body: some View {
        @Bindable var router = router
        TabView(selection: $router.selectedTab) {
            if !account.user.policy.liveOnly {
                Tab(value: AppTab.movies) {
                    HomeView(tab: .movies, account: account)
                } label: {
                    tabLabel("Movies", "film")
                }
                Tab(value: AppTab.shows) {
                    HomeView(tab: .shows, account: account)
                } label: {
                    tabLabel("Shows", "tv")
                }
            }
            if account.user.policy.enableLiveTvAccess {
                Tab(value: AppTab.live) {
                    LiveGuideView(account: account)
                } label: {
                    tabLabel("Live TV", "antenna.radiowaves.left.and.right")
                }
            }
            Tab("Search", systemImage: "magnifyingglass", value: AppTab.search, role: .search) {
                SearchView(account: account)
            }
            #if !os(tvOS)
            Tab("Settings", systemImage: "person.crop.circle", value: AppTab.settings) {
                SettingsView(account: account)
            }
            #endif
        }
        .tabViewStyle(tabStyle)
        .onChange(of: account.user.policy, initial: true) { _, policy in
            if policy.liveOnly && [.movies, .shows, .live].contains(router.selectedTab) {
                #if os(tvOS)
                router.selectedTab = policy.enableLiveTvAccess ? .live : .search
                #else
                router.selectedTab = policy.enableLiveTvAccess ? .live : .settings
                #endif
            }
        }
        #if !os(tvOS)
        .background {
            // Hardware keyboard shortcuts for iPadOS (and macOS).
            VStack {
                if !account.user.policy.liveOnly {
                    Button("Movies") { router.selectedTab = .movies }.keyboardShortcut("1", modifiers: .command)
                    Button("Shows") { router.selectedTab = .shows }.keyboardShortcut("2", modifiers: .command)
                }
                if account.user.policy.enableLiveTvAccess {
                    Button("Live TV") { router.selectedTab = .live }.keyboardShortcut("3", modifiers: .command)
                }
                Button("Search") { router.selectedTab = .search }.keyboardShortcut("f", modifiers: .command)
                Button("Settings") { router.selectedTab = .settings }.keyboardShortcut(",", modifiers: .command)
            }
            .frame(width: 0, height: 0)
            .opacity(0.001)
            .accessibilityHidden(true)
        }
        #endif
        #if os(tvOS)
        // Settings sits in the corner, so Search ends the tab bar and nothing swipes past it.
        // It is reached by moving right from Search. Elsewhere it would take focus at launch,
        // stranded above content it cannot move down into.
        .overlay(alignment: .topTrailing) {
            let gear = Button { settingsOpen = true } label: { Image(systemName: "gearshape") }
                .glassPillStyle()
                .accessibilityLabel("Settings")
            if router.selectedTab == .search {
                gear
            } else {
                gear.focusable(false)
            }
        }
        .fullScreenCover(isPresented: $settingsOpen) {
            SettingsView(account: account).background(Theme.canvas.ignoresSafeArea())
        }
        #endif
    }

    private var tabStyle: some TabViewStyle {
        #if os(tvOS)
        return .automatic
        #else
        return .sidebarAdaptable
        #endif
    }

    /// Monochrome: a symbol's hierarchical layers (the tv stand, the antenna waves)
    /// otherwise keep a lighter tint when the tab is selected.
    private func tabLabel(_ title: String, _ symbol: String) -> some View {
        Label {
            Text(title)
        } icon: {
            Image(systemName: symbol).symbolRenderingMode(.monochrome)
        }
    }
}

/// Full-screen playback over whatever is on screen.
struct PlayerPresentationModifier: ViewModifier {
    @Environment(PlaybackCoordinator.self) private var playback

    func body(content: Content) -> some View {
        @Bindable var playback = playback
        #if os(macOS)
        content
        #else
        content.fullScreenCover(item: $playback.screen) { screen in
            PlayerScreen(screen: screen)
        }
        #endif
    }
}

extension View {
    func playerPresentation() -> some View { modifier(PlayerPresentationModifier()) }
}

struct PlayerScreen: View {
    var screen: PlaybackCoordinator.Screen
    @Environment(SessionModel.self) private var session

    var body: some View {
        if let account = session.account {
            ZStack(alignment: .bottom) {
                switch screen {
                case .video(let presentation):
                    VideoPlayerView(presentation: presentation, account: account)
                case .live(let tune, let channels):
                    LivePlayerView(initial: tune, channels: channels, account: account)
                case .unplayable(let item):
                    UnplayableView(item: item)
                }
                ToastOverlay()
            }
            .overlay(alignment: .top) {
                OfflineBannerOverlay()
            }
        }
    }
}

/// Where a tap goes: Detail for titles, straight to playback for Up Next.
@MainActor
enum Navigation {
    /// Negotiates a VOD presentation without mutating shared coordinator state so callers
    /// can validate generation and active account identity before presenting.
    static func negotiatePlay(_ item: Item, account: SessionModel.Account, fromStart: Bool = false) async throws -> PlaybackCoordinator.Screen? {
        var target = item
        if item.type == .series {
            async let resume = account.client.resume()
            async let nextUp = account.client.nextUp()
            async let episodes = account.client.episodes(seriesId: item.id)
            guard let entry = try await EpisodeOrder.entryPoint(seriesId: item.id, resume: resume, nextUp: nextUp, episodes: episodes) else {
                return nil
            }
            target = entry
        }
        do {
            let presentation = try await account.client.presentation(for: target, fromStart: fromStart)
            return .video(presentation)
        } catch CorrosionError.incompatible {
            return .unplayable(item)
        }
    }

    @discardableResult
    static func play(_ item: Item, account: SessionModel.Account, session: SessionModel, playback: PlaybackCoordinator, fromStart: Bool = false) async -> Bool {
        #if os(macOS)
        guard playback.beginPresentation() else { return false }
        defer { playback.endPresentation() }
        #endif
        await playback.awaitPendingVodTeardown()
        do {
            let target: Item
            if !fromStart, item.type != .series, let fresh = try? await account.client.item(item.id), fresh.userData != nil {
                target = fresh
            } else {
                target = item
            }
            guard let screen = try await negotiatePlay(target, account: account, fromStart: fromStart) else {
                guard session.account?.stored.accountKey == account.stored.accountKey else { return false }
                session.toast = Toast("No episodes available.")
                return false
            }
            #if os(macOS)
            guard !playback.cancelled else { return false }
            #endif
            guard session.account?.stored.accountKey == account.stored.accountKey else { return false }
            playback.screen = screen
            if case .video = screen { return true }
            return false
        } catch {
            guard session.account?.stored.accountKey == account.stored.accountKey else { return false }
            session.report(error)
            return false
        }
    }

    static func tune(_ channel: Item, channels: [Item], account: SessionModel.Account, session: SessionModel, playback: PlaybackCoordinator) async {
        guard playback.beginPresentation() else { return }
        defer { playback.endPresentation() }
        do {
            let tune = try await account.client.tune(channel)
            if playback.cancelled {
                await Task { try? await account.client.closeLiveStream(tune.leaseId) }.value
                return
            }
            guard session.account?.stored.accountKey == account.stored.accountKey else {
                await Task { try? await account.client.closeLiveStream(tune.leaseId) }.value
                return
            }
            playback.presentLive(tune, channels: channels, client: account.client)
        } catch {
            guard session.account?.stored.accountKey == account.stored.accountKey else { return }
            session.report(error)
        }
    }
}
