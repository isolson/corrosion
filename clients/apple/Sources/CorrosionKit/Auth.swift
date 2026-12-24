import Foundation

public struct UserPolicy: Codable, Hashable, Sendable {
    public var isAdministrator: Bool
    public var enableLiveTvAccess: Bool
    public var liveOnly: Bool = false

    enum CodingKeys: String, CodingKey {
        case isAdministrator = "IsAdministrator"
        case liveOnly = "LiveOnly"
        case enableLiveTvAccess = "EnableLiveTvAccess"
    }

    public init(isAdministrator: Bool = false, enableLiveTvAccess: Bool = false) {
        self.isAdministrator = isAdministrator
        self.enableLiveTvAccess = enableLiveTvAccess
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        isAdministrator = try c.decodeIfPresent(Bool.self, forKey: .isAdministrator) ?? false
        liveOnly = try c.decodeIfPresent(Bool.self, forKey: .liveOnly) ?? false
        enableLiveTvAccess = try c.decodeIfPresent(Bool.self, forKey: .enableLiveTvAccess) ?? false
    }
}

public struct User: Codable, Hashable, Identifiable, Sendable {
    public var id: String
    public var name: String
    public var policy: UserPolicy

    enum CodingKeys: String, CodingKey {
        case id = "Id", name = "Name", policy = "Policy"
    }

    public init(id: String, name: String, policy: UserPolicy = UserPolicy()) {
        self.id = id
        self.name = name
        self.policy = policy
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? "User"
        policy = try c.decodeIfPresent(UserPolicy.self, forKey: .policy) ?? UserPolicy()
    }
}

public struct AuthResult: Decodable, Sendable {
    public var accessToken: String
    public var user: User

    enum CodingKeys: String, CodingKey {
        case accessToken = "AccessToken", user = "User"
    }
}

public struct QuickConnectStart: Decodable, Hashable, Sendable {
    public var code: String
    public var secret: String

    enum CodingKeys: String, CodingKey {
        case code = "Code", secret = "Secret"
    }

    public init(code: String, secret: String) {
        self.code = code
        self.secret = secret
    }
}

public struct QuickConnectStatus: Decodable, Sendable {
    public var authenticated: Bool

    enum CodingKeys: String, CodingKey {
        case authenticated = "Authenticated"
    }
}

public struct PublicInfo: Decodable, Sendable {
    public var serverName: String
    public var version: String
    public var productName: String?
    public var bootstrapAvailable: Bool?
    public var setupCodeActive: Bool?
    public var nativePasskeyApple: Bool?
    public var nativePasskeyAndroid: Bool?

    /// True when the server advertises Corrosion's setup flags in `/System/Info/Public`.
    public var isCorrosion: Bool {
        bootstrapAvailable != nil || setupCodeActive != nil
    }

    enum CodingKeys: String, CodingKey {
        case serverName = "ServerName", version = "Version", productName = "ProductName"
        case bootstrapAvailable = "BootstrapAvailable", setupCodeActive = "SetupCodeActive"
        case nativePasskeyApple = "NativePasskeyApple", nativePasskeyAndroid = "NativePasskeyAndroid"
    }

    public init(serverName: String = "", version: String = "", productName: String? = nil,
                bootstrapAvailable: Bool? = nil, setupCodeActive: Bool? = nil,
                nativePasskeyApple: Bool? = nil, nativePasskeyAndroid: Bool? = nil) {
        self.serverName = serverName
        self.version = version
        self.productName = productName
        self.bootstrapAvailable = bootstrapAvailable
        self.setupCodeActive = setupCodeActive
        self.nativePasskeyApple = nativePasskeyApple
        self.nativePasskeyAndroid = nativePasskeyAndroid
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        serverName = try c.decodeIfPresent(String.self, forKey: .serverName) ?? ""
        version = try c.decodeIfPresent(String.self, forKey: .version) ?? ""
        productName = try c.decodeIfPresent(String.self, forKey: .productName)
        bootstrapAvailable = try c.decodeIfPresent(Bool.self, forKey: .bootstrapAvailable)
        setupCodeActive = try c.decodeIfPresent(Bool.self, forKey: .setupCodeActive)
        nativePasskeyApple = try c.decodeIfPresent(Bool.self, forKey: .nativePasskeyApple)
        nativePasskeyAndroid = try c.decodeIfPresent(Bool.self, forKey: .nativePasskeyAndroid)
    }
}

/// One Jellyfin scheduled task from `GET /ScheduledTasks` (used to trigger Live TV guide refresh on Jellyfin).
public struct ScheduledTask: Decodable, Sendable {
    public var id: String
    public var key: String?

    enum CodingKeys: String, CodingKey {
        case id = "Id", key = "Key"
    }
}

/// Server challenge returned by `POST /auth/passkey/login`.
public struct PasskeyLoginStart: Decodable, Equatable, Sendable {
    public var flow: String
    public var challenge: String
    public var rpId: String
    public var allowCredentials: [String]

