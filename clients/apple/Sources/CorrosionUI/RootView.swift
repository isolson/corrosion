import CorrosionKit
import SwiftUI

/// What is playing full screen, if anything.
@MainActor @Observable
public final class PlaybackCoordinator {
    public enum Screen: Identifiable {
        case video(Presentation)
        case live(LiveTune, channels: [Item])
        case unplayable(Item)

        public var id: String {
            switch self {
            case .video(let p): return "video-\(p.item.id)"
            case .live(let t, _): return "live-\(t.leaseId)"
            case .unplayable(let item): return "unplayable-\(item.id)"
            }
        }
    }

    public var screen: Screen?
    /// Bumped when playback ends so lists refresh resume state.
    public var generation = 0

    public init() {}
}

/// The app shell. Signed out shows sign-in; signed in shows the platform's tabs.
public struct RootView: View {
    @State private var session: SessionModel
    @State private var playback = PlaybackCoordinator()

    public init(session: SessionModel = SessionModel()) {
        _session = State(initialValue: session)
    }

    public var body: some View {
        ZStack(alignment: .bottom) {
            Theme.canvas.ignoresSafeArea()
            switch session.state {
            case .loading:
                ProgressView().tint(Theme.text2)
            case .signedOut:
                SignInView(session: session)
            case .signedIn(let account):
                MainTabs(account: account)
                    .id(account.stored.key)
            }
            ToastView(toast: $session.toast)
        }
        .animation(.easeInOut(duration: 0.22), value: session.toast)
        // Inside the environment modifiers: the presenter and the player read both objects.
        .playerPresentation()
        .environment(session)
        .environment(playback)
        .preferredColorScheme(.dark)
        .tint(Theme.text)
        .task { await session.restore() }
    }
}

struct MainTabs: View {
    var account: SessionModel.Account
    @Environment(SessionModel.self) private var session

    var body: some View {
        TabView {
            Tab("Movies", systemImage: "film") {
                HomeView(tab: .movies, account: account)
            }
            Tab("Shows", systemImage: "tv") {
                HomeView(tab: .shows, account: account)
            }
            if account.user.policy.enableLiveTvAccess {
                Tab {
                    LiveGuideView(account: account)
                } label: {
                    // Monochrome: the hierarchical waves layer otherwise keeps a lighter tint when selected.
                    Label {
                        Text("Live TV")
                    } icon: {
                        Image(systemName: "antenna.radiowaves.left.and.right").symbolRenderingMode(.monochrome)
                    }
                }
            }
            Tab("Search", systemImage: "magnifyingglass", role: .search) {
                SearchView(account: account)
            }
            Tab("Settings", systemImage: "person.crop.circle") {
                SettingsView(account: account)
            }
        }
        .tabViewStyle(tabStyle)
    }

    private var tabStyle: some TabViewStyle {
        #if os(tvOS)
        return .automatic
        #else
        return .sidebarAdaptable
        #endif
    }
}

/// Full-screen playback over whatever is on screen.
struct PlayerPresentationModifier: ViewModifier {
    @Environment(PlaybackCoordinator.self) private var playback

    func body(content: Content) -> some View {
        @Bindable var playback = playback
        #if os(macOS)
        content.sheet(item: $playback.screen) { screen in
            PlayerScreen(screen: screen).frame(minWidth: 960, minHeight: 540)
        }
        #else
        content.fullScreenCover(item: $playback.screen) { screen in
            PlayerScreen(screen: screen)
        }
        #endif
    }
}

extension View {
    func playerPresentation() -> some View { modifier(PlayerPresentationModifier()) }
}

struct PlayerScreen: View {
    var screen: PlaybackCoordinator.Screen
    @Environment(SessionModel.self) private var session

    var body: some View {
        if let account = session.account {
            switch screen {
            case .video(let presentation):
                VideoPlayerView(presentation: presentation, account: account)
            case .live(let tune, let channels):
                LivePlayerView(initial: tune, channels: channels, account: account)
            case .unplayable(let item):
                UnplayableView(item: item)
            }
        }
    }
}

/// Where a tap goes: Detail for titles, straight to playback for Up Next.
@MainActor
enum Navigation {
    static func play(_ item: Item, account: SessionModel.Account, session: SessionModel, playback: PlaybackCoordinator, fromStart: Bool = false) async {
        do {
            var target = item
            if item.type == .series {
                async let resume = account.client.resume()
                async let nextUp = account.client.nextUp()
                async let episodes = account.client.episodes(seriesId: item.id)
                guard let entry = try await EpisodeOrder.entryPoint(seriesId: item.id, resume: resume, nextUp: nextUp, episodes: episodes) else {
                    session.toast = Toast("No episodes available.")
                    return
                }
                target = entry
            }
            let presentation = try await account.client.presentation(for: target, fromStart: fromStart)
            playback.screen = .video(presentation)
        } catch CorrosionError.incompatible {
            playback.screen = .unplayable(item)
        } catch {
            session.report(error)
        }
    }

    static func tune(_ channel: Item, channels: [Item], account: SessionModel.Account, session: SessionModel, playback: PlaybackCoordinator) async {
        do {
            let tune = try await account.client.tune(channel)
            playback.screen = .live(tune, channels: channels)
        } catch {
            session.report(error)
        }
    }
}
