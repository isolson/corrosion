import AVFoundation
import Foundation

/// Process-wide setup shared by the three app targets.
enum AppSetup {
    static func run() {
        // Artwork is immutable per tag; keep a generous cache.
        URLCache.shared = URLCache(memoryCapacity: 64 << 20, diskCapacity: 512 << 20)
        #if !os(macOS)
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        #endif
    }
}
