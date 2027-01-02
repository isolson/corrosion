#if os(tvOS) || os(macOS)
import CorrosionKit
import SwiftUI

/// The Apple TV guide, also shown in Mac Couch Mode: a muted live preview and the focused programme on top,
/// channels down and half-hour slots across below. Moving past the right edge
/// pages the window forward 30 minutes; moving past the left edge pages back, never before now.
/// A window the clock has passed moves to now; one paged ahead stays.
/// Inside the live player, `onPlay` tunes the player instead and the preview stays off,
/// so the grid never takes a second lease.
///
/// Apple TV moves focus with the system focus engine. The Mac couch remote has no focus engine, so every
/// block is a `CouchRemote` target that steers by the grid's rows and times instead of by geometry.
/// The rows scroll inside a clipped `ScrollView`: a row scrolled past the top never draws over the
/// time header, the preview or the tab bar.
struct GuideGridView: View {
    var model: LiveModel
    var account: SessionModel.Account
    var startChannelId: String?
    var onPlay: ((Item) -> Void)?
    private let tick: Duration
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    #if os(tvOS)
    @Environment(\.scenePhase) private var scenePhase
    #endif
    @State private var preview: GuidePreview
    @State private var windowStart: Date
    @State private var selection: (row: GuideGridRow, cell: GuideGridCell?)?
    @State private var previewTeardownToken: UUID?
    /// The last block focused in the rows, where closing the search returns.
    @State private var lastGridFocus: String?
    #if os(tvOS)
    @FocusState private var focused: String?
    #else
    /// The block the couch remote last selected in the grid.
    @State private var focused: String?
    /// A block the grid moved focus to itself. Its remote target takes the selection once it exists.
    @State private var claim: String?
    /// False while the window is closed, minimized or covered, or the app is hidden.
    @State private var windowPresent = true
    @Environment(\.couch) private var remote
    /// The couch remote has the search field selected.
    @State private var fieldSelected = false
    #endif

    static let visibleSlots = 4
    static let gap: CGFloat = 6
    #if os(tvOS)
    static let channelColumn: CGFloat = 330
    static let rowHeight: CGFloat = 88
    static let logoSize: CGFloat = 56
    static let previewSize = CGSize(width: 480, height: 270)
    #else
    static let channelColumn: CGFloat = 240
    static let rowHeight: CGFloat = 64
    static let logoSize: CGFloat = 40
    static let previewSize = CGSize(width: 384, height: 216)
    #endif

    init(model: LiveModel, account: SessionModel.Account, startChannelId: String? = nil,
         previewDelay: Duration = .seconds(2), tick: Duration = .seconds(60), onPlay: ((Item) -> Void)? = nil) {
        self.model = model
        self.account = account
        self.startChannelId = startChannelId
        self.onPlay = onPlay
        self.tick = tick
        _windowStart = State(initialValue: GuideGrid.slotStart(model.clock()))
        _preview = State(initialValue: GuidePreview(account: account, delay: previewDelay))
    }

    private var windowEnd: Date { end(of: windowStart) }
    private func end(of start: Date) -> Date { start.addingTimeInterval(Double(Self.visibleSlots) * GuideGrid.slot) }

