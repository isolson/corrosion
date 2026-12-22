#if os(iOS)
import AVKit
import CorrosionKit
import SwiftUI

/// Native iOS `AVPlayerViewController` wrapper for VOD playback with automatic Picture in Picture,
/// AirPlay, system scrubber/speed/audio controls, and our WebVTT `SubtitleLayer` overlay.
/// In Clamshell fold posture `showsControls` flips to `false` so the lower `VideoDeck` owns controls.
struct IOSVideoPlayerController: UIViewControllerRepresentable {
    var model: PlayerModel
    var showsControls: Bool

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let controller = AVPlayerViewController()
        controller.player = model.player
        controller.showsPlaybackControls = showsControls
        controller.allowsPictureInPicturePlayback = true
        controller.canStartPictureInPictureAutomaticallyFromInline = true
        controller.updatesNowPlayingInfoCenter = false
        controller.delegate = context.coordinator
        let overlay = UIHostingController(rootView: SubtitleLayer(model: model))
        overlay.view.backgroundColor = .clear
        overlay.view.isUserInteractionEnabled = false
        if let content = controller.contentOverlayView {
            controller.addChild(overlay)
            overlay.view.frame = content.bounds
            overlay.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            content.addSubview(overlay.view)
            overlay.didMove(toParent: controller)
        }
        return controller
    }

    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {
        if controller.player !== model.player {
            controller.player = model.player
        }
        if controller.showsPlaybackControls != showsControls {
            controller.showsPlaybackControls = showsControls
        }
        context.coordinator.model = model
    }

    func makeCoordinator() -> Coordinator { Coordinator(model: model) }

    @MainActor final class Coordinator: NSObject, AVPlayerViewControllerDelegate {
        var model: PlayerModel

        init(model: PlayerModel) {
            self.model = model
        }

        nonisolated func playerViewControllerWillStartPictureInPicture(_ playerViewController: AVPlayerViewController) {
            Task { @MainActor in self.model.isPiPActive = true }
        }

        nonisolated func playerViewControllerDidStopPictureInPicture(_ playerViewController: AVPlayerViewController) {
            Task { @MainActor in self.model.isPiPActive = false }
        }

        nonisolated func playerViewController(
            _ playerViewController: AVPlayerViewController,
            restoreUserInterfaceForPictureInPictureStopWithCompletionHandler completionHandler: @escaping (Bool) -> Void
        ) {
            completionHandler(true)
        }
    }
}

/// Manages `AVPictureInPictureController` for the custom Live TV `AVPlayerLayer`.
@MainActor @Observable
final class LivePiPController: NSObject, AVPictureInPictureControllerDelegate {
    var isPossible = false
    var isActive = false
    private var pip: AVPictureInPictureController?
    private var possibleWatcher: NSKeyValueObservation?

    func attach(to playerLayer: AVPlayerLayer) {
        guard AVPictureInPictureController.isPictureInPictureSupported() else { return }
        if pip?.playerLayer === playerLayer { return }
        detach()
        guard let controller = AVPictureInPictureController(playerLayer: playerLayer) else { return }
        controller.delegate = self
        controller.canStartPictureInPictureAutomaticallyFromInline = true
        pip = controller
        isPossible = controller.isPictureInPicturePossible
        possibleWatcher = controller.observe(\.isPictureInPicturePossible, options: [.new]) { [weak self] ctrl, _ in
            let possible = ctrl.isPictureInPicturePossible
            Task { @MainActor in self?.isPossible = possible }
        }
    }

    func toggle() {
        guard let pip else { return }
        if pip.isPictureInPictureActive {
            pip.stopPictureInPicture()
        } else if pip.isPictureInPicturePossible {
            pip.startPictureInPicture()
        }
    }

    func detach() {
        possibleWatcher?.invalidate()
        possibleWatcher = nil
        if pip?.isPictureInPictureActive == true {
            pip?.stopPictureInPicture()
        }
        pip?.delegate = nil
        pip = nil
        isPossible = false
        isActive = false
    }

    nonisolated func pictureInPictureControllerWillStartPictureInPicture(_ pictureInPictureController: AVPictureInPictureController) {
        Task { @MainActor in self.isActive = true }
    }

    nonisolated func pictureInPictureControllerDidStopPictureInPicture(_ pictureInPictureController: AVPictureInPictureController) {
        Task { @MainActor in self.isActive = false }
    }

    nonisolated func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        failedToStartPictureInPictureWithError error: Error
    ) {
        Task { @MainActor in self.isActive = false }
    }

    nonisolated func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        restoreUserInterfaceForPictureInPictureStopWithCompletionHandler completionHandler: @escaping (Bool) -> Void
    ) {
        completionHandler(true)
    }
}
#endif
