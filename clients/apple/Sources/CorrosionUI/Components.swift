import CorrosionKit
import SwiftUI

/// 2:3 poster. Pushes Detail unless an action is given.
/// Apple TV: a borderless lockup with the system highlight (lift, soft shadow, tilt); the focused poster shows its
/// title inside the art. Elsewhere the caption sits under the art.
struct PosterCard: View {
    var item: Item
    var client: CorrosionClient
    var action: (() -> Void)? = nil

    var body: some View {
        #if os(tvOS)
        PosterTVLockup(
            item: item,
            url: client.posterURL(item),
            blurHash: item.blurHash(kind: .primary),
            action: action
        )
        #else
        VStack(alignment: .leading, spacing: 8) {
            link { art }
                .cardStyle()
                .itemContextMenu(item)
                .accessibilityLabel(item.name)
            VStack(alignment: .leading, spacing: 2) {
                Text(item.name).themeFont(Theme.caption, weight: .semibold, relativeTo: .caption).foregroundStyle(Theme.text).lineLimit(1)
                if let year = item.productionYear {
                    Text(String(year)).themeFont(Theme.caption - 1, relativeTo: .caption2).foregroundStyle(Theme.text3)
                }
            }
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            .frame(width: Theme.posterWidth, alignment: .leading)
        }
        #endif
    }

    @ViewBuilder
    private func link(@ViewBuilder _ label: () -> some View) -> some View {
        if let action {
            Button(action: action, label: label)
        } else {
            NavigationLink(value: Route.item(item), label: label)
        }
    }

    private var art: some View {
        ArtworkImage(url: client.posterURL(item), blurHash: item.blurHash(kind: .primary), fallbackTitle: item.name, aspect: 2 / 3)
            .frame(width: Theme.posterWidth)
            .clipShape(RoundedRectangle(cornerRadius: Theme.cardRadius))
    }
}

#if os(tvOS)
/// Isolated tvOS poster lockup: keeps `url`/`blurHash` precomputed and the focus caption mounted
/// so swiping across a shelf never recomputes URLs, rebuilds the highlight tree, or re-evaluates `ArtworkImage`.
private struct PosterTVLockup: View {
    var item: Item
    var url: URL?
    var blurHash: String?
    var action: (() -> Void)?
    @FocusState private var focused: Bool

    var body: some View {
        link {
            ArtworkImage(url: url, blurHash: blurHash, fallbackTitle: item.name, aspect: 2 / 3)
                .frame(width: Theme.posterWidth)
                .clipShape(RoundedRectangle(cornerRadius: Theme.cardRadius))
                .overlay(alignment: .bottomLeading) {
                    focusCaption
                        .opacity(focused ? 1 : 0)
                        .allowsHitTesting(false)
                        .animation(.easeOut(duration: 0.15), value: focused)
                }
                .hoverEffect(.highlight)
        }
        .buttonStyle(.borderless)
        .focused($focused)
        .itemContextMenu(item)
        .accessibilityLabel(item.name)
    }

    @ViewBuilder
    private func link(@ViewBuilder _ label: () -> some View) -> some View {
        if let action {
            Button(action: action, label: label)
        } else {
            NavigationLink(value: Route.item(item), label: label)
        }
    }

    private var focusCaption: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(item.name).font(.system(size: Theme.caption, weight: .semibold)).lineLimit(2)
            if let year = item.productionYear {
                Text(String(year)).font(.system(size: Theme.caption - 2)).foregroundStyle(Theme.text2)
            }
        }
        .foregroundStyle(Theme.text)
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(CardScrim())
        .clipShape(UnevenRoundedRectangle(bottomLeadingRadius: Theme.cardRadius, bottomTrailingRadius: Theme.cardRadius))
    }
}
#endif

/// 16:9 card. Apple TV: title, progress line and bar inside the art, lifted like a lockup.
/// Elsewhere the bar sits flush to the bottom edge and the caption under the art.
struct WideCard: View {
    var item: Item
    var client: CorrosionClient
    var onInfo: (() -> Void)? = nil
    var onGoToSeries: ((String) -> Void)? = nil
    var action: () -> Void

