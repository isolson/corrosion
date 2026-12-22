import CorrosionKit
import SwiftUI

/// Pure list of quick actions offered in a long-press context menu for a title card or episode row.
enum ItemQuickAction: Equatable, Sendable {
    case play(resume: Bool)
    case startOver
    case moreInfo
    case goToSeries(seriesId: String)
    case toggleWatched(targetPlayed: Bool)
    case toggleFavorite(targetFavorite: Bool)

    var title: String {
        switch self {
        case .play(let resume): return resume ? "Resume" : "Play"
        case .startOver: return "Start Over"
        case .moreInfo: return "More Info"
        case .goToSeries: return "Go to Series"
        case .toggleWatched(let target): return target ? "Mark as Watched" : "Mark as Unwatched"
        case .toggleFavorite(let target): return target ? "Favorite" : "Remove Favorite"
        }
    }

    var systemImage: String {
        switch self {
        case .play: return "play.fill"
        case .startOver: return "arrow.counterclockwise"
        case .moreInfo: return "info.circle"
        case .goToSeries: return "tv"
        case .toggleWatched(let target): return target ? "checkmark.circle" : "checkmark.circle.fill"
        case .toggleFavorite(let target): return target ? "heart" : "heart.slash"
        }
    }
}

enum ItemQuickActions {
    static func actions(for item: Item, hasInfo: Bool = false, hasSeriesLink: Bool = false) -> [ItemQuickAction] {
        guard item.type == .movie || item.type == .series || item.type == .episode else { return [] }
        var out: [ItemQuickAction] = [.play(resume: item.isInProgress && item.type != .series)]
        if item.isInProgress && item.type != .series {
            out.append(.startOver)
        }
        if hasInfo {
            out.append(.moreInfo)
        }
        if hasSeriesLink, item.type == .episode, let seriesId = item.seriesId, !seriesId.isEmpty {
            out.append(.goToSeries(seriesId: seriesId))
        }
        if item.type != .series {
            out.append(.toggleWatched(targetPlayed: !item.played))
        }
        out.append(.toggleFavorite(targetFavorite: !item.isFavorite))
        return out
    }
}

/// Attaches a native iOS/macOS long-press `.contextMenu` to any title card or episode row.
struct ItemContextMenuModifier: ViewModifier {
    var item: Item
    var onInfo: (() -> Void)? = nil
    var onGoToSeries: ((String) -> Void)? = nil

    @Environment(SessionModel.self) private var session
    @Environment(PlaybackCoordinator.self) private var playback
    @State private var hapticCount = 0

    func body(content: Content) -> some View {
        let actions = ItemQuickActions.actions(
            for: item,
            hasInfo: onInfo != nil,
            hasSeriesLink: onGoToSeries != nil
        )
        if actions.isEmpty {
            content
        } else {
            content
                .contextMenu {
                    ForEach(Array(actions.enumerated()), id: \.offset) { _, action in
                        Button {
                            perform(action)
                        } label: {
                            Label(action.title, systemImage: action.systemImage)
                        }
                    }
                }
                .haptic(.impactSoft, trigger: hapticCount)
        }
    }

    private func perform(_ action: ItemQuickAction) {
        guard let account = session.account else { return }
        switch action {
        case .play:
            Task {
                // Re-fetch authoritative UserData when acting on partial items (such as Jellyfin SearchHints)
                // so resume ticks are never dropped to 0.
                let target: Item
                if item.userData == nil {
                    target = (try? await account.client.item(item.id)) ?? item
                } else {
                    target = item
                }
                await Navigation.play(target, account: account, session: session, playback: playback)
            }
        case .startOver:
            Task { await Navigation.play(item, account: account, session: session, playback: playback, fromStart: true) }
        case .moreInfo:
            onInfo?()
        case .goToSeries(let seriesId):
            onGoToSeries?(seriesId)
        case .toggleWatched(let target):
            hapticCount += 1
            Task {
                do {
                    let effectiveTarget: Bool
                    if item.userData == nil, let fresh = try? await account.client.item(item.id) {
                        effectiveTarget = !fresh.played
                    } else {
                        effectiveTarget = target
                    }
                    try await account.client.setPlayed(effectiveTarget, itemId: item.id, userId: account.user.id)
                    playback.generation += 1
                    session.toast = Toast(effectiveTarget ? "Marked as watched." : "Marked as unwatched.")
                } catch {
                    session.report(error)
                }
            }
        case .toggleFavorite(let target):
            hapticCount += 1
            Task {
                do {
                    let effectiveTarget: Bool
                    if item.userData == nil, let fresh = try? await account.client.item(item.id) {
                        effectiveTarget = !fresh.isFavorite
                    } else {
                        effectiveTarget = target
                    }
                    try await account.client.setFavorite(effectiveTarget, itemId: item.id, userId: account.user.id)
                    playback.generation += 1
                    session.toast = Toast(effectiveTarget ? "Added to Favorites." : "Removed from Favorites.")
                } catch {
                    session.report(error)
                }
            }
        }
    }
}

extension View {
    func itemContextMenu(_ item: Item, onInfo: (() -> Void)? = nil, onGoToSeries: ((String) -> Void)? = nil) -> some View {
        modifier(ItemContextMenuModifier(item: item, onInfo: onInfo, onGoToSeries: onGoToSeries))
    }
}
