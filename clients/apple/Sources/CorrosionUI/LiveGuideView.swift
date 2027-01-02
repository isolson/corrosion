import CorrosionKit
import SwiftUI

@MainActor @Observable
final class LiveModel {
    let account: SessionModel.Account
    var rows: [GuideRow] = [] {
        didSet {
            cachedGroups = GuideComposer.groups(in: rows)
            if let group {
                let resolved = GuideComposer.selectedGroup(group, in: cachedGroups)
                if resolved != group { self.group = resolved }
            }
            invalidateFilterCache()
        }
    }
    var channels: [Item] = []
    var loaded = false
    var error: String?
    var failure: Error?
    var now = Date()
    private var refreshGeneration = 0
    var refreshing = false
    var query = "" {
        didSet { if query != oldValue { invalidateFilterCache() } }
    }
    var group: String? {
        didSet { if group != oldValue { invalidateFilterCache() } }
    }

    @ObservationIgnored private var cachedGroups: [String] = []
    @ObservationIgnored private var filterEpoch = 0
    @ObservationIgnored private var filteredCache: (epoch: Int, rows: [GuideRow])?

    /// The big-screen guide's search field is open, even with an empty term.
    var searching = false

    /// Posted after an administrator refreshes the channels from Settings.
    static let channelsRefreshed = Notification.Name("io.github.isolson.corrosion.liveChannelsRefreshed")

    init(account: SessionModel.Account) {
        self.account = account
    }

    private func invalidateFilterCache() {
        filterEpoch += 1
        filteredCache = nil
        gridCache = nil
    }

    /// Category pills; empty when the playlist has fewer than two M3U groups.
    var groups: [String] {
        _ = rows
        return cachedGroups
    }

    /// Rows after the category and text filter. A vanished group falls back to all.
    var filtered: [GuideRow] {
        let currentRows = rows
        let currentGroup = group
        let currentQuery = query
        if let filteredCache, filteredCache.epoch == filterEpoch { return filteredCache.rows }
        let result = GuideComposer.filter(currentRows, group: currentGroup, query: currentQuery)
        filteredCache = (filterEpoch, result)
        return result
    }

    func clearFilter() {
        query = ""
        group = nil
        searching = false
    }

    /// One Back or Escape in the search: clears the term first, then closes the field. False when neither applies.
    @discardableResult
    func clearSearch() -> Bool {
        if !query.isEmpty {
            query = ""
            return true
        }
        guard searching else { return false }
        searching = false
        return true
    }

    /// One Back on the Live TV page: the search as above, then the category.
    func backStep() -> Bool {
        if clearSearch() { return true }
        guard group != nil else { return false }
        group = nil
        return true
    }

    // MARK: Time grid

    /// The time grid's clock. Tests move it.
    @ObservationIgnored var clock: () -> Date = { Date() }

    /// Programmes for the time grid, any channel, covering `gridRange`.
    private(set) var gridPrograms: [Item] = [] {
        didSet { gridCache = nil }
    }
    /// Bumped when channels are refreshed, so the grid refetches at once.
    private(set) var gridEpoch = 0
    @ObservationIgnored private var gridRange: (start: Date, end: Date)?
    @ObservationIgnored private var gridFetchedAt: Date?
    /// Written while views read it, so changes must not notify observers.
    @ObservationIgnored private var gridCache: (start: Date, end: Date, epoch: Int, rows: [GuideGridRow])?

    /// Fetches programmes so [start, end] is covered. Refetches after five minutes so late guide edits appear.
    /// Returns whether the requested window is covered, including by cached listings if a refresh fails.
    @discardableResult
    func ensureGrid(from start: Date, to end: Date) async -> Bool {
        let covered = gridRange.map { $0.start <= start && $0.end >= end } ?? false
        let fresh = gridFetchedAt.map { clock().timeIntervalSince($0) < 300 } ?? false
        if fresh && covered { return true }
        let from = min(start, GuideGrid.slotStart(clock()))
        let until = max(end, start.addingTimeInterval(6 * 3600))
        guard let list = try? await account.client.programs(overlapping: from, until: until), !Task.isCancelled else { return covered }
        if gridPrograms != list { gridPrograms = list }
        gridRange = (from, until)
        gridFetchedAt = clock()
        return true
    }

