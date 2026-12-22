import CorrosionUI
import SwiftUI

@main
struct CorrosionTVApp: App {
    init() { AppSetup.run() }

    var body: some Scene {
        WindowGroup {
            RootView()
        }
    }
}
