import CorrosionKit
import SwiftUI

/// Detected server capabilities from `GET /System/Info/Public` and `GET /QuickConnect/Enabled`.
struct ServerProbe: Equatable, Sendable {
    var serverName: String
    var isCorrosion: Bool
    var quickConnectEnabled: Bool
    var nativePasskeyApple: Bool
}

/// Two-step server-aware sign-in:
/// 1. Enter server URL → Continue → probe `/System/Info/Public` & `/QuickConnect/Enabled`.
/// 2. Corrosion shows Passkey (native in-app with web-sheet fallback), Quick Connect, and App Password;
///    Jellyfin shows Username + Password (with OS password manager autofill) and Quick Connect if enabled.
@MainActor @Observable
final class SignInModel {
    enum Phase: Equatable {
        case idle
        case probing
        case waiting(code: String)
        case busy
    }

    var serverText = ""
    var username = ""
    var password = ""
    var phase: Phase = .idle {
        didSet { if phase == .idle { viaPasskey = false } }
    }
    var error: String?
    /// The code is being approved with a passkey in this device's browser sheet.
    private(set) var viaPasskey = false
    /// Set once the user advances past Step 1 (server URL).
    var server: URL?
    var probe: ServerProbe?

    private let session: SessionModel
    private let pollInterval: Duration
    private let passkeyPerformer: (any PasskeyPerformer)?
    private var polling: Task<Void, Never>?

    init(session: SessionModel, pollInterval: Duration = .seconds(2), passkeyPerformer: (any PasskeyPerformer)? = nil) {
        self.session = session
        self.pollInterval = pollInterval
        #if os(iOS) || os(macOS)
        self.passkeyPerformer = passkeyPerformer ?? ApplePasskeyPerformer()
        #else
        self.passkeyPerformer = passkeyPerformer
        #endif
        if let recent = session.recentServers.first {
            serverText = recent.absoluteString
            username = session.history.lastUserName(for: recent) ?? ""
        }
    }

    var canContinue: Bool { phase == .idle && !serverText.trimmingCharacters(in: .whitespaces).isEmpty }
    var canStart: Bool { phase == .idle && (server != nil || !serverText.trimmingCharacters(in: .whitespaces).isEmpty) }
    var isJellyfin: Bool { probe.map { !$0.isCorrosion } ?? false }

    /// The approval page for the browser sheet, while a Corrosion passkey web-sheet sign-in waits.
    var passkeyURL: URL? {
        guard viaPasskey, !isJellyfin, case .waiting(let code) = phase, let server else { return nil }
        return session.client(for: server).approvalURL(code: code)
    }

    /// Step 1 → Step 2: probe `/System/Info/Public` and `/QuickConnect/Enabled`.
    func continueToAuth() {
        polling?.cancel()
        polling = Task { [weak self] in
            await self?.probeServer()
        }
    }

    func probeServer() async {
        guard case .success(let url) = ServerAddress.parse(serverText) else {
            error = CorrosionError.invalidURL.message
            return
        }
        error = nil
        phase = .probing
        let client = session.client(for: url)
        do {
            async let infoCall = client.publicInfo()
            async let qcCall = try? client.quickConnectEnabled()
            let info = try await infoCall
            let qc = await qcCall ?? info.isCorrosion
            server = url
            probe = ServerProbe(
                serverName: info.serverName.isEmpty ? (info.isCorrosion ? "Corrosion" : "Jellyfin") : info.serverName,
                isCorrosion: info.isCorrosion,
                quickConnectEnabled: qc,
                nativePasskeyApple: info.nativePasskeyApple ?? false
            )
            if username.isEmpty {
                username = session.history.lastUserName(for: url) ?? ""
            }
            phase = .idle
        } catch is CancellationError {
            phase = .idle
        } catch {
            phase = .idle
            self.error = (error as? CorrosionError)?.message ?? "Couldn't reach the server."
        }
    }

