package io.github.isolson.corrosion.tv.data

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import java.io.IOException

class QuickConnectException(message: String) : Exception(message)

/** Sign-in, token validation and sign-out against one session store. */
class Auth(
    private val store: SessionStore,
    private val apiFor: (server: String, token: String?) -> CorrosionApi,
    private val pollMs: Long = 2_000,
    /** Keystore and file work stays off the main thread. */
    private val io: CoroutineDispatcher = Dispatchers.IO,
) {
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

    private suspend fun store(server: String, r: AuthResult): Session = withContext(io) {
        val s = Session(
            server = normalizeServer(server),
            userId = r.user.id,
            userName = r.user.name,
            token = r.accessToken,
            isAdmin = r.user.policy.isAdministrator,
            liveTv = r.user.policy.enableLiveTvAccess,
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
            s.copy(userName = me.name, isAdmin = me.policy.isAdministrator, liveTv = me.policy.enableLiveTvAccess)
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