    var body: some View {
        #if os(tvOS)
        Button(action: action) {
            artwork.overlay(alignment: .bottomLeading) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(item.displayTitle).font(.system(size: Theme.caption + 1, weight: .bold)).lineLimit(1)
                    Text(item.type == .episode ? "\(item.upNextCaption) · \(item.name)" : item.upNextCaption)
                        .font(.system(size: Theme.caption - 2, weight: .medium)).foregroundStyle(Theme.text2).lineLimit(1)
                    if item.isInProgress { ProgressBar(fraction: item.progress).frame(width: 120).padding(.top, 4) }
                }
                .foregroundStyle(Theme.text)
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(CardScrim())
            }
            .clipShape(RoundedRectangle(cornerRadius: Theme.cardRadius))
            .hoverEffect(.highlight)
        }
        .buttonStyle(.borderless)
        .itemContextMenu(item, onInfo: onInfo, onGoToSeries: onGoToSeries)
        .accessibilityLabel("\(item.displayTitle), \(item.upNextCaption)")
        #else
        VStack(alignment: .leading, spacing: 8) {
            Button(action: action) {
                ZStack(alignment: .bottom) {
                    artwork
                    if item.isInProgress {
                        ProgressBar(fraction: item.progress).padding(.horizontal, 8).padding(.bottom, 6)
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: Theme.cardRadius))
            }
            .cardStyle()
            .itemContextMenu(item, onInfo: onInfo, onGoToSeries: onGoToSeries)
            .accessibilityLabel("\(item.displayTitle), \(item.upNextCaption)")
            VStack(alignment: .leading, spacing: 2) {
                Text(item.displayTitle).themeFont(Theme.caption, weight: .semibold, relativeTo: .caption).foregroundStyle(Theme.text).lineLimit(1)
                Text(item.type == .episode ? "\(item.upNextCaption) · \(item.name)" : item.upNextCaption)
                    .themeFont(Theme.caption - 1, relativeTo: .caption2).foregroundStyle(Theme.text3).lineLimit(1)
            }
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            .frame(width: Theme.wideWidth, alignment: .leading)
        }
        #endif
    }

    private var artwork: some View {
        ArtworkImage(url: client.backdropURL(item, width: 640), blurHash: item.blurHash(kind: .backdrop), fallbackTitle: item.displayTitle, aspect: 16 / 9)
            .frame(width: Theme.wideWidth)
    }
}

/// Bottom-up darkening so text inside artwork stays legible.
struct CardScrim: View {
    var body: some View {
        LinearGradient(colors: [.clear, .black.opacity(0.75)], startPoint: .top, endPoint: .bottom)
    }
}

/// A titled horizontal rail. Edge cards align with the hero lockup.
struct ShelfView<Card: View, Trailing: View>: View {
    var title: String
    var items: [Item]
    @ViewBuilder var trailing: () -> Trailing
    @ViewBuilder var card: (Item) -> Card

    init(title: String, items: [Item], @ViewBuilder trailing: @escaping () -> Trailing, @ViewBuilder card: @escaping (Item) -> Card) {
        self.title = title
        self.items = items
        self.trailing = trailing
        self.card = card
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            #if os(tvOS)
            // Beside the title, in a full-width section: moving up from any card, or down from
            // the shelf above, stops here instead of needing the card under the far right edge.
            HStack(alignment: .center, spacing: 24) {
                Text(title).font(.system(size: Theme.shelfTitle, weight: .semibold)).foregroundStyle(Theme.text)
                trailing()
                Spacer(minLength: 0)
            }
            .padding(.horizontal, Theme.safeInset)
            .focusSection()
            #else
            HStack(alignment: .firstTextBaseline) {
                Text(title).themeFont(Theme.shelfTitle, weight: .semibold, relativeTo: .title2).foregroundStyle(Theme.text)
                Spacer()
                trailing()
            }
            .horizontalSafePadding()
            #endif
            #if os(tvOS)
            // On tvOS the focus engine drives shelf scrolling; `.scrollTargetBehavior(.viewAligned)`
            // fights focus-driven offsets and causes horizontal jitter.
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: Theme.railGap) {
                    ForEach(items) { item in
                        card(item)
                    }
                }
                .padding(.horizontal, Theme.safeInset)
                .padding(.vertical, 12)
            }
            .scrollIndicators(.hidden)
            .scrollClipDisabled()
            // The full-width rail takes focus moving up or down, even past a short row's last card.
            .focusSectionIfAvailable()
            #else
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: Theme.railGap) {
                    ForEach(items) { item in
                        card(item)
                    }
                }
                .horizontalSafePadding()
                .padding(.vertical, 12)
                .scrollTargetLayout()
            }
            .scrollIndicators(.hidden)
            .scrollTargetBehavior(.viewAligned)
            .scrollClipDisabled()
            // The full-width rail takes focus moving up or down, even past a short row's last card.
            .focusSectionIfAvailable()
            #endif
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(title)
    }
}

