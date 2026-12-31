import CorrosionKit
import SwiftUI
#if canImport(WidgetKit) && os(iOS)
import WidgetKit
#endif

enum Route: Hashable {
    case item(Item)
    case series(Item, seasonId: String? = nil, seasonNumber: Int? = nil)
    case library(LibraryTab)

    /// Route to an episode's parent series, pre-selected to that episode's season.
    static func series(for episode: Item) -> Route? {
        guard episode.type == .episode, let seriesId = episode.seriesId, !seriesId.isEmpty else { return nil }
        let show = Item(id: seriesId, name: episode.seriesName ?? episode.name, type: .series)
        return .series(show, seasonId: episode.seasonId, seasonNumber: episode.parentIndexNumber)
    }
}

@MainActor @Observable
final class HomeModel {
    enum Phase: Equatable { case loading, ready, failed(String) }

    let tab: LibraryTab
    let account: SessionModel.Account
    var phase: Phase = .loading
    var hero: [Item] = []
    var upNext: [Item] = []
    var recent: [Item] = []
    var recentPreview: [Item] = []
    var genres: [Shelf] = []
    var total = 0
    /// The day's seeded library sample for the genre shelves: the same 300 titles all day on every client.
    private var genrePool: (day: String, items: [Item])?
    private var loadGeneration = 0
    /// What sat above the genre shelves when they were first built today. Kept for the day, so
    /// watching a title (which puts it in Up Next) does not move it within its genre row on return.
    private var genreFeatured: (day: String, items: [Item])?

    init(tab: LibraryTab, account: SessionModel.Account) {
        self.tab = tab
        self.account = account
    }

    @discardableResult
    func load(isStillActive: (() -> Bool)? = nil, widgetDefaults: UserDefaults? = nil) async -> Bool {
        loadGeneration += 1
        let mine = loadGeneration
        let client = account.client
        do {
            // The primary page decides success; the other rows are best effort.
            // Skip /Shows/NextUp on the Movies tab where it is unused.
            async let primary = client.items(type: tab.itemType, sortBy: "DateCreated", descending: true, limit: 60)
            async let pool = try? client.items(type: tab.itemType, sortBy: "SortName", limit: 100)
            async let latest = try? client.latestTitles()
            async let resume = try? client.resume()
            let day = HomeComposer.daySeed()
            let needsSample = genrePool?.day != day
            async let sample: ItemPage? = needsSample ? (try? await client.items(type: tab.itemType, sortBy: "Random", limit: 300, seed: day)) : nil
            async let nextUp: [Item]? = tab == .shows ? (try? await client.nextUp()) : nil
            let page = try await primary
            let fetchedPool = await pool
            let fetchedLatest = await latest ?? []
            let fetchedResume = await resume ?? []
            let fetchedSample = await sample
            let fetchedNextUp = await nextUp ?? []
            guard !Task.isCancelled, mine == loadGeneration, isStillActive?() ?? true else { return false }
            let titles = HomeComposer.titles(page.items)
            let nextRecentPreview = Array(titles.prefix(24))
            let heroPool = HomeComposer.titles(fetchedPool?.items ?? titles)
            let nextHero = HomeComposer.heroSlides(pool: heroPool, latest: fetchedLatest, day: day)
            let nextUpNext = HomeComposer.upNext(tab: tab, resume: fetchedResume, nextUp: fetchedNextUp)
            if let fresh = fetchedSample { genrePool = (day, HomeComposer.titles(fresh.items)) }
            var seen = Set<String>()
            let genreSource = ((genrePool?.items ?? []) + titles).filter { seen.insert($0.id).inserted }
            if genreFeatured?.day != day { genreFeatured = (day, nextHero + nextUpNext + Array(titles.prefix(6))) }
            let nextGenres = HomeComposer.genreShelves(genreSource, day: day, featured: genreFeatured?.items ?? [])
            if recent != titles { recent = titles }
            if recentPreview != nextRecentPreview { recentPreview = nextRecentPreview }
            if total != page.totalRecordCount { total = page.totalRecordCount }
            if hero != nextHero { hero = nextHero }
            if upNext != nextUpNext { upNext = nextUpNext }
            if genres != nextGenres { genres = nextGenres }
            failure = nil
            if phase != .ready { phase = .ready }
            let accountKey = account.stored.accountKey
            UpNextSnapshotStore.update(tab: tab, items: upNext, accountKey: accountKey, defaults: widgetDefaults)
            #if canImport(WidgetKit) && os(iOS)
            WidgetCenter.shared.reloadTimelines(ofKind: "CorrosionUpNextWidget")
            #endif
            SpotlightIndexer.index(items: upNext + recentPreview, accountKey: accountKey)
            return true
        } catch {
            guard !Task.isCancelled, mine == loadGeneration, isStillActive?() ?? true else { return false }
            if phase != .ready { phase = .failed("Couldn't load your library.") }
            failure = error
            return false
        }
    }

    /// The last load error, so the view can end the session on a 401.
    var failure: Error?
}

private struct HomeLoadTrigger: Equatable {
    var active: Bool
    var generation: Int
}

