#if os(macOS)
import AVFoundation
import SwiftUI
import IOKit.pwr_mgt

@MainActor final class DisplayWake {
    private var assertion: IOPMAssertionID?
    private let acquire: () -> IOPMAssertionID?
    private let release: (IOPMAssertionID) -> Void

    init(acquire: @escaping () -> IOPMAssertionID? = {
        var id: IOPMAssertionID = 0
        let result = IOPMAssertionCreateWithName(kIOPMAssertionTypePreventUserIdleDisplaySleep as CFString,
            IOPMAssertionLevel(kIOPMAssertionLevelOn), "Corrosion video playback" as CFString, &id)
        return result == kIOReturnSuccess ? id : nil
    }, release: @escaping (IOPMAssertionID) -> Void = { IOPMAssertionRelease($0) }) {
        self.acquire = acquire
        self.release = release
    }

    func update(_ status: AVPlayer.TimeControlStatus) {
        if status == .playing {
            if assertion == nil { assertion = acquire() }
        } else { stop() }
    }

    func stop() {
        if let assertion { release(assertion) }
        assertion = nil
    }
}

struct MacPlayback: ViewModifier {
    let player: AVPlayer
    @State private var wake = DisplayWake()
    func body(content: Content) -> some View {
        content
            .onReceive(player.publisher(for: \.timeControlStatus).receive(on: DispatchQueue.main)) { _ in
                wake.update(player.timeControlStatus)
            }
            .onDisappear { wake.stop() }
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.willTerminateNotification)) { _ in wake.stop() }
    }
}

extension CouchRemote {
    func leave(_ action: RemoteAction, playback: PlaybackCoordinator, stop: @escaping @MainActor () async -> Void) {
        guard !exiting else { return }
        exiting = true
        cancelInput()
        Task {
            await stop()
            playback.screen = nil
            player = nil
            edge = nil
            unobstructed = { false }
            exiting = false
            if action == .home { navigate(.movies, reset: true) }
            if [.search, .voiceSearch, .keyboard].contains(action) {
                navigate(.search, reset: true)
                input(action)
            }
        }
    }
}

extension AVPlayer {
    func adjustVolume(_ action: RemoteAction, defaults: UserDefaults = .standard) {
        guard defaults.bool(forKey: "trackpadVolume") else { return }
        volume = min(1, max(0, volume + (action == .louder ? 0.05 : -0.05)))
    }
}

extension LivePlayerModel {
    func channelCommand(_ action: RemoteAction) async {
        switch action {
        case .up, .down:
            // Swipes step the surf picker, as on Apple TV; it tunes once they stop.
            guard !guideOpen else { return }
            surf(step: action == .up ? -1 : 1)
        case .lastChannel: await lastChannel()
        default: break
        }
    }
}
#endif