extension ShelfView where Trailing == EmptyView {
    init(title: String, items: [Item], @ViewBuilder card: @escaping (Item) -> Card) {
        self.init(title: title, items: items, trailing: { EmptyView() }, card: card)
    }
}

private struct HeroTaskKey: Equatable {
    var index: Int
    var ids: [String]
    var active: Bool
}

/// Full-bleed artwork with a two-layer scrim and the title lockup bottom-left.
struct HeroView: View {
    var slides: [Item]
    var client: CorrosionClient
    var onPlay: (Item) -> Void
    var onInfo: (Item) -> Void
    /// The page's scroller. Focus only scrolls Play into view, so entering the hero scrolls it fully in.
    var scrollProxy: ScrollViewProxy?

    static let scrollID = "hero"

    private enum Action: Hashable { case play, info }

    @State private var index = 0
    @State private var hovered = false
    @FocusState private var focusedAction: Action?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.isTabActive) private var isTabActive
    @Environment(PlaybackCoordinator.self) private var playback
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    #endif

    private var paused: Bool { !isTabActive || hovered || focusedAction != nil || playback.screen != nil }

    static func swipedIndex(from index: Int, count: Int, translation: CGSize) -> Int? {
        let dx = translation.width
        guard count > 1, abs(dx) >= 56, abs(dx) > abs(translation.height) * 1.4 else { return nil }
        return (index + (dx < 0 ? 1 : count - 1)) % count
    }

    private var current: Item? { slides.indices.contains(index) ? slides[index] : nil }

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            // Sizes the hero. A lockup taller than this box grows the hero instead of clipping the title.
            Color.clear.heroAspect().frame(maxWidth: .infinity)
            // Every slide's lockup, hidden, so the hero takes the tallest one's height and Play never moves.
            ForEach(slides) { item in
                lockup(item, interactive: false).hidden().disabled(true).accessibilityHidden(true)
            }
            if let current {
                lockup(current, interactive: true)
                    .id(current.id)
                    .transition(.asymmetric(insertion: .offset(y: 12).combined(with: .opacity), removal: .opacity))
            }
            if slides.count > 1 {
                HStack(spacing: 8) {
                    ForEach(slides.indices, id: \.self) { i in
                        Capsule().fill(i == index ? Color.white : Color.white.opacity(0.35))
                            .frame(width: i == index ? 22 : 8, height: 8)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .trailing)
                .horizontalSafePadding()
                .padding(.bottom, 24)
                .animation(.spring(response: 0.3), value: index)
                .accessibilityHidden(true)
            }
        }
        .frame(maxWidth: .infinity)
        .background { backdrop }
        .clipped()
        #if os(iOS)
        .contentShape(Rectangle())
        .simultaneousGesture(
            DragGesture(minimumDistance: 56, coordinateSpace: .global).onEnded { drag in
                if let next = Self.swipedIndex(from: index, count: slides.count, translation: drag.translation) {
                    index = next
                }
            }
        )
        #endif
        // The full-width hero takes focus moving down from the centered tab bar or up from any card
        // below, and lands on Play rather than the closer-to-center More Info icon.
        .focusSectionIfAvailable()
        #if os(tvOS)
        .defaultFocus($focusedAction, .play, priority: .userInitiated)
        #endif
        .id(Self.scrollID)
        .onChange(of: focusedAction != nil) { _, focused in
            if focused, let scrollProxy { withAnimation { scrollProxy.scrollTo(Self.scrollID, anchor: .top) } }
        }
        .onChange(of: slides.map(\.id)) { _, _ in
            index = 0
        }
        .task(id: HeroTaskKey(index: index, ids: slides.map(\.id), active: isTabActive)) {
            if !slides.indices.contains(index) { index = 0 }
            guard isTabActive, slides.count > 1, !reduceMotion else { return }
            let nextIndex = (index + 1) % slides.count
            let nextSlide = slides[nextIndex]
            ArtworkCache.shared.prefetch([client.backdropURL(nextSlide), client.logoURL(nextSlide)].compactMap { $0 })
            repeat {
                do { try await Task.sleep(for: .seconds(8)) } catch { return }
            } while paused
            index = nextIndex
        }
        .trackHover($hovered)
    }

    /// The backdrop fills the hero edge to edge at the hero's own shape, cropping the 16:9 art as needed.
    private var backdrop: some View {
        ZStack {
            GeometryReader { geo in
                let aspect = max(geo.size.width, 1) / max(geo.size.height, 1)
                ZStack {
                    ForEach(Array(slides.enumerated()), id: \.element.id) { i, item in
                        if i == index {
                            ArtworkImage(url: client.backdropURL(item), blurHash: item.blurHash(kind: .backdrop), fallbackTitle: item.name, aspect: aspect)
                                .transition(.opacity)
                                .id(item.id)
                        }
                    }
                }
                .animation(reduceMotion ? nil : .easeInOut(duration: 0.6), value: index)
            }
            scrim
        }
    }

    private var scrim: some View {
        ZStack {
            LinearGradient(stops: [
                .init(color: Theme.canvas, location: 0), .init(color: Theme.canvas.opacity(0.92), location: 0.18),
                .init(color: Theme.canvas.opacity(0.55), location: 0.42), .init(color: Theme.canvas.opacity(0.12), location: 0.68),
                .init(color: .clear, location: 1),
            ], startPoint: .bottom, endPoint: .top)
            LinearGradient(stops: [
                .init(color: Theme.canvas.opacity(0.72), location: 0), .init(color: Theme.canvas.opacity(0.35), location: 0.38),
                .init(color: .clear, location: 0.7),
            ], startPoint: .leading, endPoint: .trailing)
        }
        .allowsHitTesting(false)
    }

    private func lockup(_ item: Item, interactive: Bool) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            if let logo = client.logoURL(item) {
                RemoteLogoImage(url: logo) {
                    title(item)
                }
                .frame(maxWidth: 420, maxHeight: 120, alignment: .leading)
            } else {
                title(item)
            }
            if !item.metadataLine.isEmpty {
                Text(item.metadataLine.uppercased())
                    .themeFont(Theme.caption, weight: .semibold, relativeTo: .caption).tracking(0.8)
                    .foregroundStyle(Theme.text2)
            }
            if let overview = item.overview, !overview.isEmpty {
                Text(overview).themeFont(Theme.body, relativeTo: .body).foregroundStyle(Theme.text2).lineLimit(3)
            }
            HStack(spacing: 12) {
                if interactive {
                    Button { onPlay(item) } label: {
                        Label(item.isInProgress ? "Resume" : "Play", systemImage: "play.fill")
                    }
                    .playPillStyle()
                    .focused($focusedAction, equals: .play)
                    .remotePriority(1)
                    Button { onInfo(item) } label: { Label("More Info", systemImage: "info") }
                        .glassIconStyle()
                        .focused($focusedAction, equals: .info)
                } else {
                    Button {} label: {
                        Label(item.isInProgress ? "Resume" : "Play", systemImage: "play.fill")
                    }
                    .playPillStyle()
                    Button {} label: { Label("More Info", systemImage: "info") }
                        .glassIconStyle()
                }
            }
            .padding(.top, 4)
        }
        .frame(maxWidth: lockupWidth, alignment: .leading)
        .horizontalSafePadding()
        .padding(.top, 24)
        .padding(.bottom, Theme.sectionGap)
    }

    /// A narrow phone gives the lockup the full width. A wide window keeps the overview off the art.
    private var lockupWidth: CGFloat {
        #if os(iOS)
        HeroAspect.isWide(horizontal: horizontalSizeClass, vertical: verticalSizeClass) ? 640 : .infinity
        #else
        720
        #endif
    }

    private func title(_ item: Item) -> some View {
        Text(item.name).themeFont(Theme.heroTitle, weight: .bold, relativeTo: .largeTitle).tracking(-Theme.heroTitle * 0.03)
            .foregroundStyle(Theme.text).lineLimit(2).minimumScaleFactor(0.6)
    }
}

