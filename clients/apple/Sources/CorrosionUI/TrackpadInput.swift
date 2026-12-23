#if os(macOS)
import SwiftUI
import AppKit

struct TrackpadInput: NSViewRepresentable {
    let remote: CouchRemote
    @AppStorage("couchMode") var enabled = false

    func makeNSView(context: Context) -> TrackpadView {
        let view = TrackpadView()
        view.remote = remote
        view.allowedTouchTypes = [.indirect]
        view.wantsRestingTouches = true
        view.pressureConfiguration = NSPressureConfiguration(pressureBehavior: .primaryDeepClick)
        return view
    }
    func updateNSView(_ view: TrackpadView, context: Context) {
        if view.enabled != enabled {
            view.enabled = enabled
            view.pointer = false
            Task { @MainActor in view.refresh() }
        }
    }
    static func dismantleNSView(_ view: TrackpadView, coordinator: ()) { view.detach() }
}

final class TrackpadView: NSView {
    weak var remote: CouchRemote?
    var enabled = false
    var pointer = false
    private var captured = false
    private var monitor: Any?
    private var pad = Clickpad()
    private var held = false
    private var forced = false
    private var suppressClickUntil = 0.0
    private var eligible: Bool { enabled || window?.styleMask.contains(.fullScreen) == true }

    override func hitTest(_ point: NSPoint) -> NSView? { captured ? super.hitTest(point) : nil }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        detach()
        guard let window else { return }
        let center = NotificationCenter.default
        for name in [NSWindow.didBecomeKeyNotification, NSWindow.didEnterFullScreenNotification, NSWindow.didEndSheetNotification] {
            center.addObserver(self, selector: #selector(refresh), name: name, object: window)
        }
        for name in [NSWindow.didResignKeyNotification, NSWindow.willBeginSheetNotification, NSWindow.willCloseNotification] {
            center.addObserver(self, selector: #selector(releasePointer), name: name, object: window)
        }
        center.addObserver(self, selector: #selector(exitFullscreen), name: NSWindow.willExitFullScreenNotification, object: window)
        center.addObserver(self, selector: #selector(refresh), name: NSApplication.didBecomeActiveNotification, object: nil)
        for name in [NSApplication.didResignActiveNotification, NSApplication.willTerminateNotification] {
            center.addObserver(self, selector: #selector(releasePointer), name: name, object: nil)
        }
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.gesture, .mouseMoved, .leftMouseDragged, .rightMouseDragged,
            .leftMouseDown, .rightMouseDown, .leftMouseUp, .rightMouseUp, .pressure, .scrollWheel, .keyDown]) { [weak self] event in
            MainActor.assumeIsolated { self?.consume(event) == true } ? nil : event
        }
        Task { @MainActor [weak self] in self?.refresh() }
    }

    func detach() {
        NotificationCenter.default.removeObserver(self)
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        releasePointer()
    }

    @objc private func exitFullscreen() {
        pointer = enabled
        remote?.couchLayout = enabled
        releasePointer()
    }

    @objc func refresh() {
        remote?.couchLayout = eligible
        guard eligible, !pointer, NSApp.isActive, window?.isKeyWindow == true, window?.attachedSheet == nil else {
            releasePointer()
            return
        }
        guard !captured, CGAssociateMouseAndMouseCursorPosition(0) == .success else { return }
        NSCursor.hide()
        captured = true
        remote?.active = true
        remote?.focusDefault()
    }

    @objc private func releasePointer() {
        pad = Clickpad()
        held = false
        forced = false
        remote?.suspend()
        guard captured else { return }
        captured = false
        CGAssociateMouseAndMouseCursorPosition(1)
        NSCursor.unhide()
        remote?.active = false
    }

    private func consume(_ event: NSEvent) -> Bool {
        guard let window, window.isKeyWindow, window.attachedSheet == nil, NSApp.isActive,
              event.window === window || event.window == nil, let remote else { return false }
        if event.type == .keyDown {
            guard event.modifierFlags.intersection([.command, .control, .option]).isEmpty,
                  !(window.firstResponder is NSTextView) else { return false }
            let keys: [UInt16: RemoteAction] = [123: .left, 124: .right, 125: .down, 126: .up, 36: .select, 76: .select, 53: .back, 49: .playPause]
            let shortcuts: [String: RemoteAction] = ["g": .guide, "l": .lastChannel, "/": .search]
            guard let action = keys[event.keyCode] ?? shortcuts[event.charactersIgnoringModifiers?.lowercased() ?? ""],
                  captured || remote.player != nil || action == .search || action == .back else { return false }
            remote.send([action])
            return true
        }
        guard eligible else { return false }
        let wasCaptured = captured
        switch event.type {
        case .gesture:
            let all = event.allTouches()
            guard !all.isEmpty else { return false }
            if all.contains(where: { $0.phase == .cancelled }) {
                pad = Clickpad()
                held = false
                return false
            }
            let fingers = all.filter { $0.phase != .ended }
            if !fingers.isEmpty {
                let count = CGFloat(fingers.count)
                let center = fingers.reduce(CGPoint.zero) { point, touch in
                    CGPoint(x: point.x + touch.normalizedPosition.x / count, y: point.y + touch.normalizedPosition.y / count)
                }
                pad.sample(count: fingers.count, center: center, time: event.timestamp)
            } else if !held { finish(event.timestamp) }
            return false
        case .leftMouseDown, .rightMouseDown:
            guard event.timestamp > suppressClickUntil else { return captured }
            forced = false
            held = true
            pad.press()
            if !captured {
                if pad.finish(time: event.timestamp) == [.pointer] {
                    pointer = false
                    refresh()
                    return true
                }
                held = false
            }
        case .pressure:
            if event.stage >= 2, held, !forced, pad.canForce {
                forced = true
                pad.press(force: true)
                finish(event.timestamp)
            }
        case .leftMouseUp, .rightMouseUp:
            if held {
                held = false
                if forced { pad = Clickpad() } else { finish(event.timestamp) }
                forced = false
            }
        default: break
        }
        return wasCaptured
    }

    private func finish(_ time: Double) {
        guard let remote else { return }
        let actions = pad.finish(time: time, unobstructed: remote.unobstructed() && !remote.keyboard)
        guard captured, !actions.isEmpty else { return }
        if actions == [.pointer] {
            pointer = true
            releasePointer()
        } else {
            if actions == [.back] || actions == [.keyboard] || actions == [.voiceSearch] { suppressClickUntil = time + 0.09 }
            remote.send(actions)
        }
    }
}
#endif