struct HomeView: View {
    var tab: LibraryTab
    var account: SessionModel.Account
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    @Environment(NavigationRouter.self) private var router
    @Environment(\.isTabActive) private var isTabActive
    @State private var model: HomeModel
    @State private var loadedGeneration: Int?
    #if os(macOS)
    @Environment(\.couch) private var remote
    #endif
    @State private var path = NavigationPath()

    init(tab: LibraryTab, account: SessionModel.Account) {
        self.tab = tab
        self.account = account
        _model = State(initialValue: HomeModel(tab: tab, account: account))
    }

    var body: some View {
        NavigationStack(path: $path) {
            ScrollViewReader { proxy in
                ScrollView {
                    content(proxy)
                }
            }
            .refreshable { await reload() }
            .scrollIndicators(.hidden)
            .fullBleedHorizontalScroll()
            .background(Theme.canvas.ignoresSafeArea())
            .navigationDestination(for: Route.self) { route in
                switch route {
                case .item(let item): DetailView(item: item, account: account)
                case .series(let item, let seasonId, let seasonNumber):
                    DetailView(item: item, account: account, preferredSeasonId: seasonId, preferredSeasonNumber: seasonNumber)
                case .library(let tab): LibraryGridView(tab: tab, account: account)
                }
            }
            .hideNavigationBar()
        }
        #if os(macOS)
        .modifier(RemoteNavigation(path: $path, page: tab == .movies ? .movies : .shows))
        #endif
        .task(id: HomeLoadTrigger(active: isTabActive, generation: playback.generation)) {
            let generation = playback.generation
            guard !Task.isCancelled, isTabActive, loadedGeneration != generation else { return }
            if await reload(), !Task.isCancelled {
                loadedGeneration = generation
            }
        }
        .onAppear {
            if let pending = router.consumePendingItem(for: tab) {
                path.append(Route.item(pending))
            }
        }
        .onChange(of: router.pendingItems[tab]?.id) { _, _ in
            if let pending = router.consumePendingItem(for: tab) {
                path.append(Route.item(pending))
            }
        }
        .onChange(of: router.resetToken) { _, _ in
            let myAppTab: AppTab = tab == .movies ? .movies : .shows
            if router.selectedTab == myAppTab {
                path = NavigationPath()
            }
        }
    }

    @discardableResult
    private func reload() async -> Bool {
        let loaded = await model.load(
            isStillActive: { session.account?.client === account.client },
            widgetDefaults: session.widgetDefaults
        )
        #if os(iOS)
        if loaded { session.refreshWidgetArtwork() }
        #endif
        if !Task.isCancelled, let error = model.failure as? CorrosionError, error == .unauthorized { session.report(error) }
        return loaded
    }

    @ViewBuilder
    private func content(_ proxy: ScrollViewProxy) -> some View {
        switch model.phase {
        case .loading:
            VStack(alignment: .leading, spacing: Theme.sectionGap) {
                RoundedRectangle(cornerRadius: 0).fill(Theme.surface).heroAspect()
                SkeletonShelf(wide: true, count: 3)
                SkeletonShelf()
            }
            .accessibilityLabel("Loading")
        case .failed(let message):
            VStack(spacing: Theme.sectionGap) {
                Spacer(minLength: 120)
                ErrorRow(text: message) { Task { await reload() } }
            }
        case .ready:
            LazyVStack(alignment: .leading, spacing: Theme.sectionGap) {
                if !model.hero.isEmpty {
                    HeroView(slides: model.hero, client: account.client,
                             onPlay: { item in Task { await Navigation.play(item, account: account, session: session, playback: playback) } },
                             onInfo: { item in path.append(Route.item(item)) },
                             scrollProxy: proxy)
                }
                if !model.upNext.isEmpty {
                    ShelfView(title: "Up Next", items: model.upNext) { item in
                        WideCard(
                            item: item,
                            client: account.client,
                            onInfo: { path.append(Route.item(item)) },
                            onGoToSeries: Route.series(for: item).map { route in
                                { _ in path.append(route) }
                            }
                        ) {
                            Task {
                                if await Navigation.play(item, account: account, session: session, playback: playback),
                                   let route = Route.series(for: item),
                                   path.isEmpty {
                                    path.append(route)
                                }
                            }
                        }
                    }
                }
                if model.recent.isEmpty {
                    EmptyRow(text: account.user.policy.isAdministrator ? "No titles yet. Add a library on the server." : "No titles yet.")
                } else {
                    ShelfView(title: "Recently Added", items: model.recentPreview,
                              trailing: { seeAll }) { item in
                        PosterCard(item: item, client: account.client)
                    }
                    ForEach(model.genres) { shelf in
                        ShelfView(title: shelf.title, items: shelf.items) { item in
                            PosterCard(item: item, client: account.client)
                        }
                    }
                }
                Spacer(minLength: Theme.sectionGap)
            }
        }
    }

    private var seeAll: some View {
        Button { path.append(Route.library(tab)) } label: { Label("All \(tab.title) · \(model.total)", systemImage: "square.grid.2x2") }
            .glassPillStyle()
            .themeFont(Theme.caption, relativeTo: .caption)
    }
}