    var body: some View {
        let rows = model.gridRows(from: windowStart, to: windowEnd)
        let now = model.clock()
        let canPageBack = windowStart > GuideGrid.slotStart(now)
        // Only the preview and programme above the time axis; the categories and search sit under the programme.
        VStack(alignment: .leading, spacing: 18) {
            GuideHeaderView(preview: preview, selection: selection, client: account.client,
                            showPreview: onPlay == nil, pills: pillsRow)
            GeometryReader { geo in
                let perMinute = max(1, (geo.size.width - Self.channelColumn - Self.gap * 2) / CGFloat(Self.visibleSlots * 30))
                VStack(alignment: .leading, spacing: 8) {
                    timeHeader(perMinute: perMinute)
                    ScrollViewReader { proxy in
                        // Clipped: blocks only change colour on focus, so nothing needs to draw outside.
                        // The vertical padding keeps the pressed first and last rows inside.
                        ScrollView {
                            LazyVStack(alignment: .leading, spacing: Self.gap) {
                                ForEach(rows) { row in
                                    GuideGridRowView(
                                        row: row,
                                        perMinute: perMinute,
                                        now: now,
                                        canPageBack: canPageBack,
                                        client: account.client,
                                        focusable: focusable,
                                        first: row.id == rows.first?.id,
                                        onPlay: { channel in Task { await play(channel) } },
                                        onChoose: { cell, row in Task { await choose(cell, in: row) } }
                                    )
                                    .id(row.id)
                                }
                            }
                            .padding(.vertical, 6)
                        }
                        .scrollIndicators(.hidden)
                        .overlay(alignment: .topLeading) { nowLine(perMinute: perMinute) }
                        #if os(macOS)
                        .onChange(of: focused) { _, id in
                            if let row = rows.first(where: { id?.hasPrefix($0.id + "|") == true }) { proxy.scrollTo(row.id) }
                        }
                        #endif
                        .onAppear {
                            guard let id = startChannelId else { return }
                            proxy.scrollTo(id, anchor: .center)
                            Task { @MainActor in setFocus("\(id)|channel") }
                        }
                    }
                }
            }
        }
        .padding(.horizontal, Theme.safeInset)
        .task(id: "\(windowStart.timeIntervalSince1970)|\(model.gridEpoch)|\(inFront)") {
            var retried = false
            while !Task.isCancelled {
                // Listings load before the window moves, so focus lands on a programme and not a gap.
                let start = max(windowStart, GuideGrid.slotStart(model.clock()))
                let covered = await model.ensureGrid(from: start, to: end(of: start))
                guard !Task.isCancelled else { return }
                if start > windowStart {
                    if covered {
                        moveWindow(to: start)
                    } else if !retried {
                        // Keep the focused block while the connection wakes up. Retry once before the next tick.
                        retried = true
                        try? await Task.sleep(for: min(tick, .seconds(1)))
                        continue
                    }
                }
                try? await Task.sleep(for: tick)
            }
        }
        .onChange(of: focused) { _, id in focusChanged(id, rows: rows) }
        #if os(macOS)
        .onChange(of: typing) { _, now in
            // The keyboard or voice search closed: the field closes and focus returns to the rows.
            guard !now else { return }
            model.searching = false
            returnToGrid()
        }
        .onChange(of: model.searching) { _, open in
            // Back closed the field while the remote was on it: focus returns to the rows.
            if !open, fieldSelected, model.query.isEmpty { returnToGrid() }
        }
        // Changing pages resets it; the Live TV guide under a player keeps it.
        .onAppear { remote?.clearFieldOnBack = true }
        #endif
        .onChange(of: playback.screen == nil) { _, closed in
            // Back from full screen: preview the focused channel again. Opening a player stops the
            // preview; a hand-off has already given its lease away, so this closes only a stray tune.
            if closed { resumePreview() } else { preview.beginStop() }
        }
        #if os(tvOS)
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { resumePreview() } else { preview.beginStop() }
        }
        #else
        // A Mac scene phase follows the app, not this window, so the window itself decides.
        .background(WindowPresence { present in
            windowPresent = present
            if present { resumePreview() } else { preview.beginStop() }
        })
        #endif
        .onAppear {
            let guidePreview = preview
            previewTeardownToken = playback.registerLiveTeardown {
                await guidePreview.stop()
            }
        }
        .onDisappear {
            let token = previewTeardownToken
            previewTeardownToken = nil
            let stopTask = preview.beginStop()
            playback.trackPendingLiveTeardown(stopTask, unregistering: token)
        }
    }

    // MARK: Categories and search

    /// The search field shows while it is in use or holds a term.
    private var searchVisible: Bool {
        model.searching || typing || !model.query.isEmpty
    }

    /// The couch remote's keyboard or voice input is writing into the search.
    private var typing: Bool {
        #if os(macOS)
        remote?.keyboard == true || remote?.listening == true
        #else
        false
        #endif
    }

    /// The playlist's categories, and the search field while it is open, under the programme info.
    @ViewBuilder
    private var pillsRow: some View {
        let groups = model.groups
        VStack(alignment: .leading, spacing: 0) {
            #if os(tvOS)
            if !searchVisible {
                // Focus lands here when moving up from the categories (or the top row without them);
                // it opens the search field. The Siri Remote has no search button.
                Color.white.opacity(0.001).frame(maxWidth: .infinity).frame(height: 2)
                    .focusable()
                    .focused($focused, equals: Self.searchEdgeID)
            }
            #endif
            if searchVisible || groups.count >= 2 {
                ScrollView(.horizontal) {
                    HStack(spacing: 10) {
                        if searchVisible { searchField }
                        if groups.count >= 2 {
                            groupPill(nil, title: "All", glyph: "square.stack.3d.up")
                            ForEach(groups, id: \.self) { groupPill($0, title: $0, glyph: "number") }
                        }
                    }
                    // Room for the focused pill's lift inside the clipped row.
                    .padding(.vertical, 8).padding(.horizontal, 4)
                }
                .scrollIndicators(.hidden)
                .accessibilityLabel("Categories")
            }
        }
    }

    private func groupPill(_ group: String?, title: String, glyph: String) -> some View {
        focusable(
            Button { model.group = group } label: { Label(title, systemImage: glyph) }
                .buttonStyle(GuidePillStyle(selected: model.group == group)),
            id: Self.pillID(group)
        ) { model.group = group }
    }

    @ViewBuilder
    private var searchField: some View {
        #if os(tvOS)
        // Select opens the system keyboard; the grid filters as the term changes.
        TextField("Search channels and shows", text: Bindable(model).query)
            .frame(width: 520)
            .focused($focused, equals: Self.searchID)
            .onExitCommand { closeSearchStep() }
            .accessibilityLabel("Search Live TV")
        #else
        focusable(
            Button { openKeyboard() } label: {
                SearchFieldLabel(term: model.query, listening: remote?.listening == true) { selected in
                    // Selecting the field opens it; the remote leaving it empty closes it.
                    fieldSelected = selected
                    if selected { model.searching = true } else if model.query.isEmpty, !typing { model.searching = false }
                }
            }
            .buttonStyle(GuidePillStyle(selected: false)),
            id: Self.searchID
        ) { openKeyboard() }
        .accessibilityLabel("Search Live TV")
        .overlay(alignment: .trailing) {
            // As on the web: a × inside the field while it holds a term. It clears the term and keeps the field open.
            if !model.query.isEmpty {
                Button {
                    model.query = ""
                    model.searching = true
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: Theme.body + 2))
                        .foregroundStyle(Theme.text2)
                        .padding(.horizontal, 12)
                        .frame(maxHeight: .infinity)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Clear search")
            }
        }
        #endif
    }

    #if os(macOS)
    private func openKeyboard() {
        model.searching = true
        remote?.attach(Bindable(model).query)
        remote?.input(.keyboard)
    }
    #endif

    #if os(tvOS)
    /// Menu in the field: the first press clears the term, the next closes the field and returns to the grid.
    private func closeSearchStep() {
        if model.clearSearch(), !model.searching { returnToGrid() }
    }
    #endif

    /// Back to the block the grid had before the search took focus, else the top row's programme on now.
    private func returnToGrid() {
        let rows = model.gridRows(from: windowStart, to: windowEnd)
        if let last = lastGridFocus, rows.contains(where: { last.hasPrefix($0.id + "|") }) {
            setFocus(last)
        } else if let row = rows.first, let cell = GuideGrid.cell(in: row, at: model.clock()) {
            setFocus("\(row.id)|\(cell.id)")
        }
    }

    static let searchID = "search"
    static let searchEdgeID = "search-edge"
    static func pillID(_ group: String?) -> String { "pill|" + (group ?? "") }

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

    private var focusable: GuideFocus {
        #if os(tvOS)
        GuideFocus(focused: $focused)
        #else
        GuideFocus(focused: $focused, claim: $claim, step: step)
        #endif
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
        if id == Self.searchEdgeID {
            // Up from the categories opens the search field and moves into it.
            model.searching = true
            Task { @MainActor in setFocus(Self.searchID) }
            return
        }
        if id == Self.searchID {
            model.searching = true
        } else if model.query.isEmpty, !typing {
            // Leaving an empty field closes it.
            model.searching = false
        }
        guard let id, let row = rows.first(where: { id.hasPrefix($0.id + "|") }) else { return }
        lastGridFocus = id
        let key = String(id.dropFirst(row.id.count + 1))
        switch key {
        case "edge": pageForward(row: row.id)
        case "back": pageBack(row: row.id)
        case "channel":
            selection = (row, GuideGrid.cell(in: row, at: model.clock()))
            if previewAllowed { preview.focus(row.channel) }
        default:
            selection = (row, row.cells.first { $0.id == key })
            if previewAllowed { preview.focus(row.channel) }
        }
    }

    /// Pages forward and lands on the programme that starts at the old right edge.
    private func pageForward(row id: String) {
        let edge = windowEnd
        windowStart = windowStart.addingTimeInterval(GuideGrid.slot)
        refocus(row: id, at: edge)
    }

    /// Pages back toward now, never before it, and lands on the programme before the old left edge.
    private func pageBack(row id: String) {
        let edge = windowStart.addingTimeInterval(-1)
        windowStart = max(GuideGrid.slotStart(model.clock()), windowStart.addingTimeInterval(-GuideGrid.slot))
        refocus(row: id, at: edge)
    }

    /// Moves a past window to `start`. Focus stays on its block, or goes to the programme on now if that block is gone.
    private func moveWindow(to start: Date) {
        let inGrid = gridFocused
        windowStart = start
        guard let last = lastGridFocus,
              let row = model.gridRows(from: start, to: end(of: start)).first(where: { last.hasPrefix($0.id + "|") }) else { return }
        let key = String(last.dropFirst(row.id.count + 1))
        let airing = GuideGrid.cell(in: row, at: model.clock())
        let kept = row.cells.first { $0.id == key }
        selection = (row, kept ?? airing)
        guard key != "channel", kept == nil, let airing else { return }
        let id = "\(row.id)|\(airing.id)"
        lastGridFocus = id
        if inGrid { Task { @MainActor in setFocus(id) } }
    }

    /// Focus is on a block in the rows, not on the header, the tab bar or another page.
    private var gridFocused: Bool {
        #if os(macOS)
        // `focused` keeps its value when the remote leaves the guide. Only guide blocks steer.
        guard remote?.targets.allObjects.contains(where: { $0.id == remote?.selection && $0.steer != nil }) == true else { return false }
        #endif
        return focused != nil && focused == lastGridFocus
    }

    private func refocus(row id: String, at date: Date) {
        Task { @MainActor in
            let rows = model.gridRows(from: windowStart, to: windowEnd)
            guard let row = rows.first(where: { $0.id == id }), let cell = GuideGrid.cell(in: row, at: date) else { return }
            setFocus("\(row.id)|\(cell.id)")
        }
    }

    /// Moves focus from code. On the Mac the block's remote target also takes the remote's selection.
    private func setFocus(_ id: String) {
        focused = id
        #if os(macOS)
        claim = id
        #endif
    }

    #if os(macOS)
    /// One remote press from the block `id`, by rows and times. Up and down keep the programme's start time;
    /// left and right walk the row and page the window past either edge, as on Apple TV.
    /// Returns false when the press leaves the grid (up from the top row), so the remote searches the screen.
    private func step(from id: String, _ direction: RemoteAction) -> Bool {
        let rows = model.gridRows(from: windowStart, to: windowEnd)
        guard let index = rows.firstIndex(where: { id.hasPrefix($0.id + "|") }) else {
            // Down from the search field or a category enters the rows at the programme on now.
            guard direction == .down, id == Self.searchID || id.hasPrefix("pill|"), let row = rows.first,
                  let cell = GuideGrid.cell(in: row, at: model.clock()) else { return false }
            setFocus("\(row.id)|\(cell.id)")
            return true
        }
        let row = rows[index]
        let key = String(id.dropFirst(row.id.count + 1))
        let column = row.cells.firstIndex { $0.id == key }
        switch direction {
        case .up, .down:
            let next = index + (direction == .up ? -1 : 1)
            if direction == .up, index == 0 {
                // Up from the top row: the open search field, else the selected category, else it opens the field.
                if !searchVisible && model.groups.count < 2 { model.searching = true }
                if searchVisible || model.groups.count < 2 {
                    Task { @MainActor in setFocus(Self.searchID) }
                } else {
                    setFocus(Self.pillID(GuideComposer.selectedGroup(model.group, in: model.groups)))
                }
                return true
            }
            guard rows.indices.contains(next) else { return direction == .down }
            let target = rows[next]
            if let column, let cell = GuideGrid.cell(in: target, at: row.cells[column].start) {
                setFocus("\(target.id)|\(cell.id)")
            } else {
                setFocus("\(target.id)|channel")
            }
        case .left:
            guard let column else { return true }
            if column > 0 {
                setFocus("\(row.id)|\(row.cells[column - 1].id)")
            } else if windowStart > GuideGrid.slotStart(model.clock()) {
                pageBack(row: row.id)
            } else {
                setFocus("\(row.id)|channel")
            }
        case .right:
            if let column, column + 1 < row.cells.count {
                setFocus("\(row.id)|\(row.cells[column + 1].id)")
            } else if column == nil, let cell = row.cells.first {
                setFocus("\(row.id)|\(cell.id)")
            } else {
                pageForward(row: row.id)
            }
        default:
            return false
        }
        return true
    }
    #endif

    /// The preview runs only on the Live TV page, with no player open, while the scene and window are in front.
    private var previewAllowed: Bool { onPlay == nil && playback.screen == nil && inFront }

    private var inFront: Bool {
        #if os(macOS)
        return windowPresent
        #else
        return scenePhase == .active
        #endif
    }

    private func resumePreview() {
        guard previewAllowed, let row = selection?.row else { return }
        preview.focus(row.channel)
    }

    private func choose(_ cell: GuideGridCell, in row: GuideGridRow) async {
        if let program = cell.program, let start = Format.date(program.startDate), start > model.clock() {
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
        // A second Select must not stop the preview while it hands over.
        guard playback.beginPresentation() else { return }
        if preview.tune?.channel.id == channel.id, let tune = await preview.handOff() {
            playback.presentLive(tune, channels: model.channels, client: account.client)
            playback.endPresentation()
            return
        }
        await preview.stop()
        // Navigation.tune claims it again at once.
        playback.endPresentation()
        await Navigation.tune(channel, channels: model.channels, account: account, session: session, playback: playback)
    }
}