/// 16:9 episode row with code, runtime, overview, progress and a played check.
struct EpisodeRow: View {
    var episode: Item
    var client: CorrosionClient
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(alignment: .top, spacing: 16) {
                ZStack(alignment: .bottom) {
                    ArtworkImage(url: client.posterURL(episode, width: 640) ?? client.backdropURL(episode, width: 640),
                                 blurHash: episode.blurHash(kind: .primary), fallbackTitle: episode.name, aspect: 16 / 9)
                    if episode.isInProgress {
                        ProgressBar(fraction: episode.progress).padding(.horizontal, 8).padding(.bottom, 6)
                    }
                }
                .frame(width: Theme.wideWidth * 0.7)
                .clipShape(RoundedRectangle(cornerRadius: Theme.cardRadius))
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 8) {
                        Text([episode.indexNumber.map { "E\($0)" }, episode.name].compactMap { $0 }.joined(separator: " · "))
                            .themeFont(Theme.body + 1, weight: .semibold, relativeTo: .headline).foregroundStyle(Theme.text).lineLimit(1)
                        if episode.played {
                            Image(systemName: "checkmark.circle.fill").foregroundStyle(Theme.text2).accessibilityLabel("Watched")
                        }
                    }
                    if let caption = episode.rowCaption {
                        Text(caption).themeFont(Theme.caption, relativeTo: .caption).foregroundStyle(Theme.text3).lineLimit(1)
                    }
                    if let overview = episode.overview {
                        Text(overview).themeFont(Theme.caption + 1, relativeTo: .subheadline).foregroundStyle(Theme.text2).lineLimit(2)
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(12)
            .contentShape(RoundedRectangle(cornerRadius: Theme.cardRadius + 4))
        }
        .cardStyle()
        .itemContextMenu(episode)
    }
}

