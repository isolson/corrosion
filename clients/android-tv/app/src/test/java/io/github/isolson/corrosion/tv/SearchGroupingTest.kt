package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.ui.groupHints
import org.junit.Assert.assertEquals
import org.junit.Test

class SearchGroupingTest {
    @Test fun groupsInContractOrder() {
        val hints = listOf(
            Item("ch", type = "TvChannel"), Item("m1", type = "Movie"), Item("e1", type = "Episode"),
            Item("s1", type = "Series"), Item("m2", type = "Movie"), Item("ch2", type = "TvChannel"),
        )
        val groups = groupHints(hints)
        assertEquals(listOf("Top Result", "Movies", "TV Shows", "Episodes", "Live TV"), groups.map { it.title })
        assertEquals(listOf("ch"), groups[0].items.map { it.id })
        assertEquals(listOf("m1", "m2"), groups[1].items.map { it.id })
        assertEquals(listOf("ch2"), groups[4].items.map { it.id })
    }
}
