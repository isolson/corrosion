import SwiftUI

/// Tokens from docs/apple-tv-ui-spec.md § 3, one value set per platform.
public enum Theme {
    public static let canvas = Color(red: 5 / 255, green: 5 / 255, blue: 6 / 255)
    public static let surface = Color(red: 15 / 255, green: 16 / 255, blue: 19 / 255)
    public static let text = Color(red: 245 / 255, green: 245 / 255, blue: 247 / 255)
    public static let text2 = text.opacity(0.68)
    public static let text3 = text.opacity(0.45)
    public static let accent = Color(red: 232 / 255, green: 128 / 255, blue: 58 / 255)
    public static let verdigris = Color(red: 47 / 255, green: 191 / 255, blue: 154 / 255)
    public static let glass = Color.white.opacity(0.10)
    public static let glassStrong = Color.white.opacity(0.16)
    public static let rim = Color.white.opacity(0.14)

    #if os(tvOS)
    public static let safeInset: CGFloat = 80
    public static let posterWidth: CGFloat = 256
    public static let wideWidth: CGFloat = 456
    public static let railGap: CGFloat = 24
    public static let sectionGap: CGFloat = 56
    public static let cardRadius: CGFloat = 14
    public static let heroTitle: CGFloat = 72
    public static let shelfTitle: CGFloat = 28
    public static let caption: CGFloat = 23
    public static let body: CGFloat = 26
    public static let codeSize: CGFloat = 72
    public static let pillHeight: CGFloat = 66
    public static let heroAspect: CGFloat = 16 / 7
    public static let channelTile: CGFloat = 72
    public static let guideCardMin: CGFloat = 520
    #elseif os(macOS)
    public static let safeInset: CGFloat = 48
    public static let posterWidth: CGFloat = 180
    public static let wideWidth: CGFloat = 320
    public static let railGap: CGFloat = 16
    public static let sectionGap: CGFloat = 40
    public static let cardRadius: CGFloat = 12
    public static let heroTitle: CGFloat = 48
    public static let shelfTitle: CGFloat = 22
    public static let caption: CGFloat = 13
    public static let body: CGFloat = 15
    public static let codeSize: CGFloat = 48
    public static let pillHeight: CGFloat = 48
    public static let heroAspect: CGFloat = 16 / 7
    public static let channelTile: CGFloat = 56
    public static let guideCardMin: CGFloat = 340
    #else
    public static let safeInset: CGFloat = 20
    public static let posterWidth: CGFloat = 132
    public static let wideWidth: CGFloat = 288
    public static let railGap: CGFloat = 12
    public static let sectionGap: CGFloat = 32
    public static let cardRadius: CGFloat = 10
    public static let heroTitle: CGFloat = 32
    public static let shelfTitle: CGFloat = 20
    public static let caption: CGFloat = 13
    public static let body: CGFloat = 15
    public static let codeSize: CGFloat = 40
    public static let pillHeight: CGFloat = 48
    public static let heroAspect: CGFloat = 4 / 3
    /// A wide window (iPad, an unfolded iPhone Duo, a phone in landscape) takes the Mac and Apple TV band.
    public static let heroAspectWide: CGFloat = 16 / 7
    public static let channelTile: CGFloat = 48
    public static let guideCardMin: CGFloat = 340
    #endif

    public static func display(_ size: CGFloat) -> Font {
        .system(size: size, weight: .bold, design: .default)
    }
}

/// System font anchored at an exact base point size that scales with iOS Dynamic Type.
struct ScaledFont: ViewModifier {
    @ScaledMetric var size: CGFloat
    var weight: Font.Weight
    var design: Font.Design

    init(size: CGFloat, weight: Font.Weight = .regular, design: Font.Design = .default, relativeTo textStyle: Font.TextStyle = .body) {
        _size = ScaledMetric(wrappedValue: size, relativeTo: textStyle)
        self.weight = weight
        self.design = design
    }

    func body(content: Content) -> some View {
        content.font(.system(size: size, weight: weight, design: design))
    }
}

