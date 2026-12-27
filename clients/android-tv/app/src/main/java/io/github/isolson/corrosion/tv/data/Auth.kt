package io.github.isolson.corrosion.tv.data

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import java.io.IOException

class QuickConnectException(message: String) : Exception(message)

/** Detected server identity and auth capabilities from `/System/Info/Public` and `/QuickConnect/Enabled`. */
data class ServerProbe(
    val serverName: String,
    val isCorrosion: Boolean,
    val quickConnectEnabled: Boolean,
    val nativePasskeyAndroid: Boolean,
)

/** Sign-in, token validation and sign-out against one session store. */
class Auth(
    private val store: SessionStore,
    private val apiFor: (server: String, token: String?) -> CorrosionApi,
    private val pollMs: Long = 2_000,
    /** Keystore and file work stays off the main thread. */
    private val io: CoroutineDispatcher = Dispatchers.IO,
) {
    /** Step 1 → Step 2 probe: identifies Corrosion vs. Jellyfin and available sign-in methods. */
    suspend fun probe(server: String): ServerProbe = coroutineScope {
        val api = apiFor(server, null)
        val infoDeferred = async { api.publicInfo() }
        val qcDeferred = async { runCatching { api.quickConnectEnabled() }.getOrNull() }
        val info = infoDeferred.await()
        val qc = qcDeferred.await() ?: info.isCorrosion
        ServerProbe(
            serverName = info.serverName.ifBlank { if (info.isCorrosion) "Corrosion" else "Jellyfin" },
            isCorrosion = info.isCorrosion,
            quickConnectEnabled = qc,
            nativePasskeyAndroid = info.nativePasskeyAndroid == true,
        )
    }

    /** `POST /QuickConnect/Initiate`. The header carries no token, so the server records this client. */
    suspend fun initiate(server: String): QuickConnectState = try {
        apiFor(server, null).initiateQuickConnect()
    } catch (e: ApiException) {
        if (e.code == 429) throw QuickConnectException("Try again in a minute.")
        throw e
    }

    /**
     * Poll every 2 s until the code is approved. A 404 means the code expired and is thrown.
     * Network failures (Wi-Fi blips) are retried at the same cadence.
     */
    suspend fun awaitApproval(server: String, secret: String) {
        val api = apiFor(server, null)
        while (true) {
            try {
                if (api.quickConnectState(secret).authenticated) return
            } catch (e: ApiException) {
                throw e
            } catch (e: IOException) {
                // retry
            }
            delay(pollMs)
        }
    }

    suspend fun exchange(server: String, secret: String): Session =
        store(server, apiFor(server, null).authenticateWithQuickConnect(secret))

    suspend fun signInWithPassword(server: String, username: String, password: String): Session =
        store(server, apiFor(server, null).authenticateByName(username, password))

    suspend fun passkeyLoginStart(server: String, username: String? = null): PasskeyLoginStart =
        apiFor(server, null).passkeyLoginStart(username)

    suspend fun signInWithPasskey(server: String, flow: String, credential: JsonObject): Session =
        store(server, apiFor(server, null).passkeyLoginFinish(flow, credential))

    private suspend fun store(server: String, r: AuthResult): Session = withContext(io) {
        val s = Session(
            server = normalizeServer(server),
            userId = r.user.id,
            userName = r.user.name,
            token = r.accessToken,
            isAdmin = r.user.policy.isAdministrator,
            liveTv = r.user.policy.enableLiveTvAccess,
            liveOnly = r.user.policy.liveOnly,
        )
        this@Auth.store.save(s)
        s
    }

    /**
     * Validate the stored token with `GET /Users/Me`. A 401 clears the session.
     * Other failures keep it, so an offline launch does not sign the user out.
     */
    suspend fun validate(): Session? {
        val s = withContext(io) { store.load() } ?: return null
        return try {
            val me = apiFor(s.server, s.token).me()
            s.copy(userName = me.name, isAdmin = me.policy.isAdministrator, liveTv = me.policy.enableLiveTvAccess, liveOnly = me.policy.liveOnly)
                .also { withContext(io) { store.save(it) } }
        } catch (e: ApiException) {
            if (e.code == 401) {
                withContext(io) { store.clear() }
                null
            } else s
        } catch (e: java.io.IOException) {
            s
        }
    }

    fun signOut() = store.clear()
}