    /// Grid rows for the filtered channels in [start, end], cached until the inputs change.
    func gridRows(from start: Date, to end: Date) -> [GuideGridRow] {
        // Read observed inputs so SwiftUI tracks changes to rows, filters, or programme data.
        let programs = gridPrograms
        let visible = filtered
        if let gridCache, gridCache.start == start, gridCache.end == end, gridCache.epoch == filterEpoch {
            return gridCache.rows
        }
        let rows = GuideGrid.rows(channels: visible.map(\.channel), programs: programs, from: start, to: end)
        gridCache = (start, end, filterEpoch, rows)
        return rows
    }

    /// Loads channels once (or on user pull-to-refresh) concurrently with airing programmes, then upcoming programmes.
    /// Failures keep the last rows; overlapping refreshes drop stale completions.
    func refresh(reloadChannels: Bool = false) async {
        refreshGeneration += 1
        let mine = refreshGeneration
        let client = account.client
        do {
            let fetchedChannelList: [Item]
            let airingList: [Item]
            if channels.isEmpty || reloadChannels {
                async let fetchedChannels = client.channels()
                async let fetchedAiring = client.airingPrograms()
                fetchedChannelList = try await fetchedChannels
                airingList = try await fetchedAiring
            } else {
                fetchedChannelList = channels
                airingList = try await client.airingPrograms()
            }
            let upcoming = try await client.upcomingPrograms(from: Date(), limit: GuideComposer.upcomingLimit(channelCount: fetchedChannelList.count))
            guard mine == refreshGeneration else { return }
            let nextNow = Date()
            let nextRows = GuideComposer.rows(channels: fetchedChannelList, airing: airingList, upcoming: upcoming, at: nextNow)
            let nextChannels = nextRows.map(\.channel)
            now = nextNow
            if rows != nextRows { rows = nextRows }
            if channels != nextChannels { channels = nextChannels }
            if error != nil { error = nil }
            failure = nil
        } catch {
            guard mine == refreshGeneration else { return }
            self.error = channels.isEmpty ? "Couldn't load the guide." : "Couldn't refresh the guide."
            self.failure = error
        }
        loaded = true
    }

    func refreshChannels() async {
        refreshing = true
        defer { refreshing = false }
        do {
            try await account.client.refreshLiveTv()
            await reloadChannels()
        } catch {
            self.error = (error as? CorrosionError)?.message ?? "Couldn't refresh channels."
            self.failure = error
        }
    }

    /// Reloads channels and the grid after the server refreshed them.
    func reloadChannels() async {
        channels = []
        gridFetchedAt = nil
        gridEpoch += 1
        failure = nil
        await refresh()
    }
}

