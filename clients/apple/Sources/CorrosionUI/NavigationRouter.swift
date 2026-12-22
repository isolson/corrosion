import CorrosionKit
import Foundation
import Observation

/// Coordinates top-level tab selection and inbound deep links from URLs, widgets,
/// Home Screen Quick Actions, Handoff, CoreSpotlight, and App Intents.
/// Each window owns its own instance; `NavigationRouter.shared` acts as the process-wide
/// inbox for App Intents and UIApplicationDelegate Quick Actions, drained by the active scene.
@MainActor @Observable
public final class NavigationRouter {
    public static let shared = NavigationRouter()

    public var selectedTab: AppTab = .movies
    public var pendingSearchQuery: String?
    public var shouldResetSearch = false
    public var pendingItems: [LibraryTab: Item] = [:]
    public var pendingDeepLink: DeepLink?
    public var pendingHandoff: HandoffPayload?
    /// Incremented when a Quick Action or root deep link should pop nested navigation stacks.
    public var resetToken = 0

    private var dispatchGeneration = 0

    public init() {}

    public func open(_ link: DeepLink) {
        pendingHandoff = nil
        pendingDeepLink = link
    }

    public func open(handoff: HandoffPayload) {
        pendingDeepLink = nil
        pendingHandoff = handoff
    }

    @discardableResult
    public func open(url: URL) -> Bool {
        guard let link = DeepLink(url: url) else { return false }
        open(link)
        return true
    }

    @discardableResult
    public func open(shortcutType: String) -> Bool {
        guard let link = DeepLink(shortcutType: shortcutType) else { return false }
        open(link)
        return true
    }

    /// Drains any pending external link/handoff from another router (e.g. `NavigationRouter.shared`)
    /// into this scene-local router.
    public func drain(from inbox: NavigationRouter) {
        guard inbox !== self else { return }
        if let link = inbox.pendingDeepLink {
            inbox.pendingDeepLink = nil
            open(link)
        }
        if let handoff = inbox.pendingHandoff {
            inbox.pendingHandoff = nil
            open(handoff: handoff)
        }
    }

    /// Clears pending cross-account navigation state when signing out or switching users.
    public func resetForAccountChange() {
        dispatchGeneration += 1
        pendingDeepLink = nil
        pendingHandoff = nil
        pendingItems.removeAll()
        pendingSearchQuery = nil
        shouldResetSearch = false
        resetToken += 1
    }

    public func consumePendingItem(for tab: LibraryTab) -> Item? {
        pendingItems.removeValue(forKey: tab)
    }

    public func consumePendingSearchUpdate() -> (shouldUpdate: Bool, query: String) {
        if let query = pendingSearchQuery {
            pendingSearchQuery = nil
            shouldResetSearch = false
            return (true, query)
        }
        if shouldResetSearch {
            shouldResetSearch = false
            return (true, "")
        }
        return (false, "")
    }

    public var hasPendingDispatch: Bool {
        pendingDeepLink != nil || pendingHandoff != nil
    }

    /// Executes any queued deep link or Handoff payload once the user is signed in.
    public func dispatchIfReady(
        account: SessionModel.Account,
        session: SessionModel,
        playback: PlaybackCoordinator
    ) async {
        if let handoff = pendingHandoff {
            pendingHandoff = nil
            await perform(handoff: handoff, account: account, session: session, playback: playback)
            return
        }
        guard let link = pendingDeepLink else { return }
        pendingDeepLink = nil
        await perform(link, account: account, session: session, playback: playback)
    }

