import CorrosionKit
import SwiftUI

/// Quick Connect first; app password behind one disclosure.
@MainActor @Observable
final class SignInModel {
    enum Phase: Equatable {
        case idle
        case waiting(code: String)
        case busy
    }

    var serverText = ""
    var username = ""
    var password = ""
    var phase: Phase = .idle
    var error: String?
    var server: URL?

    private let session: SessionModel
    private let pollInterval: Duration
    private var polling: Task<Void, Never>?

    init(session: SessionModel, pollInterval: Duration = .seconds(2)) {
        self.session = session
        self.pollInterval = pollInterval
        if let recent = session.recentServers.first {
            serverText = recent.absoluteString
            username = session.history.lastUserName(for: recent) ?? ""
        }
    }

    var canStart: Bool { phase == .idle && !serverText.trimmingCharacters(in: .whitespaces).isEmpty }

    func startQuickConnect() {
        guard case .success(let url) = ServerAddress.parse(serverText) else {
            error = CorrosionError.invalidURL.message
            return
        }
        error = nil
        server = url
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
        guard case .success(let url) = ServerAddress.parse(serverText) else {
            error = CorrosionError.invalidURL.message
            return
        }
        guard !username.isEmpty, !password.isEmpty else { return }
        error = nil
        phase = .busy
        Task {
            do {
                let auth = try await session.client(for: url).authenticateByName(username: username, password: password)
                session.complete(auth, server: url)
            } catch {
                self.error = (error as? CorrosionError).map { $0 == .unauthorized ? "That name or app password didn't match." : $0.message } ?? "Couldn't reach the server."
            }
            phase = .idle
        }
    }
}

struct SignInView: View {
    @Environment(SessionModel.self) private var session
    @State private var model: SignInModel
    @State private var showPassword = false

    init(session: SessionModel) {
        _model = State(initialValue: SignInModel(session: session))
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 28) {
                header
                if case .waiting(let code) = model.phase, let server = model.server {
                    codeCard(code: code, address: session.client(for: server).connectAddress)
                } else {
                    form
                }
                if let error = model.error {
                    Text(error).font(.system(size: Theme.body)).foregroundStyle(Theme.accent).multilineTextAlignment(.center)
                }
                storedSessions
            }
            .frame(maxWidth: sheetWidth)
            .padding(.horizontal, Theme.safeInset)
            .padding(.vertical, Theme.sectionGap)
            .frame(maxWidth: .infinity)
        }
        .background(Theme.canvas.ignoresSafeArea())
        .onDisappear { model.cancel() }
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
            Text("Corrosion").font(Theme.display(Theme.heroTitle * 0.6)).foregroundStyle(Theme.text)
            Text("Sign in to your home cinema").font(.system(size: Theme.body)).foregroundStyle(Theme.text2)
        }
    }

    private var form: some View {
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
                .onSubmit { model.startQuickConnect() }
            if !model.serverText.isEmpty, model.phase == .idle, session.recentServers.count > 1 {
                recentServers
            }
            Button {
                model.startQuickConnect()
            } label: {
                Label("Connect with a code", systemImage: "tv").frame(maxWidth: .infinity)
            }
            .playPillStyle()
            .disabled(!model.canStart)
            Button {
                withAnimation { showPassword.toggle() }
            } label: {
                Label("Use an app password", systemImage: "key")
                    .frame(maxWidth: .infinity)
            }
            .glassPillStyle()
            if showPassword {
                VStack(spacing: 12) {
                    TextField("User name", text: $model.username)
                        .textContentType(.username).autocorrectionDisabled()
                        .textFieldStyle(.plain).padding(.horizontal, 18).frame(minHeight: fieldHeight).glass(RoundedRectangle(cornerRadius: 14))
                    SecureField("App password (XXXX-XXXX-XXXX-XXXX)", text: $model.password)
                        .textContentType(.password)
                        .textFieldStyle(.plain).padding(.horizontal, 18).frame(minHeight: fieldHeight).glass(RoundedRectangle(cornerRadius: 14))
                        .onSubmit { model.signInWithPassword() }
                    Button { model.signInWithPassword() } label: { Label("Sign in", systemImage: "key.fill") }
                        .glassPillStyle()
                        .disabled(model.phase != .idle || model.username.isEmpty || model.password.isEmpty)
                        .frame(maxWidth: .infinity)
                    Text("Create one on the web under Connect a TV → App Password.")
                        .font(.system(size: Theme.caption)).foregroundStyle(Theme.text3).multilineTextAlignment(.center)
                }
                .padding(.top, 4)
                .transition(.opacity.combined(with: .move(edge: .top)))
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
                    Button(url.host ?? url.absoluteString) {
                        model.serverText = url.absoluteString
                        model.username = session.history.lastUserName(for: url) ?? ""
                    }
                    .glassPillStyle()
                    .font(.system(size: Theme.caption))
                }
            }
        }
        .scrollIndicators(.hidden)
    }

    private func codeCard(code: String, address: String) -> some View {
        VStack(spacing: 20) {
            Text(code.map(String.init).joined(separator: " "))
                .font(.system(size: Theme.codeSize, weight: .semibold, design: .monospaced))
                .foregroundStyle(Theme.text)
                .accessibilityLabel("Code \(code.map(String.init).joined(separator: " "))")
            VStack(spacing: 6) {
                Text("On your phone, open").foregroundStyle(Theme.text2)
                Text(address).font(.system(size: Theme.body + 1, weight: .semibold, design: .monospaced)).foregroundStyle(Theme.text)
                Text("and enter this code.").foregroundStyle(Theme.text2)
            }
            .font(.system(size: Theme.body))
            .multilineTextAlignment(.center)
            ProgressView().tint(Theme.text2).accessibilityLabel("Waiting for approval")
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
