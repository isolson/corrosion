import CorrosionKit
import SwiftUI

/// What the Better Picture pill says. The channel always starts on a fast feed; the pill swaps in a
/// sharper one while the first keeps playing.
enum BetterPicture: Equatable {
    case none
    case ready(String)
    case loading
    case slow
    /// The way back to the standard picture.
    case returning
    case on(String)
    case notice(String)

    static let failed = BetterPicture.notice("Couldn’t get better picture")
    static let stuck = BetterPicture.notice("Couldn’t go back")
    static let busy = BetterPicture.notice("All streams are in use")
    static let dropped = BetterPicture.notice("Back to standard picture")

    /// True when Select does something: start, cancel or go back.
    var pressable: Bool {
        switch self {
        case .ready, .loading, .slow, .returning, .on: true
        case .none, .notice: false
        }
    }

    var isLoading: Bool { self == .loading || self == .slow || self == .returning }

    var text: String {
        switch self {
        case .none: ""
        case .ready: "Better Picture"
        case .loading: "Getting better picture…"
        case .slow: "Still trying…"
        case .returning: "Going back…"
        case .on(let name), .notice(let name): name
        }
    }
}

/// Waits used by the upgrade. Tests shorten them.
struct BetterPictureTiming {
    /// The picture settles this long before the pill looks for an offer or a remembered channel upgrades.
    var settle: Duration = .seconds(3)
    var slow: Duration = .seconds(4)
    /// The slowest sharp feed measured needs about 5 s before its first frame, plus player start.
    var limit: Duration = .seconds(12)
    var confirm: Duration = .seconds(2)
    var notice: Duration = .seconds(3)
    var fade: Duration = .milliseconds(250)
}

/// Channels the person upgraded. They start fast, then upgrade without a word.
struct BetterPictureMemory {
    static let key = "betterPictureChannels"
    var defaults: UserDefaults = .standard

    func contains(_ id: String) -> Bool { (defaults.stringArray(forKey: Self.key) ?? []).contains(id) }

    func set(_ id: String, _ wanted: Bool) {
        var ids = (defaults.stringArray(forKey: Self.key) ?? []).filter { $0 != id }
        if wanted { ids.append(id) }
        defaults.set(ids, forKey: Self.key)
    }
}

/// White while Select would press it, dark glass while it only reports.
struct BetterPicturePill: View {
    var state: BetterPicture
    var selected: Bool

    private static let ink = Color(red: 10 / 255, green: 10 / 255, blue: 12 / 255)

    var body: some View {
        HStack(spacing: 12) {
            icon
            Text(state.text)
            if case .ready(let name) = state {
                Text(name).font(.system(size: Theme.caption, weight: .semibold)).opacity(0.6)
            }
        }
        .font(.system(size: Theme.body + 2, weight: .semibold))
        .lineLimit(1)
        .fixedSize()
        .padding(.horizontal, 24)
        .frame(height: Theme.pillHeight)
        .foregroundStyle(selected ? Self.ink : Theme.text)
        .background {
            if selected {
                Capsule().fill(.white)
            } else {
                // Darker than the HUD's glass, so it reads over a bright picture.
                Color.clear.glass().background(.black.opacity(0.58), in: Capsule())
            }
        }
        .shadow(color: .black.opacity(selected ? 0.5 : 0), radius: 18, y: 10)
        .scaleEffect(selected ? 1.08 : 1, anchor: .trailing)
        .animation(.spring(response: 0.42, dampingFraction: 0.72), value: state)
        .animation(.spring(response: 0.25, dampingFraction: 0.8), value: selected)
        .accessibilityElement(children: .combine)
        .onChange(of: state) { _, new in
            if new != .none { AccessibilityNotification.Announcement(new.text).post() }
        }
    }

    @ViewBuilder
    private var icon: some View {
        switch state {
        case .none: EmptyView()
        case .ready: Image(systemName: "sparkles")
        case .loading, .slow, .returning:
            ProgressView().controlSize(.small).tint(selected ? Self.ink : Theme.text).frame(width: 30, height: 30)
        case .on: Image(systemName: "checkmark")
        case .notice: Image(systemName: "exclamationmark.circle")
        }
    }
}