    private enum RootKeys: String, CodingKey { case flow, options }
    private enum OptionsKeys: String, CodingKey { case publicKey }
    private enum PublicKeyKeys: String, CodingKey { case challenge, rpId, allowCredentials }
    private struct Descriptor: Decodable { let id: String }

    public init(flow: String, challenge: String, rpId: String, allowCredentials: [String] = []) {
        self.flow = flow
        self.challenge = challenge
        self.rpId = rpId
        self.allowCredentials = allowCredentials
    }

    public init(from decoder: Decoder) throws {
        let root = try decoder.container(keyedBy: RootKeys.self)
        flow = try root.decode(String.self, forKey: .flow)
        let options = try root.nestedContainer(keyedBy: OptionsKeys.self, forKey: .options)
        let pk = try options.nestedContainer(keyedBy: PublicKeyKeys.self, forKey: .publicKey)
        challenge = try pk.decode(String.self, forKey: .challenge)
        rpId = try pk.decode(String.self, forKey: .rpId)
        allowCredentials = (try pk.decodeIfPresent([Descriptor].self, forKey: .allowCredentials) ?? []).map(\.id)
    }
}

/// WebAuthn assertion posted to `POST /auth/passkey/finish` with `native: true`.
public struct PasskeyAssertion: Encodable, Equatable, Sendable {
    public struct Credential: Encodable, Equatable, Sendable {
        public struct Response: Encodable, Equatable, Sendable {
            public var authenticatorData: String
            public var clientDataJSON: String
            public var signature: String
            public var userHandle: String?

            public init(authenticatorData: String, clientDataJSON: String, signature: String, userHandle: String?) {
                self.authenticatorData = authenticatorData
                self.clientDataJSON = clientDataJSON
                self.signature = signature
                self.userHandle = userHandle
            }
        }

        public var id: String
        public var rawId: String
        public var type = "public-key"
        public var response: Response

        public init(id: String, rawId: String, response: Response) {
            self.id = id
            self.rawId = rawId
            self.response = response
        }
    }

    public var flow: String
    public var native = true
    public var credential: Credential

    public init(flow: String, credential: Credential) {
        self.flow = flow
        self.credential = credential
    }
}

public extension Data {
    /// RFC 4648 base64url without `=` padding (WebAuthn wire format).
    func base64URLEncodedString() -> String {
        base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }

    init?(base64URLEncoded string: String) {
        var s = string.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        let rem = s.count % 4
        if rem > 0 { s += String(repeating: "=", count: 4 - rem) }
        self.init(base64Encoded: s)
    }
}

/// One signed-in server. Stored in the synchronizable Keychain.
public struct StoredSession: Codable, Hashable, Sendable {
    public var serverURL: URL
    public var token: String
    public var userId: String
    public var userName: String

    public init(serverURL: URL, token: String, userId: String, userName: String) {
        self.serverURL = serverURL
        self.token = token
        self.userId = userId
        self.userName = userName
    }

    /// Stable key per server, so one entry exists per origin.
    public var key: String { StoredSession.key(for: serverURL) }

    /// Non-secret account scope (origin + reverse-proxy path + user ID) for isolating system caches
    /// such as widgets and Spotlight between users on the same server.
    public var accountKey: String {
        "\(StoredSession.serverIdentity(for: serverURL))|\(userId)"
    }

    public static func key(for url: URL) -> String {
        var c = URLComponents(url: url, resolvingAgainstBaseURL: false)
        c?.path = ""
        c?.query = nil
        c?.fragment = nil
        return (c?.string ?? url.absoluteString).lowercased()
    }

    /// Normalized server origin + path (scheme and host lowercased, path case preserved, trailing slash stripped)
    /// for Handoff and account isolation across distinct reverse-proxy deployments on one origin.
    public static func serverIdentity(for url: URL) -> String {
        guard var c = URLComponents(url: url, resolvingAgainstBaseURL: false) else {
            return url.absoluteString
        }
        c.scheme = c.scheme?.lowercased()
        c.host = c.host?.lowercased()
        c.query = nil
        c.fragment = nil
        if c.path.hasSuffix("/") {
            c.path = String(c.path.dropLast())
        }
        return c.string ?? url.absoluteString
    }
}

/// Normalizes what a person types into a server URL. Adds https, strips paths.
public enum ServerAddress {
    public enum Failure: Error, Equatable { case empty, invalid }

    public static func parse(_ raw: String) -> Result<URL, Failure> {
        var text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return .failure(.empty) }
        if !text.contains("://") { text = "https://" + text }
        guard var c = URLComponents(string: text), let host = c.host, !host.isEmpty,
              c.scheme == "https" || c.scheme == "http" else { return .failure(.invalid) }
        c.path = c.path.hasSuffix("/") ? String(c.path.dropLast()) : c.path
        c.query = nil
        c.fragment = nil
        c.user = nil
        c.password = nil
        guard let url = c.url else { return .failure(.invalid) }
        return .success(url)
    }
}
