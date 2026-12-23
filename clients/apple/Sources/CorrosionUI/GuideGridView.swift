#if os(tvOS) || os(macOS)
import CorrosionKit
import SwiftUI

/// The Apple TV guide, also shown in Mac Couch Mode: a muted live preview and the focused programme on top,
/// channels down and half-hour slots across below. Moving past the right edge
/// pages the window forward 30 minutes; moving past the left edge pages back, never before now.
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
    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    #if os(tvOS)
    @Environment(\.scenePhase) private var scenePhase
    #endif
    @State private var preview: GuidePreview
    @State private var windowStart = GuideGrid.slotStart(Date())
    @State private var selection: (row: GuideGridRow, cell: GuideGridCell?)?
    @State private var previewTeardownToken: UUID?
    #if os(tvOS)
    @FocusState private var focused: String?
    #else
    /// The block the couch remote last selected in the grid.
    @State private var focused: String?
    /// A block the grid moved focus to itself. Its remote target takes the selection once it exists.
    @State private var claim: String?
    /// False while the window is closed, minimized or covered, or the app is hidden or in the background.
    @State private var windowPresent = true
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
         previewDelay: Duration = .seconds(2), onPlay: ((Item) -> Void)? = nil) {
        self.model = model
        self.account = account
        self.startChannelId = startChannelId
        self.onPlay = onPlay
        _preview = State(initialValue: GuidePreview(account: account, delay: previewDelay))
    }

    private var windowEnd: Date { windowStart.addingTimeInterval(Double(Self.visibleSlots) * GuideGrid.slot) }

    var body: some View {
        let rows = model.gridRows(from: windowStart, to: windowEnd)
        VStack(alignment: .leading, spacing: 18) {
            header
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
                        // Clipped: blocks only change colour on focus, so nothing needs to draw outside.
                        // The vertical padding keeps the pressed first and last rows inside.
                        ScrollView {
                            LazyVStack(alignment: .leading, spacing: Self.gap) {
                                ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                                    rowView(row, perMinute: perMinute, first: index == 0).id(row.id)
                                }
                            }
                            .padding(.vertical, 6)
                        }
                        .scrollIndicators(.hidden)
                        .overlay(alignment: .topLeading) { nowLine(perMinute: perMinute) }
                        .onChange(of: focused) { _, id in
                            if let row = rows.first(where: { id?.hasPrefix($0.id + "|") == true }) { proxy.scrollTo(row.id) }
                        }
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
        .task(id: "\(windowStart.timeIntervalSince1970)|\(model.gridEpoch)") {
            // ensureGrid refetches only when the window is uncovered or the data is five minutes old.
            while !Task.isCancelled {
                await model.ensureGrid(from: windowStart, to: windowEnd)
                try? await Task.sleep(for: .seconds(60))
            }
        }
        .onChange(of: focused) { _, id in focusChanged(id, rows: rows) }
        .onChange(of: playback.screen == nil) { _, closed in
            // Back from full screen: preview the focused channel again. Opening a player stops the
            // preview; a hand-off has already given its lease away, so this closes only a stray tune.
            if closed { resumePreview() } else { Task { await preview.stop() } }
        }
        #if os(tvOS)
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { resumePreview() } else { Task { await preview.stop() } }
        }
        #else
        // A Mac scene phase follows the app, not this window, so the window itself decides.
        .background(WindowPresence { present in
            windowPresent = present
            if present { resumePreview() } else { Task { await preview.stop() } }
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
            let guidePreview = preview
            let stopTask = Task { @MainActor in
                await guidePreview.stop()
            }
            playback.trackPendingLiveTeardown(stopTask, unregistering: token)
        }
    }

    // MARK: Top

    private var header: some View {
        HStack(alignment: .top, spacing: 36) {
            if onPlay == nil { previewBox }
            info.frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(height: Self.previewSize.height)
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
                    ChannelLogo(channel: channel, client: account.client, size: 96)
                }
            }
        }
        .frame(width: Self.previewSize.width, height: Self.previewSize.height)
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
                    Text(GuideGrid.displayName(channel.name)).font(.system(size: Theme.caption, weight: .semibold)).foregroundStyle(Theme.text2)
                    if let cell = selection.cell, cell.isAiring(at: Date()) { LiveBadge() }
                }
                Text(program?.name ?? "No guide information")
                    .font(.system(size: Theme.shelfTitle * 1.3, weight: .bold)).foregroundStyle(Theme.text).lineLimit(2)
                if let program, let start = Format.date(program.startDate), let end = Format.date(program.endDate) {
                    Text("\(Format.time(start)) – \(Format.time(end))").font(.system(size: Theme.body)).foregroundStyle(Theme.text2)
                }
                if let overview = program?.overview, !overview.isEmpty {
                    Text(overview).font(.system(size: Theme.body)).foregroundStyle(Theme.text2).lineLimit(3)
                }
            }
        } else {
            Text("Live TV").font(Theme.display(Theme.heroTitle * 0.66)).foregroundStyle(Theme.text)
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

    private func rowView(_ row: GuideGridRow, perMinute: CGFloat, first: Bool) -> some View {
        HStack(spacing: Self.gap) {
            focusable(
                Button { Task { await play(row.channel) } } label: { channelLabel(row.channel) }
                    .buttonStyle(GridCellStyle(live: false)),
                id: "\(row.id)|channel"
            ) { Task { await play(row.channel) } }
            #if os(tvOS)
            if windowStart > GuideGrid.slotStart(Date()) {
                // Focus lands here when moving left off the first block; it pages back toward now.
                Color.white.opacity(0.001).frame(width: 2, height: Self.rowHeight)
                    .focusable()
                    .focused($focused, equals: "\(row.id)|back")
            }
            #endif
            ForEach(Array(row.cells.enumerated()), id: \.element.id) { index, cell in
                // In Couch Mode the remote starts on what is on now on the top channel.
                focusable(
                    Button { Task { await choose(cell, in: row) } } label: { cellLabel(cell) }
                        .buttonStyle(GridCellStyle(live: cell.isAiring(at: Date())))
                        .frame(width: max(8, CGFloat(cell.minutes) * perMinute - Self.gap)),
                    id: "\(row.id)|\(cell.id)",
                    priority: first && index == 0 ? 1 : 0
                ) { Task { await choose(cell, in: row) } }
            }
            #if os(tvOS)
            // Focus lands here when moving right past the window; it pages forward.
            Color.white.opacity(0.001).frame(width: 2, height: Self.rowHeight)
                .focusable()
                .focused($focused, equals: "\(row.id)|edge")
            #endif
        }
        .frame(height: Self.rowHeight)
    }

    /// Binds a block to the grid's focus: the focus engine on Apple TV, a steering remote target on the Mac.
    @ViewBuilder
    private func focusable(_ content: some View, id: String, priority: Int = 0, action: @escaping () -> Void) -> some View {
        #if os(tvOS)
        content.focused($focused, equals: id)
        #else
        content
            .remoteTarget(claim: claim == id, activate: action, focus: {
                focused = id
                if claim == id { claim = nil }
            }, steer: { step(from: id, $0) })
            .remotePriority(priority)
        #endif
    }

    private func channelLabel(_ channel: Item) -> some View {
        HStack(spacing: 12) {
            ChannelLogo(channel: channel, client: account.client, size: Self.logoSize)
            VStack(alignment: .leading, spacing: 2) {
                if let number = channel.number {
                    Text(number).font(.system(size: Theme.caption, weight: .semibold, design: .monospaced)).foregroundStyle(Theme.text3)
                }
                Text(GuideGrid.displayName(channel.name)).font(.system(size: Theme.body, weight: .semibold)).lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .frame(width: Self.channelColumn, height: Self.rowHeight, alignment: .leading)
    }

    private func cellLabel(_ cell: GuideGridCell) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text((cell.continued ? "‹ " : "") + (cell.program?.name ?? "No information"))
                .font(.system(size: Theme.body, weight: .semibold)).lineLimit(1)
            if let program = cell.program, let start = Format.date(program.startDate) {
                Text(Format.time(start)).font(.system(size: Theme.caption)).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .padding(.horizontal, 14)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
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
        guard let id, let row = rows.first(where: { id.hasPrefix($0.id + "|") }) else { return }
        let key = String(id.dropFirst(row.id.count + 1))
        switch key {
        case "edge": pageForward(row: row.id)
        case "back": pageBack(row: row.id)
        case "channel":
            selection = (row, GuideGrid.cell(in: row, at: Date()))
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
        windowStart = max(GuideGrid.slotStart(Date()), windowStart.addingTimeInterval(-GuideGrid.slot))
        refocus(row: id, at: edge)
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
        guard let index = rows.firstIndex(where: { id.hasPrefix($0.id + "|") }) else { return false }
        let row = rows[index]
        let key = String(id.dropFirst(row.id.count + 1))
        let column = row.cells.firstIndex { $0.id == key }
        switch direction {
        case .up, .down:
            let next = index + (direction == .up ? -1 : 1)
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
            } else if windowStart > GuideGrid.slotStart(Date()) {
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
    private var previewAllowed: Bool {
        guard onPlay == nil, playback.screen == nil else { return false }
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

/// Reports when the hosting window stops or resumes being watchable: closed, minimized, covered,
/// hidden with the app, or left for another app. The guide preview releases its lease while it is not.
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
        for name in [NSApplication.didHideNotification, NSApplication.didResignActiveNotification] {
            center.addObserver(self, selector: #selector(left), name: name, object: nil)
        }
        for name in [NSApplication.didUnhideNotification, NSApplication.didBecomeActiveNotification] {
            center.addObserver(self, selector: #selector(returned), name: name, object: nil)
        }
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
