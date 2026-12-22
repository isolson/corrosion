package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.GuideComposer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.time.Instant

class GuideComposerTest {
    private fun ch(id: String, n: String) = Item(id = id, name = id, type = "TvChannel", number = n)
    private fun prog(id: String, ch: String, start: String, end: String) =
        Item(id = id, name = id, type = "Program", channelId = ch, startDate = start, endDate = end)

    private val now = Instant.parse("2026-12-20T20:15:00Z")

    @Test fun nowNextAndOrder() {
        val channels = listOf(ch("b", "10"), ch("a", "2"), ch("c", "3"))
        val airing = listOf(
            prog("a-now", "a", "2026-12-20T20:00:00+00:00", "2026-12-20T20:30:00+00:00"),
            prog("b-now", "b", "2026-12-20T19:00:00Z", "2026-12-20T21:00:00Z"),
        )
        val upcoming = listOf(
            prog("a-later", "a", "2026-12-20T21:00:00+00:00", "2026-12-20T22:00:00+00:00"),
            prog("a-next", "a", "2026-12-20T20:30:00+00:00", "2026-12-20T21:00:00+00:00"),
            prog("c-next", "c", "2026-12-20T20:45:00+00:00", "2026-12-20T21:00:00+00:00"),
        )
        val rows = GuideComposer.rows(channels, airing, upcoming, now)
        assertEquals(listOf("a", "c", "b"), rows.map { it.channel.id })
        assertEquals("a-now", rows[0].now?.id)
        assertEquals("a-next", rows[0].next?.id)
        assertNull(rows[1].now)
        assertEquals("c-next", rows[1].next?.id)
        assertNull(rows[2].next)
    }

    @Test fun progressFraction() {
        val p = prog("p", "a", "2026-12-20T20:00:00Z", "2026-12-20T20:30:00Z")
        assertEquals(0.5f, GuideComposer.progress(p, now), 0.001f)
        assertEquals(1f, GuideComposer.progress(p, now.plusSeconds(3600)), 0f)
        assertEquals(0f, GuideComposer.progress(null, now), 0f)
    }

    @Test fun zapWrapsBothWays() {
        val order = listOf("a", "b", "c")
        assertEquals("b", GuideComposer.zap(order, "a", 1))
        assertEquals("a", GuideComposer.zap(order, "c", 1))
        assertEquals("c", GuideComposer.zap(order, "a", -1))
        assertNull(GuideComposer.zap(emptyList(), "a", 1))
    }
}
