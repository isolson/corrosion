import SwiftUI

#if os(macOS)

enum ExternalTVStatus: String, Equatable {
    case on
    case standby
    case waking
    case enteringStandby = "entering-standby"
    case unknown

    var label: String {
        switch self {
        case .on: return "On"
        case .standby: return "Standby"
        case .waking: return "Waking"
        case .enteringStandby: return "Entering standby"
        case .unknown: return "Connected"
        }
    }
}

enum ExternalDisplayNotification {
    static let volumeGesture = Notification.Name("io.github.isolson.corrosion.volumeGesture")
    static let tvWake = Notification.Name("io.github.isolson.corrosion.tvWake")
    static let tvStandby = Notification.Name("io.github.isolson.corrosion.tvStandby")
    static let tvPowerQuery = Notification.Name("io.github.isolson.corrosion.tvPowerQuery")
    static let tvPowerStatus = Notification.Name("io.github.isolson.corrosion.tvPowerStatus")
}

@MainActor @Observable
final class CouchRemote {
    enum Page: String, CaseIterable { case movies = "Movies", shows = "Shows", live = "Live TV", search = "Search", settings = "Settings" }
    var homePage = Page.movies
    var page = Page.movies
    var visited: Set<Page> = [.movies]
    var homeID = UUID()
    var active = false
    /// True while the window is in Couch Mode (fullscreen, or the setting outside fullscreen), even while
    /// the pointer is briefly released. Screens pick their big-screen layout from this, not from `active`.
    var couchLayout = false
    var selection: UUID?
    var keyboard = false
    var key = 0
    var hint = ""
    var listening = false
    var textFocusRequest = 0
    var exiting = false
    var externalTVStatus: ExternalTVStatus?
    @ObservationIgnored var pop: (() -> Bool)?
    @ObservationIgnored var clearFilter: (() -> Bool)?
    /// Back while typing clears a non-empty term before it closes the keyboard (the Live TV guide search).
    @ObservationIgnored var clearFieldOnBack = false
    @ObservationIgnored var player: ((RemoteAction) -> Bool)?
    /// Runs when a press finds no target in its direction, such as moving left past the Guide drawer.
    @ObservationIgnored var edge: ((RemoteAction) -> Bool)?
    @ObservationIgnored var unobstructed: () -> Bool = { false }
    @ObservationIgnored var field: Binding<String>?
    @ObservationIgnored var browsingField: Binding<String>?
    @ObservationIgnored weak var playback: PlaybackCoordinator?
    @ObservationIgnored var pendingInput: RemoteAction?
    @ObservationIgnored let targets = NSHashTable<FocusTarget>.weakObjects()
    @ObservationIgnored private var focusPending = false
    @ObservationIgnored private var speechTask: Task<Void, Never>?
    @ObservationIgnored private var repeatTask: Task<Void, Never>?
    @ObservationIgnored private var speech: any SpeechSource
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let postDistributed: (Notification.Name, String?) -> Void
    @ObservationIgnored private var statusObserver: NSObjectProtocol?

    init(
        speech: any SpeechSource = LocalSpeech(),
        defaults: UserDefaults = .standard,
        postDistributed: @escaping (Notification.Name, String?) -> Void = { name, object in
            DistributedNotificationCenter.default().post(name: name, object: object, userInfo: nil)
        }
    ) {
        self.speech = speech
        self.defaults = defaults
        self.postDistributed = postDistributed
    }

    var externalControlEnabled: Bool { !defaults.bool(forKey: "trackpadVolume") }

    func postExternal(_ name: Notification.Name, object: String? = nil) {
        guard externalControlEnabled else { return }
        // Public names and static state strings only; userInfo stays nil for App Sandbox.
        postDistributed(name, object)
    }

    func notifyCouchActive() {
        postExternal(ExternalDisplayNotification.tvWake)
    }

    func notifyPlaybackStarted() {
        guard active else { return }
        postExternal(ExternalDisplayNotification.tvWake)
    }

    func requestTVWake() {
        postExternal(ExternalDisplayNotification.tvWake)
    }

    func requestTVStandby() {
        postExternal(ExternalDisplayNotification.tvStandby)
    }

    func queryTVPower() {
        postExternal(ExternalDisplayNotification.tvPowerQuery)
    }

    func receiveTVPowerStatus(_ raw: String?) {
        guard externalControlEnabled else {
            externalTVStatus = nil
            return
        }
        guard let raw, let status = ExternalTVStatus(rawValue: raw) else { return }
        externalTVStatus = status
    }

