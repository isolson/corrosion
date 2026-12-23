import CorrosionUI
import SwiftUI

@main
struct CorrosionMacApp: App {
    init() { AppSetup.run() }

    #if os(macOS)
    @State private var fullscreenPending = CommandLine.arguments.contains("--couch-fullscreen")
    #endif

    var body: some Scene {
        // The package builds every target for each platform in Package.swift;
        // these window modifiers exist on macOS only.
        #if os(macOS)
        WindowGroup("Corrosion") {
            RootView()
                .frame(minWidth: 1024, minHeight: 640)
                .onReceive(NotificationCenter.default.publisher(for: NSWindow.didBecomeKeyNotification)) { note in
                    guard fullscreenPending, let window = note.object as? NSWindow,
                          window.canBecomeMain, window.sheetParent == nil else { return }
                    fullscreenPending = false
                    if !window.styleMask.contains(.fullScreen) { window.toggleFullScreen(nil) }
                }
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
