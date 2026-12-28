package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.Session
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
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

    @Test fun tvRecommendationsRequireTitlesAndPostersAndKeepServerOrder() {
        val movie = Item("one", "Movie", "Movie", imageTags = mapOf("Primary" to "tag"))
        val series = movie.copy(id = "two", type = "Series")
        val mixed = listOf(movie, movie.copy(id = "invalid?x=1"), movie.copy(id = "ep", type = "Episode"),
            series.copy(id = "blank", name = " "), series.copy(id = "no-art", imageTags = emptyMap()),
            series.copy(id = "no-tag", imageTags = mapOf("Primary" to "")), series, movie)
        assertEquals(listOf(movie, series), tvTitles(mixed))
        assertEquals(8, tvTitles(List(30) { movie.copy(id = "m-$it") }).size)
    }

    @Test fun shelfIdentityChangesWithProfileOrServerAndExcludesLiveOnly() {
        val viewer = Session("http://localhost", "viewer", "Viewer", "")
        assertEquals(viewer.shelfOwner(), viewer.copy(userName = "Renamed").shelfOwner())
        assertNotEquals(viewer.shelfOwner(), viewer.copy(userId = "child").shelfOwner())
        assertNotEquals(viewer.shelfOwner(), viewer.copy(server = "http://127.0.0.1").shelfOwner())
        assertNull(viewer.copy(liveOnly = true).shelfOwner())
    }
}
