import CorrosionKit
import SwiftUI
import Testing
@testable import CorrosionUI

@Test @MainActor func heroSwipesPageOnceAndLeaveVerticalScrollingAlone() {
    func swipe(_ x: CGFloat, _ y: CGFloat, from index: Int = 0, count: Int = 4) -> Int? {
        HeroView.swipedIndex(from: index, count: count, translation: CGSize(width: x, height: y))
    }
    #expect(swipe(-220, 20) == 1)
    #expect(swipe(100, 0) == 3)
    #expect(swipe(-100, 0, from: 3) == 0)
    #expect(swipe(20, 0) == nil)
    #expect(swipe(80, -150) == nil)
    #expect(swipe(-100, 95) == nil)
    #expect(swipe(-100, 0, count: 1) == nil)
}

#if os(macOS)
import AppKit

@Suite @MainActor struct HeroFocusMacTests {
    @Test func verticalNavigationIntoHeroFocusesPlayBeforeInfo() async throws {
        let transport = ScriptedTransport()
        let (session, _, _) = makeSession(transport)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"fixture\",\"User\":\(me)}".utf8))
        session.complete(auth, server: URL(string: "http://127.0.0.1:1")!)
        let account = try #require(session.account)
        let slides = [
            Item(id: "m1", name: "Heat", type: .movie, overview: "A heist in Los Angeles."),
            Item(id: "m2", name: "Collateral", type: .movie, overview: "One night across the city."),
        ]

        let remote = CouchRemote()
        remote.active = true
        var activated: [String] = []

        let view = VStack(spacing: 0) {
            HStack {
                ForEach(["Movies", "Shows", "Live TV", "Search", "Settings"], id: \.self) { label in
                    Button(label) { activated.append("tab:\(label)") }
                        .remoteStyle(LetterStyle(selected: label == "Movies", monospaced: false))
                        .remotePriority(-1)
                }
            }
            .padding(.vertical, 12)
            HeroView(
                slides: slides,
                client: account.client,
                onPlay: { _ in activated.append("play") },
                onInfo: { _ in activated.append("info") }
            )
            HStack(spacing: 24) {
                ForEach(0..<4, id: \.self) { i in
                    Button { activated.append("card:\(i)") } label: {
                        Text("Card \(i)").frame(width: 280, height: 140)
                    }
                    .cardStyle()
                }
            }
            .padding(.horizontal, Theme.safeInset)
            .padding(.top, 24)
            Spacer(minLength: 0)
        }
        .environment(\.couch, remote)
        .environment(PlaybackCoordinator())

        let host = NSHostingView(rootView: view)
        let window = NSWindow(
            contentRect: CGRect(x: 0, y: 0, width: 1440, height: 900),
            styleMask: [.titled],
            backing: .buffered,
            defer: false
        )
        window.contentView = host
        defer { window.contentView = nil }
        host.layoutSubtreeIfNeeded()
        try await Task.sleep(for: .milliseconds(50))
        host.layoutSubtreeIfNeeded()

        let tabs = remote.targets.allObjects
            .filter { $0.priority == -1 && $0.window != nil && !$0.bounds.isEmpty }
            .sorted { $0.rect.minX < $1.rect.minX }
        #expect(tabs.count == 5)

        // Moving down from any centered top-bar tab lands on Play, not Info.
        for tab in tabs {
            activated.removeAll()
            tab.choose()
            remote.handle(.down)
            remote.handle(.select)
            #expect(activated == ["play"], "moving down from the top bar should focus Play first")
        }

        // Moving right from Play still reaches Info, and left returns to Play.
        activated.removeAll()
        remote.handle(.right)
        remote.handle(.select)
        remote.handle(.left)
        remote.handle(.select)
        #expect(activated == ["info", "play"])

        // Moving up from a card far to the right below the hero also lands on Play first.
        let bottomCards = remote.targets.allObjects
            .filter { $0.priority == 0 && $0.window != nil && !$0.bounds.isEmpty && $0.rect.height > 100 }
            .sorted { $0.rect.minX < $1.rect.minX }
        let rightmostCard = try #require(bottomCards.last)
        activated.removeAll()
        rightmostCard.choose()
        remote.handle(.up)
        remote.handle(.select)
        #expect(activated == ["play"], "moving up from a card below the hero should land on Play first")
    }
}
#endif

