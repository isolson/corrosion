import CorrosionKit
import SwiftUI
import UIKit
import WidgetKit

struct LibraryTimelineEntry: TimelineEntry {
    let date: Date
    let items: [HomeScreenEntry]
    var images: [String: UIImage] = [:]
}

struct LibraryProvider: TimelineProvider {
    func placeholder(in context: Context) -> LibraryTimelineEntry {
        LibraryTimelineEntry(date: Date(), items: sampleItems)
    }

    func getSnapshot(in context: Context, completion: @escaping (LibraryTimelineEntry) -> Void) {
        let loaded = items
        completion(entry(loaded.isEmpty && context.isPreview ? sampleItems : loaded, family: context.family))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<LibraryTimelineEntry>) -> Void) {
        let now = Date()
        let entry = entry(items, family: context.family)
        let nextRefresh = Calendar.current.date(byAdding: .minute, value: 30, to: now) ?? now.addingTimeInterval(1800)
        completion(Timeline(entries: [entry], policy: .after(nextRefresh)))
    }

    let recent: Bool

    private func entry(_ items: [HomeScreenEntry], family: WidgetFamily) -> LibraryTimelineEntry {
        let count = family == .systemSmall ? 1 : (recent ? 4 : 2) * (family == .systemLarge ? 2 : 1)
        var result = LibraryTimelineEntry(date: Date(), items: Array(items.prefix(count)))
        guard let directory = WidgetArtwork.directory else { return result }
        for item in result.items {
            let shelf = recent && family != .systemSmall && result.items.count > 1
            let sources = shelf ? [item.poster ?? item.still] : [item.still, item.poster]
            for art in sources.compactMap({ $0 }) {
                let file = art.file(in: directory, accountKey: item.accountKey)
                if let image = UIImage(contentsOfFile: file.path) {
                    result.images[item.id] = image
                    break
                }
            }
        }
        return result
    }

    private var items: [HomeScreenEntry] {
        recent ? RecentlyAddedStore.load() : UpNextSnapshotStore.load().items
    }

    private var sampleItems: [HomeScreenEntry] {
        if recent {
            return [
                HomeScreenEntry(id: "sample-1", tab: .shows, title: "Severance", subtitle: "2022", progress: 0, accountKey: "sample"),
                HomeScreenEntry(id: "sample-2", tab: .movies, title: "Blade Runner 2049", subtitle: "2017 · 2h 44m", progress: 0, accountKey: "sample"),
            ]
        }
        return [
            HomeScreenEntry(id: "sample-1", tab: .shows, title: "Severance", subtitle: "S2 E4 · 18m left", progress: 0.42, accountKey: "sample"),
            HomeScreenEntry(id: "sample-2", tab: .movies, title: "Blade Runner 2049", subtitle: "2017 · 2h 44m", progress: 0.65, accountKey: "sample"),
            HomeScreenEntry(id: "sample-3", tab: .shows, title: "The Bear", subtitle: "S3 E1 · 24m left", progress: 0.15, accountKey: "sample"),
        ]
    }
}

struct LibraryWidgetView: View {
    @Environment(\.widgetRenderingMode) private var mode
    @Environment(\.widgetFamily) private var family
    var entry: LibraryTimelineEntry
    let recent: Bool

    private func destination(_ item: HomeScreenEntry) -> URL {
        recent ? item.detailURL : item.playURL
    }

    private var fullColor: Bool { mode == .fullColor }
    private var accent: Color { fullColor ? Color(red: 0.95, green: 0.32, blue: 0.24) : .white }
    private let surface = Color.white.opacity(0.10)
    private var heading: String { recent ? "Recently Added" : "Up Next" }
    private var icon: String { recent ? "clock.fill" : "play.circle.fill" }

