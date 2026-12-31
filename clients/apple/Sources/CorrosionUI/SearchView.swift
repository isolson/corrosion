import CorrosionKit
import SwiftUI

@MainActor @Observable
final class SearchModel {
    let account: SessionModel.Account
    var query = ""
    var groups: [SearchGroup] = []
    var searched = false
    var error: String?
    var channels: [Item] = []
    private var sequence = 0

    init(account: SessionModel.Account) {
        self.account = account
    }

    /// Debounced by the view; late replies are dropped.
    func search() async {
        let term = query.trimmingCharacters(in: .whitespaces)
        sequence += 1
        let mine = sequence
        guard !term.isEmpty else {
            groups = []
            searched = false
            return
        }
        do {
            let hints = try await account.client.searchHints(term)
            guard mine == sequence, !Task.isCancelled else { return }
            groups = SearchGrouper.groups(for: term, hints: hints)
            searched = true
            error = nil
        } catch {
            // A newer keystroke cancelled this search; its replacement reports the outcome.
            guard mine == sequence, !Task.isCancelled else { return }
            groups = []
            searched = true
            self.error = "Couldn't search right now."
        }
    }

    func loadChannels() async {
        guard account.user.policy.enableLiveTvAccess, channels.isEmpty else { return }
        channels = (try? await account.client.channels()) ?? []
    }
}

struct SearchView: View {
    var account: SessionModel.Account
    @State private var model: SearchModel
    #if os(macOS)
    @Environment(\.couch) private var remote
    #endif
    @State private var path = NavigationPath()
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    @Environment(NavigationRouter.self) private var router

    init(account: SessionModel.Account) {
        self.account = account
        _model = State(initialValue: SearchModel(account: account))
    }

    var body: some View {
        NavigationStack(path: $path) {
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.sectionGap) {
                    #if os(macOS)
                    RemoteField(text: $model.query, prompt: "Movies, shows, genres, channels")
                        .padding(.horizontal, Theme.safeInset)
                    #endif
                    if let error = model.error {
                        ErrorRow(text: error) { Task { await model.search() } }
                    } else if model.groups.isEmpty {
                        Text(model.searched ? "No results for “\(model.query)”." : "Search movies, shows, episodes and live channels.")
                            .themeFont(Theme.body, relativeTo: .body).foregroundStyle(Theme.text2)
                            .padding(.horizontal, Theme.safeInset).padding(.top, 40)
                    }
                    ForEach(model.groups) { group in
                        #if os(tvOS)
                        section(group).focusSection()
                        #else
                        section(group).remotePriority(group.title == "Top Result" ? 2 : 0)
                        #endif
                    }
                }
                .padding(.vertical, 24)
            }
            .scrollIndicators(.hidden)
            #if os(tvOS)
            // Keep a full-width focus destination below the inline keyboard, even for short rows.
            .frame(maxWidth: .infinity)
            .focusSection()
            // Inside the stack, the search container tracks these results and scrolls the keyboard away with them.
            .searchable(text: $model.query, prompt: "Movies, shows, genres, channels")
            #endif
            .background(Theme.canvas.ignoresSafeArea())
            .navigationDestination(for: Route.self) { route in
                switch route {
                case .item(let item):
                    DetailView(item: item, account: account)
                case .series(let item, let seasonId, let seasonNumber):
                    DetailView(item: item, account: account, preferredSeasonId: seasonId, preferredSeasonNumber: seasonNumber)
                case .library:
                    EmptyView()
                }
            }
            .navigationTitle("Search")
        }
        #if os(macOS)
        .modifier(RemoteNavigation(path: $path))
        .onAppear {
            remote?.attach($model.query)
            remote?.clearFilter = {
                guard path.isEmpty, !model.query.isEmpty else { return false }
                model.query = ""
                return true
            }
        }
        .onChange(of: model.groups) { _, _ in
            guard path.isEmpty, remote?.keyboard == false else { return }
            Task { @MainActor in remote?.focusDefault() }
        }
        #elseif os(iOS)
        .searchable(text: $model.query, prompt: "Movies, shows, genres, channels")
        #endif
        .task(id: model.query) { [term = model.query] in
            try? await Task.sleep(for: .milliseconds(180))
            // Search only the term this task was started for. A busy main thread can wake an older task
            // before SwiftUI cancels it; the task for the newer term does that search.
            guard !Task.isCancelled, term == model.query else { return }
            await model.search()
        }
        .task { await model.loadChannels() }
        .onAppear { applyPendingSearch() }
        .onChange(of: router.pendingSearchQuery) { _, _ in applyPendingSearch() }
        .onChange(of: router.resetToken) { _, _ in
            if router.selectedTab == .search {
                path = NavigationPath()
                applyPendingSearch()
            }
        }
        .onChange(of: playback.generation) { _, _ in
            guard !model.query.trimmingCharacters(in: .whitespaces).isEmpty else { return }
            Task { await model.search() }
        }
    }

    private func applyPendingSearch() {
        let update = router.consumePendingSearchUpdate()
        if update.shouldUpdate {
            path = NavigationPath()
            model.query = update.query
        }
    }

    @ViewBuilder
    private func section(_ group: SearchGroup) -> some View {
        switch group.title {
        case "Top Result", "Episodes":
            VStack(alignment: .leading, spacing: 12) {
                Text(group.title).themeFont(Theme.shelfTitle, weight: .semibold, relativeTo: .title2).foregroundStyle(Theme.text)
                    .padding(.horizontal, Theme.safeInset)
                ForEach(group.items) { item in
                    if item.type == .tvChannel {
                        channelRow(item)
                    } else if item.type == .episode || group.title == "Top Result" {
                        EpisodeRow(episode: item, client: account.client) { open(item) }
                            .padding(.horizontal, Theme.safeInset - 12)
                    }
                }
            }
        case "Live TV":
            VStack(alignment: .leading, spacing: 12) {
                Text(group.title).themeFont(Theme.shelfTitle, weight: .semibold, relativeTo: .title2).foregroundStyle(Theme.text)
                    .padding(.horizontal, Theme.safeInset)
                ForEach(group.items) { channelRow($0) }
            }
        default:
            ShelfView(title: group.title, items: group.items) { item in
                PosterCard(item: item, client: account.client)
            }
        }
    }

    private func channelRow(_ channel: Item) -> some View {
        ChannelCard(row: GuideRow(channel: channel, now: nil, next: nil), client: account.client, now: .distantPast) {
            Task { await Navigation.tune(channel, channels: model.channels.isEmpty ? [channel] : model.channels, account: account, session: session, playback: playback) }
        }
        .padding(.horizontal, Theme.safeInset)
    }

    private func open(_ item: Item) {
        if item.type == .tvChannel {
            Task { await Navigation.tune(item, channels: model.channels.isEmpty ? [item] : model.channels, account: account, session: session, playback: playback) }
        } else if item.type == .episode {
            Task {
                // Re-fetch authoritative UserData for partial Jellyfin SearchHints so resume ticks aren't lost.
                let target: Item
                if item.userData == nil {
                    target = (try? await account.client.item(item.id)) ?? item
                } else {
                    target = item
                }
                await Navigation.play(target, account: account, session: session, playback: playback)
            }
        } else {
            path.append(Route.item(item))
        }
    }
}
