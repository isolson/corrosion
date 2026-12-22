#if os(iOS) || os(macOS)
import AuthenticationServices
#if os(iOS)
import UIKit
#else
import AppKit
#endif

/// Opens the server's approval page in a system browser sheet that shares the device's
/// passkeys and browser sign-in. The page approves this device's Quick Connect code;
/// the app signs in through its own polling, so no token passes through a URL.
@MainActor
final class BrowserApproval: NSObject, ASWebAuthenticationPresentationContextProviding {
    private var session: ASWebAuthenticationSession?

    /// Shows `url`. `closed` runs once when the sheet closes for any reason.
    func open(_ url: URL, closed: @escaping @MainActor () -> Void) {
        cancel()
        let sheet = ASWebAuthenticationSession(url: url, callback: .customScheme("corrosion")) { _, _ in
            Task { @MainActor in closed() }
        }
        sheet.presentationContextProvider = self
        // Share the browser's cookies, so an existing web sign-in skips the passkey prompt.
        sheet.prefersEphemeralWebBrowserSession = false
        session = sheet
        if !sheet.start() {
            session = nil
            closed()
        }
    }

    func cancel() {
        session?.cancel()
        session = nil
    }

    nonisolated func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated {
            #if os(iOS)
            let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            if let key = scenes.flatMap(\.windows).first(where: \.isKeyWindow) { return key }
            return ASPresentationAnchor(windowScene: scenes[0])
            #else
            return NSApplication.shared.keyWindow ?? NSApplication.shared.windows.first ?? ASPresentationAnchor()
            #endif
        }
    }
}
#endif
