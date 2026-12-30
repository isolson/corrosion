import CorrosionKit
import SwiftUI

/// Every title of one type, A–Z, with a letter jump row and paging.
@MainActor @Observable
final class LibraryModel {
    let tab: LibraryTab
    let account: SessionModel.Account
    var letter = "All"
    var items: [Item] = []
    var total = 0
    var loading = false
    var error: String?
    var failure: Error?
    private var generation = 0

    init(tab: LibraryTab, account: SessionModel.Account) {
        self.tab = tab
        self.account = account
    }

    var hasMore: Bool { items.count < total }

    func select(_ letter: String) async {
        self.letter = letter
        items = []
        total = 0
        // Abandon any page in flight for the previous letter.
        generation += 1
        loading = false
        await loadMore()
    }

    /// Pull-to-refresh: fetches page 0 fresh without clearing existing posters until the reply arrives.
    func refresh() async {
        generation += 1
        let mine = generation
        loading = true
        defer { if mine == generation { loading = false } }
        do {
            let page = try await account.client.items(
                type: tab.itemType, sortBy: "SortName", startIndex: 0, limit: 60,
                nameStartsWith: letter == "All" || letter == "#" ? nil : letter,
                nameLessThan: letter == "#" ? "A" : nil
            )
            guard mine == generation else { return }
            items = HomeComposer.titles(page.items)
            total = page.totalRecordCount
            error = nil
            failure = nil
        } catch {
            guard mine == generation else { return }
            self.error = "Couldn't load your library."
            self.failure = error
        }
    }

    func loadMore() async {
        guard !loading else { return }
        loading = true
        generation += 1
        let mine = generation
        defer { if mine == generation { loading = false } }
        do {
            let page = try await account.client.items(
                type: tab.itemType, sortBy: "SortName", startIndex: items.count, limit: 60,
                nameStartsWith: letter == "All" || letter == "#" ? nil : letter,
                nameLessThan: letter == "#" ? "A" : nil
            )
            guard mine == generation else { return }
            items += HomeComposer.titles(page.items)
            total = page.totalRecordCount
            error = nil
            failure = nil
        } catch {
            guard mine == generation else { return }
            self.error = "Couldn't load your library."
            self.failure = error
        }
    }
}

struct LibraryGridView: View {
    var tab: LibraryTab
    var account: SessionModel.Account
    @State private var model: LibraryModel
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback

    init(tab: LibraryTab, account: SessionModel.Account) {
        self.tab = tab
        self.account = account
        _model = State(initialValue: LibraryModel(tab: tab, account: account))
    }

    private static let columns: [GridItem] = [
        GridItem(.adaptive(minimum: Theme.posterWidth, maximum: Theme.posterWidth * 1.3), spacing: Theme.railGap, alignment: .top),
    ]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                Text("All \(tab.title)").themeFont(Theme.heroTitle * 0.66, weight: .bold, relativeTo: .title).foregroundStyle(Theme.text)
                    .padding(.horizontal, Theme.safeInset).padding(.top, 24)
                letters
                if let error = model.error, model.items.isEmpty {
                    ErrorRow(text: error) { Task { await loadMoreCheckingAuth() } }
                } else if model.items.isEmpty, !model.loading {
                    EmptyRow(text: model.letter == "All" ? "No titles yet." : "No titles start with \(model.letter).")
                } else {
                    LazyVGrid(columns: Self.columns, alignment: .leading, spacing: Theme.sectionGap / 2) {
                        let prefetchIndex = max(0, model.items.count - 12)
                        let prefetchId = model.items.indices.contains(prefetchIndex) ? model.items[prefetchIndex].id : nil
                        ForEach(model.items) { item in
                            NavigationLink(value: Route.item(item)) {
                                LibraryGridTile(item: item, client: account.client)
                            }
                            .cardStyle()
                            .itemContextMenu(item)
                            .onAppear {
                                if (item.id == prefetchId || item.id == model.items.last?.id), model.hasMore {
                                    Task { await loadMoreCheckingAuth() }
                                }
                            }
                        }
                    }
                    .padding(.horizontal, Theme.safeInset)
                    if model.loading { ProgressView().tint(Theme.text2).frame(maxWidth: .infinity).padding() }
                }
            }
            .padding(.bottom, Theme.sectionGap)
        }
        .refreshable { await refreshCheckingAuth() }
        .scrollIndicators(.hidden)
        .background(Theme.canvas.ignoresSafeArea())
        .task {
            if model.items.isEmpty { await loadMoreCheckingAuth() }
        }
        .onChange(of: playback.generation) { _, _ in
            guard !model.items.isEmpty else { return }
            Task { await refreshCheckingAuth() }
        }
    }

    private func refreshCheckingAuth() async {
        await model.refresh()
        if let error = model.failure as? CorrosionError, error == .unauthorized { session.report(error) }
    }

    private func loadMoreCheckingAuth() async {
        await model.loadMore()
        if let error = model.failure as? CorrosionError, error == .unauthorized { session.report(error) }
    }

    private var letters: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                ForEach(HomeComposer.letters, id: \.self) { letter in
                    Button(letter) {
                        Task {
                            await model.select(letter)
                            if let error = model.failure as? CorrosionError, error == .unauthorized { session.report(error) }
                        }
                    }
                        .remoteStyle(LetterStyle(selected: letter == model.letter))
                }
            }
            .padding(.horizontal, Theme.safeInset)
            .padding(.vertical, 8)
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
        .focusSectionIfAvailable()
        .haptic(.selection, trigger: model.letter)
        .accessibilityLabel("Jump to letter")
    }
}

struct LibraryGridTile: View {
    var item: Item
    var client: CorrosionClient

    #if os(tvOS)
    /// Insets the single-line caption inside tvOS `.card` buttons so the card's
    /// rounded bottom corners never clip the first letter or trailing ellipsis.
    static let captionInsets = EdgeInsets(top: 8, leading: 14, bottom: 12, trailing: 14)
    #endif

    var body: some View {
        #if os(tvOS)
        VStack(alignment: .leading, spacing: 0) {
            ArtworkImage(url: client.posterURL(item), blurHash: item.blurHash(kind: .primary), fallbackTitle: item.name, aspect: 2 / 3)
                .clipShape(RoundedRectangle(cornerRadius: Theme.cardRadius))
            Text(item.name)
                .themeFont(Theme.caption, weight: .semibold, relativeTo: .caption)
                .foregroundStyle(Theme.text)
                .lineLimit(1)
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(Self.captionInsets)
        }
        #else
        VStack(alignment: .leading, spacing: 8) {
            ArtworkImage(url: client.posterURL(item), blurHash: item.blurHash(kind: .primary), fallbackTitle: item.name, aspect: 2 / 3)
                .clipShape(RoundedRectangle(cornerRadius: Theme.cardRadius))
            Text(item.name)
                .themeFont(Theme.caption, weight: .semibold, relativeTo: .caption)
                .foregroundStyle(Theme.text)
                .lineLimit(1)
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        }
        #endif
    }
}
