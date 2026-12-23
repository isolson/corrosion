import Foundation
#if !os(macOS)
import AVFoundation
#endif

/// Pure decision logic for audio interruptions and route changes (testable on every platform).
enum AudioSessionAction: Equatable, Sendable {
    case pause
    case resume
    case none
}

/// Tracks interruption and route-change transitions deterministically without requiring live audio hardware.
struct AudioSessionStateMachine: Equatable, Sendable {
    /// Raw values matching `AVAudioSession.InterruptionType` and `InterruptionOptions`.
    static let interruptionBegan: UInt = 1
    static let interruptionEnded: UInt = 0
    static let shouldResumeOption: UInt = 1
    /// Raw value matching `AVAudioSession.RouteChangeReason.oldDeviceUnavailable`.
    static let oldDeviceUnavailable: UInt = 2

    private(set) var shouldResumeAfterInterruption = false

    mutating func handleInterruption(typeRaw: UInt, optionsRaw: UInt, isCurrentlyPlaying: Bool) -> AudioSessionAction {
        if typeRaw == Self.interruptionBegan {
            shouldResumeAfterInterruption = isCurrentlyPlaying
            return .pause
        }
        if typeRaw == Self.interruptionEnded {
            let resume = shouldResumeAfterInterruption && (optionsRaw & Self.shouldResumeOption) != 0
            shouldResumeAfterInterruption = false
            return resume ? .resume : .none
        }
        return .none
    }

    mutating func handleRouteChange(reasonRaw: UInt) -> Bool {
        guard reasonRaw == Self.oldDeviceUnavailable else { return false }
        // Losing headphones during or outside an interruption must prevent automatic speaker resume.
        shouldResumeAfterInterruption = false
        return true
    }

    mutating func cancelPendingResume() {
        shouldResumeAfterInterruption = false
    }
}

enum AudioSessionDecision {
    static let interruptionBegan = AudioSessionStateMachine.interruptionBegan
    static let interruptionEnded = AudioSessionStateMachine.interruptionEnded
    static let shouldResumeOption = AudioSessionStateMachine.shouldResumeOption
    static let oldDeviceUnavailable = AudioSessionStateMachine.oldDeviceUnavailable

    static func onInterruption(typeRaw: UInt, optionsRaw: UInt, wasPlayingBeforeInterruption: Bool) -> AudioSessionAction {
        var machine = AudioSessionStateMachine()
        if typeRaw == interruptionEnded, wasPlayingBeforeInterruption {
            _ = machine.handleInterruption(typeRaw: interruptionBegan, optionsRaw: 0, isCurrentlyPlaying: true)
        }
        return machine.handleInterruption(typeRaw: typeRaw, optionsRaw: optionsRaw, isCurrentlyPlaying: wasPlayingBeforeInterruption)
    }

    static func shouldPauseOnRouteChange(reasonRaw: UInt) -> Bool {
        reasonRaw == oldDeviceUnavailable
    }
}

/// Manages `AVAudioSession` activation, phone-call/Siri interruptions, and AirPods/headphone disconnects.
@MainActor
final class AudioSessionMonitor {
    private var watchers: [Task<Void, Never>] = []
    private var state = AudioSessionStateMachine()

    func start(
        isPlaying: @escaping @MainActor () -> Bool,
        onPause: @escaping @MainActor () -> Void,
        onResume: @escaping @MainActor () -> Void
    ) {
        stop(deactivate: false)
        #if !os(macOS)
        let session = AVAudioSession.sharedInstance()
        try? session.setCategory(.playback, mode: .moviePlayback)
        try? session.setActive(true)

        watchers.append(Task { [weak self] in
            for await note in NotificationCenter.default.notifications(named: AVAudioSession.interruptionNotification) {
                guard let self,
                      let info = note.userInfo,
                      let typeVal = info[AVAudioSessionInterruptionTypeKey] as? UInt else { continue }
                let optionsVal = (info[AVAudioSessionInterruptionOptionKey] as? UInt) ?? 0
                switch self.state.handleInterruption(typeRaw: typeVal, optionsRaw: optionsVal, isCurrentlyPlaying: isPlaying()) {
                case .pause:
                    onPause()
                case .resume:
                    try? AVAudioSession.sharedInstance().setActive(true)
                    onResume()
                case .none:
                    break
                }
            }
        })

        watchers.append(Task { [weak self] in
            for await note in NotificationCenter.default.notifications(named: AVAudioSession.routeChangeNotification) {
                guard let self,
                      let reason = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt,
                      self.state.handleRouteChange(reasonRaw: reason) else { continue }
                onPause()
            }
        })
        #endif
    }

    /// Clears pending automatic interruption resume after an explicit pause or background suspension.
    func cancelPendingResume() {
        state.cancelPendingResume()
    }

    func stop(deactivate: Bool = true) {
        watchers.forEach { $0.cancel() }
        watchers.removeAll()
        state.cancelPendingResume()
        #if !os(macOS)
        if deactivate {
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        }
        #endif
    }
}
