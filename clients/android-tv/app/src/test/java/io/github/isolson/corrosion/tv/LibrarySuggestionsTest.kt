package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.HomeTab
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LibrarySuggestionsTest {
    @After fun reset() = LibrarySuggestions.clear()

    @Test fun suggestsOnlyValidatedTitlesFromTheActiveSnapshot() {
        val movie = Item("one", "Harbor Lights", "Movie", productionYear = 2023, runTimeTicks = 12_340_000)
        val episode = Item("two", "Pilot", "Episode", seriesName = "Harbor")
        LibrarySuggestions.replace(HomeTab.Movies, sequenceOf(movie, movie, movie.copy(id = "../bad"), episode,
            movie.copy(id = "channel", type = "TvChannel")))
        assertEquals(listOf(
            Suggestion("Harbor Lights", 2023, 1234, "corrosion://item/one"),
            Suggestion("Harbor · Pilot", null, 0, "corrosion://item/two"),
        ), LibrarySuggestions.matches(" hARbOr "))
        LibrarySuggestions.replace(HomeTab.Movies, sequenceOf(movie.copy(name = "Other")))
        assertTrue(LibrarySuggestions.matches("Harbor").isEmpty())
        LibrarySuggestions.clear()
        assertTrue(LibrarySuggestions.matches("Other").isEmpty())
    }

    @Test fun refreshingOneTabPreservesTheOtherUntilSignOut() {
        LibrarySuggestions.replace(HomeTab.Shows, sequenceOf(Item("series", "Harbor", "Series")))
        LibrarySuggestions.replace(HomeTab.Movies, sequenceOf(Item("film", "Harbor Lights", "Movie")))
        assertEquals(2, LibrarySuggestions.matches("harbor").size)
        LibrarySuggestions.replace(HomeTab.Shows, emptySequence())
        assertEquals("Harbor Lights", LibrarySuggestions.matches("harbor").single().title)
        LibrarySuggestions.clear()
        assertTrue(LibrarySuggestions.matches("harbor").isEmpty())
    }

    @Test fun boundsSnapshotAndResultsAndRejectsBlankOrInvalidQueries() {
        LibrarySuggestions.replace(HomeTab.Movies, (1..60).asSequence().map { Item("id-$it", "Movie $it", "Movie") })
        assertEquals(8, LibrarySuggestions.matches("Movie").size)
        assertTrue(LibrarySuggestions.matches("Movie 21").isEmpty())
        for (query in listOf("", "   ", "Movie\n", "x".repeat(257))) {
            assertTrue(LibrarySuggestions.matches(query).isEmpty())
        }
    }
}
