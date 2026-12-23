package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.CorrosionJson
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.GuideFilter
import io.github.isolson.corrosion.tv.domain.GuideRow
import io.github.isolson.corrosion.tv.domain.GuideSearch
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Same cases as the Apple `ComposerTests` guide group and filter tests. */
class GuideFilterTest {
    private fun channel(id: String, name: String, number: String, tags: List<String>? = null) =
        Item(id = id, name = name, type = "TvChannel", number = number, tags = tags)

    private fun program(id: String, name: String, channel: String) = Item(id = id, name = name, type = "Program", channelId = channel)

    private fun row(channel: Item, now: Item? = null, next: Item? = null) = GuideRow(channel, now, next)

    @Test fun groupsNeedTwoDistinctValuesAndKeepChannelOrder() {
        val flat = listOf(row(channel("a", "One", "1")), row(channel("b", "Two", "2", listOf("News"))))
        assertEquals("a single group shows no pills", emptyList<String>(), GuideFilter.groups(flat))
        assertEquals(emptyList<String>(), GuideFilter.groups(emptyList()))

        val rows = listOf(
            row(channel("a", "One", "1", listOf("Sports"))),
            row(channel("b", "Two", "2", listOf("", " News "))),
            row(channel("c", "Three", "3", listOf("Sports", "Kids"))),
            row(channel("d", "Four", "4")),
            row(channel("e", "Five", "5", listOf("Kids"))),
        )
        assertEquals("first non-empty tag, deduplicated, in channel order", listOf("Sports", "News", "Kids"), GuideFilter.groups(rows))
        assertEquals(listOf("Kids", "Sports", "News"), GuideFilter.groups(rows.reversed()))
    }

    @Test fun groupsIgnoreCaseAndTrimNewlines() {
        val rows = listOf(
            row(channel("a", "One", "1", listOf("\n", " News\r\n"))),
            row(channel("b", "Two", "2", listOf("news"))),
            row(channel("c", "Three", "3", listOf("Sports"))),
        )
        val groups = GuideFilter.groups(rows)
        assertEquals(listOf("News", "Sports"), groups)
        assertEquals(listOf("a", "b"), GuideFilter.filter(rows, "NEWS", "").map { it.channel.id })
    }

    @Test fun vanishedSelectionFallsBackToAll() {
        val groups = listOf("News", "Sports")
        assertEquals("News", GuideFilter.selectedGroup("news", groups))
        assertNull("a group that left the playlist selects All", GuideFilter.selectedGroup("Kids", groups))
        assertNull(GuideFilter.selectedGroup(null, groups))
        assertNull("no pills means All", GuideFilter.selectedGroup("News", emptyList()))
    }

    @Test fun filterMatchesChannelNumberNowAndNextWithinGroup() {
        val rows = listOf(
            row(channel("a", "ESPN", "206", listOf("Sports")), program("p1", "SportsCenter", "a"), program("p2", "NBA Tonight", "a")),
            row(channel("b", "CNN", "202", listOf("News")), program("p3", "Newsroom", "b")),
            row(channel("c", "FS1", "219", listOf("Sports")), next = program("p4", "The Herd", "c")),
            row(channel("d", "Local 5", "5")),
        )
        fun ids(query: String, group: String? = null) = GuideFilter.filter(rows, group, query).map { it.channel.id }
        assertEquals("empty query keeps every row", listOf("a", "b", "c", "d"), ids(""))
        assertEquals("whitespace is an empty query", listOf("a", "b", "c", "d"), ids("   "))
        assertEquals("channel name, case-insensitive", listOf("a"), ids("espn"))
        assertEquals("channel number substring", listOf("a", "b"), ids("20"))
        assertEquals("current programme", listOf("b"), ids("newsroom"))
        assertEquals("next programme", listOf("c"), ids("herd"))
        assertEquals(listOf("a"), ids("nba"))
        assertEquals("group alone", listOf("a", "c"), ids("", "Sports"))
        assertEquals("group and query combine", listOf("c"), ids("the", "Sports"))
        assertEquals(emptyList<String>(), ids("espn", "News"))
        assertEquals(emptyList<String>(), ids("zzz"))
    }

