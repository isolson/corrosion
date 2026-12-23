#if os(tvOS)
import CorrosionKit
import SwiftUI

/// The Apple TV guide: a muted live preview and the focused programme on top,
/// channels down and half-hour slots across below. Moving past the right edge
/// pages the window forward 30 minutes; moving past the left edge pages back, never before now.
/// Inside the live player, `onPlay` tunes the player instead and the preview stays off,
/// so the grid never takes a second lease.
struct GuideGridView: View {
    var model: LiveModel
    var account: SessionModel.Account
    var startChannelId: String?
    var onPlay: ((Item) -> Void)?
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    @Environment(\.scenePhase) private var scenePhase
    @State private var preview: GuidePreview
    @State private var windowStart = GuideGrid.slotStart(Date())
    @FocusState private var focused: String?
    @State private var selection: (row: GuideGridRow, cell: GuideGridCell?)?
    @State private var previewTeardownToken: UUID?

    static let visibleSlots = 4
    static let channelColumn: CGFloat = 330
    static let rowHeight: CGFloat = 88
    static let gap: CGFloat = 6

    init(model: LiveModel, account: SessionModel.Account, startChannelId: String? = nil, onPlay: ((Item) -> Void)? = nil) {
        self.model = model
        self.account = account
        self.startChannelId = startChannelId
        self.onPlay = onPlay
        _preview = State(initialValue: GuidePreview(account: account))
    }

    private var windowEnd: Date { windowStart.addingTimeInterval(Double(Self.visibleSlots) * GuideGrid.slot) }

    var body: some View {
        let rows = model.gridRows(from: windowStart, to: windowEnd)
        let now = Date()
        let canPageBack = windowStart > GuideGrid.slotStart(now)
        VStack(alignment: .leading, spacing: 18) {
            GuideHeaderView(preview: preview, selection: selection, client: account.client, showPreview: onPlay == nil)
            HStack(spacing: 16) {
                if GuideFilterBar.hasContent(groups: model.groups) {
                    GuideFilterBar(query: Bindable(model).query, group: Bindable(model).group, groups: model.groups)
                }
                Spacer(minLength: 0)
                if account.user.policy.isAdministrator {
                    Button {
                        Task {
                            await model.refreshChannels()
                            if let error = model.failure as? CorrosionError, error == .unauthorized { session.report(error) }
                        }
                    } label: { Label("Refresh channels", systemImage: "arrow.clockwise") }
                        .glassPillStyle()
                        .disabled(model.refreshing)
                }
            }
            GeometryReader { geo in
                let perMinute = max(1, (geo.size.width - Self.channelColumn - Self.gap * 2) / CGFloat(Self.visibleSlots * 30))
                VStack(alignment: .leading, spacing: 8) {
                    timeHeader(perMinute: perMinute)
                    ScrollViewReader { proxy in
                        ScrollView {
                            LazyVStack(alignment: .leading, spacing: Self.gap) {
                                ForEach(rows) { row in
                                    GuideGridRowView(
                                        row: row,
                                        perMinute: perMinute,
                                        now: now,
                                        canPageBack: canPageBack,
                                        client: account.client,
                                        focused: $focused,
                                        onPlay: { channel in Task { await play(channel) } },
                                        onChoose: { cell, row in Task { await choose(cell, in: row) } }
                                    )
                                    .id(row.id)
                                }
                            }
                            .padding(.vertical, 6)
                        }
                        .scrollClipDisabled()
                        .overlay(alignment: .topLeading) { nowLine(perMinute: perMinute) }
                        .onAppear {
                            guard let id = startChannelId else { return }
                            proxy.scrollTo(id, anchor: .center)
                            Task { @MainActor in focused = "\(id)|channel" }
                        }
                    }
                }
            }
        }
        .padding(.horizontal, Theme.safeInset)
        .task(id: "\(windowStart.timeIntervalSince1970)|\(model.gridEpoch)") {
            // ensureGrid refetches only when the window is uncovered or the data is five minutes old.
            while !Task.isCancelled {
                await model.ensureGrid(from: windowStart, to: windowEnd)
                try? await Task.sleep(for: .seconds(60))
            }
        }
        .onChange(of: focused) { _, id in focusChanged(id, rows: rows) }
        .onChange(of: playback.screen == nil) { _, closed in
            // Back from full screen: preview the focused channel again.
            if closed, let row = selection?.row { preview.focus(row.channel) }
        }
        .onChange(of: scenePhase) { _, phase in
            if phase != .active { Task { await preview.stop() } }
        }
        .onAppear {
            let guidePreview = preview
            previewTeardownToken = playback.registerLiveTeardown {
                await guidePreview.stop()
            }
        }
        .onDisappear {
            let token = previewTeardownToken
            previewTeardownToken = nil
            let guidePreview = preview
            let stopTask = Task { @MainActor in
                await guidePreview.stop()
            }
            playback.trackPendingLiveTeardown(stopTask, unregistering: token)
        }
    }

