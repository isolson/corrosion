import CorrosionKit
import SwiftUI

@MainActor @Observable
final class DetailModel {
    let account: SessionModel.Account
    let preferredSeasonId: String?
    let preferredSeasonNumber: Int?
    var item: Item
    var seasons: [Item] = []
    var episodes: [Item] = []
    var similar: [Item] = []
    var selectedSeason: Item? {
        didSet {
            if selectedSeason?.id != oldValue?.id {
                recomputeSeasonEpisodes()
            }
        }
    }
    private(set) var seasonEpisodes: [Item] = []
    var loaded = false
    var error: String?

    init(item: Item, account: SessionModel.Account, preferredSeasonId: String? = nil, preferredSeasonNumber: Int? = nil) {
        self.item = item
        self.account = account
        self.preferredSeasonId = preferredSeasonId
        self.preferredSeasonNumber = preferredSeasonNumber
    }

    static func initialSeason(in seasons: [Item], seasonId: String?, seasonNumber: Int?) -> Item? {
        if let seasonId, let match = seasons.first(where: { $0.id == seasonId }) {
            return match
        }
        if let seasonNumber, let match = seasons.first(where: { $0.indexNumber == seasonNumber }) {
            return match
        }
        return seasons.first
    }

    private func recomputeSeasonEpisodes() {
        let next: [Item]
        if let season = selectedSeason {
            next = EpisodeOrder.sorted(
                episodes.filter { $0.parentId == season.id || ($0.parentIndexNumber != nil && $0.parentIndexNumber == season.indexNumber) }
            )
        } else {
            next = EpisodeOrder.sorted(episodes)
        }
        if seasonEpisodes != next { seasonEpisodes = next }
    }

    func load() async {
        let client = account.client
        let id = item.id
        let likelySeries = item.type == .series
        do {
            // Fan out item + similar (and seasons + episodes when already known to be a series) in one RTT.
            async let fetchedItem = client.item(id)
            async let fetchedSimilar = try? client.similar(id)
            async let fetchedSeasons: [Item]? = likelySeries ? (try? await client.seasons(seriesId: id)) : nil
            async let fetchedEpisodes: [Item]? = likelySeries ? (try? await client.episodes(seriesId: id)) : nil

            let resolved = try await fetchedItem
            if item != resolved { item = resolved }
            if resolved.type == .series {
                let nextSeasons: [Item]
                let nextEpisodes: [Item]
                if let s = await fetchedSeasons, let e = await fetchedEpisodes {
                    nextSeasons = s.sorted { ($0.indexNumber ?? Int.max) < ($1.indexNumber ?? Int.max) }
                    nextEpisodes = e
                } else {
                    async let s = client.seasons(seriesId: id)
                    async let e = client.episodes(seriesId: id)
                    nextSeasons = try await s.sorted { ($0.indexNumber ?? Int.max) < ($1.indexNumber ?? Int.max) }
                    nextEpisodes = try await e
                }
                if seasons != nextSeasons { seasons = nextSeasons }
                if episodes != nextEpisodes { episodes = nextEpisodes }
                if selectedSeason == nil {
                    selectedSeason = Self.initialSeason(in: seasons, seasonId: preferredSeasonId, seasonNumber: preferredSeasonNumber)
                }
                recomputeSeasonEpisodes()
            }
            let nextSimilar = await fetchedSimilar ?? []
            if similar != nextSimilar { similar = nextSimilar }
            if error != nil { error = nil }
        } catch {
            self.error = (error as? CorrosionError)?.message ?? "Couldn't load this title."
        }
        if !loaded { loaded = true }
    }

    func toggleWatched() async {
        let target = !item.played
        var data = item.userData ?? UserData()
        data.played = target
        if target { data.playbackPositionTicks = 0 }
        item.userData = data
        do {
            try await account.client.setPlayed(target, itemId: item.id, userId: account.user.id)
        } catch {
            data.played = !target
            item.userData = data
            self.error = (error as? CorrosionError)?.message
        }
    }

    func toggleFavorite() async {
        let target = !item.isFavorite
        var data = item.userData ?? UserData()
        data.isFavorite = target
        item.userData = data
        do {
            try await account.client.setFavorite(target, itemId: item.id, userId: account.user.id)
        } catch {
            data.isFavorite = !target
            item.userData = data
            self.error = (error as? CorrosionError)?.message
        }
    }
}

struct DetailView: View {
    var account: SessionModel.Account
    @State private var model: DetailModel
    #if os(tvOS)
    @FocusState private var seasonFocus: String?
    @Namespace private var seasonScope
    #endif
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback

