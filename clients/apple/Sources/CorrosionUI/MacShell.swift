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
                        if page != .live || account.user.policy.enableLiveTvAccess {
                            Button(page.rawValue) { remote.navigate(page) }
                                .remoteStyle(LetterStyle(selected: remote.page == page, monospaced: false))
                                .remotePriority(-1)
                        }
                    }
                }.padding(.vertical, 12)
                Group {
                    switch remote.page {
                    case .movies: HomeView(tab: .movies, account: account)
                    case .shows: HomeView(tab: .shows, account: account)
                    case .live: LiveGuideView(account: account)
                    case .search: SearchView(account: account)
                    case .settings: SettingsView(account: account)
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
        .onAppear {
            remote.playback = playback
            remote.startObservingExternalDisplay()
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

struct RemoteNavigation: ViewModifier {
    @Environment(\.couch) var remote
    @Binding var path: NavigationPath
    func body(content: Content) -> some View {
        content.onAppear {
            remote?.pop = {
                guard !path.isEmpty else { return false }
                path.removeLast()
                return true
            }
        }
        .onChange(of: path.count) { _, _ in
            remote?.cancelInput()
            Task { @MainActor in remote?.focusDefault() }
        }
    }
}
#endif
