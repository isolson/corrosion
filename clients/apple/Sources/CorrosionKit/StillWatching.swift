import Foundation

/// When autoplay stops to ask "Are you still watching?".
public enum StillWatching {
    public static let episodeLimit = 3
    public static let idleLimit: TimeInterval = 90 * 60

    public static func shouldAsk(enabled: Bool, episodesSinceInteraction: Int, secondsSinceInteraction: TimeInterval) -> Bool {
        enabled && (episodesSinceInteraction >= episodeLimit || secondsSinceInteraction >= idleLimit)
    }
}

/// Episodes autoplay has rolled through since the person last touched the player. One per player.
public struct StillWatchingTracker: Equatable, Sendable {
    public private(set) var episodes = 0
    public private(set) var lastInteraction: Date

    public init(now: Date = Date()) {
        lastInteraction = now
    }

    /// Opening the player, pause, resume, seek, choosing an episode, Continue: start the count over.
    public mutating func interacted(at now: Date = Date()) {
        episodes = 0
        lastInteraction = now
    }

    /// An episode ended and autoplay would advance. True: ask before playing the next one.
    public mutating func episodeEnded(enabled: Bool, at now: Date = Date()) -> Bool {
        episodes += 1
        return StillWatching.shouldAsk(enabled: enabled, episodesSinceInteraction: episodes,
                                       secondsSinceInteraction: now.timeIntervalSince(lastInteraction))
    }
}