    var body: some View {
        Group {
            if family == .systemSmall, let item = entry.items.first {
                card(item, small: true)
                    .widgetURL(destination(item))
            } else {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 5) {
                        Image(systemName: icon).foregroundStyle(accent)
                        Text(heading).foregroundStyle(.white).lineLimit(1).minimumScaleFactor(0.8)
                    }
                    .font(.caption.weight(.semibold))
                    if entry.items.isEmpty {
                        emptyRow
                        Spacer(minLength: 0)
                    } else {
                        shelf
                    }
                    if family == .systemLarge { shortcuts }
                }
                .padding(14)
                .widgetURL(DeepLink.tab(.shows).url)
            }
        }
        .containerBackground(Color(red: 0.055, green: 0.055, blue: 0.067), for: .widget)
    }

    private var shelf: some View {
        let count = max(1, entry.items.count)
        let limit = recent ? 4 : 2
        let columns = family == .systemLarge && count <= limit ? (count + 1) / 2 : min(count, limit)
        let rows = (entry.items.count + columns - 1) / columns
        return VStack(spacing: 8) {
            ForEach(0..<rows, id: \.self) { row in
                HStack(spacing: 8) {
                    ForEach(0..<columns, id: \.self) { column in
                        let index = row * columns + column
                        if index < entry.items.count {
                            let item = entry.items[index]
                            Link(destination: destination(item)) {
                                card(item, small: false)
                                    .clipShape(RoundedRectangle(cornerRadius: 11, style: .continuous))
                            }
                        } else {
                            Color.clear
                        }
                    }
                }
            }
        }
    }

    private func artwork(_ image: UIImage) -> some View {
        Color.clear.overlay {
            Image(uiImage: image)
                .resizable()
                .widgetAccentedRenderingMode(.fullColor)
                .scaledToFill()
                .accessibilityHidden(true)
        }.clipped()
    }

    private func card(_ item: HomeScreenEntry, small: Bool) -> some View {
        let image = entry.images[item.id]
        let poster = recent && !small && entry.items.count > 1
        let cover = poster && item.poster != nil
        let subtitle = item.compactSubtitle ?? item.subtitle
        return ZStack(alignment: .topLeading) {
            if cover, let image {
                artwork(image)
            } else if fullColor, let image {
                artwork(image)
                LinearGradient(colors: [.clear, .black.opacity(0.9)], startPoint: .init(x: 0.5, y: 0.3), endPoint: .bottom)
            } else if image == nil {
                RoundedRectangle(cornerRadius: 11).fill(surface)
            }
            if !cover || image == nil {
                VStack(alignment: .leading, spacing: small ? 5 : 3) {
                    if !fullColor, let image {
                        artwork(image)
                            .clipShape(RoundedRectangle(cornerRadius: small ? 16 : 8, style: .continuous))
                    } else {
                        Spacer(minLength: 0)
                    }
                    Text(item.title)
                        .font(small ? .headline : .subheadline.weight(.semibold))
                        .lineLimit(small || image == nil ? 2 : 1)
                        .minimumScaleFactor(0.82)
                        .layoutPriority(1)
                    if !poster, let subtitle {
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(.white.opacity(0.84))
                            .lineLimit(1)
                            .minimumScaleFactor(0.8)
                    }
                    if !recent && item.progress > 0 { progressBar(item.progress) }
                }
                .foregroundStyle(.white)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                .padding(small ? 14 : 8)
            }
            if small {
                Image(systemName: icon)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(.white)
                    .shadow(radius: 3)
                    .padding(fullColor ? 15 : 21)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([small ? heading : nil, item.title, subtitle].compactMap { $0 }.joined(separator: ", "))
    }

    private var shortcuts: some View {
        HStack(spacing: 8) {
            Link(destination: DeepLink.tab(.live).url) {
                Label("Live TV", systemImage: "antenna.radiowaves.left.and.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 8)
                    .background(surface, in: Capsule())
            }
            Link(destination: DeepLink.search(query: nil).url) {
                Label("Search", systemImage: "magnifyingglass")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 8)
                    .background(surface, in: Capsule())
            }
        }
    }

    private func progressBar(_ progress: Double) -> some View {
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule().fill(.white.opacity(0.18))
                if progress > 0 {
                    Capsule().fill(accent).frame(width: max(4, geo.size.width * min(max(progress, 0), 1)))
                }
            }
        }
        .frame(height: 3)
    }

    private var emptyRow: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(recent ? "No recent titles" : "You're all caught up")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.white)
            Text(recent ? "Open Corrosion to refresh your library." : "Movies and episodes you start appear here.")
                .font(.caption)
                .foregroundStyle(.white.opacity(0.6))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 8)
    }
}

private struct RecentlyAddedWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: RecentlyAddedStore.widgetKind, provider: LibraryProvider(recent: true)) { entry in
            LibraryWidgetView(entry: entry, recent: true)
        }
        .configurationDisplayName("Recently Added")
        .description("Browse the newest movies and shows in your library.")
        .contentMarginsDisabled()
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

struct CorrosionUpNextWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "CorrosionUpNextWidget", provider: LibraryProvider(recent: false)) { entry in
            LibraryWidgetView(entry: entry, recent: false)
        }
        .configurationDisplayName("Up Next")
        .description("Resume movies and episodes right from your Home Screen.")
        .contentMarginsDisabled()
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

@main
struct CorrosionWidgetBundle: WidgetBundle {
    var body: some Widget {
        RecentlyAddedWidget()
        CorrosionUpNextWidget()
    }
}