    init(item: Item, account: SessionModel.Account, preferredSeasonId: String? = nil, preferredSeasonNumber: Int? = nil) {
        self.account = account
        _model = State(initialValue: DetailModel(
            item: item,
            account: account,
            preferredSeasonId: preferredSeasonId,
            preferredSeasonNumber: preferredSeasonNumber
        ))
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Theme.sectionGap) {
                hero
                if let error = model.error {
                    ErrorRow(text: error) { Task { await model.load() } }
                }
                if model.item.type == .series {
                    seasons
                }
                if !model.similar.isEmpty {
                    ShelfView(title: "You Might Also Like", items: model.similar) { item in
                        // The open movie sits in its place within its set; selecting it stays here.
                        PosterCard(item: item, client: account.client, action: item.id == model.item.id ? {} : nil)
                    }
                }
                Spacer(minLength: Theme.sectionGap)
            }
        }
        .refreshable { await model.load() }
        .scrollIndicators(.hidden)
        .fullBleedHorizontalScroll()
        .background(Theme.canvas.ignoresSafeArea())
        .task(id: playback.generation) { await model.load() }
        .userActivity(Handoff.viewItemActivityType, element: model.item) { item, activity in
            let payload = HandoffPayload(
                itemId: item.id,
                title: item.displayTitle,
                serverKey: StoredSession.serverIdentity(for: account.stored.serverURL),
                isPlayback: false
            )
            activity.title = item.displayTitle
            activity.isEligibleForHandoff = true
            activity.isEligibleForSearch = false
            activity.userInfo = payload.userInfo
        }
        #if os(iOS)
        .navigationTitle(model.item.displayTitle)
        .toolbarBackground(.hidden, for: .navigationBar)
        #endif
    }

    private var hero: some View {
        ZStack(alignment: .bottomLeading) {
            Color.clear.aspectRatio(16 / 9, contentMode: .fit).frame(maxWidth: .infinity)
            lockup
        }
        .frame(maxWidth: .infinity)
        .background { heroBackdrop }
        .clipped()
        // Full width, so moving up from a card or season far to the right still reaches the actions.
        .focusSectionIfAvailable()
    }

    private var heroBackdrop: some View {
        ZStack {
            GeometryReader { geo in
                let aspect = max(geo.size.width, 1) / max(geo.size.height, 1)
                ArtworkImage(url: account.client.backdropURL(model.item), blurHash: model.item.blurHash(kind: .backdrop), fallbackTitle: model.item.name, aspect: aspect)
            }
            LinearGradient(stops: [
                .init(color: Theme.canvas, location: 0), .init(color: Theme.canvas.opacity(0.9), location: 0.2),
                .init(color: Theme.canvas.opacity(0.4), location: 0.55), .init(color: .clear, location: 1),
            ], startPoint: .bottom, endPoint: .top)
            .allowsHitTesting(false)
        }
    }

    private var lockup: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let logo = account.client.logoURL(model.item) {
                RemoteLogoImage(url: logo) { title }
                    .frame(maxWidth: 420, maxHeight: 120, alignment: .leading)
            } else {
                title
            }
            if !metadata.isEmpty {
                Text(metadata.uppercased()).themeFont(Theme.caption, weight: .semibold, relativeTo: .caption).tracking(0.8).foregroundStyle(Theme.text2)
            }
            if let overview = model.item.overview, !overview.isEmpty {
                Text(overview).themeFont(Theme.body, relativeTo: .body).foregroundStyle(Theme.text2).lineLimit(6)
            }
            actions
        }
        .frame(maxWidth: 760, alignment: .leading)
        .horizontalSafePadding()
        .padding(.bottom, 24)
    }

    private var title: some View {
        Text(model.item.name).themeFont(Theme.heroTitle * 0.85, weight: .bold, relativeTo: .largeTitle).tracking(-Theme.heroTitle * 0.025)
            .foregroundStyle(Theme.text).lineLimit(2).minimumScaleFactor(0.6)
    }

    private var metadata: String {
        if model.item.type == .series {
            var parts: [String] = []
            if let year = model.item.productionYear { parts.append(String(year)) }
            if let rating = model.item.officialRating, !rating.isEmpty { parts.append(rating) }
            if !model.seasons.isEmpty { parts.append("\(model.seasons.count) season\(model.seasons.count == 1 ? "" : "s")") }
            if !model.item.genres.isEmpty { parts.append(model.item.genres.prefix(3).joined(separator: ", ")) }
            return parts.joined(separator: " · ")
        }
        return model.item.metadataLine
    }

    private var actions: some View {
        #if os(iOS)
        DetailActionLayout { playButton } secondary: { secondaryButtons }
            .padding(.top, 6)
        #else
        HStack(spacing: 12) {
            playButton
            secondaryButtons.actionPillStyle()
        }
        .padding(.top, 6)
        #endif
    }

    private var playButton: some View {
        Button {
            Task { await Navigation.play(model.item, account: account, session: session, playback: playback) }
        } label: {
            Label(model.item.isInProgress ? "Resume" : "Play", systemImage: "play.fill")
        }
        .playPillStyle().remotePriority(3)
    }

    @ViewBuilder
    private var secondaryButtons: some View {
        if model.item.isInProgress, model.item.type != .series {
            Button {
                Task { await Navigation.play(model.item, account: account, session: session, playback: playback, fromStart: true) }
            } label: {
                Label("Start Over", systemImage: "arrow.counterclockwise")
            }
            .accessibilityLabel("Start Over")
        }
        if model.item.type != .series {
            Button {
                Task { await model.toggleWatched() }
            } label: {
                Label(model.item.played ? "Watched" : "Mark as Watched", systemImage: model.item.played ? "checkmark.circle.fill" : "checkmark.circle")
            }
            .accessibilityLabel(model.item.played ? "Watched" : "Mark as Watched")
            .haptic(.impactSoft, trigger: model.item.played)
        }
        Button {
            Task { await model.toggleFavorite() }
        } label: {
            Label("Favorite", systemImage: model.item.isFavorite ? "heart.fill" : "heart")
        }
        .accessibilityLabel("Favorite")
        .haptic(.impactSoft, trigger: model.item.isFavorite)
    }

    @ViewBuilder
    private var seasons: some View {
        VStack(alignment: .leading, spacing: 16) {
            if model.seasons.count > 1 {
                ScrollView(.horizontal) {
                    HStack(spacing: seasonSpacing) {
                        ForEach(model.seasons) { season in
                            seasonTab(season)
                        }
                    }
                    .horizontalSafePadding()
                    .padding(.vertical, 8)
                }
                .scrollIndicators(.hidden)
                .scrollClipDisabled()
                .focusSectionIfAvailable()
                .haptic(.selection, trigger: model.selectedSeason?.id)
                #if os(tvOS)
                .focusScope(seasonScope)
                // Focusing a season shows its episodes; no click needed.
                .onChange(of: seasonFocus) { _, id in
                    if let id, model.selectedSeason?.id != id,
                       let season = model.seasons.first(where: { $0.id == id }) {
                        model.selectedSeason = season
                    }
                }
                #endif
            }
            let episodes = model.seasonEpisodes
            if model.loaded, episodes.isEmpty {
                EmptyRow(text: "No episodes in this season.")
            } else {
                LazyVStack(spacing: 8) {
                    ForEach(episodes) { episode in
                        EpisodeRow(episode: episode, client: account.client) {
                            Task { await Navigation.play(episode, account: account, session: session, playback: playback) }
                        }
                    }
                }
                .horizontalSafePadding(Theme.safeInset - 12)
            }
        }
    }

    private func seasonTab(_ season: Item) -> some View {
        let selected = season.id == model.selectedSeason?.id
        #if os(tvOS)
        return Button(season.name) { model.selectedSeason = season }
            .buttonStyle(SeasonTabStyle(selected: selected))
            .focused($seasonFocus, equals: season.id)
            // Moving up from the episodes returns to the season they belong to.
            .prefersDefaultFocus(selected, in: seasonScope)
            .accessibilityAddTraits(selected ? .isSelected : [])
        #else
        return Button(season.name) { model.selectedSeason = season }
            .remoteStyle(LetterStyle(selected: selected, monospaced: false))
            .accessibilityAddTraits(selected ? .isSelected : [])
        #endif
    }

    private var seasonSpacing: CGFloat {
        #if os(tvOS)
        16
        #else
        8
        #endif
    }
}

