import CorrosionKit
import SwiftUI
import WidgetKit

struct UpNextTimelineEntry: TimelineEntry {
    let date: Date
    let items: [UpNextEntry]
}

struct UpNextProvider: TimelineProvider {
    func placeholder(in context: Context) -> UpNextTimelineEntry {
        UpNextTimelineEntry(date: Date(), items: Self.sampleItems)
    }

    func getSnapshot(in context: Context, completion: @escaping (UpNextTimelineEntry) -> Void) {
        let loaded = UpNextSnapshotStore.load().items
        completion(UpNextTimelineEntry(date: Date(), items: loaded.isEmpty && context.isPreview ? Self.sampleItems : loaded))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<UpNextTimelineEntry>) -> Void) {
        let now = Date()
        let entry = UpNextTimelineEntry(date: now, items: UpNextSnapshotStore.load().items)
        let nextRefresh = Calendar.current.date(byAdding: .minute, value: 30, to: now) ?? now.addingTimeInterval(1800)
        completion(Timeline(entries: [entry], policy: .after(nextRefresh)))
    }

    private static let sampleItems: [UpNextEntry] = [
        UpNextEntry(id: "sample-1", tab: .shows, title: "Severance", subtitle: "S2 E4 · Woe's Hollow", progress: 0.42, accountKey: "sample"),
        UpNextEntry(id: "sample-2", tab: .movies, title: "Blade Runner 2049", subtitle: "2017 · 2h 44m", progress: 0.65, accountKey: "sample"),
        UpNextEntry(id: "sample-3", tab: .shows, title: "The Bear", subtitle: "S3 E1 · Tomorrow", progress: 0.15, accountKey: "sample"),
    ]
}

struct UpNextWidgetView: View {
    @Environment(\.widgetFamily) private var family
    var entry: UpNextTimelineEntry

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
                progressBar(first.progress)
            } else {
                Text("Nothing in Up Next")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(.white.opacity(0.75))
                Text("Start watching in Corrosion.")
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.5))
            }
        }
        .widgetURL(entry.items.first?.playURL ?? DeepLink.tab(.shows).url)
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
            Image(systemName: "play.circle.fill")
                .foregroundStyle(accent)
            Text("Up Next")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.white.opacity(0.75))
            Spacer()
        }
    }

    private func itemLinkRow(_ item: UpNextEntry) -> some View {
        Link(destination: item.playURL) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline) {
                    Text(item.title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.white)
                        .lineLimit(1)
                    Spacer(minLength: 6)
                    Image(systemName: "play.fill")
                        .font(.caption2)
                        .foregroundStyle(accent)
                }
                if let subtitle = item.subtitle {
                    Text(subtitle)
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.65))
                        .lineLimit(1)
                }
                progressBar(item.progress)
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
            Text("You're all caught up")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.white)
            Text("Movies and episodes you start appear here.")
                .font(.caption)
                .foregroundStyle(.white.opacity(0.6))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 8)
    }
}

struct CorrosionUpNextWidget: Widget {
    let kind: String = "CorrosionUpNextWidget"

    var body: some WidgetConfiguration {
        StaticConfiguration(kind: kind, provider: UpNextProvider()) { entry in
            UpNextWidgetView(entry: entry)
        }
        .configurationDisplayName("Up Next")
        .description("Resume movies and episodes right from your Home Screen.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

@main
struct CorrosionWidgetBundle: WidgetBundle {
    var body: some Widget {
        CorrosionUpNextWidget()
    }
}
