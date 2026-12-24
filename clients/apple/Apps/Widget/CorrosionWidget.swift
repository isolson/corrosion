import CorrosionKit
import SwiftUI
import WidgetKit

struct LibraryTimelineEntry: TimelineEntry {
    let date: Date
    let items: [HomeScreenEntry]
}

struct LibraryProvider: TimelineProvider {
    func placeholder(in context: Context) -> LibraryTimelineEntry {
        LibraryTimelineEntry(date: Date(), items: sampleItems)
    }

    func getSnapshot(in context: Context, completion: @escaping (LibraryTimelineEntry) -> Void) {
        let loaded = items
        completion(LibraryTimelineEntry(date: Date(), items: loaded.isEmpty && context.isPreview ? sampleItems : loaded))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<LibraryTimelineEntry>) -> Void) {
        let now = Date()
        let entry = LibraryTimelineEntry(date: now, items: items)
        let nextRefresh = Calendar.current.date(byAdding: .minute, value: 30, to: now) ?? now.addingTimeInterval(1800)
        completion(Timeline(entries: [entry], policy: .after(nextRefresh)))
    }

    let recent: Bool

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
            HomeScreenEntry(id: "sample-1", tab: .shows, title: "Severance", subtitle: "S2 E4 · Woe's Hollow", progress: 0.42, accountKey: "sample"),
            HomeScreenEntry(id: "sample-2", tab: .movies, title: "Blade Runner 2049", subtitle: "2017 · 2h 44m", progress: 0.65, accountKey: "sample"),
            HomeScreenEntry(id: "sample-3", tab: .shows, title: "The Bear", subtitle: "S3 E1 · Tomorrow", progress: 0.15, accountKey: "sample"),
        ]
    }
}

struct LibraryWidgetView: View {
    @Environment(\.widgetFamily) private var family
    var entry: LibraryTimelineEntry
    let recent: Bool

    private func destination(_ item: HomeScreenEntry) -> URL {
        recent ? item.detailURL : item.playURL
    }

    private let accent = Color(red: 0.90, green: 0.31, blue: 0.24)
    private let surface = Color.white.opacity(0.08)

    var body: some View {
        Group {
            switch family {
            case .systemSmall:
                smallView
            case .systemMedium:
                mediumView
            default:
                largeView
            }
        }
        .containerBackground(Color(red: 0.055, green: 0.055, blue: 0.067), for: .widget)
    }

    private var smallView: some View {
        VStack(alignment: .leading, spacing: 8) {
            header
            Spacer(minLength: 4)
            if let first = entry.items.first {
                Text(first.title)
                    .font(.headline)
                    .foregroundStyle(.white)
                    .lineLimit(2)
                if let subtitle = first.subtitle {
                    Text(subtitle)
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.68))
                        .lineLimit(1)
                }
                if !recent { progressBar(first.progress) }
            } else {
                Text(recent ? "No recent titles" : "Nothing in Up Next")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(.white.opacity(0.75))
                Text(recent ? "Open Corrosion to refresh." : "Start watching in Corrosion.")
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.5))
            }
        }
        .widgetURL(entry.items.first.map(destination) ?? DeepLink.tab(.shows).url)
    }

    private var mediumView: some View {
        VStack(alignment: .leading, spacing: 10) {
            header
            if entry.items.isEmpty {
                emptyRow
            } else {
                VStack(spacing: 8) {
                    ForEach(entry.items.prefix(2)) { item in
                        itemLinkRow(item)
                    }
                }
            }
            Spacer(minLength: 0)
        }
    }

    private var largeView: some View {
        VStack(alignment: .leading, spacing: 10) {
            header
            if entry.items.isEmpty {
                emptyRow
            } else {
                VStack(spacing: 8) {
                    ForEach(entry.items.prefix(4)) { item in
                        itemLinkRow(item)
                    }
                }
            }
            Spacer(minLength: 0)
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
    }

    private var header: some View {
        HStack(spacing: 6) {
            Image(systemName: recent ? "clock.fill" : "play.circle.fill")
                .foregroundStyle(accent)
            Text(recent ? "Recently Added" : "Up Next")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.white.opacity(0.75))
            Spacer()
        }
    }

    private func itemLinkRow(_ item: HomeScreenEntry) -> some View {
        Link(destination: destination(item)) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline) {
                    Text(item.title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.white)
                        .lineLimit(1)
                    Spacer(minLength: 6)
                    Image(systemName: recent ? "chevron.right" : "play.fill")
                        .font(.caption2)
                        .foregroundStyle(accent)
                }
                if let subtitle = item.subtitle {
                    Text(subtitle)
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.65))
                        .lineLimit(1)
                }
                if !recent { progressBar(item.progress) }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(surface, in: RoundedRectangle(cornerRadius: 10))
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
