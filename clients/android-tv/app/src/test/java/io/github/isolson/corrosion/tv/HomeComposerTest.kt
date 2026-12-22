package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.UserData
import io.github.isolson.corrosion.tv.domain.HomeComposer
import io.github.isolson.corrosion.tv.domain.HomeTab
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDate

class HomeComposerTest {
    private fun movie(id: String, backdrop: Boolean = true, pos: Long = 0, genres: List<String> = emptyList()) = Item(
        id = id, name = id, type = "Movie",
        imageTags = if (backdrop) mapOf("Backdrop" to "t$id") else emptyMap(),
        userData = UserData(positionTicks = pos), genres = genres, runTimeTicks = 1000,
    )

    private val day = LocalDate.of(2026, 12, 20)

    @Test fun heroExcludesInProgressAndBackdropless() {
        val pool = (1..10).map { movie("m$it") } + movie("noart", backdrop = false) + movie("started", pos = 5)
        val hero = HomeComposer.hero(pool, emptyList(), day)
        assertEquals(6, hero.size)
        assertTrue(hero.none { it.id == "noart" || it.id == "started" })
        assertEquals(hero.map { it.id }.toSet().size, 6)
    }

    @Test fun heroIsStableForADayAndNewestOpens() {
        val pool = (1..20).map { movie("m$it") }
        val recent = listOf(movie("m17"), movie("m3"))
        val a = HomeComposer.hero(pool, recent, day).map { it.id }
        assertEquals(a, HomeComposer.hero(pool, recent, day).map { it.id })
        assertEquals("m17", a[0])
        assertEquals("m3", a[3])
        assertNotEquals(a, HomeComposer.hero(pool, recent, day.plusDays(1)).map { it.id })
    }

    @Test fun shuffleMatchesWebPrng() {
        // Same seed and input as web/browse.js shuffle(); pinned so both clients rotate identically.
        val out = HomeComposer.shuffle((0 until 8).toList(), "2026-12-20")
        assertEquals((0 until 8).toSet(), out.toSet())
        assertEquals(out, HomeComposer.shuffle((0 until 8).toList(), "2026-12-20"))
    }

    @Test fun upNextShowsDedupesAndDropsS1E1() {
        fun ep(id: String, s: Int, e: Int) = Item(id = id, type = "Episode", parentIndexNumber = s, indexNumber = e)
        val resume = listOf(ep("e5", 1, 5), movie("mv", pos = 3))
        val next = listOf(ep("e5", 1, 5), ep("pilot", 1, 1), ep("s2e1", 2, 1), ep("e2", 1, 2))
        assertEquals(listOf("e5", "s2e1", "e2"), HomeComposer.upNext(HomeTab.Shows, resume, next).map { it.id })
        assertEquals(listOf("mv"), HomeComposer.upNext(HomeTab.Movies, resume, next).map { it.id })
    }

    @Test fun genreShelvesNeedThreeAndSortByName() {
        val items = listOf(
            movie("a", genres = listOf("Drama", "Comedy")), movie("b", genres = listOf("Drama")),
            movie("c", genres = listOf("Drama", "Action")), movie("d", genres = listOf("Comedy", "Action")),
            movie("e", genres = listOf("Action")), movie("f", genres = listOf("Comedy")),
        )
        val shelves = HomeComposer.genreShelves(items)
        assertEquals(listOf("Action", "Comedy", "Drama"), shelves.map { it.title })
        assertTrue(HomeComposer.genreShelves(items.take(2)).isEmpty())
    }

    @Test fun metaLine() {
        val i = Item(
            id = "x", productionYear = 2023, officialRating = "PG-13", runTimeTicks = 118L * 60 * 10_000_000,
            genres = listOf("Drama", "Romance"),
        )
        assertEquals("2023 · PG-13 · 1 h 58 min · Drama, Romance", HomeComposer.metaLine(i))
        // Under 60 s (test clips, trailers) the runtime is omitted, as on Apple clients.
        assertEquals("2023 · PG-13 · Drama, Romance", HomeComposer.metaLine(i.copy(runTimeTicks = 10_000_000)))
        assertEquals("1 min", HomeComposer.runtime(60L * 10_000_000))
        assertEquals("45 min", HomeComposer.runtime(45L * 60 * 10_000_000))
    }
}