    @Test fun channelTagsDecodeAndStayOptional() {
        val tagged = CorrosionJson.decodeFromString(Item.serializer(), """{"Id":"c","Name":"ESPN","Type":"TvChannel","Tags":["Sports"]}""")
        assertEquals(listOf("Sports"), tagged.tags)
        assertEquals("Sports", GuideFilter.primaryGroup(tagged))
        val plain = CorrosionJson.decodeFromString(Item.serializer(), """{"Id":"c","Name":"ESPN","Type":"TvChannel"}""")
        assertNull(plain.tags)
        assertNull(GuideFilter.primaryGroup(plain))
    }

    @Test fun searchFieldShowsWhileActiveOrHoldingATerm() {
        val closed = GuideSearch()
        assertFalse(closed.shown)
        val open = closed.opened()
        assertTrue(open.shown)
        assertFalse("leaving an empty field hides it", open.fieldFocusChanged(false).shown)
        val typed = open.typed("news")
        assertTrue(typed.fieldFocusChanged(false).shown)
        assertEquals("news", typed.fieldFocusChanged(false).term)
    }

    @Test fun backClearsTheTermThenClosesTheField() {
        val typed = GuideSearch(open = true, term = "news")
        val cleared = typed.back()!!
        assertEquals(GuideSearch(open = true, term = ""), cleared)
        assertTrue("the field stays for a new term", cleared.shown)
        val closed = cleared.back()!!
        assertFalse(closed.shown)
        assertNull("Back leaves the guide once the search is closed", closed.back())

        val fromGrid = GuideSearch(open = false, term = "news").back()!!
        assertFalse("clearing from the grid also hides the field", fromGrid.shown)
    }

    @Test fun upFromTheTopRowOpensSearchWhenThereAreNoPills() {
        val closed = GuideSearch()
        assertEquals("no pills: Up opens the search", GuideSearch.Up.OpenSearch, closed.upFromTop(hasPills = false))
        assertTrue("and the field then shows", closed.opened().shown)
        assertEquals("with pills: Up goes to the selected pill", GuideSearch.Up.Pill, closed.upFromTop(hasPills = true))
        assertEquals(GuideSearch.Up.Field, GuideSearch(open = false, term = "news").upFromTop(hasPills = false))
        assertEquals(GuideSearch.Up.Field, GuideSearch(open = false, term = "news").upFromTop(hasPills = true))
    }

    @Test fun upAfterLeavingTypedSearchRestoresTwoStepBack() {
        val grid = GuideSearch().opened().typed("news").fieldFocusChanged(false)
        assertFalse(grid.open)
        assertEquals(GuideSearch.Up.Field, grid.upFromTop(hasPills = true))
        val field = grid.fieldFocusChanged(true)
        assertEquals("news", field.term)
        val cleared = field.back()!!
        assertEquals(GuideSearch(open = true), cleared)
        assertEquals(GuideSearch(), cleared.back())
    }

    @Test fun focusReturnsToTheFocusedChannelElseTheFirstRow() = runTest {
        val results = List(100) { "channel-$it" }
        var viewport = 70..79
        suspend fun restore(focused: String?): String? {
            val id = GuideSearch.returnRow(results, focused) { index ->
                if (index !in viewport) viewport = index until index + 10
            }
            assertTrue(results.indexOf(id) in viewport)
            return id
        }
        assertEquals("channel-75", restore("channel-75"))
        assertEquals("channel-0", restore("excluded"))
        assertEquals("channel-0", restore(null))
        assertNull(GuideSearch.returnRow(emptyList(), "a") { error("No results to scroll to") })
    }
}
