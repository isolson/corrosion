import CorrosionKit
import SwiftUI

struct SettingsView: View {
    /// The same addresses go in the App Store listing.
    private static let privacyURL = URL(string: "https://github.com/isolson/corrosion/blob/main/PRIVACY.md")!
    private static let supportURL = URL(string: "https://github.com/isolson/corrosion/blob/main/SUPPORT.md")!

    var account: SessionModel.Account
    @Environment(\.openURL) private var openURL
    @Environment(SessionModel.self) private var session
    #if os(macOS)
    @Environment(\.couch) private var remote
    @AppStorage("couchMode") private var couchMode = false
    @AppStorage("trackpadVolume") private var trackpadVolume = false
    #endif
    @State private var refreshing = false

    private let languages: [(String?, String)] = [(nil, "Off"), ("eng", "English"), ("spa", "Spanish"), ("fra", "French"), ("deu", "German"), ("por", "Portuguese"), ("jpn", "Japanese")]

    #if os(macOS)
    private func remoteToggle(_ title: String, _ value: Binding<Bool>) -> some View {
        Button { value.wrappedValue.toggle() } label: {
            Label(title, systemImage: value.wrappedValue ? "checkmark.square.fill" : "square")
        }
    }
    #endif

    /// Apple TV has no browser, so it shows the address to open on another device.
    @ViewBuilder
    private func webPage(_ title: String, _ url: URL, systemImage: String) -> some View {
        #if os(tvOS)
        LabeledContent(title, value: url.absoluteString.replacingOccurrences(of: "https://", with: "")).readOnlyRow()
        #else
        Button { openURL(url) } label: { Label(title, systemImage: systemImage) }
        #endif
    }

    var body: some View {
        @Bindable var session = session
        NavigationStack {
            Form {
                #if os(macOS)
                Section("Trackpad") {
                    remoteToggle("Couch Mode outside fullscreen", $couchMode)
                    remoteToggle("Two-finger volume in Corrosion", $trackpadVolume)
                    if !trackpadVolume, let status = remote?.externalTVStatus {
                        LabeledContent("TV", value: status.label).readOnlyRow()
                        Button { remote?.requestTVWake() } label: { Label("Wake TV", systemImage: "tv") }
                        Button { remote?.requestTVStandby() } label: { Label("TV standby", systemImage: "moon") }
                    }
                }
                #endif
                Section("Account") {
                    LabeledContent("Signed in as", value: account.user.name).readOnlyRow()
                    LabeledContent("Server", value: account.client.host).readOnlyRow()
                    if session.storedSessions.count > 1 {
                        ForEach(session.storedSessions.filter { $0.key != account.stored.key }, id: \.key) { stored in
                            Button {
                                Task { await session.switchTo(stored) }
                            } label: {
                                Label("Switch to \(stored.userName) on \(stored.serverURL.host ?? "")", systemImage: "person.2")
                            }
                        }
                    }
                    Button(role: .destructive) { session.signOut() } label: { Label("Sign out", systemImage: "rectangle.portrait.and.arrow.right") }
                }
                Section("Playback") {
                    #if os(macOS)
                    remoteToggle("Play next episode automatically", $session.settings.autoplayNextEpisode)
                    remoteToggle("Ask if I'm still watching", $session.settings.askStillWatching)
                        .disabled(!session.settings.autoplayNextEpisode)
                    Button {
                        let current = languages.firstIndex { $0.0 == session.settings.preferredSubtitleLanguage } ?? 0
                        session.settings.preferredSubtitleLanguage = languages[(current + 1) % languages.count].0
                    } label: {
                        Text("Subtitles · " + (languages.first { $0.0 == session.settings.preferredSubtitleLanguage }?.1 ?? "Off"))
                    }
                    #else
                    Toggle("Play next episode automatically", isOn: $session.settings.autoplayNextEpisode)
                    Toggle("Ask if I'm still watching", isOn: $session.settings.askStillWatching)
                        .disabled(!session.settings.autoplayNextEpisode)
                    Picker("Subtitles", selection: $session.settings.preferredSubtitleLanguage) {
                        ForEach(languages, id: \.0) { code, name in
                            Text(name).tag(code)
                        }
                    }
                    #endif
                }
                Section("Connect another TV") {
                    Text("On the TV, choose Connect with a code. On your phone, open \(account.client.connectAddress) and enter it.")
                        .foregroundStyle(Theme.text2)
                        .readOnlyRow()
                }
                if account.user.policy.isAdministrator {
                    Section("Server") {
                        Button {
                            refreshing = true
                            Task {
                                do {
                                    try await account.client.refreshLibrary()
                                    session.toast = Toast("Library refreshed.")
                                } catch {
                                    session.report(error)
                                }
                                refreshing = false
                            }
                        } label: {
                            Label("Refresh library", systemImage: "arrow.clockwise")
                        }
                        .disabled(refreshing)
                        if account.user.policy.enableLiveTvAccess {
                            // The big-screen guide has no admin controls; channels refresh here.
                            Button {
                                refreshing = true
                                Task {
                                    do {
                                        try await account.client.refreshLiveTv()
                                        NotificationCenter.default.post(name: LiveModel.channelsRefreshed, object: nil)
                                        session.toast = Toast("Channels refreshed.")
                                    } catch {
                                        session.report(error)
                                    }
                                    refreshing = false
                                }
                            } label: {
                                Label("Refresh channels", systemImage: "antenna.radiowaves.left.and.right")
                            }
                            .disabled(refreshing)
                        }
                    }
                }
                Section("About") {
                    LabeledContent("Corrosion", value: session.identity.version).readOnlyRow()
                    LabeledContent("This device", value: session.identity.deviceName).readOnlyRow()
                    webPage("Privacy Policy", Self.privacyURL, systemImage: "hand.raised")
                    webPage("Support", Self.supportURL, systemImage: "questionmark.circle")
                }
            }
            #if os(macOS)
            .remoteStyle(CardButtonStyle())
            .onAppear { remote?.queryTVPower() }
            .onChange(of: trackpadVolume) { _, inApp in
                if inApp {
                    remote?.externalTVStatus = nil
                } else {
                    remote?.queryTVPower()
                }
            }
            #endif
            #if !os(tvOS)
            .formStyle(.grouped)
            .scrollContentBackground(.hidden)
            #endif
            .background(Theme.canvas.ignoresSafeArea())
            .navigationTitle("Settings")
        }
    }
}

private extension View {
    /// tvOS scrolls a form only to a focused row; a read-only row must take focus or the rows below it stay out of reach.
    @ViewBuilder
    func readOnlyRow() -> some View {
        #if os(tvOS)
        focusable()
        #else
        self
        #endif
    }
}
