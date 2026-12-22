import CorrosionUI
import SwiftUI

@main
struct CorrosionApp: App {
    init() { AppSetup.run() }

    var body: some Scene {
        WindowGroup {
            RootView()
        }
    }
}