    /// Step 2 → Step 1.
    func changeServer() {
        cancel()
        server = nil
        probe = nil
        password = ""
        error = nil
    }

    /// Corrosion Passkey sign-in on iOS/macOS: tries native in-app WebAuthn when the server
    /// advertises Apple Associated Domains (`NativePasskeyApple`), falling back cleanly to the
    /// `ASWebAuthenticationSession` web sheet if native passkeys aren't associated or configured.
    func signInWithPasskey(username: String? = nil) {
        guard let url = resolvedServerURL() else {
            error = CorrosionError.invalidURL.message
            return
        }
        if url.scheme?.lowercased() != "https" {
            error = "Passkeys need an https:// server address. Connect with a code instead."
            return
        }
        guard probe?.nativePasskeyApple == true, let performer = passkeyPerformer else {
            startQuickConnect(viaPasskey: true)
            return
        }
        error = nil
        server = url
        phase = .busy
        polling?.cancel()
        polling = Task { [weak self] in
            guard let self else { return }
            let client = session.client(for: url)
            let cleanUser = username?.trimmingCharacters(in: .whitespacesAndNewlines)
            let requestedUser = cleanUser?.isEmpty == false ? cleanUser : nil
            do {
                let start = try await client.passkeyLoginStart(username: requestedUser)
                switch await performer.assert(start: start) {
                case .assertion(let payload):
                    let auth = try await client.passkeyLoginFinish(payload)
                    session.complete(auth, server: url)
                    phase = .idle
                case .canceled:
                    phase = .idle
                case .unavailable:
                    // App not signed with webcredentials:<host> — fall back to the browser sheet.
                    phase = .idle
                    startQuickConnect(viaPasskey: true)
                }
            } catch is CancellationError {
                phase = .idle
            } catch {
                phase = .idle
                self.error = (error as? CorrosionError)?.message ?? "Couldn't sign in with a passkey."
            }
        }
    }

    func startQuickConnect(viaPasskey: Bool = false) {
        guard let url = resolvedServerURL() else {
            error = CorrosionError.invalidURL.message
            return
        }
        if viaPasskey, url.scheme?.lowercased() != "https" {
            error = "Passkeys need an https:// server address. Connect with a code instead."
            return
        }
        error = nil
        server = url
        self.viaPasskey = viaPasskey
        phase = .busy
        polling?.cancel()
        polling = Task { [weak self] in
            guard let self else { return }
            let client = session.client(for: url)
            do {
                let start = try await client.quickConnectInitiate()
                phase = .waiting(code: start.code)
                while !Task.isCancelled {
                    try await Task.sleep(for: pollInterval)
                    if try await client.quickConnectStatus(secret: start.secret).authenticated {
                        let auth = try await client.authenticateWithQuickConnect(secret: start.secret)
                        session.complete(auth, server: url)
                        phase = .idle
                        return
                    }
                }
            } catch is CancellationError {
                phase = .idle
            } catch CorrosionError.notFound {
                // The server forgets a secret after its window; the person starts over.
                phase = .idle
                self.error = "That code expired. Start again."
            } catch CorrosionError.unauthorized, CorrosionError.forbidden {
                phase = .idle
                self.error = isJellyfin
                    ? "Quick Connect isn't enabled on this server. Sign in with your password instead."
                    : CorrosionError.unauthorized.message
            } catch {
                phase = .idle
                self.error = (error as? CorrosionError)?.message ?? "Couldn't reach the server."
            }
        }
    }

    func cancel() {
        polling?.cancel()
        polling = nil
        phase = .idle
    }

