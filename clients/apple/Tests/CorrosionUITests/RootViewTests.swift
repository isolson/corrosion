import SwiftUI
import Testing
@testable import CorrosionUI
#if canImport(UIKit)
import UIKit
#else
import AppKit
#endif

@Suite @MainActor struct RootViewTests {
    /// Renders the app shell in a window. A view that reads a missing environment
    /// object traps here instead of at launch on a device.
    @Test func rootViewRendersWithItsEnvironment() {
        let (session, _, _) = makeSession(ScriptedTransport())
        let root = RootView(session: session)
        #if canImport(UIKit)
        let window = (HostWindow() as any WindowFactory).make()
        window.frame = CGRect(x: 0, y: 0, width: 1920, height: 1080)
        let host = UIHostingController(rootView: root)
        window.rootViewController = host
        window.isHidden = false
        host.view.layoutIfNeeded()
        #expect(host.view.window === window)
        #else
        let host = NSHostingView(rootView: root)
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 1440, height: 900),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.contentView = host
        host.layoutSubtreeIfNeeded()
        host.displayIfNeeded()
        #expect(host.window === window)
        #endif
    }

    @Test func foregroundRefreshTracksBackgroundAcrossInactiveTransition() {
        var wasBackgrounded = false

        // Transient .inactive (e.g. Control Center or alert) does not trigger a foreground refresh.
        #expect(!RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .active, newPhase: .inactive, isSignedIn: true, isPlaying: false
        ))
        #expect(!RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .inactive, newPhase: .active, isSignedIn: true, isPlaying: false
        ))
        #expect(!wasBackgrounded)

        // iOS/iPadOS/tvOS background -> inactive -> active triggers one refresh and consumes the flag.
        #expect(!RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .inactive, newPhase: .background, isSignedIn: true, isPlaying: false
        ))
        #expect(wasBackgrounded)
        #expect(!RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .background, newPhase: .inactive, isSignedIn: true, isPlaying: false
        ))
        #expect(wasBackgrounded)
        #expect(RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .inactive, newPhase: .active, isSignedIn: true, isPlaying: false
        ))
        #expect(!wasBackgrounded)

        // Subsequent transient .inactive -> .active does not re-trigger.
        #expect(!RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .active, newPhase: .inactive, isSignedIn: true, isPlaying: false
        ))
        #expect(!RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .inactive, newPhase: .active, isSignedIn: true, isPlaying: false
        ))

        // Direct .background -> .active also refreshes once.
        #expect(RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .background, newPhase: .active, isSignedIn: true, isPlaying: false
        ))
        #expect(!wasBackgrounded)

        // Returning while playing or signed out suppresses refresh and still consumes the flag.
        #expect(!RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .inactive, newPhase: .background, isSignedIn: true, isPlaying: true
        ))
        #expect(!RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .inactive, newPhase: .active, isSignedIn: true, isPlaying: true
        ))
        #expect(!wasBackgrounded)

        #expect(!RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .inactive, newPhase: .background, isSignedIn: false, isPlaying: false
        ))
        #expect(!RootView.shouldRefreshOnForeground(
            wasBackgrounded: &wasBackgrounded, oldPhase: .inactive, newPhase: .active, isSignedIn: false, isPlaying: false
        ))
        #expect(!wasBackgrounded)
    }
}

#if canImport(UIKit)
/// The test process has no UIWindowScene, so it uses the scene-less window.
/// The protocol call keeps that deprecation out of the build log.
@MainActor private protocol WindowFactory { func make() -> UIWindow }
private struct HostWindow: WindowFactory {
    @available(iOS, deprecated: 26.0)
    @available(tvOS, deprecated: 26.0)
    func make() -> UIWindow { UIWindow() }
}
#endif
