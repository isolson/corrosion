package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Item
import org.junit.Assert.assertEquals
import org.junit.Test

class HomeWidgetsTest {
    @Test fun recentCombinesMoviesAndSeriesInServerOrder() {
        val items = listOf(
            Item("one", type = "Series"), Item("ep", type = "Episode"), Item("one", type = "Series"),
            Item("../invalid", type = "Movie"), Item("two", type = "Movie"), Item("live", type = "TvChannel"),
        )
        assertEquals(listOf("one", "two"), widgetItems(items, upNext = false).map { it.id })
        assertEquals(listOf("ep", "two"), widgetItems(items, upNext = true).map { it.id })
    }

    @Test fun boundsCardCountsForBothSizesAndKinds() {
        val movies = List(50) { Item("movie-$it", type = "Movie") }
        assertEquals(8, widgetItems(movies, upNext = false).size)
        assertEquals(4, widgetItems(movies, upNext = true).size)
        assertEquals(1, widgetColumns(0, false))
        assertEquals(1, widgetColumns(90, true))
        assertEquals(4, widgetColumns(360, false))
        assertEquals(2, widgetColumns(360, true))
    }
}