    // MARK: Grid

    private func timeHeader(perMinute: CGFloat) -> some View {
        HStack(spacing: 0) {
            Text(windowStart, format: .dateTime.weekday(.abbreviated).month(.abbreviated).day())
                .font(.system(size: Theme.caption, weight: .semibold)).foregroundStyle(Theme.text2)
                .frame(width: Self.channelColumn + Self.gap, alignment: .leading)
            ForEach(GuideGrid.slots(from: windowStart, count: Self.visibleSlots), id: \.self) { slot in
                Text(Format.time(slot)).font(.system(size: Theme.caption, weight: .semibold)).foregroundStyle(Theme.text2)
                    .frame(width: 30 * perMinute, alignment: .leading)
            }
        }
    }

    private func nowLine(perMinute: CGFloat) -> some View {
        TimelineView(.periodic(from: .now, by: 30)) { context in
            let minutes = context.date.timeIntervalSince(windowStart) / 60
            if minutes >= 0, minutes < Double(Self.visibleSlots * 30) {
                Rectangle().fill(Theme.accent).frame(width: 2)
                    .offset(x: Self.channelColumn + Self.gap + CGFloat(minutes) * perMinute)
                    .allowsHitTesting(false)
            }
        }
    }

    // MARK: Actions

    private func focusChanged(_ id: String?, rows: [GuideGridRow]) {
        guard let id, let sep = id.firstIndex(of: "|") else { return }
        let rowId = String(id[..<sep])
        guard let row = rows.first(where: { $0.id == rowId }) else { return }
        let key = String(id[id.index(after: sep)...])
        switch key {
        case "edge":
            // Page forward and land on the programme that starts at the old right edge.
            let edge = windowEnd
            windowStart = windowStart.addingTimeInterval(GuideGrid.slot)
            refocus(row: row.id, at: edge)
        case "back":
            let edge = windowStart.addingTimeInterval(-1)
            windowStart = max(GuideGrid.slotStart(Date()), windowStart.addingTimeInterval(-GuideGrid.slot))
            refocus(row: row.id, at: edge)
        case "channel":
            selection = (row, GuideGrid.cell(in: row, at: Date()))
            if onPlay == nil { preview.focus(row.channel) }
        default:
            selection = (row, row.cells.first { $0.id == key })
            if onPlay == nil { preview.focus(row.channel) }
        }
    }

    private func refocus(row id: String, at date: Date) {
        Task { @MainActor in
            let rows = model.gridRows(from: windowStart, to: windowEnd)
            guard let row = rows.first(where: { $0.id == id }), let cell = GuideGrid.cell(in: row, at: date) else { return }
            focused = "\(row.id)|\(cell.id)"
        }
    }

    private func choose(_ cell: GuideGridCell, in row: GuideGridRow) async {
        if let program = cell.program, let start = Format.date(program.startDate), start > Date() {
            session.toast = Toast("\(program.name) starts at \(Format.time(start)).")
            return
        }
        await play(row.channel)
    }

    /// Full screen. The preview hands over its lease when it already shows this channel.
    private func play(_ channel: Item) async {
        if let onPlay {
            onPlay(channel)
            return
        }
        if preview.tune?.channel.id == channel.id, let tune = await preview.handOff() {
            playback.presentLive(tune, channels: model.channels, client: account.client)
            return
        }
        await preview.stop()
        await Navigation.tune(channel, channels: model.channels, account: account, session: session, playback: playback)
    }
}

/// Isolated header so live preview state transitions (tuning, playing, failed) do not re-evaluate the grid below.
private struct GuideHeaderView: View {
    var preview: GuidePreview
    var selection: (row: GuideGridRow, cell: GuideGridCell?)?
    var client: CorrosionClient
    var showPreview: Bool