#if os(tvOS)
import UIKit

@Suite @MainActor struct HeroFocusTVTests {
    private func makeWindow() -> UIWindow {
        if let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first {
            let window = UIWindow(windowScene: scene)
            window.frame = CGRect(x: 0, y: 0, width: 1920, height: 1080)
            return window
        }
        return (LegacyWindowFactory() as any TVWindowFactory).make()
    }

    private func focusItems(in env: UIFocusEnvironment, bounds: CGRect) -> [UIFocusItem] {
        var result: [UIFocusItem] = []
        if let item = env as? UIFocusItem, item.canBecomeFocused {
            result.append(item)
        }
        if let container = env.focusItemContainer {
            for child in container.focusItems(in: bounds) {
                result.append(contentsOf: focusItems(in: child, bounds: bounds))
            }
        }
        return result
    }

    private func resolvePreferredFocusItem(from env: UIFocusEnvironment, maxDepth: Int = 16) -> UIFocusItem? {
        guard maxDepth > 0 else { return nil }
        if let item = env as? UIFocusItem, item.canBecomeFocused {
            return item
        }
        for preferred in env.preferredFocusEnvironments where preferred !== env {
            if let resolved = resolvePreferredFocusItem(from: preferred, maxDepth: maxDepth - 1) {
                return resolved
            }
        }
        return nil
    }

    @Test func heroDefaultFocusSectionTargetsPlayInsteadOfInfo() async throws {
        let transport = ScriptedTransport()
        let (session, _, _) = makeSession(transport)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"fixture\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let slides = [
            Item(id: "m1", name: "Heat", type: .movie, overview: "A heist in Los Angeles."),
            Item(id: "m2", name: "Collateral", type: .movie, overview: "One night across the city."),
        ]

        let root = ScrollView {
            HeroView(
                slides: slides,
                client: account.client,
                onPlay: { _ in },
                onInfo: { _ in }
            )
        }
        .environment(PlaybackCoordinator())

        let controller = UIHostingController(rootView: root)
        let window = makeWindow()
        window.rootViewController = controller
        window.makeKeyAndVisible()
        defer { window.isHidden = true }

        let bounds = CGRect(x: 0, y: 0, width: 1920, height: 1080)
        var buttons: [UIFocusItem] = []
        for _ in 0..<40 {
            controller.view.layoutIfNeeded()
            buttons = focusItems(in: controller.view, bounds: bounds)
            if buttons.count == 2 { break }
            try await Task.sleep(for: .milliseconds(25))
        }

        // Only the visible slide's Play and More Info buttons are focusable (hidden sizing lockups stay inert).
        #expect(buttons.count == 2)
        let ordered = buttons.sorted { $0.frame.minX < $1.frame.minX }
        let play = try #require(ordered.first)
        let info = try #require(ordered.last)
        #expect(play.frame.minX < info.frame.minX)

        // Entering the hero resolves preferred focus to Play, not the closer-to-center More Info button.
        let preferred = try #require(resolvePreferredFocusItem(from: controller.view))
        #expect(preferred === play, "expected HeroView default focus to target Play (\(play.frame)), got \(preferred.frame)")
    }
}

@MainActor private protocol TVWindowFactory { func make() -> UIWindow }
private struct LegacyWindowFactory: TVWindowFactory {
    @available(tvOS, deprecated: 26.0)
    func make() -> UIWindow { UIWindow(frame: CGRect(x: 0, y: 0, width: 1920, height: 1080)) }
}
#endif