struct LiveGuideView: View {
    var account: SessionModel.Account
    #if os(macOS)
    @Environment(\.couch) private var remote
    #endif
    @State private var model: LiveModel
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.isTabActive) private var isTabActive

    init(account: SessionModel.Account) {
        self.account = account
        _model = State(initialValue: LiveModel(account: account))
    }

    /// True on the big screen: always on Apple TV, and in Mac Couch Mode.
    private var couch: Bool {
        #if os(tvOS)
        true
        #elseif os(macOS)
        remote?.couchLayout == true
        #else
        false
        #endif
    }

    /// The big screen gets the Apple TV time grid with its preview once channels load.
    /// Pointer and touch layouts, and the loading, empty and error states, keep the channel cards.
    static func showsGrid(couch: Bool, loaded: Bool, hasChannels: Bool) -> Bool {
        couch && loaded && hasChannels
    }

    /// As many columns as fit: three on tvOS and a wide Mac, two on iPad, one on iPhone.
    private var columns: [GridItem] { [GridItem(.adaptive(minimum: Theme.guideCardMin), spacing: 12)] }

    var body: some View {
        NavigationStack {
            Group {
                #if os(tvOS) || os(macOS)
                if Self.showsGrid(couch: couch, loaded: model.loaded, hasChannels: !model.rows.isEmpty) {
                    GuideGridView(model: model, account: account)
                } else {
                    cards
                }
                #else
                cards
                #endif
            }
            .background(Theme.canvas.ignoresSafeArea())
            .hideNavigationBar()
        }
        #if os(macOS)
        .onAppear { bindLiveRemote() }
        .onChange(of: remote?.page) { _, _ in bindLiveRemote() }
        #endif
        .onReceive(NotificationCenter.default.publisher(for: LiveModel.channelsRefreshed)) { _ in
            Task { await model.reloadChannels() }
        }
        .task(id: isTabActive && scenePhase != .background) {
            guard isTabActive, scenePhase != .background else { return }
            while !Task.isCancelled {
                await model.refresh()
                if let error = model.failure as? CorrosionError, error == .unauthorized {
                    session.report(error)
                    return
                }
                try? await Task.sleep(for: .seconds(60))
            }
        }
    }

    #if os(macOS)
    private func bindLiveRemote() {
        guard remote?.page == .live else { return }
        remote?.attach($model.query)
        weak let couchRemote = remote
        remote?.clearFilter = {
            if couchRemote?.couchLayout == true { return model.backStep() }
            guard !model.query.isEmpty || model.group != nil else { return false }
            model.clearFilter()
            return true
        }
    }
    #endif

    /// The channel cards: loading, empty and error states everywhere, and the guide on iPhone, iPad and a Mac window.
    private var cards: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HStack {
                    Text("Live TV").themeFont(Theme.heroTitle * 0.66, weight: .bold, relativeTo: .title).foregroundStyle(Theme.text)
                    Spacer()
                    if account.user.policy.isAdministrator {
                        Button {
                            Task {
                                await model.refreshChannels()
                                if let error = model.failure as? CorrosionError, error == .unauthorized { session.report(error) }
                            }
                        } label: {
                            Label("Refresh channels", systemImage: "arrow.clockwise")
                        }
                        .glassPillStyle()
                        .disabled(model.refreshing)
                    }
                }
                .padding(.horizontal, Theme.safeInset).padding(.top, 24)
                if let error = model.error {
                    ErrorRow(text: error) {
                        Task {
                            await model.refresh()
                            if let error = model.failure as? CorrosionError, error == .unauthorized { session.report(error) }
                        }
                    }
                }
                if model.loaded, model.rows.isEmpty, model.error == nil {
                    EmptyRow(text: account.user.policy.isAdministrator ? "No channels. Check the tuner on the server." : "No channels available.")
                } else if !model.loaded {
                    LazyVGrid(columns: columns, spacing: 12) {
                        ForEach(0..<9, id: \.self) { _ in
                            RoundedRectangle(cornerRadius: 16).fill(Theme.surface).frame(height: Theme.channelTile + 24)
                        }
                    }
                    .padding(.horizontal, Theme.safeInset)
                    .accessibilityLabel("Loading")
                } else if !model.rows.isEmpty {
                    let groups = model.groups
                    if GuideFilterBar.hasContent(groups: groups) {
                        GuideFilterBar(query: $model.query, group: $model.group, groups: groups)
                            .padding(.horizontal, Theme.safeInset)
                    }
                    let visible = model.filtered
                    if visible.isEmpty {
                        EmptyRow(text: "No channels match.", action: ("Clear", "xmark", { model.clearFilter() }))
                    } else {
                        LazyVGrid(columns: columns, alignment: .leading, spacing: 12) {
                            ForEach(visible) { row in
                                ChannelCard(row: row, client: account.client, now: model.now) {
                                    Task { await Navigation.tune(row.channel, channels: model.channels, account: account, session: session, playback: playback) }
                                }
                            }
                        }
                        .padding(.horizontal, Theme.safeInset)
                    }
                }
            }
            .padding(.bottom, Theme.sectionGap)
        }
        .refreshable {
            await model.refresh(reloadChannels: true)
            if let error = model.failure as? CorrosionError, error == .unauthorized { session.report(error) }
        }
        .scrollIndicators(.hidden)
    }
}
