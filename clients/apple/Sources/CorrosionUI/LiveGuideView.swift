import CorrosionKit
import SwiftUI

@MainActor @Observable
final class LiveModel {
    let account: SessionModel.Account
    var rows: [GuideRow] = [] {
        didSet {
            if let group { self.group = GuideComposer.selectedGroup(group, in: groups) }
        }
    }
    var channels: [Item] = []
    var loaded = false
    var error: String?
    var now = Date()
    var refreshing = false
    var query = ""
    var group: String?

    init(account: SessionModel.Account) {
        self.account = account
    }

    /// Category pills; empty when the playlist has fewer than two M3U groups.
    var groups: [String] { GuideComposer.groups(in: rows) }

    /// Rows after the category and text filter. A vanished group falls back to all.
    var filtered: [GuideRow] {
        GuideComposer.filter(rows, group: group, query: query)
    }

    func clearFilter() {
        query = ""
        group = nil
    }

    /// Loads channels once (concurrently with airing programmes), then upcoming programmes.
    /// Failures keep the last rows.
    func refresh() async {
        let client = account.client
        do {
            let airingList: [Item]
            if channels.isEmpty {
                async let fetchedChannels = client.channels()
                async let fetchedAiring = client.airingPrograms()
                channels = try await fetchedChannels
                airingList = try await fetchedAiring
            } else {
                airingList = try await client.airingPrograms()
            }
            let upcoming = try await client.upcomingPrograms(from: Date(), limit: GuideComposer.upcomingLimit(channelCount: channels.count))
            now = Date()
            rows = GuideComposer.rows(channels: channels, airing: airingList, upcoming: upcoming, at: now)
            channels = rows.map(\.channel)
            error = nil
        } catch {
            self.error = channels.isEmpty ? "Couldn't load the guide." : "Couldn't refresh the guide."
        }
        loaded = true
    }

    func refreshChannels() async {
        refreshing = true
        defer { refreshing = false }
        do {
            try await account.client.refreshLiveTv()
            channels = []
            await refresh()
        } catch {
            self.error = (error as? CorrosionError)?.message ?? "Couldn't refresh channels."
        }
    }
}

struct LiveGuideView: View {
    var account: SessionModel.Account
    @State private var model: LiveModel
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    @Environment(\.scenePhase) private var scenePhase

    init(account: SessionModel.Account) {
        self.account = account
        _model = State(initialValue: LiveModel(account: account))
    }

    /// As many columns as fit: three on tvOS and a wide Mac, two on iPad, one on iPhone.
    private var columns: [GridItem] { [GridItem(.adaptive(minimum: Theme.guideCardMin), spacing: 12)] }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    HStack {
                        Text("Live TV").font(Theme.display(Theme.heroTitle * 0.66)).foregroundStyle(Theme.text)
                        Spacer()
                        if account.user.policy.isAdministrator {
                            Button {
                                Task { await model.refreshChannels() }
                            } label: {
                                Label("Refresh channels", systemImage: "arrow.clockwise")
                            }
                            .glassPillStyle()
                            .disabled(model.refreshing)
                        }
                    }
                    .padding(.horizontal, Theme.safeInset).padding(.top, 24)
                    if let error = model.error {
                        ErrorRow(text: error) { Task { await model.refresh() } }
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
            .scrollIndicators(.hidden)
            .background(Theme.canvas.ignoresSafeArea())
            .hideNavigationBar()
        }
        .task(id: scenePhase) {
            guard scenePhase != .background else { return }
            while !Task.isCancelled {
                await model.refresh()
                try? await Task.sleep(for: .seconds(60))
            }
        }
    }
}