/// Isolated header so live preview state transitions (tuning, playing, failed) do not re-evaluate the grid below.
private struct GuideHeaderView<Pills: View>: View {
    var preview: GuidePreview
    var selection: (row: GuideGridRow, cell: GuideGridCell?)?
    var client: CorrosionClient
    var showPreview: Bool
    var pills: Pills

    var body: some View {
        HStack(alignment: .top, spacing: 36) {
            if showPreview { previewBox }
            VStack(alignment: .leading, spacing: 8) {
                info
                Spacer(minLength: 0)
                pills
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .frame(height: GuideGridView.previewSize.height)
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
        .frame(width: GuideGridView.previewSize.width, height: GuideGridView.previewSize.height)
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
                    .font(.system(size: Theme.shelfTitle * 1.3, weight: .bold)).foregroundStyle(Theme.text).lineLimit(1)
                if let cell = selection.cell, cell.program != nil,
                   let start = cell.programStart ?? Format.date(cell.program?.startDate),
                   let end = cell.programEnd ?? Format.date(cell.program?.endDate) {
                    Text("\(cell.startLabel ?? Format.time(start)) – \(Format.time(end))").font(.system(size: Theme.body)).foregroundStyle(Theme.text2)
                }
                if let overview = program?.overview, !overview.isEmpty {
                    Text(overview).font(.system(size: Theme.body)).foregroundStyle(Theme.text2).lineLimit(2)
                }
            }
        } else {
            Text("Live TV").font(Theme.display(Theme.heroTitle * 0.66)).foregroundStyle(Theme.text)
        }
    }
}

