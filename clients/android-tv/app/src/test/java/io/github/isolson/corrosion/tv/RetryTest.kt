package io.github.isolson.corrosion.tv

import androidx.media3.common.PlaybackException
import io.github.isolson.corrosion.tv.data.ApiException
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.PlaybackReport
import io.github.isolson.corrosion.tv.domain.PlaybackReporter
import io.github.isolson.corrosion.tv.domain.VodReconnect
import io.github.isolson.corrosion.tv.domain.isIncompatibleError
import io.github.isolson.corrosion.tv.domain.isTransientError
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonObject
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.SocketPolicy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class RetryTest {
    private fun serve(vararg replies: MockResponse, call: suspend (CorrosionApi) -> Unit): Pair<Int, Throwable?> {
        val server = MockWebServer().apply { start() }
        replies.forEach(server::enqueue)
        val error = runCatching {
            runBlocking { call(CorrosionApi(server.base(), CLIENT, { "tok" }, retryDelaysMs = listOf(1, 1, 1))) }
        }.exceptionOrNull()
        return (server.requestCount to error).also { server.shutdown() }
    }

    private fun down(code: Int) = Array(5) { json("", code) }

    @Test fun getsRecoverFromABriefRestart() {
        val dropped = json("""{"Id":"u1"}""").setSocketPolicy(SocketPolicy.DISCONNECT_DURING_RESPONSE_BODY)
        val (count, error) = serve(json("", 502), json("", 503), dropped, json("""{"Id":"u1"}""")) { it.me() }
        assertEquals(null, error)
        assertEquals(4, count)
    }

    @Test fun retriesAreBoundedAndSkipRealAnswers() {
        val (count, error) = serve(*down(503)) { it.me() }
        assertEquals(4, count)
        assertEquals(503, (error as ApiException).code)
        for (code in listOf(401, 404, 429, 500)) assertEquals("$code", 1, serve(*down(code)) { it.me() }.first)
    }

    @Test fun onlySafePostsRetry() {
        val report = PlaybackReport("m1", 5, null, null, false)
        fun count(call: suspend (CorrosionApi) -> Unit) = serve(*down(503), call = call).first
        assertEquals(4, count { it.report(PlaybackReporter.START, report) })
        assertEquals(4, count { it.report(PlaybackReporter.STOPPED, report) })
        assertEquals(4, count { it.playbackInfo("m1", JsonObject(emptyMap()), retry = true) })
        assertEquals("a late copy would rewind the position", 1, count { it.report(PlaybackReporter.PROGRESS, report) })
        assertEquals("a second tune could hold a second lease", 1, count { it.playbackInfo("c1", JsonObject(emptyMap())) })
        assertEquals(1, count { it.authenticateByName("a", "b") })
        assertEquals(1, count { it.initiateQuickConnect() })
        assertEquals(1, count { it.passkeyLoginStart() })
    }

    @Test fun playbackErrorsSplitNetworkFromFormat() {
        val bad = PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS
        for (code in 502..504) assertTrue(isTransientError(bad, code))
        for (code in listOf(401, 404, 415, 500, null)) assertFalse(isTransientError(bad, code))
        assertTrue(isTransientError(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED, null))
        assertTrue(isTransientError(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT, null))
        for (code in listOf(
            PlaybackException.ERROR_CODE_DECODING_FAILED, PlaybackException.ERROR_CODE_DECODER_INIT_FAILED,
            PlaybackException.ERROR_CODE_DECODING_FORMAT_UNSUPPORTED, PlaybackException.ERROR_CODE_PARSING_CONTAINER_UNSUPPORTED,
        )) {
            assertFalse(isTransientError(code, null))
            assertTrue(isIncompatibleError(code))
        }
    }

    private class Rig(test: TestScope) {
        var reloads = 0
        var gaveUp = 0
        val reconnect = VodReconnect(test.backgroundScope, { reloads++ }, { gaveUp++ })
    }

    @Test fun reconnectsWithBackoffThenGivesUp() = runTest {
        val rig = Rig(this)
        for ((i, wait) in listOf(1_000L, 3_000L, 8_000L).withIndex()) {
            rig.reconnect.failed(playWhenReady = true)
            advanceTimeBy(wait)
            assertEquals(i, rig.reloads)
            runCurrent()
            assertEquals(i + 1, rig.reloads)
        }
        assertEquals(0, rig.gaveUp)
        rig.reconnect.failed(playWhenReady = true)
        advanceTimeBy(60_000)
        assertEquals(3, rig.reloads)
        assertEquals(1, rig.gaveUp)
    }

    @Test fun pauseHoldsTheReconnectAndPlayResumesIt() = runTest {
        val rig = Rig(this)
        rig.reconnect.failed(playWhenReady = true)
        rig.reconnect.playWhenReadyChanged(false)
        advanceTimeBy(60_000)
        assertEquals(0, rig.reloads)
        rig.reconnect.playWhenReadyChanged(true)
        assertEquals(1, rig.reloads)

        // A player that fails while paused waits too.
        rig.reconnect.failed(playWhenReady = false)
        advanceTimeBy(60_000)
        assertEquals(1, rig.reloads)
        rig.reconnect.playWhenReadyChanged(true)
        assertEquals(2, rig.reloads)

        // A healthy player ignores pause and Play.
        rig.reconnect.playWhenReadyChanged(false)
        rig.reconnect.playWhenReadyChanged(true)
        assertEquals(2, rig.reloads)
    }

    @Test fun anotherFileCancelsTheReconnect() = runTest {
        val rig = Rig(this)
        rig.reconnect.failed(playWhenReady = true)
        rig.reconnect.reset()
        advanceTimeBy(60_000)
        assertEquals(0, rig.reloads)
    }

    @Test fun onlySteadyPlaybackRestoresTheAttempts() = runTest {
        val rig = Rig(this)
        fun failAndReload() {
            rig.reconnect.failed(playWhenReady = true)
            advanceTimeBy(8_001)
        }
        repeat(3) { failAndReload() }
        // Too short: the next failure still gives up.
        rig.reconnect.playingChanged(true)
        advanceTimeBy(30_000)
        rig.reconnect.playingChanged(false)
        failAndReload()
        assertEquals(1, rig.gaveUp)

        rig.reconnect.playingChanged(true)
        advanceTimeBy(60_001)
        failAndReload()
        assertEquals(1, rig.gaveUp)
        assertEquals(4, rig.reloads)
    }
}
