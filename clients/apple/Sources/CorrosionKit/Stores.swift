import Foundation
import Security

/// Where signed-in sessions live. The Keychain store syncs through iCloud.
public protocol CredentialStore: Sendable {
    func load() -> [StoredSession]
    func save(_ session: StoredSession) throws
    func remove(key: String)
}

/// One generic-password item per server, marked synchronizable so iCloud
/// Keychain carries it to the person's other Apple devices.
public struct KeychainCredentialStore: CredentialStore {
    let service: String

    public init(service: String = "io.github.isolson.corrosion.session") {
        self.service = service
    }

    public func load() -> [StoredSession] {
        var query = base()
        query[kSecMatchLimit as String] = kSecMatchLimitAll
        query[kSecReturnData as String] = true
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let blobs = result as? [Data] else { return [] }
        return blobs.compactMap { try? JSONDecoder().decode(StoredSession.self, from: $0) }
            .sorted { $0.userName < $1.userName }
    }

    public func save(_ session: StoredSession) throws {
        let data = try JSONEncoder().encode(session)
        var query = base()
        query[kSecAttrAccount as String] = session.key
        let attributes: [String: Any] = [kSecValueData as String: data]
        let status = SecItemUpdate(query as CFDictionary, attributes as CFDictionary)
        if status == errSecSuccess { return }
        guard status == errSecItemNotFound else { throw KeychainError(status) }
        var insert = query
        insert[kSecValueData as String] = data
        insert[kSecAttrSynchronizable as String] = kCFBooleanTrue
        insert[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
        let added = SecItemAdd(insert as CFDictionary, nil)
        guard added == errSecSuccess else { throw KeychainError(added) }
    }

    public func remove(key: String) {
        var query = base()
        query[kSecAttrAccount as String] = key
        SecItemDelete(query as CFDictionary)
    }

    private func base() -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrSynchronizable as String: kSecAttrSynchronizableAny,
        ]
    }
}

public struct KeychainError: Error {
    public let status: OSStatus
    init(_ status: OSStatus) { self.status = status }
}

/// For tests and previews.
public final class MemoryCredentialStore: CredentialStore, @unchecked Sendable {
    private let lock = NSLock()
    private var sessions: [String: StoredSession] = [:]

    public init() {}

    public func load() -> [StoredSession] {
        lock.withLock { sessions.values.sorted { $0.userName < $1.userName } }
    }

    public func save(_ session: StoredSession) throws {
        lock.withLock { sessions[session.key] = session }
    }

    public func remove(key: String) {
        lock.withLock { _ = sessions.removeValue(forKey: key) }
    }
}

/// Non-secret sign-in hints shared across devices: recent servers and the
/// last user name per server.
public protocol ServerHistory: Sendable {
    func recentServers() -> [URL]
    func lastUserName(for server: URL) -> String?
    func remember(server: URL, userName: String?)
    func forget(server: URL)
}

/// Backed by iCloud key-value storage. Cheap, synced, never holds a secret.
public final class CloudServerHistory: ServerHistory, @unchecked Sendable {
    private let store: NSUbiquitousKeyValueStore
    private let serversKey = "recentServers"
    private let namesKey = "userNames"

    public init(store: NSUbiquitousKeyValueStore = .default) {
        self.store = store
        store.synchronize()
    }

    public func recentServers() -> [URL] {
        (store.array(forKey: serversKey) as? [String] ?? []).compactMap(URL.init(string:))
    }

    public func lastUserName(for server: URL) -> String? {
        (store.dictionary(forKey: namesKey) as? [String: String])?[StoredSession.key(for: server)]
    }

    public func remember(server: URL, userName: String?) {
        var servers = (store.array(forKey: serversKey) as? [String] ?? []).filter { !Self.same($0, server) }
        servers.insert(server.absoluteString, at: 0)
        store.set(Array(servers.prefix(8)), forKey: serversKey)
        if let userName {
            var names = store.dictionary(forKey: namesKey) as? [String: String] ?? [:]
            names[StoredSession.key(for: server)] = userName
            store.set(names, forKey: namesKey)
        }
        store.synchronize()
    }

    public func forget(server: URL) {
        let servers = (store.array(forKey: serversKey) as? [String] ?? []).filter { !Self.same($0, server) }
        store.set(servers, forKey: serversKey)
        var names = store.dictionary(forKey: namesKey) as? [String: String] ?? [:]
        names[StoredSession.key(for: server)] = nil
        store.set(names, forKey: namesKey)
        store.synchronize()
    }

    /// One server per `StoredSession.key`, so a host's spelling never splits history.
    static func same(_ entry: String, _ server: URL) -> Bool {
        URL(string: entry).map(StoredSession.key(for:)) == StoredSession.key(for: server)
    }
}

public final class MemoryServerHistory: ServerHistory, @unchecked Sendable {
    private let lock = NSLock()
    private var servers: [URL] = []
    private var names: [String: String] = [:]

    public init() {}

    public func recentServers() -> [URL] { lock.withLock { servers } }

    public func lastUserName(for server: URL) -> String? { lock.withLock { names[StoredSession.key(for: server)] } }

    public func remember(server: URL, userName: String?) {
        lock.withLock {
            servers.removeAll { StoredSession.key(for: $0) == StoredSession.key(for: server) }
            servers.insert(server, at: 0)
            if let userName { names[StoredSession.key(for: server)] = userName }
        }
    }

    public func forget(server: URL) {
        lock.withLock {
            servers.removeAll { StoredSession.key(for: $0) == StoredSession.key(for: server) }
            names[StoredSession.key(for: server)] = nil
        }
    }
}

/// A stable per-device identifier. Local only: each device keeps its own.
public enum DeviceIdentifier {
    public static func current(defaults: UserDefaults = .standard) -> String {
        let key = "corrosion.deviceId"
        if let existing = defaults.string(forKey: key) { return existing }
        let fresh = UUID().uuidString.lowercased()
        defaults.set(fresh, forKey: key)
        return fresh
    }
}

/// Small, synced playback preferences.
public struct PlaybackSettings: Codable, Hashable, Sendable {
    public var autoplayNextEpisode = true
    /// Pause autoplay with "Are you still watching?" after a run of untouched episodes. Opt in.
    public var askStillWatching = false
    public var preferredSubtitleLanguage: String?

    public init() {}

    /// Missing keys keep their defaults, so settings saved by older builds still load.
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        autoplayNextEpisode = try c.decodeIfPresent(Bool.self, forKey: .autoplayNextEpisode) ?? true
        askStillWatching = try c.decodeIfPresent(Bool.self, forKey: .askStillWatching) ?? false
        preferredSubtitleLanguage = try c.decodeIfPresent(String.self, forKey: .preferredSubtitleLanguage)
    }

    public static func load(defaults: UserDefaults = .standard) -> PlaybackSettings {
        guard let data = defaults.data(forKey: "corrosion.playback"),
              let settings = try? JSONDecoder().decode(PlaybackSettings.self, from: data) else { return PlaybackSettings() }
        return settings
    }

    public func save(defaults: UserDefaults = .standard) {
        if let data = try? JSONEncoder().encode(self) { defaults.set(data, forKey: "corrosion.playback") }
    }
}