    func startObservingExternalDisplay(center: DistributedNotificationCenter = .default()) {
        stopObservingExternalDisplay(center: center)
        statusObserver = center.addObserver(
            forName: ExternalDisplayNotification.tvPowerStatus,
            object: nil,
            queue: .main
        ) { [weak self] note in
            let value = note.object as? String
            Task { @MainActor [weak self] in
                self?.receiveTVPowerStatus(value)
            }
        }
    }

    func stopObservingExternalDisplay(center: DistributedNotificationCenter = .default()) {
        if let statusObserver {
            center.removeObserver(statusObserver)
            self.statusObserver = nil
        }
    }

    func navigate(_ destination: Page, reset: Bool = false) {
        cancelInput()
        if page != destination || reset {
            pop = nil
            clearFilter = nil
            clearFieldOnBack = false
            field = nil
            browsingField = nil
            selection = nil
            page = destination
            if reset {
                visited = [destination]
                homeID = UUID()
            } else {
                visited.insert(destination)
            }
        }
    }

    func attach(_ binding: Binding<String>) {
        if player == nil { browsingField = binding }
        field = binding
        if let pendingInput { input(pendingInput) }
    }

    func suspend() {
        repeatTask?.cancel()
        cancelInput()
    }

    func cancelInput() {
        speechTask?.cancel()
        speechTask = nil
        speech.stop()
        pendingInput = nil
        keyboard = false
        listening = false
        hint = ""
    }

    func input(_ action: RemoteAction) {
        cancelInput()
        guard let field else { pendingInput = action; return }
        if action == .search && !active {
            textFocusRequest += 1
            return
        }
        key = 0
        guard action == .voiceSearch else { keyboard = true; return }
        listening = true
        speechTask = Task { [weak self, speech] in
            guard !Task.isCancelled else { return }
            do {
                let stream = try await speech.start()
                for try await transcript in stream {
                    guard !Task.isCancelled else { return }
                    field.wrappedValue = transcript
                }
            } catch {
                guard !Task.isCancelled else { return }
                self?.hint = "Voice search unavailable. Use the keyboard."
                self?.keyboard = true
            }
            guard !Task.isCancelled else { return }
            speech.stop()
            self?.listening = false
        }
    }

    static let keys = Array("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789").map(String.init) + ["Space", "Delete", "Clear", "Done"]

    private func type(_ action: RemoteAction) {
        guard let field else { cancelInput(); return }
        switch action {
        case .up: key = max(0, key - 8)
        case .down: key = min(39, key + 8)
        case .left: key = max(0, key - 1)
        case .right: key = min(39, key + 1)
        case .select:
            switch Self.keys[key] {
            case "Space": field.wrappedValue += " "
            case "Delete": field.wrappedValue = String(field.wrappedValue.dropLast())
            case "Clear": field.wrappedValue = ""
            case "Done": cancelInput(); focusDefault()
            case let letter: field.wrappedValue += letter
            }
        default: break
        }
    }

    func send(_ actions: [RemoteAction]) {
        repeatTask?.cancel()
        guard let first = actions.first else { return }
        // One swipe is one seek or zap. A drawer can coast through many rows.
        let single = player != nil && !keyboard && current?.layerIndex != 11
        handle(first)
        guard !single, actions.count > 1 else { return }
        repeatTask = Task { [weak self] in
            for action in actions.dropFirst() {
                try? await Task.sleep(for: .milliseconds(90))
                guard !Task.isCancelled else { return }
                self?.handle(action)
            }
        }
    }

    static func externalVolume(_ action: RemoteAction, playerVolume: Bool) -> String? {
        guard !playerVolume else { return nil }
        switch action {
        case .louder: return "up"
        case .quieter: return "down"
        default: return nil
        }
    }

    func handle(_ action: RemoteAction) {
        guard !exiting else { return }
        if let direction = Self.externalVolume(action, playerVolume: defaults.bool(forKey: "trackpadVolume")) {
            // Only the direction leaves the app. The optional companion owns device control.
            postDistributed(ExternalDisplayNotification.volumeGesture, direction)
            return
        }
        if action == .back && (keyboard || listening) {
            if clearFieldOnBack, let field, !field.wrappedValue.isEmpty {
                field.wrappedValue = ""
                return
            }
            cancelInput()
            return
        }
        if keyboard, [.left, .right, .up, .down, .select].contains(action) { type(action); return }
        if action == .home || action == .back { playback?.cancelPresentation() }
        if action == .home {
            cancelInput()
            requestTVWake()
        }
        if player?(action) == true { return }
        switch action {
        case .home: navigate(homePage, reset: true)
        case .back:
            if clearFilter?() == true || pop?() == true { return }
            navigate(homePage)
        case .voiceSearch, .keyboard, .search:
            if page != .live { navigate(.search, reset: page == .search && pop?() == true) }
            input(action)
        case .select:
            if listening { cancelInput() }
            current?.trigger()
        case .up, .down, .left, .right: move(action)
        default: break
        }
    }

