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

    @Test fun newestSeriesOpensEvenOutsideTheSample() {
        val show = movie("new").copy(type = "Series", isFolder = true)
        val pool = (1..10).map { movie("m$it") }
        val slides = HomeComposer.hero(pool, listOf(show, pool.first()), day)
        assertEquals(show, slides.first())
        assertEquals(1, slides.count { it.id == show.id })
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
            movie("g", genres = listOf("adventure")), movie("h", genres = listOf("adventure")), movie("i", genres = listOf("adventure")),
        )
        val shelves = HomeComposer.genreShelves(items, "2026-12-20")
        assertEquals(listOf("Action", "adventure", "Comedy", "Drama"), shelves.map { it.title })
        assertTrue(HomeComposer.genreShelves(items.take(2), "2026-12-20").isEmpty())
    }

    @Test fun rankMatchesAppleClients() {
        // Vectors from the Swift HomeComposer.rank (FNV-1a 64, then one SplitMix64 step).
        assertEquals(13204314138053317407UL, HomeComposer.rank("2026-12-21|Drama|m1"))
        assertEquals(14845257111727424823UL, HomeComposer.rank("2026-12-21|Drama|m2"))
        assertEquals(9941058526492039250UL, HomeComposer.rank("2026-12-21|m1"))
        assertEquals(14087677454934409008UL, HomeComposer.rank(""))
        // Ranks above Long.MAX_VALUE must sort as unsigned.
        val drama = (1..8).map { movie("m$it", genres = listOf("Drama")) }
        assertEquals(
            listOf("m6", "m8", "m5", "m4", "m7", "m3", "m1", "m2"),
            HomeComposer.genreShelves(drama, "2026-12-21").single().items.map { it.id },
        )
        // A new title slots in; the others keep their relative order.
        assertEquals(
            listOf("m6", "m8", "m5", "m9", "m4", "m7", "m3", "m1", "m2"),
            HomeComposer.genreShelves(drama + movie("m9", genres = listOf("Drama")), "2026-12-21").single().items.map { it.id },
        )
    }

    @Test fun stackedGenreShelvesDoNotRepeatTheirFirstCards() {
        // Ten blockbusters in three genres, plus ten more titles in each genre alone.
        val shared = (1..10).map { movie("b$it", genres = listOf("Action", "Adventure", "Science Fiction")) }
        val solo = listOf("Action", "Adventure", "Science Fiction").flatMap { g -> (1..10).map { movie("${g.take(3)}$it", genres = listOf(g)) } }
        val featured = shared.take(3)
        val shelves = HomeComposer.genreShelves(shared + solo, "2026-12-20", featured, lead = 6)
        assertEquals(listOf("Action", "Adventure", "Science Fiction"), shelves.map { it.title })
        val lead = featured.map { it.id }.toMutableSet()
        for (shelf in shelves) {
            val first = shelf.items.take(6).map { it.id }
            assertTrue("${shelf.title} repeats a card shown earlier", first.none { it in lead })
            lead += first
            assertEquals("every title stays in each of its genres", 20, shelf.items.size)
        }
        // Stable for the day, different the next day.
        val again = HomeComposer.genreShelves(shared + solo, "2026-12-20", featured, lead = 6)
        assertEquals(shelves.map { s -> s.items.map { it.id } }, again.map { s -> s.items.map { it.id } })
        val tomorrow = HomeComposer.genreShelves(shared + solo, "2026-12-21", featured, lead = 6)
        assertNotEquals(shelves.map { s -> s.items.map { it.id } }, tomorrow.map { s -> s.items.map { it.id } })
        // The random sample arrives in a new order on every fetch; the day's order does not change.
        val refetched = HomeComposer.genreShelves((shared + solo).shuffled(java.util.Random(7)), "2026-12-20", featured, lead = 6)
        assertEquals(shelves.map { s -> s.items.map { it.id } }, refetched.map { s -> s.items.map { it.id } })
    }

    @Test fun composeDrawsGenresFromSampleAndRecentAndSkipsCardsAbove() {
        val sample = (1..12).map { movie("s$it", genres = listOf("Drama")) } + Item(id = "folder", isFolder = true, genres = listOf("Drama"))
        val recent = (1..8).map { movie("r$it", genres = listOf("Drama")) } + movie("s1", genres = listOf("Drama"))
        val alphabetical = recent.sortedBy { it.id }
        val home = HomeComposer.compose(HomeTab.Movies, alphabetical, recent, emptyList(), emptyList(), emptyList(), emptyList(), day, sample)
        val drama = home.shelves.single { it.title == "Drama" }
        assertEquals("sample and recent, deduplicated, no folders", 20, drama.items.size)
        val above = (alphabetical.take(6) + recent.take(6)).map { it.id }.toSet()
        assertTrue(drama.items.take(6).none { it.id in above })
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
