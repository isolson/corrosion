import Foundation
import Network
import Observation

/// Pure connectivity snapshot derived from `NWPath`.
public struct NetworkStatus: Equatable, Sendable {
    public var isConnected: Bool
    public var isExpensive: Bool
    public var isConstrained: Bool

    public init(isConnected: Bool = true, isExpensive: Bool = false, isConstrained: Bool = false) {
        self.isConnected = isConnected
        self.isExpensive = isExpensive
        self.isConstrained = isConstrained
    }

    /// Short user-facing status when the device cannot reach the network.
    public var offlineBanner: String? {
        isConnected ? nil : "No network connection"
    }

    /// Non-blocking notice when starting media playback on a cellular or hotspot interface.
    public var cellularNotice: String? {
        guard isConnected else { return nil }
        if isConstrained { return "Streaming in Low Data Mode" }
        if isExpensive { return "Streaming over cellular" }
        return nil
    }
}

/// Observes system network reachability using `NWPathMonitor`.
@MainActor @Observable
public final class NetworkMonitor {
    public private(set) var status: NetworkStatus
    private var monitor: NWPathMonitor?
    private let queue = DispatchQueue(label: "io.github.isolson.corrosion.network", qos: .utility)

    public init(initialStatus: NetworkStatus = NetworkStatus()) {
        self.status = initialStatus
    }

    public func start() {
        guard monitor == nil else { return }
        let pathMonitor = NWPathMonitor()
        pathMonitor.pathUpdateHandler = { [weak self] path in
            let next = NetworkStatus(
                isConnected: path.status == .satisfied,
                isExpensive: path.isExpensive,
                isConstrained: path.isConstrained
            )
            Task { @MainActor [weak self] in
                self?.apply(next)
            }
        }
        monitor = pathMonitor
        pathMonitor.start(queue: queue)
    }

    public func stop() {
        monitor?.cancel()
        monitor = nil
    }

    /// Applies a new status (used by the live path monitor and unit tests).
    public func apply(_ next: NetworkStatus) {
        guard status != next else { return }
        status = next
    }
}