    private var available: [FocusTarget] {
        let all = targets.allObjects.filter { $0.window != nil && !$0.isHiddenOrHasHiddenAncestor && !$0.bounds.isEmpty && $0.enabled }
        let layer = all.map(\.layerIndex).max()
        return all.filter { $0.layerIndex == layer }
    }

    var scrubberFocused: Bool {
        guard let target = current else { return false }
        return target.priority == 4 && target.layerIndex == 10
    }

    private var current: FocusTarget? {
        current(in: available)
    }

    private func current(in choices: [FocusTarget]) -> FocusTarget? {
        choices.first { $0.id == selection } ?? preferred(choices)
    }

    private func preferred(_ choices: [FocusTarget]) -> FocusTarget? {
        choices.min {
            if $0.priority != $1.priority { return $0.priority > $1.priority }
            let a = $0.rect, b = $1.rect
            return a.maxY == b.maxY ? a.minX < b.minX : a.maxY > b.maxY
        }
    }

    // A grid can attach many buttons in one layout pass. Resolve focus once after layout.
    func scheduleFocus() {
        guard !focusPending else { return }
        focusPending = true
        Task { @MainActor [weak self] in
            guard let self else { return }
            focusPending = false
            focusDefault(force: false)
        }
    }

    func focusDefault(force: Bool = true) {
        guard active else { return }
        let choices = available
        if !force, let selected = choices.first(where: { $0.id == selection }) {
            if selected.priority >= 0 || !choices.contains(where: { $0.priority >= 0 }) { return }
        }
        preferred(choices)?.choose()
    }

    private func move(_ direction: RemoteAction) {
        let choices = available
        guard let from = current(in: choices) else { return }
        // A target that knows its own neighbours (a guide grid cell) moves first.
        if from.steer?(direction) == true { return }
        let origin = from.rect
        let vertical = direction == .up || direction == .down
        func score(_ target: FocusTarget) -> CGFloat {
            let r = target.rect
            let dx = r.midX - origin.midX, dy = r.midY - origin.midY
            let forward = vertical ? dy : dx
            let sign: CGFloat = direction == .up || direction == .right ? 1 : -1
            guard forward * sign > 2 else { return .infinity }
            let cross = abs(vertical ? dx : dy)
            if vertical && r.maxY > origin.minY && r.minY < origin.maxY { return .infinity }
            if !vertical && (r.maxY < origin.minY || r.minY > origin.maxY) { return .infinity }
            return abs(forward) + cross * 0.65
        }
        if vertical {
            let candidates = choices.filter { score($0).isFinite }
            func gap(_ target: FocusTarget) -> CGFloat {
                let r = target.rect
                return direction == .up ? r.minY - origin.maxY : origin.minY - r.maxY
            }
            if let nearest = candidates.min(by: { gap($0) < gap($1) }) {
                let row = candidates.filter { $0.rect.maxY > nearest.rect.minY && $0.rect.minY < nearest.rect.maxY }
                let bestPriority = row.map(\.priority).max() ?? nearest.priority
                if let next = row.filter({ $0.priority == bestPriority }).min(by: { score($0) < score($1) }) {
                    next.choose()
                    return
                }
            }
        }
        if let next = choices.min(by: { score($0) < score($1) }), score(next).isFinite {
            next.choose()
        } else if edge?(direction) == true {
            return
        } else if !vertical && from.layerIndex == 10 {
            // Up/down are reserved for zapping. Wrap between the two HUD rows.
            let ordered = choices.sorted {
                let a = $0.rect, b = $1.rect
                return abs(a.midY - b.midY) < 2 ? a.midX < b.midX : a.midY > b.midY
            }
            if let index = ordered.firstIndex(of: from) {
                ordered[(index + (direction == .left ? -1 : 1) + ordered.count) % ordered.count].choose()
            }
        }
    }
}

