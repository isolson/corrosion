import Foundation

public struct UserPolicy: Codable, Hashable, Sendable {
    public var isAdministrator: Bool
    public var enableLiveTvAccess: Bool

    enum CodingKeys: String, CodingKey {
        case isAdministrator = "IsAdministrator"
        case enableLiveTvAccess = "EnableLiveTvAccess"
    }

    public init(isAdministrator: Bool = false, enableLiveTvAccess: Bool = false) {
        self.isAdministrator = isAdministrator
        self.enableLiveTvAccess = enableLiveTvAccess
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        isAdministrator = try c.decodeIfPresent(Bool.self, forKey: .isAdministrator) ?? false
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

    enum CodingKeys: String, CodingKey {
        case serverName = "ServerName", version = "Version"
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

    public static func key(for url: URL) -> String {
        var c = URLComponents(url: url, resolvingAgainstBaseURL: false)
        c?.path = ""
        c?.query = nil
        c?.fragment = nil
        return (c?.string ?? url.absoluteString).lowercased()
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