@MainActor
private struct GuideFocus {
    #if os(tvOS)
    var focused: FocusState<String?>.Binding
    #else
    @Binding var focused: String?
    @Binding var claim: String?
    var step: (String, RemoteAction) -> Bool
    #endif

    /// Binds a block to the grid's focus: the focus engine on Apple TV, a steering remote target on the Mac.
    @ViewBuilder
    func callAsFunction(_ content: some View, id: String, priority: Int = 0, action: @escaping () -> Void) -> some View {
        #if os(tvOS)
        content.focused(focused, equals: id)
        #else
        content
            .remoteTarget(claim: claim == id, activate: action, focus: {
                focused = id
                if claim == id { claim = nil }
            }, steer: { step(id, $0) })
            .remotePriority(priority)
        #endif
    }
}

/// One channel row in the time grid, using precomputed display names and timestamps.
private struct GuideGridRowView: View {
    var row: GuideGridRow
    var perMinute: CGFloat
    var now: Date
    var canPageBack: Bool
    var client: CorrosionClient
    var focusable: GuideFocus
    var first: Bool
    var onPlay: (Item) -> Void
    var onChoose: (GuideGridCell, GuideGridRow) -> Void

    var body: some View {
        HStack(spacing: GuideGridView.gap) {
            focusable(
                Button { onPlay(row.channel) } label: { channelLabel }
                    .buttonStyle(GridCellStyle(live: false)),
                id: "\(row.id)|channel"
            ) { onPlay(row.channel) }
            #if os(tvOS)
            if canPageBack {
                // Focus lands here when moving left off the first block; it pages back toward now.
                Color.white.opacity(0.001).frame(width: 2, height: GuideGridView.rowHeight)
                    .focusable()
                    .focused(focusable.focused, equals: "\(row.id)|back")
            }
            #endif
            ForEach(row.cells) { cell in
                // In Couch Mode the remote starts on what is on now on the top channel.
                focusable(
                    Button { onChoose(cell, row) } label: { cellLabel(cell) }
                        .buttonStyle(GridCellStyle(live: cell.isAiring(at: now)))
                        .frame(width: max(8, CGFloat(cell.minutes) * perMinute - GuideGridView.gap)),
                    id: "\(row.id)|\(cell.id)",
                    priority: first && cell.id == row.cells.first?.id ? 1 : 0
                ) { onChoose(cell, row) }
            }
            #if os(tvOS)
            // Focus lands here when moving right past the window; it pages forward.
            Color.white.opacity(0.001).frame(width: 2, height: GuideGridView.rowHeight)
                .focusable()
                .focused(focusable.focused, equals: "\(row.id)|edge")
            #endif
        }
        .frame(height: GuideGridView.rowHeight)
    }

