package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.GridCell
import io.github.isolson.corrosion.tv.domain.GuideGrid
import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant

class GuideGridTest {
    private val start = Instant.parse("2026-12-21T21:00:00Z")
    private val end = start.plusSeconds(2 * 3600)

    private fun channel(id: String) = Item(id = id, name = "US: $id", type = "TvChannel", number = "1")
    private fun program(id: String, on: String, from: String, to: String) = Item(
        id = id, name = "Show $id", type = "Program", channelId = on,
        startDate = "2026-12-21T$from:00Z", endDate = "2026-12-21T$to:00Z",
    )

    @Test fun slotStartRoundsDownToTheHalfHour() {
        assertEquals(Instant.parse("2026-12-21T21:00:00Z"), GuideGrid.slotStart(Instant.parse("2026-12-21T21:17:42Z")))
        assertEquals(Instant.parse("2026-12-21T21:30:00Z"), GuideGrid.slotStart(Instant.parse("2026-12-21T21:45:00Z")))
        assertEquals(
            listOf("2026-12-21T21:00:00Z", "2026-12-21T21:30:00Z", "2026-12-21T22:00:00Z", "2026-12-21T22:30:00Z"),
            GuideGrid.slots(start, 4).map { it.toString() },
        )
    }

    @Test fun rowsClipToTheWindowAndFillGaps() {
        val programs = listOf(
            program("a", "c1", "19:15", "22:15"), // started before the window
            program("b", "c1", "22:15", "22:30"),
            program("c", "c1", "22:45", "23:45"), // runs past the window, gap before it
            program("old", "c1", "18:00", "19:00"), // ended before the window
            program("x", "c2", "21:00", "21:30"),
            program("y", "c2", "21:20", "22:00"), // overlaps x; cut at x's end
        )
        val rows = GuideGrid.rows(listOf(channel("c1"), channel("c2"), channel("c3")), programs, start, end)
        assertEquals(listOf("c1", "c2", "c3"), rows.map { it.channel.id })

        val c1 = rows[0].cells
        assertEquals(listOf("a", "b", "gap", "c"), c1.map { it.program?.id ?: "gap" })
        assertEquals(listOf(75.0, 15.0, 15.0, 15.0), c1.map { it.minutes })
        assertTrue(c1[0].continued && !c1[1].continued)

        val c2 = rows[1].cells
        assertEquals(listOf("x", "y", "gap"), c2.map { it.program?.id ?: "gap" })
        assertEquals(listOf(30.0, 30.0, 60.0), c2.map { it.minutes })

        val c3 = rows[2].cells
        assertTrue("a channel without data is one gap", c3.size == 1 && c3[0].program == null && c3[0].minutes == 120.0)

        for (row in rows) {
            assertEquals("every row covers the window", start, row.cells.first().start)
            assertEquals(end, row.cells.last().end)
            assertEquals("cell ids are unique", row.cells.size, row.cells.map { it.id }.toSet().size)
        }
    }

    @Test fun cellAtATimeAndAiringState() {
        val row = GuideGrid.rows(listOf(channel("c1")), listOf(program("a", "c1", "19:15", "22:15")), start, end).single()
        assertEquals("a", GuideGrid.cell(row, start.plusSeconds(600))?.program?.id)
        assertNull("past the window: the last cell", GuideGrid.cell(row, end.plusSeconds(600))?.program)
        val a = row.cells.first()
        assertTrue(a.isAiring(Instant.parse("2026-12-21T22:00:00Z")))
        assertFalse(a.isAiring(Instant.parse("2026-12-21T22:20:00Z")))
        assertEquals(Instant.parse("2026-12-21T19:15:00Z"), a.programStart)
        assertEquals(Instant.parse("2026-12-21T22:15:00Z"), a.programEnd)
        assertNull("a gap has no pre-parsed programme bounds", row.cells.last().programStart)
        assertFalse("a gap never airs", row.cells.last().isAiring(start))

        val manual = GridCell("m", program("m", "c1", "21:00", "22:00"), start, end, continued = false)
        assertTrue(manual.isAiring(Instant.parse("2026-12-21T21:30:00Z")))
        assertFalse(manual.isAiring(Instant.parse("2026-12-21T22:00:00Z")))
    }

    @Test fun displayNameDropsTheCountryTag() {
        assertEquals("ESPN", GuideGrid.displayName("US: ESPN"))
        assertEquals("Nick Jr", GuideGrid.displayName("USA | Nick Jr"))
        assertEquals("BBC One", GuideGrid.displayName("UK:BBC One"))
        assertEquals("USA NICK JR", GuideGrid.displayName("USA NICK JR"))
        assertEquals("Peacock 1:", GuideGrid.displayName("Peacock 1:"))
        assertEquals("US:", GuideGrid.displayName("US: "))
    }

    @Test fun programsWindowPagesUntilTheTotal() = runBlocking {
        val server = MockWebServer().apply { start() }
        try {
            server.enqueue(json("""{"Items":[{"Id":"p1","Name":"One","Type":"Program"},{"Id":"p2","Name":"Two","Type":"Program"}],"TotalRecordCount":3,"StartIndex":0}"""))
            server.enqueue(json("""{"Items":[{"Id":"p3","Name":"Three","Type":"Program"}],"TotalRecordCount":3,"StartIndex":2}"""))
            val programs = server.api().programs("2026-12-21T21:00:00Z", "2026-12-21T23:00:00Z", pageSize = 2)
            assertEquals(listOf("p1", "p2", "p3"), programs.map { it.id })
            assertEquals(2, server.requestCount)
            val first = server.takeRequest().requestUrl!!
            val second = server.takeRequest().requestUrl!!
            assertEquals("/LiveTv/Programs", first.encodedPath)
            assertEquals(listOf("0", "2"), listOf(first.queryParameter("StartIndex"), second.queryParameter("StartIndex")))
            assertEquals("2026-12-21T21:00:00Z", first.queryParameter("MinEndDate"))
            assertEquals("2026-12-21T23:00:00Z", first.queryParameter("MaxStartDate"))
            assertEquals("2", first.queryParameter("Limit"))
        } finally {
            server.shutdown()
        }
    }
}