/// Tactile feedback categories mapped to `.sensoryFeedback` on iOS (no-op on macOS/tvOS).
enum HapticKind {
    case selection
    case impactLight
    case impactSoft
    case success
    case error
}

extension View {
    /// Applies a Dynamic Type–scaled system font matching the design token at the default text size.
    func themeFont(_ size: CGFloat, weight: Font.Weight = .regular, design: Font.Design = .default, relativeTo textStyle: Font.TextStyle = .body) -> some View {
        modifier(ScaledFont(size: size, weight: weight, design: design, relativeTo: textStyle))
    }

    /// Fires a subtle iOS haptic when `trigger` changes; compiles to a no-op on non-iOS targets.
    @ViewBuilder
    func haptic<T: Equatable>(_ kind: HapticKind, trigger: T) -> some View {
        #if os(iOS)
        switch kind {
        case .selection:
            sensoryFeedback(.selection, trigger: trigger)
        case .impactLight:
            sensoryFeedback(.impact(weight: .light), trigger: trigger)
        case .impactSoft:
            sensoryFeedback(.impact(flexibility: .soft), trigger: trigger)
        case .success:
            sensoryFeedback(.success, trigger: trigger)
        case .error:
            sensoryFeedback(.error, trigger: trigger)
        }
        #else
        self
        #endif
    }
}

/// Frosted material. Liquid Glass on every supported system.
struct GlassBackground<S: InsettableShape>: ViewModifier {
    var shape: S
    var strong = false

    func body(content: Content) -> some View {
        content
            .background(strong ? Theme.glassStrong : Theme.glass, in: shape)
            .glassEffect(.regular, in: shape)
            .overlay(shape.stroke(Theme.rim, lineWidth: 1))
    }
}

/// Pointer hover where pointers exist. tvOS uses focus instead, see the button styles.
struct HoverTracking: ViewModifier {
    @Binding var hovered: Bool
    #if os(macOS)
    @Environment(\.couch) private var remote
    #endif

    func body(content: Content) -> some View {
        #if os(tvOS)
        content
        #elseif os(macOS)
        content.onHover { hovered = $0 && remote?.active != true }
            .onChange(of: remote?.active) { _, _ in hovered = false }
        #else
        content.onHover { hovered = $0 }
        #endif
    }
}

/// Horizontal safe-area insets captured before a full-bleed `ScrollView` ignores horizontal safe
/// areas on iOS (such as iPhone Duo's trailing clock/tab-rail column or landscape Dynamic Island).
/// Foreground content reads these insets so it stays clear of system chrome while hero backdrops
/// extend edge to edge. Zero on macOS, tvOS, and screens that don't opt into full-bleed scrolling.
struct HorizontalSafeAreaInsets: Equatable, Sendable {
    var leading: CGFloat = 0
    var trailing: CGFloat = 0
}

extension EnvironmentValues {
    @Entry var horizontalSafeAreaInsets = HorizontalSafeAreaInsets()
}

private struct HorizontalSafePaddingModifier: ViewModifier {
    var inset: CGFloat
    @Environment(\.horizontalSafeAreaInsets) private var safeArea

    func body(content: Content) -> some View {
        content
            .padding(.leading, inset + safeArea.leading)
            .padding(.trailing, inset + safeArea.trailing)
    }
}

#if os(iOS)
private struct FullBleedHorizontalScrollModifier: ViewModifier {
    @State private var insets = HorizontalSafeAreaInsets()

    func body(content: Content) -> some View {
        ZStack {
            Color.clear
                .allowsHitTesting(false)
                .accessibilityHidden(true)
                .onGeometryChange(for: HorizontalSafeAreaInsets.self) { proxy in
                    HorizontalSafeAreaInsets(
                        leading: proxy.safeAreaInsets.leading,
                        trailing: proxy.safeAreaInsets.trailing
                    )
                } action: { newValue in
                    insets = newValue
                }
            content
                .environment(\.horizontalSafeAreaInsets, insets)
                .ignoresSafeArea(edges: .horizontal)
        }
    }
}
#endif

