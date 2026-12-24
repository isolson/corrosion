#if os(macOS)
import SwiftUI

struct MacShell: View {
    let account: SessionModel.Account
    @State private var remote = CouchRemote()
    @Environment(PlaybackCoordinator.self) var playback

    var body: some View {
        ZStack {
            VStack(spacing: 0) {
                HStack {
                    ForEach(CouchRemote.Page.allCases, id: \.self) { page in
                        if (page != .live || account.user.policy.enableLiveTvAccess)
                            && (!account.user.policy.liveOnly || (page != .movies && page != .shows)) {
                            Button(page.rawValue) { remote.navigate(page) }
                                .remoteStyle(LetterStyle(selected: remote.page == page, monospaced: false))
                                .remotePriority(-1)
                        }
                    }
                }.padding(.vertical, 12)
                ZStack {
                    if !account.user.policy.liveOnly && remote.visited.contains(.movies) {
                        HomeView(tab: .movies, account: account)
                            .macTabActive(remote.page == .movies)
                    }
                    if !account.user.policy.liveOnly && remote.visited.contains(.shows) {
                        HomeView(tab: .shows, account: account)
                            .macTabActive(remote.page == .shows)
                    }
                    if account.user.policy.enableLiveTvAccess && remote.visited.contains(.live) {
                        LiveGuideView(account: account)
                            .macTabActive(remote.page == .live)
                    }
                    if remote.page == .search {
                        SearchView(account: account)
                    }
                    if remote.page == .settings {
                        SettingsView(account: account)
                    }
                }.id(remote.homeID)
            }
            .disabled(playback.screen != nil)
            if let screen = playback.screen {
                PlayerScreen(screen: screen)
                    .environment(\.remoteLayer, 10)
                    .id(screen.id)
            }
            if remote.keyboard || remote.listening {
                CouchKeyboard(remote: remote).frame(maxHeight: .infinity, alignment: .bottom)
            }
            TrackpadInput(remote: remote)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .allowsHitTesting(remote.active)
        }
        .environment(\.couch, remote)
        .onChange(of: account.user.policy, initial: true) { _, policy in
            remote.homePage = policy.liveOnly ? (policy.enableLiveTvAccess ? .live : .settings) : .movies
            if policy.liveOnly || (remote.page == .live && !policy.enableLiveTvAccess) {
                remote.navigate(remote.homePage, reset: true)
            }
        }
        .onAppear {
            remote.playback = playback
            remote.startObservingExternalDisplay()
        }
        .onChange(of: remote.page) { _, _ in
            Task { @MainActor in remote.focusDefault() }
        }
        .onChange(of: remote.active) { _, active in
            if active { remote.notifyCouchActive() }
        }
        .onChange(of: playback.screen?.id) { _, screen in
            if screen != nil {
                remote.cancelInput()
                remote.notifyPlaybackStarted()
            }
            remote.exiting = false
            if playback.screen == nil {
                remote.player = nil
                remote.edge = nil
                remote.field = remote.browsingField
                remote.unobstructed = { false }
            }
            Task { @MainActor in remote.focusDefault() }
        }
        .onDisappear {
            playback.cancelPresentation()
            remote.stopObservingExternalDisplay()
            remote.suspend()
            remote.player = nil
            remote.edge = nil
            remote.pop = nil
            remote.clearFilter = nil
            remote.unobstructed = { false }
        }
    }
}

private extension View {
    func macTabActive(_ active: Bool) -> some View {
        opacity(active ? 1 : 0)
            .allowsHitTesting(active)
            .disabled(!active)
            .accessibilityHidden(!active)
            .environment(\.isTabActive, active)
            .zIndex(active ? 1 : 0)
    }
}

struct RemoteNavigation: ViewModifier {
    @Environment(\.couch) var remote
    @Binding var path: NavigationPath
    var page: CouchRemote.Page? = nil

    private func bindPop() {
        guard page == nil || remote?.page == page else { return }
        remote?.pop = {
            guard !path.isEmpty else { return false }
            path.removeLast()
            return true
        }
    }

    func body(content: Content) -> some View {
        content.onAppear { bindPop() }
        .onChange(of: remote?.page) { _, _ in bindPop() }
        .onChange(of: path.count) { _, _ in
            guard page == nil || remote?.page == page else { return }
            remote?.cancelInput()
            Task { @MainActor in remote?.focusDefault() }
        }
    }
}
#endif
