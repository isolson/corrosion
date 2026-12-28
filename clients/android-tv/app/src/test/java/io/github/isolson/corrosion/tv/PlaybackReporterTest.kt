package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.PlaybackReport
import io.github.isolson.corrosion.tv.domain.PlaybackReporter
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import okhttp3.mockwebserver.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PlaybackReporterTest {
    @Test fun cadenceAndPayload() = runBlocking {
        var now = 0L
        val sent = mutableListOf<Pair<String, PlaybackReport>>()
        val r = PlaybackReporter("i1", "ps1", "src1", { p, b -> sent += p to b }, { now })

        r.start(0)
        for (s in 1..14) { now = s * 1000L; r.tick(s * 10_000_000L, false) }
        assertEquals(1, sent.size)
        now = 15_000; r.tick(150_000_000, false)
        assertEquals(2, sent.size)
        now = 16_000; r.pauseChanged(160_000_000, true)
        now = 17_000; r.seeked(600_000_000, true)
        now = 20_000; r.tick(600_000_000, true) // < 15 s since the seek report
        now = 40_000; r.stop(600_000_000)
        r.stop(600_000_000) // idempotent
        r.tick(0, false) // nothing after stop

        assertEquals(
            listOf(
                PlaybackReporter.START, PlaybackReporter.PROGRESS, PlaybackReporter.PROGRESS,
                PlaybackReporter.PROGRESS, PlaybackReporter.STOPPED,
            ),
            sent.map { it.first },
        )
        assertEquals(PlaybackReport("i1", 150_000_000, "ps1", "src1", false), sent[1].second)
        assertEquals(true, sent[2].second.isPaused)
        assertEquals(600_000_000L, sent[4].second.positionTicks)
    }

    @Test fun postsJsonFieldsToServer() = runBlocking {
        val server = MockWebServer().apply { start() }
        server.enqueue(json("", 204))
        server.api().report(PlaybackReporter.START, PlaybackReport("i1", 42, "ps1", "src1", false))
        val req = server.takeRequest()
        assertEquals("/Sessions/Playing", req.path)
        val body = Json.parseToJsonElement(req.body.readUtf8()).jsonObject
        assertEquals(setOf("ItemId", "PositionTicks", "PlaySessionId", "MediaSourceId", "IsPaused"), body.keys)
        server.shutdown()
    }

    @Test fun nextProgressDelayTracksDeadlineAndStops() = runBlocking {
        var now = 1_000L
        val r = PlaybackReporter("i1", "ps1", "src1", { _, _ -> }, { now }, intervalMs = 15_000L)

        assertEquals(15_000L, r.nextProgressDelayMs())
        r.start(0)
        assertEquals(15_000L, r.nextProgressDelayMs())

        now = 6_000L
        assertEquals(10_000L, r.nextProgressDelayMs())

        now = 16_000L
        assertEquals(0L, r.nextProgressDelayMs())
        r.tick(160_000_000L, false)
        assertEquals(15_000L, r.nextProgressDelayMs())

        now = 21_000L
        r.seeked(500_000_000L, false)
        now = 25_000L
        assertEquals(11_000L, r.nextProgressDelayMs())

        r.stop(500_000_000L)
        assertNull(r.nextProgressDelayMs())
    }
}
