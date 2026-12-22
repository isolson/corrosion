package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.QuickConnectException
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.data.SessionStore
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test
import java.io.File

class AuthTest {
    private lateinit var server: MockWebServer
    private lateinit var dir: File
    private lateinit var store: SessionStore

    @Before fun setUp() {
        server = MockWebServer().apply { start() }
        dir = tempDir()
        store = SessionStore(dir, FakeCipher())
    }

    @After fun tearDown() = server.shutdown()

    @Test fun quickConnectInitiatePollExchangeStoresToken() = runBlocking {
        server.enqueue(json("""{"Code":"123456","Secret":"sec1"}"""))
        server.enqueue(json("""{"Secret":"sec1","Code":"123456","Authenticated":false}"""))
        server.enqueue(json("""{"Secret":"sec1","Code":"123456","Authenticated":true}"""))
        server.enqueue(json(AUTH_RESULT))
        val a = auth(store)

        val qc = a.initiate(server.base())
        assertEquals("123456", qc.code)
        a.awaitApproval(server.base(), qc.secret)
        val s = a.exchange(server.base(), qc.secret)

        assertEquals("tok-abc", s.token)
        assertEquals("tok-abc", store.load()?.token)
        assertTrue(s.isAdmin && s.liveTv)

        val init = server.takeRequest()
        assertEquals("POST", init.method)
        assertEquals("/QuickConnect/Initiate", init.path)
        assertFalse("no token before sign-in", init.getHeader("Authorization")!!.contains("Token="))
        assertEquals("/QuickConnect/Connect?secret=sec1", server.takeRequest().path)
        assertEquals("/QuickConnect/Connect?secret=sec1", server.takeRequest().path)
        val ex = server.takeRequest()
        assertEquals("/Users/AuthenticateWithQuickConnect", ex.path)
        assertEquals("sec1", Json.parseToJsonElement(ex.body.readUtf8()).jsonObject["Secret"]!!.jsonPrimitive.content)
        // The token is sealed at rest.
        assertFalse(File(dir, "session.bin").readText().contains("tok-abc"))
    }

    @Test fun quickConnectPollSurvivesNetworkFailure() = runBlocking {
        server.enqueue(okhttp3.mockwebserver.MockResponse().setSocketPolicy(okhttp3.mockwebserver.SocketPolicy.DISCONNECT_AT_START))
        // No OkHttp-level retry: the IOException must reach awaitApproval and be retried there.
        val noRetry = okhttp3.OkHttpClient.Builder().retryOnConnectionFailure(false).build()
        val raw = io.github.isolson.corrosion.tv.data.CorrosionApi(server.base(), CLIENT, { null }, noRetry)
        try {
            raw.quickConnectState("probe")
            fail("expected IOException")
        } catch (e: java.io.IOException) {
            assertFalse(e is io.github.isolson.corrosion.tv.data.ApiException)
        }
        server.enqueue(okhttp3.mockwebserver.MockResponse().setSocketPolicy(okhttp3.mockwebserver.SocketPolicy.DISCONNECT_AT_START))
        server.enqueue(json("""{"Secret":"sec1","Code":"123456","Authenticated":true}"""))
        io.github.isolson.corrosion.tv.data.Auth(store, { srv, t -> io.github.isolson.corrosion.tv.data.CorrosionApi(srv, CLIENT, { t }, noRetry) }, pollMs = 1)
            .awaitApproval(server.base(), "sec1")
    }

    @Test fun quickConnectExpiredCodeThrows() = runBlocking {
        server.enqueue(json("", 404))
        try {
            auth(store).awaitApproval(server.base(), "gone")
            fail("expected 404")
        } catch (e: io.github.isolson.corrosion.tv.data.ApiException) {
            assertEquals(404, e.code)
        }
    }

    @Test fun quickConnect429SaysTryAgain() = runBlocking {
        server.enqueue(json("{}", 429))
        try {
            auth(store).initiate(server.base())
            fail("expected 429")
        } catch (e: QuickConnectException) {
            assertEquals("Try again in a minute.", e.message)
        }
    }

    @Test fun appPasswordPayloadAndHeader() = runBlocking {
        server.enqueue(json(AUTH_RESULT))
        server.enqueue(json("""{"Id":"u1","Name":"Alex","Policy":{}}"""))
        val s = auth(store).signInWithPassword(server.base(), "alex", "abcd-efgh-ijkl-mnop")
        val req = server.takeRequest()
        assertEquals("/Users/AuthenticateByName", req.path)
        val body = Json.parseToJsonElement(req.body.readUtf8()).jsonObject
        assertEquals("alex", body["Username"]!!.jsonPrimitive.content)
        assertEquals("abcd-efgh-ijkl-mnop", body["Pw"]!!.jsonPrimitive.content)
        assertEquals(
            "MediaBrowser Client=\"Corrosion Android TV\", Device=\"Test TV\", DeviceId=\"dev123\", Version=\"0.1.0\"",
            req.getHeader("Authorization"),
        )

        // After sign-in every request carries the token.
        auth(store).validate()
        assertEquals(
            "MediaBrowser Client=\"Corrosion Android TV\", Device=\"Test TV\", DeviceId=\"dev123\", " +
                "Version=\"0.1.0\", Token=\"${s.token}\"",
            server.takeRequest().getHeader("Authorization"),
        )
    }

    @Test fun unauthorizedOnMeClearsSession() = runBlocking {
        store.save(Session(server.base(), "u1", "Alex", "old"))
        server.enqueue(json("", 401))
        assertNull(auth(store).validate())
        assertNull(store.load())
        assertEquals("/Users/Me", server.takeRequest().path)
    }

    @Test fun serverErrorOnMeKeepsSession() = runBlocking {
        store.save(Session(server.base(), "u1", "Alex", "old"))
        server.enqueue(json("", 503))
        assertNotNull(auth(store).validate())
        assertNotNull(store.load())
    }

    @Test fun sessionStoreRoundTripAndClear() {
        val s = Session("https://tv.example.com", "u1", "Alex", "secret-token", isAdmin = true, liveTv = false)
        store.save(s)
        assertEquals(s, SessionStore(dir, FakeCipher()).load())
        store.clear()
        assertNull(store.load())
    }

    @Test fun undecryptableSessionIsDropped() {
        File(dir, "session.bin").writeBytes(byteArrayOf(1, 2, 3))
        assertNull(store.load())
        assertFalse(File(dir, "session.bin").exists())
    }
}