    func signInWithPassword() {
        guard let url = resolvedServerURL() else {
            error = CorrosionError.invalidURL.message
            return
        }
        let trimmedUser = username.trimmingCharacters(in: .whitespaces)
        guard !trimmedUser.isEmpty else { return }
        if !isJellyfin, password.isEmpty { return }
        error = nil
        phase = .busy
        Task {
            do {
                let auth = try await session.client(for: url).authenticateByName(username: trimmedUser, password: password)
                session.complete(auth, server: url)
                password = ""
            } catch {
                self.error = (error as? CorrosionError).map {
                    if $0 == .unauthorized {
                        return isJellyfin ? "That user name or password didn't match." : "That name or app password didn't match."
                    }
                    return $0.message
                } ?? "Couldn't reach the server."
            }
            phase = .idle
        }
    }

    private func resolvedServerURL() -> URL? {
        if let server { return server }
        if case .success(let url) = ServerAddress.parse(serverText) { return url }
        return nil
    }
}

struct SignInView: View {
    @Environment(SessionModel.self) private var session
    @State private var model: SignInModel
    @State private var showAppPassword = false
    #if os(iOS) || os(macOS)
    @State private var browser = BrowserApproval()
    #endif

    init(session: SessionModel) {
        _model = State(initialValue: SignInModel(session: session))
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 28) {
                header
                if case .waiting(let code) = model.phase, let server = model.server {
                    codeCard(code: code, server: server)
                } else if let server = model.server, let probe = model.probe {
                    authStep(server: server, probe: probe)
                } else {
                    serverStep
                }
                if let error = model.error {
                    Text(error).themeFont(Theme.body, relativeTo: .body).foregroundStyle(Theme.text).multilineTextAlignment(.center)
                }
                if model.server == nil {
                    storedSessions
                }
            }
            .frame(maxWidth: sheetWidth)
            .padding(.horizontal, Theme.safeInset)
            .padding(.vertical, Theme.sectionGap)
            .frame(maxWidth: .infinity)
        }
        .background(Theme.canvas.ignoresSafeArea())
        .haptic(.error, trigger: model.error)
        #if os(iOS) || os(macOS)
        .onChange(of: model.passkeyURL) { _, url in
            // Closing the sheet keeps the code on screen, so another device can still approve it.
            if let url { browser.open(url) {} } else { browser.cancel() }
        }
        .onDisappear {
            browser.cancel()
            model.cancel()
        }
        #else
        .onDisappear { model.cancel() }
        #endif
    }

    private var sheetWidth: CGFloat {
        #if os(tvOS)
        900
        #else
        440
        #endif
    }

    private var header: some View {
        VStack(spacing: 10) {
            Image(systemName: "play.square.fill").font(.system(size: 64)).foregroundStyle(Theme.accent)
                .accessibilityHidden(true)
            Text(model.probe?.serverName ?? "Corrosion")
                .themeFont(Theme.heroTitle * 0.6, weight: .bold, relativeTo: .title).foregroundStyle(Theme.text)
            if let server = model.server {
                Text(server.host ?? server.absoluteString)
                    .themeFont(Theme.body, relativeTo: .body).foregroundStyle(Theme.text2)
            } else {
                Text("Sign in to your home cinema").themeFont(Theme.body, relativeTo: .body).foregroundStyle(Theme.text2)
            }
        }
    }

    /// Step 1: pick or type a server address, then probe it.
    private var serverStep: some View {
        VStack(spacing: 16) {
            TextField("Server, like tv.example.com", text: $model.serverText)
                .textFieldStyle(.plain)
                .font(.system(size: Theme.body + 2))
                .padding(.horizontal, 18).frame(minHeight: fieldHeight)
                .glass(RoundedRectangle(cornerRadius: 14))
                .textContentType(.URL)
                .autocorrectionDisabled()
                #if !os(macOS)
                .keyboardType(.URL)
                .textInputAutocapitalization(.never)
                #endif
                .onSubmit { model.continueToAuth() }
            if !session.recentServers.isEmpty, model.phase == .idle {
                recentServers
            }
            Button {
                model.continueToAuth()
            } label: {
                if model.phase == .probing {
                    ProgressView().tint(Theme.canvas).frame(maxWidth: .infinity)
                } else {
                    Label("Continue", systemImage: "arrow.right").frame(maxWidth: .infinity)
                }
            }
            .playPillStyle()
            .disabled(!model.canContinue)
        }
    }

    /// Step 2: tailored sign-in options for the detected server.
    @ViewBuilder
    private func authStep(server: URL, probe: ServerProbe) -> some View {
        VStack(spacing: 16) {
            if probe.isCorrosion {
                corrosionAuth
            } else {
                jellyfinAuth(probe: probe)
            }
            Button {
                showAppPassword = false
                model.changeServer()
            } label: {
                Label("Change server", systemImage: "chevron.left").frame(maxWidth: .infinity)
            }
            .glassPillStyle()
            .disabled(model.phase == .busy)
        }
    }

    private var corrosionAuth: some View {
        VStack(spacing: 16) {
            #if os(iOS) || os(macOS)
            Button {
                model.signInWithPasskey()
            } label: {
                Label("Sign in with Passkey", systemImage: "person.badge.key.fill").frame(maxWidth: .infinity)
            }
            .playPillStyle()
            .disabled(!model.canStart)
            Button {
                model.startQuickConnect()
            } label: {
                Label("Connect with a code", systemImage: "tv").frame(maxWidth: .infinity)
            }
            .glassPillStyle()
            .disabled(!model.canStart)
            #else
            Button {
                model.startQuickConnect()
            } label: {
                Label("Connect with a code", systemImage: "tv").frame(maxWidth: .infinity)
            }
            .playPillStyle()
            .disabled(!model.canStart)
            #endif
            Button {
                withAnimation { showAppPassword.toggle() }
            } label: {
                Label("Use an app password", systemImage: "key").frame(maxWidth: .infinity)
            }
            .glassPillStyle()
            if showAppPassword {
                passwordFields(placeholder: "App password (XXXX-XXXX-XXXX-XXXX)", primary: false,
                               footnote: "Create one on the web under Connect a TV → App Password.")
                    .padding(.top, 4)
                    .transition(.opacity.combined(with: .move(edge: .top)))
                #if os(iOS) || os(macOS)
                if model.probe?.nativePasskeyApple == true,
                   !model.username.trimmingCharacters(in: .whitespaces).isEmpty {
                    Button {
                        model.signInWithPasskey(username: model.username)
                    } label: {
                        Label("Sign in with passkey for \(model.username.trimmingCharacters(in: .whitespaces))", systemImage: "person.badge.key.fill")
                            .frame(maxWidth: .infinity)
                    }
                    .glassPillStyle()
                    .disabled(model.phase != .idle)
                }
                #endif
            }
        }
    }

    private func jellyfinAuth(probe: ServerProbe) -> some View {
        VStack(spacing: 16) {
            passwordFields(placeholder: "Password", primary: true, footnote: nil)
            if probe.quickConnectEnabled {
                Button {
                    model.startQuickConnect()
                } label: {
                    Label("Connect with a code", systemImage: "tv").frame(maxWidth: .infinity)
                }
                .glassPillStyle()
                .disabled(!model.canStart)
            }
        }
    }

    private func passwordFields(placeholder: String, primary: Bool, footnote: String?) -> some View {
        VStack(spacing: 12) {
            TextField("User name", text: $model.username)
                .textContentType(.username)
                .autocorrectionDisabled()
                #if !os(macOS)
                .textInputAutocapitalization(.never)
                #endif
                .textFieldStyle(.plain).padding(.horizontal, 18).frame(minHeight: fieldHeight).glass(RoundedRectangle(cornerRadius: 14))
            SecureField(placeholder, text: $model.password)
                .textContentType(.password)
                .textFieldStyle(.plain).padding(.horizontal, 18).frame(minHeight: fieldHeight).glass(RoundedRectangle(cornerRadius: 14))
                .onSubmit { model.signInWithPassword() }
            let submit = Button { model.signInWithPassword() } label: {
                Label(model.phase == .busy ? "Signing in…" : "Sign in", systemImage: "key.fill").frame(maxWidth: .infinity)
            }
            .disabled(model.phase != .idle || model.username.trimmingCharacters(in: .whitespaces).isEmpty || (!model.isJellyfin && model.password.isEmpty))
            if primary {
                submit.playPillStyle()
            } else {
                submit.glassPillStyle()
            }
            if let footnote {
                Text(footnote)
                    .font(.system(size: Theme.caption)).foregroundStyle(Theme.text3).multilineTextAlignment(.center)
            }
        }
    }

    private var fieldHeight: CGFloat {
        #if os(tvOS)
        66
        #else
        48
        #endif
    }

    private var recentServers: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(session.recentServers, id: \.self) { url in
                    Button {
                        model.serverText = url.absoluteString
                        model.username = session.history.lastUserName(for: url) ?? ""
                        model.continueToAuth()
                    } label: {
                        Label(url.host ?? url.absoluteString, systemImage: "server.rack")
                    }
                    .glassPillStyle()
                    .themeFont(Theme.caption, relativeTo: .caption)
                }
            }
        }
        .scrollIndicators(.hidden)
    }

    private func codeCard(code: String, server: URL) -> some View {
        let address = session.client(for: server).connectAddress
        return VStack(spacing: 20) {
            Text(code.map(String.init).joined(separator: " "))
                .font(.system(size: Theme.codeSize, weight: .semibold, design: .monospaced))
                .foregroundStyle(Theme.text)
                .accessibilityLabel("Code \(code.map(String.init).joined(separator: " "))")
            VStack(spacing: 6) {
                if model.isJellyfin {
                    Text("On another device, open Jellyfin → Quick Connect and enter this code.")
                        .foregroundStyle(Theme.text2)
                } else {
                    Text("On your phone, open").foregroundStyle(Theme.text2)
                    Text(address).font(.system(size: Theme.body + 1, weight: .semibold, design: .monospaced)).foregroundStyle(Theme.text)
                    Text("and enter this code.").foregroundStyle(Theme.text2)
                }
            }
            .font(.system(size: Theme.body))
            .multilineTextAlignment(.center)
            ProgressView().tint(Theme.text2).accessibilityLabel("Waiting for approval")
            #if os(iOS) || os(macOS)
            if let url = model.passkeyURL {
                Button { browser.open(url) {} } label: { Label("Sign in with Passkey", systemImage: "person.badge.key.fill") }
                    .playPillStyle()
            }
            #endif
            Button { model.cancel() } label: { Label("Cancel", systemImage: "xmark") }.glassPillStyle()
        }
        .padding(28)
        .frame(maxWidth: .infinity)
        .glass(RoundedRectangle(cornerRadius: 24))
    }

    @ViewBuilder
    private var storedSessions: some View {
        let sessions = session.storedSessions
        if !sessions.isEmpty, model.phase == .idle {
            VStack(alignment: .leading, spacing: 10) {
                Text("Signed in on this account").font(.system(size: Theme.caption, weight: .semibold)).foregroundStyle(Theme.text3)
                ForEach(sessions, id: \.key) { stored in
                    Button {
                        Task { await session.switchTo(stored) }
                    } label: {
                        HStack {
                            Image(systemName: "person.crop.circle").foregroundStyle(Theme.text2)
                            VStack(alignment: .leading) {
                                Text(stored.userName).foregroundStyle(Theme.text)
                                Text(stored.serverURL.host ?? "").font(.system(size: Theme.caption)).foregroundStyle(Theme.text3)
                            }
                            Spacer()
                            Image(systemName: "chevron.right").foregroundStyle(Theme.text3)
                        }
                        .padding(14)
                        .glass(RoundedRectangle(cornerRadius: 14))
                    }
                    .cardStyle()
                }
            }
            .padding(.top, 8)
        }
    }
}
