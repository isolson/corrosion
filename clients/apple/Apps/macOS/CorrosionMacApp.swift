import CorrosionUI
import SwiftUI

@main
struct CorrosionMacApp: App {
    init() { AppSetup.run() }

    var body: some Scene {
        // The package builds every target for each platform in Package.swift;
        // these window modifiers exist on macOS only.
        #if os(macOS)
        WindowGroup("Corrosion") {
            RootView()
                .frame(minWidth: 1024, minHeight: 640)
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1440, height: 900)
        #else
        WindowGroup("Corrosion") {
            RootView()
        }
        #endif
    }
}
