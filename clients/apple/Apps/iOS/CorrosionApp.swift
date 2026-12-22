import CorrosionUI
import SwiftUI
import UIKit

@main
struct CorrosionApp: App {
    @UIApplicationDelegateAdaptor(CorrosionAppDelegate.self) private var appDelegate

    init() { AppSetup.run() }

    var body: some Scene {
        WindowGroup {
            RootView()
        }
    }
}

final class CorrosionAppDelegate: NSObject, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        configurationForConnecting connectingSceneSession: UISceneSession,
        options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        if let shortcut = options.shortcutItem {
            let type = shortcut.type
            Task { @MainActor in
                NavigationRouter.shared.open(shortcutType: type)
            }
        }
        let config = UISceneConfiguration(name: nil, sessionRole: connectingSceneSession.role)
        config.delegateClass = CorrosionSceneDelegate.self
        return config
    }
}

final class CorrosionSceneDelegate: NSObject, UIWindowSceneDelegate {
    func windowScene(
        _ windowScene: UIWindowScene,
        performActionFor shortcutItem: UIApplicationShortcutItem,
        completionHandler: @escaping (Bool) -> Void
    ) {
        let type = shortcutItem.type
        Task { @MainActor in
            let handled = NavigationRouter.shared.open(shortcutType: type)
            completionHandler(handled)
        }
    }
}
