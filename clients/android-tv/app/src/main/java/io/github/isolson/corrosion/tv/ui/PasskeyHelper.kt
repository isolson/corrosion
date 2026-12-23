package io.github.isolson.corrosion.tv.ui

import android.content.Context
import androidx.credentials.CredentialManager
import androidx.credentials.GetCredentialRequest
import androidx.credentials.GetPublicKeyCredentialOption
import androidx.credentials.PublicKeyCredential
import androidx.credentials.exceptions.GetCredentialCancellationException
import androidx.credentials.exceptions.GetCredentialException
import androidx.credentials.exceptions.NoCredentialException
import io.github.isolson.corrosion.tv.data.CorrosionJson
import kotlinx.coroutines.CancellationException
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject

sealed interface PasskeyOutcome {
    data class Assertion(val credential: JsonObject) : PasskeyOutcome
    data object Canceled : PasskeyOutcome
    data class Error(val message: String) : PasskeyOutcome
}

/**
 * Runs a native in-app WebAuthn passkey assertion via AndroidX CredentialManager (Google Password
 * Manager, 1Password, Bitwarden, etc.). The Corrosion server must serve `/.well-known/assetlinks.json`
 * with this APK's SHA-256 signing fingerprint.
 */
suspend fun requestAndroidPasskey(context: Context, publicKeyJson: String): PasskeyOutcome {
    return try {
        val manager = CredentialManager.create(context)
        val request = GetCredentialRequest(listOf(GetPublicKeyCredentialOption(publicKeyJson)))
        val result = manager.getCredential(context, request)
        val cred = result.credential as? PublicKeyCredential
            ?: return PasskeyOutcome.Error("Couldn't read the passkey response.")
        val json = CorrosionJson.parseToJsonElement(cred.authenticationResponseJson).jsonObject
        PasskeyOutcome.Assertion(json)
    } catch (e: CancellationException) {
        throw e
    } catch (_: GetCredentialCancellationException) {
        PasskeyOutcome.Canceled
    } catch (_: NoCredentialException) {
        PasskeyOutcome.Error("No passkey found for this server.")
    } catch (_: GetCredentialException) {
        PasskeyOutcome.Error("Passkey sign-in isn't available on this device.")
    } catch (_: Exception) {
        PasskeyOutcome.Error("Couldn't sign in with a passkey.")
    }
}