/// Live TV channel card: padded logo tile, number and name, what airs now with its
/// time bar, and what comes next. One button tunes the channel; the grid sets the columns.
struct ChannelCard: View {
    var row: GuideRow
    var client: CorrosionClient
    var now: Date
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(alignment: .top, spacing: 12) {
                ChannelLogo(channel: row.channel, client: client, size: Theme.channelTile)
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        if let number = row.channel.number {
                            Text(number).themeFont(Theme.caption, weight: .semibold, design: .monospaced, relativeTo: .caption).foregroundStyle(Theme.text3)
                        }
                        Text(row.channel.name).themeFont(Theme.body, weight: .semibold, relativeTo: .headline).foregroundStyle(Theme.text).lineLimit(1)
                        Spacer(minLength: 0)
                        if let span = row.nowSpan {
                            Text(span).themeFont(Theme.caption - 1, relativeTo: .caption2).foregroundStyle(Theme.text3).lineLimit(1).fixedSize()
                        }
                    }
                    Text(row.now?.name ?? "No guide data").themeFont(Theme.body - 1, relativeTo: .subheadline).foregroundStyle(row.now == nil ? Theme.text3 : Theme.text2).lineLimit(1)
                    if row.now != nil {
                        ProgressBar(fraction: row.progress(at: now), tint: Theme.accent)
                    }
                    if let next = row.nextLine {
                        Text(next).themeFont(Theme.caption, relativeTo: .caption).foregroundStyle(Theme.text3).lineLimit(1)
                    }
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .glass(RoundedRectangle(cornerRadius: 16))
            .contentShape(RoundedRectangle(cornerRadius: 16))
        }
        .cardStyle()
        .accessibilityLabel("\(row.channel.name), \(row.now?.name ?? "no guide data")")
    }
}

/// Channel logo on a dark glass tile. The even inset keeps wide network marks off the
/// rounded corners and the dark base keeps dark logos legible. Falls back to the number.
struct ChannelLogo: View {
    var channel: Item
    var client: CorrosionClient
    var size: CGFloat = 56

    private var shape: RoundedRectangle { RoundedRectangle(cornerRadius: size * 0.2) }

    var body: some View {
        Group {
            if let url = client.channelLogoURL(channel) {
                RemoteLogoImage(url: url) {
                    numberBadge
                }
                .aspectRatio(contentMode: .fit)
                .padding((size * 0.11).rounded())
            } else {
                numberBadge
            }
        }
        .frame(width: size, height: size)
        .background(Color.black.opacity(0.45), in: shape)
        .overlay(shape.stroke(Theme.rim, lineWidth: 1))
    }

    private var numberBadge: some View {
        Text(channel.number ?? "•").font(.system(size: size * 0.33, weight: .semibold, design: .monospaced)).foregroundStyle(Theme.text)
    }
}

