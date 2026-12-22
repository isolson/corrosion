import CorrosionKit
import SwiftUI

enum Route: Hashable {
    case item(Item)
    case library(LibraryTab)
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

    init(tab: LibraryTab, account: SessionModel.Account) {
        self.tab = tab
        self.account = account
    }

    func load() async {
        let client = account.client
        do {
            // The primary page decides success; the other rows are best effort.
            // Skip /Shows/NextUp on the Movies tab where it is unused.
            async let primary = client.items(type: tab.itemType, sortBy: "DateCreated", descending: true, limit: 60)
            async let pool = try? client.items(type: tab.itemType, sortBy: "SortName", limit: 100)
            async let latest = try? client.latest(type: tab.itemType, limit: 20)
            async let resume = try? client.resume()
            let day = HomeComposer.daySeed()
            let needsSample = genrePool?.day != day
            async let sample: ItemPage? = needsSample ? (try? await client.items(type: tab.itemType, sortBy: "Random", limit: 300, seed: day)) : nil
            async let nextUp: [Item]? = tab == .shows ? (try? await client.nextUp()) : nil
            let page = try await primary
            let titles = HomeComposer.titles(page.items)
            recent = titles
            recentPreview = Array(titles.prefix(24))
            total = page.totalRecordCount
            let heroPool = HomeComposer.titles(await pool?.items ?? titles)
            hero = HomeComposer.heroSlides(pool: heroPool, latest: await latest ?? [], day: day)
            upNext = HomeComposer.upNext(tab: tab, resume: await resume ?? [], nextUp: await nextUp ?? [])
            if let fresh = await sample { genrePool = (day, HomeComposer.titles(fresh.items)) }
            var seen = Set<String>()
            let genreSource = ((genrePool?.items ?? []) + titles).filter { seen.insert($0.id).inserted }
            genres = HomeComposer.genreShelves(genreSource, day: day, featured: hero + upNext + Array(titles.prefix(6)))
            failure = nil
            phase = .ready
        } catch {
            if phase != .ready { phase = .failed("Couldn't load your library.") }
            failure = error
        }
    }

    /// The last load error, so the view can end the session on a 401.
    var failure: Error?
}

struct HomeView: View {
    var tab: LibraryTab
    var account: SessionModel.Account
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    @State private var model: HomeModel
    @State private var path = NavigationPath()

    init(tab: LibraryTab, account: SessionModel.Account) {
        self.tab = tab
        self.account = account
        _model = State(initialValue: HomeModel(tab: tab, account: account))
    }

    var body: some View {
        NavigationStack(path: $path) {
            ScrollView {
                content
            }
            .scrollIndicators(.hidden)
            .background(Theme.canvas.ignoresSafeArea())
            .navigationDestination(for: Route.self) { route in
                switch route {
                case .item(let item): DetailView(item: item, account: account)
                case .library(let tab): LibraryGridView(tab: tab, account: account)
                }
            }
            .hideNavigationBar()
        }
        .task(id: playback.generation) {
            await model.load()
            if let error = model.failure as? CorrosionError, error == .unauthorized { session.report(error) }
        }
    }

    @ViewBuilder
    private var content: some View {
        switch model.phase {
        case .loading:
            VStack(alignment: .leading, spacing: Theme.sectionGap) {
                RoundedRectangle(cornerRadius: 0).fill(Theme.surface).aspectRatio(Theme.heroAspect, contentMode: .fit)
                SkeletonShelf(wide: true, count: 3)
                SkeletonShelf()
            }
            .accessibilityLabel("Loading")
        case .failed(let message):
            VStack(spacing: Theme.sectionGap) {
                Spacer(minLength: 120)
                ErrorRow(text: message) { Task { await model.load() } }
            }
        case .ready:
            VStack(alignment: .leading, spacing: Theme.sectionGap) {
                if !model.hero.isEmpty {
                    HeroView(slides: model.hero, client: account.client,
                             onPlay: { item in Task { await Navigation.play(item, account: account, session: session, playback: playback) } },
                             onInfo: { item in path.append(Route.item(item)) })
                }
                if !model.upNext.isEmpty {
                    ShelfView(title: "Up Next", items: model.upNext) { item in
                        WideCard(item: item, client: account.client) {
                            Task { await Navigation.play(item, account: account, session: session, playback: playback) }
                        }
                    }
                }
                if model.recent.isEmpty {
                    EmptyRow(text: account.user.policy.isAdministrator ? "No titles yet. Add a library on the server." : "No titles yet.")
                } else {
                    ShelfView(title: "Recently Added", items: model.recentPreview,
                              trailing: AnyView(seeAll)) { item in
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
            .font(.system(size: Theme.caption))
    }
}