    private var channelLabel: some View {
        HStack(spacing: 12) {
            ChannelLogo(channel: row.channel, client: client, size: GuideGridView.logoSize)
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

/// A category pill or the search field under the programme info: white when selected, ringed when focused.
struct GuidePillStyle: ButtonStyle {
    var selected: Bool

    func makeBody(configuration: Configuration) -> some View {
        Styled(configuration: configuration, selected: selected)
    }

    struct Styled: View {
        let configuration: Configuration
        let selected: Bool
        #if os(tvOS)
        @Environment(\.isFocused) private var focused
        #else
        @Environment(\.remoteSelected) private var focused
        #endif

        var body: some View {
            configuration.label
                .font(.system(size: Theme.caption + 2, weight: .semibold))
                .lineLimit(1)
                .foregroundStyle(selected ? Color.black : Theme.text)
                .padding(.horizontal, 16)
                .frame(minHeight: Theme.pillHeight * 0.72)
                .background(selected ? Color.white : focused ? Theme.glassStrong : Theme.glass, in: Capsule())
                .overlay(Capsule().stroke(Color.white.opacity(focused ? 0.9 : 0), lineWidth: 2).padding(-3))
                .scaleEffect(configuration.isPressed ? 0.96 : focused ? 1.04 : 1)
                .animation(.easeOut(duration: 0.12), value: focused)
                #if os(macOS)
                .contentShape(Capsule())
                #endif
        }
    }
}

#if os(macOS)
/// The Mac search field: a pill that shows the term, opens the couch keyboard and reports when the remote leaves it.
struct SearchFieldLabel: View {
    var term: String
    var listening: Bool
    var selectionChanged: (Bool) -> Void
    @Environment(\.remoteSelected) private var selected

    var body: some View {
        Label(listening ? "Listening…" : term.isEmpty ? "Search channels and shows" : term, systemImage: "magnifyingglass")
            .foregroundStyle(term.isEmpty && !listening ? Theme.text2 : Theme.text)
            .frame(minWidth: 280, alignment: .leading)
            // Room for the × that sits over the trailing end while there is a term.
            .padding(.trailing, term.isEmpty ? 0 : 28)
            .onChange(of: selected) { _, now in selectionChanged(now) }
    }
}
#endif

/// Flat guide blocks: brighter when airing, white when focused. They never scale up, so the grid can clip.
struct GridCellStyle: ButtonStyle {
    var live: Bool

    func makeBody(configuration: Configuration) -> some View {
        Styled(configuration: configuration, live: live)
    }

    struct Styled: View {
        let configuration: Configuration
        let live: Bool
        #if os(tvOS)
        @Environment(\.isFocused) private var focused
        private let hovered = false
        #else
        @Environment(\.remoteSelected) private var focused
        @State private var hovered = false
        #endif

        var body: some View {
            configuration.label
                .foregroundStyle(focused ? Color.black : Theme.text)
                .background(focused ? Color.white : live || hovered ? Theme.glassStrong : Theme.glass, in: RoundedRectangle(cornerRadius: 10))
                .scaleEffect(configuration.isPressed ? 0.97 : 1)
                .animation(.easeOut(duration: 0.12), value: focused)
                #if os(macOS)
                .contentShape(RoundedRectangle(cornerRadius: 10))
                .trackHover($hovered)
                #endif
        }
    }
}
#endif

#if os(macOS)
import AppKit

/// Reports when the hosting window stops or resumes being watchable: closed, minimized, covered or
/// hidden with the app. The guide preview releases its lease while it is not. Switching apps keeps it.
struct WindowPresence: NSViewRepresentable {
    var changed: @MainActor (Bool) -> Void

    func makeNSView(context: Context) -> WindowPresenceView {
        let view = WindowPresenceView()
        view.changed = changed
        return view
    }

    func updateNSView(_ view: WindowPresenceView, context: Context) {
        view.changed = changed
    }
}

final class WindowPresenceView: NSView {
    var changed: (@MainActor (Bool) -> Void)?

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        let center = NotificationCenter.default
        center.removeObserver(self)
        guard let window else { return }
        for name in [NSWindow.willCloseNotification, NSWindow.didMiniaturizeNotification] {
            center.addObserver(self, selector: #selector(left), name: name, object: window)
        }
        center.addObserver(self, selector: #selector(returned), name: NSWindow.didDeminiaturizeNotification, object: window)
        center.addObserver(self, selector: #selector(occlusion), name: NSWindow.didChangeOcclusionStateNotification, object: window)
        // Another app taking focus leaves the preview running; hiding the app stops it.
        center.addObserver(self, selector: #selector(left), name: NSApplication.didHideNotification, object: nil)
        center.addObserver(self, selector: #selector(returned), name: NSApplication.didUnhideNotification, object: nil)
    }

    @objc private func left() { changed?(false) }

    @objc private func returned() {
        guard let window, !window.isMiniaturized, NSApp?.isHidden != true else { return }
        changed?(true)
    }

    @objc private func occlusion() {
        guard let window else { return }
        if window.occlusionState.contains(.visible) { returned() } else { left() }
    }
}
#endif
