import CorrosionKit
import Foundation

/// Outcome of a native in-app passkey assertion attempt.
enum NativePasskeyOutcome: Equatable, Sendable {
    /// OS passkey assertion succeeded and is ready to post to `/auth/passkey/finish`.
    case assertion(PasskeyAssertion)
    /// The person dismissed the system passkey sheet.
    case canceled
    /// Native passkeys cannot run for this server (e.g. domain not in Associated Domains);
    /// callers should fall back to the `ASWebAuthenticationSession` web sheet.
    case unavailable
}

@MainActor
protocol PasskeyPerformer {
    func assert(start: PasskeyLoginStart) async -> NativePasskeyOutcome
}

#if os(iOS) || os(macOS)
import AuthenticationServices
#if os(iOS)
import UIKit
#else
import AppKit
#endif

/// Runs a native WebAuthn assertion via `ASAuthorizationPlatformPublicKeyCredentialProvider`
/// (Face ID, Touch ID, Apple Passwords, 1Password, Bitwarden). Requires the server's
/// `/.well-known/apple-app-site-association` and a matching `webcredentials:<host>` entitlement;
/// returns `.unavailable` when the OS rejects the domain association so SignInView can fall back.
@MainActor
final class ApplePasskeyPerformer: NSObject, PasskeyPerformer, ASAuthorizationControllerDelegate, ASAuthorizationControllerPresentationContextProviding {
    private var continuation: CheckedContinuation<NativePasskeyOutcome, Never>?
    private var activeFlow: String?
    private var controller: ASAuthorizationController?
    private var resolvedAnchor: ASPresentationAnchor?

    func assert(start: PasskeyLoginStart) async -> NativePasskeyOutcome {
        guard let challenge = Data(base64URLEncoded: start.challenge),
              let anchor = Self.currentAnchor() else {
            return .unavailable
        }
        let provider = ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier: start.rpId)
        let request = provider.createCredentialAssertionRequest(challenge: challenge)
        if !start.allowCredentials.isEmpty {
            request.allowedCredentials = start.allowCredentials.compactMap { id in
                Data(base64URLEncoded: id).map { ASAuthorizationPlatformPublicKeyCredentialDescriptor(credentialID: $0) }
            }
        }
        activeFlow = start.flow
        resolvedAnchor = anchor
        return await withCheckedContinuation { cont in
            self.continuation = cont
            let ctrl = ASAuthorizationController(authorizationRequests: [request])
            ctrl.delegate = self
            ctrl.presentationContextProvider = self
            self.controller = ctrl
            ctrl.performRequests()
        }
    }

    private func finish(_ outcome: NativePasskeyOutcome) {
        let cont = continuation
        continuation = nil
        activeFlow = nil
        controller = nil
        resolvedAnchor = nil
        cont?.resume(returning: outcome)
    }

    nonisolated func authorizationController(controller: ASAuthorizationController, didCompleteWithAuthorization authorization: ASAuthorization) {
        MainActor.assumeIsolated {
            guard let flow = activeFlow,
                  let cred = authorization.credential as? ASAuthorizationPlatformPublicKeyCredentialAssertion else {
                finish(.unavailable)
                return
            }
            let id = cred.credentialID.base64URLEncodedString()
            let userHandle = cred.userID.isEmpty ? nil : cred.userID.base64URLEncodedString()
            let assertion = PasskeyAssertion(
                flow: flow,
                credential: .init(
                    id: id,
                    rawId: id,
                    response: .init(
                        authenticatorData: cred.rawAuthenticatorData.base64URLEncodedString(),
                        clientDataJSON: cred.rawClientDataJSON.base64URLEncodedString(),
                        signature: cred.signature.base64URLEncodedString(),
                        userHandle: userHandle
                    )
                )
            )
            finish(.assertion(assertion))
        }
    }

    nonisolated func authorizationController(controller: ASAuthorizationController, didCompleteWithError error: Error) {
        MainActor.assumeIsolated {
            if let authError = error as? ASAuthorizationError, authError.code == .canceled {
                finish(.canceled)
            } else {
                // Includes `.failed` / `.notHandled` when the app isn't associated with the RP domain.
                finish(.unavailable)
            }
        }
    }

    private static func currentAnchor() -> ASPresentationAnchor? {
        #if os(iOS)
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        if let key = scenes.flatMap(\.windows).first(where: \.isKeyWindow) { return key }
        if let active = scenes.first(where: { $0.activationState == .foregroundActive }) ?? scenes.first {
            return ASPresentationAnchor(windowScene: active)
        }
        return nil
        #else
        return NSApplication.shared.keyWindow ?? NSApplication.shared.windows.first ?? ASPresentationAnchor()
        #endif
    }

    nonisolated func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
        MainActor.assumeIsolated {
            resolvedAnchor ?? Self.currentAnchor() ?? ASPresentationAnchor()
        }
    }
}
#endif