    var body: some View {
        HStack(alignment: .top, spacing: 36) {
            if showPreview { previewBox }
            info.frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(height: 270)
        .padding(.top, 12)
    }

    private var previewBox: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 16).fill(Color.black)
            PlayerLayerView(player: preview.player)
            if preview.tune == nil {
                if preview.failed {
                    Text("Channel unavailable").font(.system(size: Theme.caption)).foregroundStyle(Theme.text2)
                } else if preview.tuning {
                    ProgressView().tint(Theme.text2)
                } else if let channel = selection?.row.channel {
                    ChannelLogo(channel: channel, client: client, size: 96)
                }
            }
        }
        .frame(width: 480, height: 270)
        .clipShape(RoundedRectangle(cornerRadius: 16))
        .accessibilityLabel("Preview")
    }

    @ViewBuilder
    private var info: some View {
        if let selection {
            let channel = selection.row.channel
            let program = selection.cell?.program
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    if let number = channel.number {
                        Text(number).font(.system(size: Theme.caption, weight: .semibold, design: .monospaced)).foregroundStyle(Theme.text3)
                    }
                    Text(selection.row.displayName).font(.system(size: Theme.caption, weight: .semibold)).foregroundStyle(Theme.text2)
                    if let cell = selection.cell, cell.isAiring(at: Date()) { LiveBadge() }
                }
                Text(program?.name ?? "No guide information")
                    .font(.system(size: Theme.shelfTitle * 1.3, weight: .bold)).foregroundStyle(Theme.text).lineLimit(2)
                if let cell = selection.cell, cell.program != nil,
                   let start = cell.programStart ?? Format.date(cell.program?.startDate),
                   let end = cell.programEnd ?? Format.date(cell.program?.endDate) {
                    Text("\(cell.startLabel ?? Format.time(start)) – \(Format.time(end))").font(.system(size: Theme.body)).foregroundStyle(Theme.text2)
                }
                if let overview = program?.overview, !overview.isEmpty {
                    Text(overview).font(.system(size: Theme.body)).foregroundStyle(Theme.text2).lineLimit(3)
                }
            }
        } else {
            Text("Live TV").font(Theme.display(Theme.heroTitle * 0.66)).foregroundStyle(Theme.text)
        }
    }
}

/// One channel row in the time grid, using precomputed display names and timestamps.
private struct GuideGridRowView: View {
    var row: GuideGridRow
    var perMinute: CGFloat
    var now: Date
    var canPageBack: Bool
    var client: CorrosionClient
    var focused: FocusState<String?>.Binding
    var onPlay: (Item) -> Void
    var onChoose: (GuideGridCell, GuideGridRow) -> Void

    var body: some View {
        HStack(spacing: GuideGridView.gap) {
            Button { onPlay(row.channel) } label: { channelLabel }
                .buttonStyle(GridCellStyle(live: false))
                .focused(focused, equals: "\(row.id)|channel")
            if canPageBack {
                // Focus lands here when moving left off the first block; it pages back toward now.
                Color.white.opacity(0.001).frame(width: 2, height: GuideGridView.rowHeight)
                    .focusable()
                    .focused(focused, equals: "\(row.id)|back")
            }
            ForEach(row.cells) { cell in
                Button { onChoose(cell, row) } label: { cellLabel(cell) }
                    .buttonStyle(GridCellStyle(live: cell.isAiring(at: now)))
                    .frame(width: max(8, CGFloat(cell.minutes) * perMinute - GuideGridView.gap))
                    .focused(focused, equals: "\(row.id)|\(cell.id)")
            }
            // Focus lands here when moving right past the window; it pages forward.
            Color.white.opacity(0.001).frame(width: 2, height: GuideGridView.rowHeight)
                .focusable()
                .focused(focused, equals: "\(row.id)|edge")
        }
        .frame(height: GuideGridView.rowHeight)
    }

    private var channelLabel: some View {
        HStack(spacing: 12) {
            ChannelLogo(channel: row.channel, client: client, size: 56)
            VStack(alignment: .leading, spacing: 2) {
                if let number = row.channel.number {
                    Text(number).font(.system(size: Theme.caption, weight: .semibold, design: .monospaced)).foregroundStyle(Theme.text3)
                }
                Text(row.displayName).font(.system(size: Theme.body, weight: .semibold)).lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .frame(width: GuideGridView.channelColumn, height: GuideGridView.rowHeight, alignment: .leading)
    }

    private func cellLabel(_ cell: GuideGridCell) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text((cell.continued ? "‹ " : "") + (cell.program?.name ?? "No information"))
                .font(.system(size: Theme.body, weight: .semibold)).lineLimit(1)
            if let label = cell.startLabel {
                Text(label).font(.system(size: Theme.caption)).foregroundStyle(Theme.text3).lineLimit(1)
            }
        }
        .padding(.horizontal, 14)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
    }
}

/// Flat guide blocks: brighter when airing, white when focused.
struct GridCellStyle: ButtonStyle {
    var live: Bool

    func makeBody(configuration: Configuration) -> some View {
        Styled(configuration: configuration, live: live)
    }

    struct Styled: View {
        let configuration: Configuration
        let live: Bool
        @Environment(\.isFocused) private var focused

        var body: some View {
            configuration.label
                .foregroundStyle(focused ? Color.black : Theme.text)
                .background(focused ? Color.white : live ? Theme.glassStrong : Theme.glass, in: RoundedRectangle(cornerRadius: 10))
                .scaleEffect(configuration.isPressed ? 0.97 : 1)
                .animation(.easeOut(duration: 0.12), value: focused)
        }
    }
}
#endif