extension EnvironmentValues {
    @Entry var couch: CouchRemote? = nil
    @Entry var remoteLayer = 0
    @Entry var remotePriority = 0
    /// True on content inside a `remoteTarget` while the remote has it selected in Couch Mode.
    @Entry var remoteSelected = false
}

/// Measure in window coordinates at the time of the swipe, after scrolling.
/// SwiftUI owns activation, including NavigationLink and disabled buttons.
final class FocusTarget: NSView {
    let id = UUID()
    weak var remote: CouchRemote?
    var trigger: () -> Void = {}
    var focus: () -> Void = {}
    var enabled = true
    var layerIndex = 0
    var priority = 0
    var steer: (@MainActor (RemoteAction) -> Bool)?
    var rect: CGRect { convert(bounds, to: nil) }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    func choose() {
        remote?.selection = id
        focus()
        scrollToVisible(bounds.insetBy(dx: -8, dy: -8))
    }
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        remote?.scheduleFocus()
    }
}

private struct TargetView: NSViewRepresentable {
    let target: FocusTarget
    let activate: () -> Void
    let focus: () -> Void
    var steer: (@MainActor (RemoteAction) -> Bool)? = nil
    func makeNSView(context: Context) -> FocusTarget { target }
    static func dismantleNSView(_ view: FocusTarget, coordinator: ()) {
        let remote = view.remote
        remote?.targets.remove(view)
        if remote?.selection == view.id {
            remote?.scheduleFocus()
        }
        view.trigger = {}
        view.focus = {}
        view.steer = nil
    }

    func updateNSView(_ view: FocusTarget, context: Context) {
        let env = context.environment
        view.remote = env.couch
        env.couch?.targets.add(view)
        view.enabled = env.isEnabled
        view.layerIndex = env.remoteLayer
        view.priority = env.remotePriority
        view.trigger = activate
        view.focus = focus
        view.steer = steer
    }
}

struct RemoteStyle<S: ButtonStyle>: PrimitiveButtonStyle {
    let style: S
    func makeBody(configuration: Configuration) -> some View {
        RemoteButton(configuration: configuration, style: style)
    }
}

private struct RemoteButton<S: ButtonStyle>: View {
    let configuration: PrimitiveButtonStyleConfiguration
    let style: S
    @Environment(\.couch) var remote
    @State private var target = FocusTarget()
    @FocusState private var focused: Bool

    var body: some View {
        Button(configuration)
            .buttonStyle(style)
            .focusable()
            .focused($focused)
            .background(TargetView(target: target, activate: { configuration.trigger() }, focus: { focused = true }))
            .overlay {
                if remote?.active == true && remote?.selection == target.id && remote?.keyboard == false {
                    RoundedRectangle(cornerRadius: 12).stroke(.black, lineWidth: 8)
                        .overlay(RoundedRectangle(cornerRadius: 12).stroke(.white, lineWidth: 4))
                        .allowsHitTesting(false)
                }
            }
    }
}

/// A Couch Mode target for a view that draws its own highlight from `\.remoteSelected`.
/// `claim` makes it the remote's selection, for focus moved by the screen itself.
struct RemoteTarget: ViewModifier {
    var claim: Bool
    var activate: () -> Void
    var focus: () -> Void
    var steer: (@MainActor (RemoteAction) -> Bool)?
    @Environment(\.couch) private var remote
    @State private var target = FocusTarget()

    func body(content: Content) -> some View {
        content
            .environment(\.remoteSelected, remote?.active == true && remote?.selection == target.id)
            .background(TargetView(target: target, activate: activate, focus: focus, steer: steer))
            .onChange(of: claim, initial: true) { _, claim in
                guard claim, let remote else { return }
                target.remote = remote
                target.choose()
            }
    }
}

extension View {
    func remoteTarget(claim: Bool = false, activate: @escaping () -> Void, focus: @escaping () -> Void,
                      steer: (@MainActor (RemoteAction) -> Bool)? = nil) -> some View {
        modifier(RemoteTarget(claim: claim, activate: activate, focus: focus, steer: steer))
    }
}
#endif

extension View {
    func remoteStyle(_ style: some ButtonStyle) -> some View {
        #if os(macOS)
        buttonStyle(RemoteStyle(style: style))
        #else
        buttonStyle(style)
        #endif
    }

    func remotePriority(_ priority: Int) -> some View {
        #if os(macOS)
        environment(\.remotePriority, priority)
        #else
        self
        #endif
    }
}
