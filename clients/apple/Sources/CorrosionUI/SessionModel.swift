import CorrosionKit
import Foundation
import Observation
#if canImport(WidgetKit) && os(iOS)
import WidgetKit
#elseif os(tvOS)
import TVServices
#endif

/// Owns the signed-in session and the stores behind it.
@MainActor @Observable
public final class SessionModel {
    public struct Account: Sendable {
        public var client: CorrosionClient
        public var user: User
        public var stored: StoredSession
    }

    public enum State: Sendable {
        case loading
        case signedOut
        case signedIn(Account)
    }

    public private(set) var state: State = .loading
    public var toast: Toast?
    public var settings: PlaybackSettings {
        didSet { settings.save(defaults: defaults) }
    }

    let credentials: CredentialStore
    let history: ServerHistory
    let identity: ClientIdentity
    let transport: Transport
    let defaults: UserDefaults
    /// Injectable defaults suite for widget snapshots (nil uses the App Group on iOS).
    let widgetDefaults: UserDefaults?
    private static let cacheOwnerKey = "corrosion.cache.accountKey"

    public init(credentials: CredentialStore = KeychainCredentialStore(),
                history: ServerHistory = CloudServerHistory(),
                identity: ClientIdentity = .current(),
                transport: Transport = URLSessionTransport(),
                defaults: UserDefaults = .standard,
                widgetDefaults: UserDefaults? = nil) {
        self.credentials = credentials
        self.history = history
        self.identity = identity
        self.transport = transport
        self.defaults = defaults
        self.widgetDefaults = widgetDefaults
        settings = PlaybackSettings.load(defaults: defaults)
    }

    public var account: Account? {
        if case .signedIn(let account) = state { return account }
        return nil
    }

    public var storedSessions: [StoredSession] { credentials.load() }

    public var recentServers: [URL] { history.recentServers() }

    public func client(for server: URL, token: String? = nil) -> CorrosionClient {
        CorrosionClient(baseURL: server, identity: identity, token: token, transport: transport)
    }

    /// Picks the most recent stored session and checks it against the server.
    public func restore() async {
        let sessions = credentials.load()
        let ordered = history.recentServers().compactMap { url in sessions.first { $0.key == StoredSession.key(for: url) } }
            + sessions.filter { s in !history.recentServers().contains { StoredSession.key(for: $0) == s.key } }
        for stored in ordered {
            switch await validate(stored) {
            case .success(let account):
                reconcileSystemCaches(for: account.stored.accountKey)
                state = .signedIn(account)
                return
            case .failure(.unauthorized):
                credentials.remove(key: stored.key)
                clearSystemCaches()
            case .failure:
                // Offline: trust the stored session so the app opens, but still evict any
                // persisted widget/Spotlight caches that belonged to a different account.
                reconcileSystemCaches(for: stored.accountKey)
                let client = self.client(for: stored.serverURL, token: stored.token)
                state = .signedIn(Account(client: client, user: User(id: stored.userId, name: stored.userName), stored: stored))
                toast = Toast("You're offline.")
                return
            }
        }
        clearSystemCaches()
        state = .signedOut
    }

    func validate(_ stored: StoredSession) async -> Result<Account, CorrosionError> {
        let client = self.client(for: stored.serverURL, token: stored.token)
        do {
            let user = try await client.me()
            return .success(Account(client: client, user: user, stored: stored))
        } catch let error as CorrosionError {
            return .failure(error)
        } catch {
            return .failure(.transport(error.localizedDescription))
        }
    }

    public func complete(_ auth: AuthResult, server: URL) {
        let stored = StoredSession(serverURL: server, token: auth.accessToken, userId: auth.user.id, userName: auth.user.name)
        reconcileSystemCaches(for: stored.accountKey)
        do {
            try credentials.save(stored)
        } catch {
            toast = Toast("Signed in, but the session could not be saved.", isError: true)
        }
        history.remember(server: server, userName: auth.user.name)
        state = .signedIn(Account(client: client(for: server, token: auth.accessToken), user: auth.user, stored: stored))
    }