extension EnvironmentValues {
    /// True when the enclosing tab is currently visible. Inactive tabs pause polling and carousels.
    @Entry var isTabActive = true
}

extension View {
    /// Applies `Theme.safeInset` (or a custom horizontal inset) plus any captured horizontal
    /// safe-area insets from a full-bleed scroll container.
    func horizontalSafePadding(_ inset: CGFloat = Theme.safeInset) -> some View {
        modifier(HorizontalSafePaddingModifier(inset: inset))
    }

    /// Lets a vertical `ScrollView` span the full horizontal width edge to edge on iOS while
    /// publishing the horizontal safe-area insets so foreground content stays clear of system chrome.
    @ViewBuilder
    func fullBleedHorizontalScroll() -> some View {
        #if os(iOS)
        modifier(FullBleedHorizontalScrollModifier())
        #else
        self
        #endif
    }

    /// Hides the navigation bar where one exists; macOS has none.
    @ViewBuilder
    func hideNavigationBar() -> some View {
        #if os(macOS)
        self
        #else
        toolbar(.hidden, for: .navigationBar)
        #endif
    }

    func trackHover(_ hovered: Binding<Bool>) -> some View {
        modifier(HoverTracking(hovered: hovered))
    }

    /// Groups focus on tvOS and macOS; iOS has no focus sections.
    @ViewBuilder
    func focusSectionIfAvailable() -> some View {
        #if os(iOS)
        self
        #else
        focusSection()
        #endif
    }

    func glass(_ shape: some InsettableShape = Capsule(), strong: Bool = false) -> some View {
        modifier(GlassBackground(shape: shape, strong: strong))
    }

    /// Applies the platform's native focus and hover physics to a card button.
    @ViewBuilder
    func cardStyle() -> some View {
        #if os(tvOS)
        buttonStyle(.card)
        #else
        remoteStyle(CardButtonStyle())
        #endif
    }

    /// Primary white pill with dark label.
    func playPillStyle() -> some View {
        remoteStyle(PillButtonStyle(prominent: true))
    }

    /// Secondary translucent pill.
    func glassPillStyle() -> some View {
        remoteStyle(PillButtonStyle(prominent: false))
    }

    /// A secondary action beside Play. On Apple TV and in Mac Couch Mode a round icon that opens into
    /// a labeled pill while focused, so a row of actions fits beside Play without squeezing its labels.
    func actionPillStyle() -> some View {
        remoteStyle(PillButtonStyle(prominent: false, iconUntilFocused: true))
    }

    /// Round translucent button that shows only the icon. The title stays the accessibility label.
    func glassIconStyle() -> some View {
        remoteStyle(PillButtonStyle(prominent: false, iconOnly: true))
    }
}

/// Scale, lift and shadow on hover, focus and press. § 5 of the spec.
struct CardButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        Styled(configuration: configuration)
    }

    struct Styled: View {
        let configuration: Configuration
        @State private var hovered = false
        @Environment(\.isFocused) private var focused

        var body: some View {
            let lifted = (hovered || focused) && !configuration.isPressed
            configuration.label
                .scaleEffect(configuration.isPressed ? 0.95 : lifted ? 1.06 : 1)
                .offset(y: lifted ? -4 : 0)
                .shadow(color: .black.opacity(lifted ? 0.55 : 0.35), radius: lifted ? 24 : 8, y: lifted ? 24 : 8)
                .animation(configuration.isPressed ? .easeIn(duration: 0.08) : .spring(response: 0.42, dampingFraction: 0.72), value: configuration.isPressed)
                .animation(.spring(response: 0.3, dampingFraction: 0.8), value: lifted)
                .trackHover($hovered)
        }
    }
}

struct PillButtonStyle: ButtonStyle {
    var prominent: Bool
    var iconUntilFocused = false
    var iconOnly = false

    func makeBody(configuration: Configuration) -> some View {
        Styled(configuration: configuration, prominent: prominent, iconUntilFocused: iconUntilFocused, iconOnly: iconOnly)
    }

