#if os(tvOS)
import AVKit
import CorrosionKit
import SwiftUI

/// The system player on Apple TV, with a Subtitles menu in the transport bar.
/// Cues draw in the content overlay, under the system controls.
struct TVPlayerController: UIViewControllerRepresentable {
    var model: PlayerModel

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let controller = AVPlayerViewController()
        controller.player = model.player
        let overlay = UIHostingController(rootView: SubtitleLayer(model: model))
        overlay.view.backgroundColor = .clear
        if let content = controller.contentOverlayView {
            controller.addChild(overlay)
            overlay.view.frame = content.bounds
            overlay.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            content.addSubview(overlay.view)
            overlay.didMove(toParent: controller)
        }
        context.coordinator.controller = controller
        context.coordinator.refreshMenu()
        return controller
    }

    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {
        context.coordinator.model = model
        context.coordinator.refreshMenu()
    }

    func makeCoordinator() -> Coordinator { Coordinator(model: model) }

    @MainActor final class Coordinator {
        var model: PlayerModel
        weak var controller: AVPlayerViewController?
        private var lastTracks: [SubtitleTrack]?
        private var lastSelected: SubtitleTrack?

        init(model: PlayerModel) {
            self.model = model
        }

        /// Off plus each external track, the selected one checked. Rebuilt only when tracks or selection change.
        func refreshMenu() {
            guard let controller else { return }
            let tracks = model.presentation.subtitles
            let selected = model.selectedSubtitle
            if lastTracks == tracks, lastSelected == selected { return }
            lastTracks = tracks
            lastSelected = selected
            controller.allowedSubtitleOptionLanguages = Self.systemLanguages(tracks: tracks)
            controller.transportBarCustomMenuItems = Self.menu(tracks: tracks, selected: selected) { [weak self] track in
                self?.model.select(track)
                self?.refreshMenu()
            }
        }

        /// Our menu replaces the system one, which lists the same embedded tracks. `[""]` matches no
        /// language; an empty array reportedly leaves the system button up. Without our tracks, `nil` keeps it.
        static func systemLanguages(tracks: [SubtitleTrack]) -> [String]? {
            tracks.isEmpty ? nil : [""]
        }

        static func menu(tracks: [SubtitleTrack], selected: SubtitleTrack?, choose: @escaping @MainActor (SubtitleTrack?) -> Void) -> [UIMenuElement] {
            guard !tracks.isEmpty else { return [] }
            let options: [(String, SubtitleTrack?)] = [("Off", nil)] + tracks.map { ($0.label, $0) }
            let actions = options.map { title, track in
                UIAction(title: title, state: track == selected ? .on : .off) { _ in choose(track) }
            }
            return [UIMenu(title: "Subtitles", image: UIImage(systemName: "captions.bubble"), children: actions)]
        }
    }
}

enum PlayerMetadata {
    /// Title, subtitle, description, rating and genre for the transport bar and the Info tab.
    static func items(for info: PlayerInfo) -> [AVMetadataItem] {
        var out = [entry(.commonIdentifierTitle, info.title as NSString)]
        if let subtitle = info.subtitle { out.append(entry(.iTunesMetadataTrackSubTitle, subtitle as NSString)) }
        if let description = info.description { out.append(entry(.commonIdentifierDescription, description as NSString)) }
        if let rating = info.rating { out.append(entry(.iTunesMetadataContentRating, rating as NSString)) }
        if let genre = info.genre { out.append(entry(.quickTimeMetadataGenre, genre as NSString)) }
        return out
    }

    static func artwork(_ data: Data) -> AVMetadataItem {
        let item = AVMutableMetadataItem()
        item.identifier = .commonIdentifierArtwork
        item.value = data as NSData
        item.dataType = kCMMetadataBaseDataType_JPEG as String
        item.extendedLanguageTag = "und"
        return item
    }

    private static func entry(_ identifier: AVMetadataIdentifier, _ value: NSString) -> AVMetadataItem {
        let item = AVMutableMetadataItem()
        item.identifier = identifier
        item.value = value
        item.extendedLanguageTag = "und"
        return item
    }
}
#endif
