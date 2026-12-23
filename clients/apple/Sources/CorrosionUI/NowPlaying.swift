import CorrosionKit
import Foundation
import MediaPlayer
#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Pure snapshot of what Lock Screen, Control Center, and AirPods display for the current player.
struct NowPlayingMetadata: Equatable, Sendable {
    var itemId: String
    var title: String
    var subtitle: String?
    var duration: Double?
    var elapsed: Double?
    var rate: Double
    var isLiveStream: Bool

    static func vod(item: Item, position: Double, duration: Double, playing: Bool, rate: Float = 1) -> NowPlayingMetadata {
        let subtitle: String?
        if item.type == .episode {
            let parts = [item.seriesName, item.episodeCode].compactMap { $0 }.filter { !$0.isEmpty }
            subtitle = parts.isEmpty ? nil : parts.joined(separator: " · ")
        } else {
            subtitle = item.productionYear.map(String.init)
        }
        return NowPlayingMetadata(
            itemId: item.id,
            title: item.name,
            subtitle: subtitle,
            duration: duration > 0 ? duration : nil,
            elapsed: max(0, position),
            rate: playing ? Double(rate) : 0,
            isLiveStream: false
        )
    }

    static func live(channel: Item, program: Item?, paused: Bool) -> NowPlayingMetadata {
        let channelLabel = [channel.number.map { "Ch \($0)" }, channel.name]
            .compactMap { $0 }
            .filter { !$0.isEmpty }
            .joined(separator: " · ")
        let title = program?.name.isEmpty == false ? program!.name : channel.name
        let subtitle = program?.name.isEmpty == false ? channelLabel : channel.number.map { "Ch \($0)" }
        return NowPlayingMetadata(
            itemId: channel.id,
            title: title,
            subtitle: subtitle,
            duration: nil,
            elapsed: nil,
            rate: paused ? 0 : 1,
            isLiveStream: true
        )
    }
}

/// Bridges `MPNowPlayingInfoCenter` and `MPRemoteCommandCenter` for Lock Screen, Control Center,
/// and AirPods/Bluetooth media controls. Uses an explicit ownership stack and per-target handles
/// so multi-window macOS players never hijack or break each other's controls.
@MainActor
final class NowPlayingController {
    private struct WeakOwner {
        weak var controller: NowPlayingController?
    }

    private static var ownerStack: [WeakOwner] = []

    private static var activeOwner: NowPlayingController? {
        ownerStack.removeAll { $0.controller == nil }
        return ownerStack.last?.controller
    }

    private var artworkItemId: String?
    private var cachedArtwork: MPMediaItemArtwork?
    private var lastMetadata: NowPlayingMetadata?
    private var registeredTargets: [(command: MPRemoteCommand, target: Any)] = []

    func claimOwnership() {
        Self.ownerStack.removeAll { $0.controller == nil || $0.controller === self }
        Self.ownerStack.append(WeakOwner(controller: self))
    }

    func update(_ meta: NowPlayingMetadata, artworkData: Data? = nil) {
        if meta.itemId != artworkItemId {
            artworkItemId = meta.itemId
            cachedArtwork = nil
        }
        if let artworkData, let artwork = Self.makeArtwork(from: artworkData) {
            cachedArtwork = artwork
        }
        lastMetadata = meta
        if Self.activeOwner == nil {
            claimOwnership()
        }
        guard Self.activeOwner === self else { return }
        publish(meta)
    }

    func bindVOD(
        onPlay: @escaping @MainActor () -> Void,
        onPause: @escaping @MainActor () -> Void,
        onToggle: @escaping @MainActor () -> Void,
        onSkip: @escaping @MainActor (Double) -> Void,
        onSeek: @escaping @MainActor (Double) -> Void,
        onNextEpisode: (@MainActor () -> Void)?,
        claimOwnership: Bool = true
    ) {
        if claimOwnership {
            self.claimOwnership()
        }
        let isOwner = Self.activeOwner === self
        clearCommands(disableWhenOwner: false)
        let center = MPRemoteCommandCenter.shared()
        register(center.playCommand, enable: isOwner) { _ in onPlay(); return .success }
        register(center.pauseCommand, enable: isOwner) { _ in onPause(); return .success }
        register(center.togglePlayPauseCommand, enable: isOwner) { _ in onToggle(); return .success }
        if isOwner {
            center.skipForwardCommand.preferredIntervals = [10]
            center.skipBackwardCommand.preferredIntervals = [10]
        }
        register(center.skipForwardCommand, enable: isOwner) { event in
            let interval = (event as? MPSkipIntervalCommandEvent)?.interval ?? 10
            onSkip(interval)
            return .success
        }
        register(center.skipBackwardCommand, enable: isOwner) { event in
            let interval = (event as? MPSkipIntervalCommandEvent)?.interval ?? 10
            onSkip(-interval)
            return .success
        }
        register(center.changePlaybackPositionCommand, enable: isOwner) { event in
            guard let pos = (event as? MPChangePlaybackPositionCommandEvent)?.positionTime else { return .commandFailed }
            onSeek(pos)
            return .success
        }
        if let onNextEpisode {
            register(center.nextTrackCommand, enable: isOwner) { _ in onNextEpisode(); return .success }
        } else if isOwner {
            center.nextTrackCommand.isEnabled = false
        }
        if isOwner {
            center.previousTrackCommand.isEnabled = false
        }
    }