#if os(tvOS)
/// A season tab sized for the TV: white when focused, a glass pill when selected, plain text otherwise.
struct SeasonTabStyle: ButtonStyle {
    var selected: Bool

    func makeBody(configuration: Configuration) -> some View {
        Styled(configuration: configuration, selected: selected)
    }

    struct Styled: View {
        let configuration: Configuration
        let selected: Bool
        @Environment(\.isFocused) private var focused

        var body: some View {
            configuration.label
                .font(.system(size: Theme.body, weight: selected || focused ? .bold : .semibold))
                .foregroundStyle(focused ? Color.black : selected ? Theme.text : Theme.text2)
                .padding(.horizontal, 28)
                .frame(minHeight: 64)
                .background(focused ? Color.white : selected ? Theme.glassStrong : Color.clear, in: Capsule())
                .overlay(Capsule().stroke(selected && !focused ? Theme.rim : .clear, lineWidth: 1))
                .scaleEffect(configuration.isPressed ? 0.96 : focused ? 1.08 : 1)
                .shadow(color: .black.opacity(focused ? 0.35 : 0), radius: 12, y: 6)
                .animation(.spring(response: 0.25), value: focused)
                .animation(.spring(response: 0.3), value: selected)
        }
    }
}
#endif

/// Prefer labels, then compact secondary controls. Keep Play or Resume readable at every size.
struct DetailActionLayout<Primary: View, Secondary: View>: View {
    @ViewBuilder var primary: () -> Primary
    @ViewBuilder var secondary: () -> Secondary

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 12) {
                primary()
                secondary().actionPillStyle()
            }
            compactRow
            VStack(alignment: .leading, spacing: 12) {
                primary()
                HStack(spacing: 12) { secondary().glassIconStyle() }
            }
            // At accessibility sizes even a single fixed-size pill may exceed the safe area.
            ScrollView(.horizontal) { compactRow }
        }
    }

    private var compactRow: some View {
        HStack(spacing: 12) {
            primary()
            secondary().glassIconStyle()
        }
    }
}