    struct Styled: View {
        let configuration: Configuration
        let prominent: Bool
        let iconUntilFocused: Bool
        let iconOnly: Bool
        @State private var hovered = false
        @Environment(\.isFocused) private var focused
        @Environment(\.isEnabled) private var enabled
        #if os(macOS)
        @Environment(\.couch) private var remote
        #endif

        /// True when focus is the only signal: Apple TV, and the Mac in Couch Mode.
        private var couch: Bool {
            #if os(tvOS)
            true
            #elseif os(macOS)
            remote?.active == true
            #else
            false
            #endif
        }

        var body: some View {
            let raised = hovered || focused
            // From the couch the focused button alone is white, Play included.
            let filled = couch ? focused : prominent
            let compact = iconOnly || (couch && iconUntilFocused && !focused)
            let label = configuration.label
                .themeFont(Theme.body + 2, weight: .semibold, relativeTo: .headline)
                // A label never breaks mid-word; the row gives it the width it needs.
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
                .labelStyle(PillLabelStyle(iconOnly: compact))
                .padding(.horizontal, compact ? 0 : 22)
                .frame(minWidth: compact ? Theme.pillHeight : nil, minHeight: Theme.pillHeight)
            Group {
                if filled {
                    label.foregroundStyle(Color(red: 10 / 255, green: 10 / 255, blue: 12 / 255))
                        .background(Color.white, in: Capsule())
                } else {
                    label.foregroundStyle(Theme.text).glass(strong: raised)
                }
            }
            .shadow(color: .black.opacity(couch && focused ? 0.5 : 0), radius: 18, y: 10)
            .overlay(Capsule().stroke(Color.white.opacity(!couch && focused ? 0.55 : 0), lineWidth: 2).padding(-3))
            .opacity(enabled ? 1 : 0.5)
            .scaleEffect(configuration.isPressed ? 0.94 : raised ? Self.lift : 1)
            .animation(configuration.isPressed ? .easeIn(duration: 0.07) : .spring(response: 0.42, dampingFraction: 0.72), value: configuration.isPressed)
            .animation(.spring(response: 0.25, dampingFraction: 0.8), value: raised)
            .trackHover($hovered)
        }

        #if os(tvOS)
        static let lift: CGFloat = 1.08
        #else
        static let lift: CGFloat = 1.04
        #endif
    }
}

/// Icon and title, or the icon alone in a round button. The title stays the accessibility label.
struct PillLabelStyle: LabelStyle {
    var iconOnly: Bool

    func makeBody(configuration: Configuration) -> some View {
        if iconOnly {
            configuration.icon
        } else {
            HStack(spacing: 10) {
                configuration.icon
                configuration.title
            }
        }
    }
}

/// Compact selectable chip for letters and seasons; proportional type for category pills.
struct LetterStyle: ButtonStyle {
    var selected: Bool
    var monospaced = true

    func makeBody(configuration: Configuration) -> some View {
        Styled(configuration: configuration, selected: selected, monospaced: monospaced)
    }

    struct Styled: View {
        let configuration: Configuration
        let selected: Bool
        let monospaced: Bool
        @State private var hovered = false
        @Environment(\.isFocused) private var focused

        var body: some View {
            configuration.label
                .themeFont(Theme.caption + 2, weight: .semibold, design: monospaced ? .monospaced : .default, relativeTo: .caption)
                .foregroundStyle(selected ? Color.black : Theme.text)
                .frame(minWidth: 36, minHeight: 36)
                .padding(.horizontal, 6)
                .background(selected ? Color.white : (hovered || focused) ? Theme.glassStrong : Theme.glass, in: Capsule())
                .overlay(Capsule().stroke(Color.white.opacity(focused ? 0.55 : 0), lineWidth: 2).padding(-3))
                .scaleEffect(configuration.isPressed ? 0.94 : focused ? 1.06 : 1)
                .animation(.spring(response: 0.3), value: selected)
                .animation(.spring(response: 0.25), value: focused)
                .trackHover($hovered)
        }
    }
}