    func bindLive(
        onPlay: @escaping @MainActor () -> Void,
        onPause: @escaping @MainActor () -> Void,
        onToggle: @escaping @MainActor () -> Void,
        onNextChannel: @escaping @MainActor () -> Void,
        onPreviousChannel: @escaping @MainActor () -> Void
    ) {
        claimOwnership()
        clearCommands(disableWhenOwner: false)
        let center = MPRemoteCommandCenter.shared()
        register(center.playCommand, enable: true) { _ in onPlay(); return .success }
        register(center.pauseCommand, enable: true) { _ in onPause(); return .success }
        register(center.togglePlayPauseCommand, enable: true) { _ in onToggle(); return .success }
        register(center.nextTrackCommand, enable: true) { _ in onNextChannel(); return .success }
        register(center.previousTrackCommand, enable: true) { _ in onPreviousChannel(); return .success }
        center.skipForwardCommand.isEnabled = false
        center.skipBackwardCommand.isEnabled = false
        center.changePlaybackPositionCommand.isEnabled = false
    }

    func clear() {
        let wasOwner = Self.activeOwner === self
        Self.ownerStack.removeAll { $0.controller == nil || $0.controller === self }
        clearCommands(disableWhenOwner: wasOwner && Self.activeOwner == nil)
        artworkItemId = nil
        cachedArtwork = nil
        lastMetadata = nil
        if wasOwner {
            if let next = Self.activeOwner {
                next.restoreActiveOwnership()
            } else {
                MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
            }
        }
    }

    private func restoreActiveOwnership() {
        let center = MPRemoteCommandCenter.shared()
        for cmd in [
            center.playCommand, center.pauseCommand, center.togglePlayPauseCommand,
            center.skipForwardCommand, center.skipBackwardCommand, center.changePlaybackPositionCommand,
            center.nextTrackCommand, center.previousTrackCommand,
        ] {
            cmd.isEnabled = false
        }
        for entry in registeredTargets {
            entry.command.isEnabled = true
        }
        if let lastMetadata {
            publish(lastMetadata)
        }
    }

    private func publish(_ meta: NowPlayingMetadata) {
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: meta.title,
            MPNowPlayingInfoPropertyPlaybackRate: meta.rate,
            MPNowPlayingInfoPropertyIsLiveStream: meta.isLiveStream,
        ]
        if let subtitle = meta.subtitle, !subtitle.isEmpty {
            info[MPMediaItemPropertyArtist] = subtitle
        }
        if let duration = meta.duration {
            info[MPMediaItemPropertyPlaybackDuration] = duration
        }
        if let elapsed = meta.elapsed {
            info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = elapsed
        }
        if let cachedArtwork {
            info[MPMediaItemPropertyArtwork] = cachedArtwork
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    private func register(_ command: MPRemoteCommand, enable: Bool, handler: @escaping @MainActor (MPRemoteCommandEvent) -> MPRemoteCommandHandlerStatus) {
        if enable {
            command.isEnabled = true
        }
        let target = command.addTarget { [weak self] event in
            MainActor.assumeIsolated {
                guard let self, Self.activeOwner === self else { return .noActionableNowPlayingItem }
                return handler(event)
            }
        }
        registeredTargets.append((command, target))
    }

    private func clearCommands(disableWhenOwner: Bool) {
        for entry in registeredTargets {
            entry.command.removeTarget(entry.target)
            if disableWhenOwner {
                entry.command.isEnabled = false
            }
        }
        registeredTargets.removeAll()
    }

    /// MediaPlayer invokes the `MPMediaItemArtwork` request handler on its internal
    /// background queue, so this helper must be `nonisolated` to avoid inheriting
    /// `@MainActor` isolation on the handler closure.
    nonisolated static func makeArtwork(from data: Data) -> MPMediaItemArtwork? {
        #if canImport(UIKit)
        guard let image = UIImage(data: data) else { return nil }
        return MPMediaItemArtwork(boundsSize: image.size) { _ in image }
        #elseif canImport(AppKit)
        guard let image = NSImage(data: data) else { return nil }
        return MPMediaItemArtwork(boundsSize: image.size) { _ in image }
        #else
        return nil
        #endif
    }
}