/// Red-dot "LIVE" chip for the channel that is playing.
struct LiveBadge: View {
    var body: some View {
        HStack(spacing: 5) {
            Circle().fill(Color.red).frame(width: 6, height: 6)
            Text("LIVE").font(.system(size: Theme.caption - 2, weight: .bold)).tracking(0.6)
        }
        .foregroundStyle(Theme.text)
        .padding(.horizontal, 8).padding(.vertical, 4)
        .background(Color.red.opacity(0.18), in: Capsule())
        // Dark backing keeps the label readable on a focused white row.
        .background(Color.black.opacity(0.6), in: Capsule())
        .overlay(Capsule().stroke(Color.red.opacity(0.5), lineWidth: 1))
        .accessibilityLabel("Now playing")
    }
}

/// Quick filter for a channel lineup: a text field where a keyboard or touch exists, and
/// category pills when the playlist carries two or more M3U groups. tvOS shows pills
/// only, so the D-pad never lands in a keyboard.
struct GuideFilterBar: View {
    @Binding var query: String
    @Binding var group: String?
    var groups: [String]
    /// Keeps the pills inside a narrow panel instead of running past its edge.
    var clipped = false

    /// False when the bar would render nothing, so callers skip its padding.
    static func hasContent(groups: [String]) -> Bool {
        #if os(tvOS)
        groups.count >= 2
        #else
        true
        #endif
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            #if !os(tvOS)
            HStack(spacing: 8) {
                #if os(macOS)
                RemoteField(text: $query, prompt: "Filter channels or shows…")
                #else
                Image(systemName: "magnifyingglass").foregroundStyle(Theme.text3)
                TextField("Filter channels or shows…", text: $query)
                    .textFieldStyle(.plain)
                    .autocorrectionDisabled()
                    #if os(iOS)
                    .textInputAutocapitalization(.never)
                    #endif
                    .foregroundStyle(Theme.text)
                #endif
                if !query.isEmpty {
                    Button { query = "" } label: {
                        Image(systemName: "xmark.circle.fill").foregroundStyle(Theme.text3)
                    }
                    #if os(macOS)
                    .remoteStyle(CardButtonStyle())
                    #else
                    .buttonStyle(.plain)
                    #endif
                    .accessibilityLabel("Clear filter")
                }
            }
            .themeFont(Theme.body, relativeTo: .body)
            .padding(.horizontal, 14)
            .frame(minHeight: 40)
            .glass(Capsule())
            #endif
            if groups.count >= 2 {
                ScrollView(.horizontal) {
                    HStack(spacing: 8) {
                        pill("All", selected: group == nil) { group = nil }
                        ForEach(groups, id: \.self) { name in
                            pill(name, selected: group == name) { group = name }
                        }
                    }
                    .padding(.vertical, 4)
                    .focusSectionIfAvailable()
                }
                .scrollIndicators(.hidden)
                .scrollClipDisabled(!clipped)
                .contentMargins(.horizontal, clipped ? 12 : 0, for: .scrollContent)
                .haptic(.selection, trigger: group)
                .accessibilityLabel("Categories")
            }
        }
    }

    private func pill(_ title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) { Text(title).padding(.horizontal, 6) }
            .remoteStyle(LetterStyle(selected: selected, monospaced: false))
    }
}

/// The hero's shape. A narrow phone gets 4:3. On iOS a wide window (iPad, an unfolded iPhone Duo,
/// a phone in landscape) gets the 16:7 band of Mac and Apple TV, so the shelves stay in view below it.
struct HeroAspect: ViewModifier {
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var horizontal
    @Environment(\.verticalSizeClass) private var vertical
    #endif

    func body(content: Content) -> some View {
        #if os(iOS)
        content.aspectRatio(Self.isWide(horizontal: horizontal, vertical: vertical) ? Theme.heroAspectWide : Theme.heroAspect, contentMode: .fit)
        #else
        content.aspectRatio(Theme.heroAspect, contentMode: .fit)
        #endif
    }

    #if os(iOS)
    static func isWide(horizontal: UserInterfaceSizeClass?, vertical: UserInterfaceSizeClass?) -> Bool {
        horizontal == .regular || vertical == .compact
    }
    #endif
}

extension View {
    func heroAspect() -> some View { modifier(HeroAspect()) }
}
