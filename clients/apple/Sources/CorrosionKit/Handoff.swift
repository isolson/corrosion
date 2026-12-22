import Foundation

/// Constants and serialization for Apple Handoff (`NSUserActivity`) across iPhone, iPad, Mac, and Apple TV.
public enum Handoff {
    public static let viewItemActivityType = "io.github.isolson.corrosion.viewItem"
    public static let playItemActivityType = "io.github.isolson.corrosion.playItem"

    public enum Key {
        public static let itemId = "itemId"
        public static let title = "title"
        public static let serverKey = "serverKey"
        public static let positionTicks = "positionTicks"
    }
}

/// Serializable payload carried inside a Handoff `NSUserActivity`. Contains no credentials or tokens.
public struct HandoffPayload: Equatable, Hashable, Sendable {
    public var itemId: String
    public var title: String
    public var serverKey: String
    public var positionTicks: Int64?
    public var isPlayback: Bool

    public init(itemId: String, title: String, serverKey: String, positionTicks: Int64? = nil, isPlayback: Bool) {
        self.itemId = itemId
        self.title = title
        self.serverKey = serverKey
        self.positionTicks = positionTicks
        self.isPlayback = isPlayback
    }

    public var activityType: String {
        isPlayback ? Handoff.playItemActivityType : Handoff.viewItemActivityType
    }

    public var userInfo: [String: Any] {
        var info: [String: Any] = [
            Handoff.Key.itemId: itemId,
            Handoff.Key.title: title,
            Handoff.Key.serverKey: serverKey,
        ]
        if let positionTicks, positionTicks > 0 {
            info[Handoff.Key.positionTicks] = NSNumber(value: positionTicks)
        }
        return info
    }

    public init?(userInfo: [AnyHashable: Any]?, activityType: String) {
        guard activityType == Handoff.viewItemActivityType || activityType == Handoff.playItemActivityType,
              let info = userInfo,
              let itemId = info[Handoff.Key.itemId] as? String, !itemId.isEmpty else {
            return nil
        }
        self.itemId = itemId
        self.title = (info[Handoff.Key.title] as? String) ?? ""
        self.serverKey = (info[Handoff.Key.serverKey] as? String) ?? ""
        if let number = info[Handoff.Key.positionTicks] as? NSNumber {
            let value = number.int64Value
            self.positionTicks = value > 0 ? value : nil
        } else if let ticks = info[Handoff.Key.positionTicks] as? Int64, ticks > 0 {
            self.positionTicks = ticks
        } else {
            self.positionTicks = nil
        }
        self.isPlayback = activityType == Handoff.playItemActivityType
    }

    /// Converts this Handoff payload into the corresponding in-app deep link.
    public var deepLink: DeepLink {
        if isPlayback {
            return .play(itemId: itemId, positionTicks: positionTicks)
        }
        return .item(itemId: itemId)
    }
}