    public func switchTo(_ stored: StoredSession) async {
        clearSystemCaches()
        state = .loading
        switch await validate(stored) {
        case .success(let account):
            defaults.set(account.stored.accountKey, forKey: Self.cacheOwnerKey)
            history.remember(server: stored.serverURL, userName: stored.userName)
            state = .signedIn(account)
        case .failure(let error):
            if error == .unauthorized { credentials.remove(key: stored.key) }
            toast = Toast(error.message, isError: true)
            state = .signedOut
        }
    }

    /// The person signs out: drop this server's Keychain session and its synced iCloud hints.
    public func signOut() {
        if let account {
            credentials.remove(key: account.stored.key)
            history.forget(server: account.stored.serverURL)
        }
        clearSystemCaches()
        state = .signedOut
    }

    /// The server ended the session: drop the token, keep the server for the next sign-in.
    func endSession() {
        if let account {
            credentials.remove(key: account.stored.key)
        }
        clearSystemCaches()
        state = .signedOut
    }

    /// Reconciles persisted widget/Spotlight cache ownership across cold launches and account switches.
    private func reconcileSystemCaches(for accountKey: String) {
        let previousOwner = defaults.string(forKey: Self.cacheOwnerKey)
        if previousOwner != accountKey {
            clearSystemCaches()
            defaults.set(accountKey, forKey: Self.cacheOwnerKey)
        }
    }

    #if os(iOS)
    @ObservationIgnored private lazy var widgetArt = widgetDefaults == nil
        ? WidgetArtwork.directory.map { WidgetArtworkCache(directory: $0) } : nil

    func refreshWidgetArtwork() {
        guard let account, let widgetArt else { return }
        widgetArt.update(client: account.client, accountKey: account.stored.accountKey,
                         recent: RecentlyAddedStore.load(), next: UpNextSnapshotStore.load().items) {
            WidgetCenter.shared.reloadAllTimelines()
        }
    }
    #endif

    func refreshRecentlyAdded() async {
        guard let current = account else { return }
        do {
            let entries = try await current.client.recentlyAdded(accountKey: current.stored.accountKey)
            guard !Task.isCancelled, current.client === account?.client else { return }
            RecentlyAddedStore.save(entries, defaults: widgetDefaults)
            #if os(tvOS)
            TVTopShelfContentProvider.topShelfContentDidChange()
            #elseif os(iOS)
            WidgetCenter.shared.reloadTimelines(ofKind: RecentlyAddedStore.widgetKind)
            refreshWidgetArtwork()
            #endif
        } catch {
            if !Task.isCancelled, current.client === account?.client, error as? CorrosionError == .unauthorized {
                endSession()
            }
        }
    }

    /// Clears system-visible caches (WidgetKit snapshot and Spotlight index) so no previous
    /// profile's titles ever leak across account transitions or parental rating caps.
    private func clearSystemCaches() {
        defaults.removeObject(forKey: Self.cacheOwnerKey)
        UpNextSnapshotStore.clear(defaults: widgetDefaults)
        RecentlyAddedStore.clear(defaults: widgetDefaults)
        SpotlightIndexer.clear()
        #if canImport(WidgetKit) && os(iOS)
        widgetArt?.clear()
        WidgetCenter.shared.reloadAllTimelines()
        #elseif os(tvOS)
        TVTopShelfContentProvider.topShelfContentDidChange()
        #endif
    }

    /// Routes one failure: 401 ends the session, everything else is a toast.
    public func report(_ error: Error) {
        if let error = error as? CorrosionError {
            if error == .unauthorized {
                endSession()
                toast = Toast("Your session ended. Sign in again.", isError: true)
            } else {
                toast = Toast(error.message, isError: true)
            }
        } else if !(error is CancellationError) {
            toast = Toast(error.localizedDescription, isError: true)
        }
    }
}

public extension ClientIdentity {
    /// This device: platform client name, the user-facing device name, a stable id and the bundle version.
    @MainActor
    static func current(defaults: UserDefaults = .standard) -> ClientIdentity {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev"
        return ClientIdentity(clientName: platformClientName, deviceName: localDeviceName, deviceId: DeviceIdentifier.current(defaults: defaults), version: version)
    }

    @MainActor
    static var localDeviceName: String {
        #if os(macOS)
        return Host.current().localizedName ?? "Mac"
        #else
        return UIDevice.current.name
        #endif
    }
}

#if !os(macOS)
import UIKit
#endif