/// 4 px progress bar flush to the bottom of a card.
struct ProgressBar: View {
    var fraction: Double
    var tint: Color = .white

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Color.white.opacity(0.25)
                tint.frame(width: geo.size.width * max(0, min(1, fraction)))
            }
        }
        .frame(height: 4)
        .clipShape(Capsule())
    }
}

/// One line in text-2 plus an optional action. § 4.13.
struct EmptyRow: View {
    var text: String
    var action: (title: String, icon: String, run: () -> Void)?

    var body: some View {
        HStack(spacing: 16) {
            Text(text).foregroundStyle(Theme.text2)
            if let action {
                Button(action: action.run) { Label(action.title, systemImage: action.icon) }.glassPillStyle()
            }
        }
        .themeFont(Theme.body, relativeTo: .body)
        .horizontalSafePadding()
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Inline glass row with Retry, never a modal.
struct ErrorRow: View {
    var text: String
    var retry: () -> Void

    var body: some View {
        HStack(spacing: 16) {
            Image(systemName: "exclamationmark.circle").foregroundStyle(Theme.text2)
            Text(text).foregroundStyle(Theme.text)
            Spacer(minLength: 0)
            Button(action: retry) { Label("Retry", systemImage: "arrow.clockwise") }.glassPillStyle()
        }
        .themeFont(Theme.body, relativeTo: .body)
        .padding(16)
        .glass(RoundedRectangle(cornerRadius: 16))
        .horizontalSafePadding()
    }
}

/// Surface blocks in the final layout while data loads.
struct SkeletonShelf: View {
    var wide = false
    var count = 6

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            RoundedRectangle(cornerRadius: 6).fill(Theme.surface).frame(width: 160, height: Theme.shelfTitle)
            HStack(spacing: Theme.railGap) {
                ForEach(0..<count, id: \.self) { _ in
                    RoundedRectangle(cornerRadius: Theme.cardRadius).fill(Theme.surface)
                        .frame(width: wide ? Theme.wideWidth : Theme.posterWidth,
                               height: wide ? Theme.wideWidth * 9 / 16 : Theme.posterWidth * 3 / 2)
                }
            }
        }
        .horizontalSafePadding()
        .redacted(reason: .placeholder)
        .accessibilityHidden(true)
    }
}

/// Transient status at the bottom. Errors stay until dismissed where a tap can
/// reach them; on tvOS they fade after eight seconds.
public struct Toast: Equatable, Sendable {
    public var text: String
    public var isError: Bool

    public init(_ text: String, isError: Bool = false) {
        self.text = text
        self.isError = isError
    }
}

struct ToastView: View {
    @Binding var toast: Toast?

    var body: some View {
        if let toast {
            Text(toast.text)
                .themeFont(Theme.body, weight: .medium, relativeTo: .callout)
                .foregroundStyle(Theme.text)
                .padding(.horizontal, 20)
                .padding(.vertical, 12)
                .glass(strong: toast.isError)
                .padding(.bottom, 24)
                .transition(.move(edge: .bottom).combined(with: .opacity))
                .onTapGesture { self.toast = nil }
                .task(id: toast) {
                    #if os(tvOS)
                    let seconds: Double = toast.isError ? 8 : 4
                    #else
                    guard !toast.isError else { return }
                    let seconds: Double = 4
                    #endif
                    try? await Task.sleep(for: .seconds(seconds))
                    if self.toast == toast { self.toast = nil }
                }
                .accessibilityAddTraits(.updatesFrequently)
        }
    }
}

/// The app icon's rusted play mark. Crossed out, faded and struck through, for a title that can't play.
struct BrandMark: View {
    var crossedOut = false

    var body: some View {
        Image("Mark", bundle: .module)
            .resizable()
            .scaledToFit()
            .saturation(crossedOut ? 0.35 : 1)
            .opacity(crossedOut ? 0.7 : 1)
            .overlay {
                if crossedOut {
                    Capsule().fill(Theme.text).frame(width: 5).rotationEffect(.degrees(-40)).padding(-4)
                        .shadow(color: .black.opacity(0.6), radius: 3)
                }
            }
            .accessibilityHidden(true)
    }
}