    /// Resolves a Handoff activity, validating server identity and clamping explicit playback position.
    public func perform(
        handoff: HandoffPayload,
        account: SessionModel.Account,
        session: SessionModel,
        playback: PlaybackCoordinator
    ) async {
        let activeAccount: SessionModel.Account
        let activeIdentity = StoredSession.serverIdentity(for: account.stored.serverURL)
        if handoff.serverKey.isEmpty || handoff.serverKey == activeIdentity || handoff.serverKey == account.stored.key {
            activeAccount = account
        } else if let matching = session.storedSessions.first(where: {
            StoredSession.serverIdentity(for: $0.serverURL) == handoff.serverKey || $0.key == handoff.serverKey
        }) {
            await session.switchTo(matching)
            guard let switched = session.account else { return }
            activeAccount = switched
        } else {
            session.toast = Toast("Sign in to that server to continue from Handoff.")
            return
        }

        if handoff.isPlayback {
            await performPlay(
                itemId: handoff.itemId,
                explicitPositionTicks: handoff.positionTicks,
                account: activeAccount,
                session: session,
                playback: playback
            )
        } else {
            await perform(.item(itemId: handoff.itemId), account: activeAccount, session: session, playback: playback)
        }
    }

    public func perform(
        _ link: DeepLink,
        account: SessionModel.Account,
        session: SessionModel,
        playback: PlaybackCoordinator
    ) async {
        dispatchGeneration += 1
        let mine = dispatchGeneration

        switch link {
        case .tab(let tab):
            if tab == .live, !account.user.policy.enableLiveTvAccess {
                session.toast = Toast("Live TV isn't available for this account.")
                return
            }
            playback.screen = nil
            selectedTab = tab
            resetToken += 1

        case .search(let query):
            playback.screen = nil
            selectedTab = .search
            if let query, !query.isEmpty {
                pendingSearchQuery = query
                shouldResetSearch = false
            } else {
                pendingSearchQuery = nil
                shouldResetSearch = true
            }
            resetToken += 1

        case .item(let itemId):
            playback.screen = nil
            do {
                let item = try await account.client.item(itemId)
                guard mine == dispatchGeneration else { return }
                let targetTab: LibraryTab = item.type == .movie ? .movies : .shows
                selectedTab = targetTab == .movies ? .movies : .shows
                pendingItems[targetTab] = item
            } catch {
                guard mine == dispatchGeneration else { return }
                session.report(error)
            }

        case .play(let itemId, let positionTicks):
            await performPlay(
                itemId: itemId,
                explicitPositionTicks: positionTicks,
                generation: mine,
                account: account,
                session: session,
                playback: playback
            )

        case .tune(let channelId):
            guard account.user.policy.enableLiveTvAccess else {
                session.toast = Toast("Live TV isn't available for this account.")
                return
            }
            // Dismiss any currently playing screen so its lease closes before tuning a new channel.
            if playback.screen != nil {
                playback.screen = nil
                await Task.yield()
            }
            selectedTab = .live
            resetToken += 1
            do {
                let channels = try await account.client.channels()
                guard mine == dispatchGeneration else { return }
                let target: Item
                if let match = channels.first(where: { $0.id == channelId }) {
                    target = match
                } else {
                    target = try await account.client.item(channelId)
                    guard mine == dispatchGeneration else { return }
                }
                let tune = try await Task { try await account.client.tune(target) }.value
                guard mine == dispatchGeneration else {
                    await Task { try? await account.client.closeLiveStream(tune.leaseId) }.value
                    return
                }
                playback.screen = .live(tune, channels: channels.isEmpty ? [target] : channels)
            } catch {
                guard mine == dispatchGeneration else { return }
                session.report(error)
            }
        }
    }

    private func performPlay(
        itemId: String,
        explicitPositionTicks: Int64?,
        generation: Int? = nil,
        account: SessionModel.Account,
        session: SessionModel,
        playback: PlaybackCoordinator
    ) async {
        let mine: Int
        if let generation {
            mine = generation
        } else {
            dispatchGeneration += 1
            mine = dispatchGeneration
        }
        do {
            var item = try await account.client.item(itemId)
            guard mine == dispatchGeneration else { return }
            if let explicit = explicitPositionTicks, explicit > 0 {
                let clamped = item.runTimeTicks.map { min(explicit, max(0, $0)) } ?? explicit
                var data = item.userData ?? UserData()
                data.playbackPositionTicks = clamped
                item.userData = data
            }
            await Navigation.play(item, account: account, session: session, playback: playback)
        } catch {
            guard mine == dispatchGeneration else { return }
            session.report(error)
        }
    }
}
