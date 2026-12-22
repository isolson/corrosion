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

    func loadMore() async {
        guard !loading else { return }
        loading = true
        generation += 1
        let mine = generation
        defer { loading = false }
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
        } catch {
            guard mine == generation else { return }
            self.error = "Couldn't load your library."
        }
    }
}

struct LibraryGridView: View {
    var tab: LibraryTab
    var account: SessionModel.Account
    @State private var model: LibraryModel
    @Environment(SessionModel.self) private var session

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
                Text("All \(tab.title)").font(Theme.display(Theme.heroTitle * 0.66)).foregroundStyle(Theme.text)
                    .padding(.horizontal, Theme.safeInset).padding(.top, 24)
                letters
                if let error = model.error, model.items.isEmpty {
                    ErrorRow(text: error) { Task { await model.loadMore() } }
                } else if model.items.isEmpty, !model.loading {
                    EmptyRow(text: model.letter == "All" ? "No titles yet." : "No titles start with \(model.letter).")
                } else {
                    LazyVGrid(columns: Self.columns, alignment: .leading, spacing: Theme.sectionGap / 2) {
                        ForEach(model.items) { item in
                            NavigationLink(value: Route.item(item)) {
                                VStack(alignment: .leading, spacing: 8) {
                                    ArtworkImage(url: account.client.posterURL(item), blurHash: item.blurHash(kind: .primary), fallbackTitle: item.name, aspect: 2 / 3)
                                        .clipShape(RoundedRectangle(cornerRadius: Theme.cardRadius))
                                    Text(item.name).font(.system(size: Theme.caption, weight: .semibold)).foregroundStyle(Theme.text).lineLimit(1)
                                }
                            }
                            .cardStyle()
                            .onAppear {
                                if item.id == model.items.last?.id, model.hasMore { Task { await model.loadMore() } }
                            }
                        }
                    }
                    .padding(.horizontal, Theme.safeInset)
                    if model.loading { ProgressView().tint(Theme.text2).frame(maxWidth: .infinity).padding() }
                }
            }
            .padding(.bottom, Theme.sectionGap)
        }
        .scrollIndicators(.hidden)
        .background(Theme.canvas.ignoresSafeArea())
        .task { if model.items.isEmpty { await model.loadMore() } }
    }

    private var letters: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                ForEach(HomeComposer.letters, id: \.self) { letter in
                    Button(letter) { Task { await model.select(letter) } }
                        .buttonStyle(LetterStyle(selected: letter == model.letter))
                }
            }
            .padding(.horizontal, Theme.safeInset)
            .padding(.vertical, 8)
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
        .focusSectionIfAvailable()
        .accessibilityLabel("Jump to letter")
    }
}
