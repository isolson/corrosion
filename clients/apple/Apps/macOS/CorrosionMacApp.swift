import CorrosionUI
import SwiftUI

@main
struct CorrosionMacApp: App {
    init() { AppSetup.run() }

    var body: some Scene {
        WindowGroup("Corrosion") {
            RootView()
                .frame(minWidth: 1024, minHeight: 640)
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1440, height: 900)
    }
}
