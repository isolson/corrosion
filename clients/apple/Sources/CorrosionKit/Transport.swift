import Foundation

/// The one seam between the client and the network. Tests inject a mock.
public protocol Transport: Sendable {
    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse)
}

public struct URLSessionTransport: Transport {
    /// Shared tuned session: connection pooling (8/host), generous cache, and native gzip/deflate/br.
    public static let defaultSession: URLSession = {
        let config = URLSessionConfiguration.default
        config.httpMaximumConnectionsPerHost = 8
        config.timeoutIntervalForRequest = 30
        config.timeoutIntervalForResource = 120
        config.urlCache = URLCache.shared
        return URLSession(configuration: config)
    }()

    let session: URLSession

    public init(session: URLSession = URLSessionTransport.defaultSession) {
        self.session = session
    }

    public func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse else { throw CorrosionError.transport("No HTTP response") }
        return (data, http)
    }
}

public enum CorrosionError: Error, Equatable, Sendable {
    /// 401: the token is gone. The session must sign in again.
    case unauthorized
    /// 403: the account may not do this (rating cap, Live TV access).
    case forbidden
    case notFound
    /// 429 on Quick Connect initiate.
    case rateLimited
    /// `NoCompatibleStream` from PlaybackInfo.
    case incompatible
    /// 502 or 504 from a tune: the upstream is unavailable.
    case channelUnavailable
    case http(Int)
    case decoding(String)
    case transport(String)
    case invalidURL

    /// One calm sentence for the UI.
    public var message: String {
        switch self {
        case .unauthorized: return "Sign in to continue."
        case .forbidden: return "This account can't open that."
        case .notFound: return "That title is no longer on the server."
        case .rateLimited: return "Too many attempts. Try again in a minute."
        case .incompatible: return "Can't play this title on this device."
        case .channelUnavailable: return "Channel unavailable right now."
        case .http(let code): return "The server answered \(code)."
        case .decoding: return "The server sent something unexpected."
        case .transport: return "You're offline."
        case .invalidURL: return "That server address isn't valid."
        }
    }
}

/// Who this device is to the server.
public struct ClientIdentity: Hashable, Sendable {
    public var clientName: String
    public var deviceName: String
    public var deviceId: String
    public var version: String

    public init(clientName: String, deviceName: String, deviceId: String, version: String) {
        self.clientName = clientName
        self.deviceName = deviceName
        self.deviceId = deviceId
        self.version = version
    }

    public static var platformClientName: String {
        #if os(tvOS)
        return "Corrosion tvOS"
        #elseif os(iOS)
        return "Corrosion iOS"
        #else
        return "Corrosion macOS"
        #endif
    }

    /// `MediaBrowser Client="…", Device="…", DeviceId="…", Version="…", Token="…"`.
    /// Values are printable ASCII: a server may drop a header with other bytes, token included.
    public func authorizationHeader(token: String?) -> String {
        func q(_ s: String) -> String {
            let plain = s.folding(options: [.diacriticInsensitive, .widthInsensitive], locale: nil)
                .replacingOccurrences(of: "[‘’ʼ]", with: "'", options: .regularExpression)
                .replacingOccurrences(of: "[“”]", with: "\"", options: .regularExpression)
                .unicodeScalars.filter { (0x20...0x7E).contains($0.value) }
            return "\"" + String(String.UnicodeScalarView(plain))
                .replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"") + "\""
        }
        var parts = [
            "Client=\(q(clientName))", "Device=\(q(deviceName))", "DeviceId=\(q(deviceId))", "Version=\(q(version))",
        ]
        if let token, !token.isEmpty { parts.append("Token=\(q(token))") }
        return "MediaBrowser " + parts.joined(separator: ", ")
    }
}
