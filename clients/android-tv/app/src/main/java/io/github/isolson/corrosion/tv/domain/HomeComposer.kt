package io.github.isolson.corrosion.tv.domain

import androidx.compose.runtime.Immutable
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import java.time.LocalDate

enum class HomeTab(val itemType: String, val title: String) {
    Movies("Movie", "Movies"),
    Shows("Series", "Shows"),
}

@Immutable
data class Shelf(val title: String, val items: List<Item>)

@Immutable
data class Home(val hero: List<Item>, val upNext: List<Item>, val shelves: List<Shelf>)

/** Pure home-screen composition. Same rules as the web UI (`web/browse.js`). */
object HomeComposer {
    fun dayKey(d: LocalDate): String = "%04d-%02d-%02d".format(d.year, d.monthValue, d.dayOfMonth)

    /** FNV-seeded mulberry32 PRNG, bit-identical to the web hero shuffle. */
    private fun random(seed: String): () -> Double {
        var s = 2166136261L.toInt()
        for (c in seed) s = (s xor c.code) * 16777619
        return {
            s += 0x6d2b79f5
            var t = (s xor (s ushr 15)) * (1 or s)
            t = (t + (t xor (t ushr 7)) * (61 or t)) xor t
            ((t xor (t ushr 14)).toLong() and 0xffffffffL).toDouble() / 4294967296.0
        }
    }

    fun <T> shuffle(list: List<T>, seed: String): List<T> {
        val next = random(seed)
        val out = list.toMutableList()
        for (i in out.size - 1 downTo 1) {
            val j = kotlin.math.floor(next() * (i + 1)).toInt()
            val tmp = out[i]; out[i] = out[j]; out[j] = tmp
        }
        return out
    }

    /**
     * Movies and series with a backdrop and no resume position, shuffled by the day.
     * The newest addition opens the carousel and the second newest sits fourth. At most [size].
     */
    fun hero(pool: List<Item>, recent: List<Item>, date: LocalDate, size: Int = 6): List<Item> {
        val eligible = pool.filter {
            (!it.isFolder || it.type == "Series") && it.backdropTag != null && it.userData.positionTicks == 0L
        }
        val shuffled = shuffle(eligible, dayKey(date))
        val ids = eligible.map { it.id }.toSet()
        val fresh = recent.filter { it.id in ids }
        val order = listOf(fresh.getOrNull(0), shuffled.getOrNull(0), shuffled.getOrNull(1), fresh.getOrNull(1), shuffled.getOrNull(2)) +
            shuffled.drop(3)
        val seen = HashSet<String>()
        return order.filterNotNull().filter { seen.add(it.id) }.take(size)
    }

    /** Movies: resume movies. Shows: resume episodes, then Next Up without S1E1. Deduplicated by Id. */
    fun upNext(tab: HomeTab, resume: List<Item>, nextUp: List<Item>): List<Item> {
        val wanted = if (tab == HomeTab.Shows) "Episode" else "Movie"
        val started = nextUp.filter { (it.parentIndexNumber ?: 1) > 1 || (it.indexNumber ?: 1) > 1 }
        val seen = HashSet<String>()
        return (resume + if (tab == HomeTab.Shows) started else emptyList())
            .filter { it.type == wanted && seen.add(it.id) }
    }

    /** One shelf per genre with 3 or more titles, sorted by name. */
    fun genreShelves(items: List<Item>): List<Shelf> {
        val by = sortedMapOf<String, MutableList<Item>>()
        for (i in items) for (g in i.genres) by.getOrPut(g) { mutableListOf() }.add(i)
        return by.filter { it.value.size >= 3 }.map { Shelf(it.key, it.value) }
    }

    fun compose(
        tab: HomeTab,
        alphabetical: List<Item>,
        recentlyAdded: List<Item>,
        pool: List<Item>,
        latest: List<Item>,
        resume: List<Item>,
        nextUp: List<Item>,
        date: LocalDate,
    ): Home {
        val shelves = buildList {
            if (alphabetical.isNotEmpty()) add(Shelf(tab.title, alphabetical))
            if (recentlyAdded.isNotEmpty()) add(Shelf("Recently Added", recentlyAdded))
            addAll(genreShelves(alphabetical))
        }
        return Home(hero(pool, latest, date), upNext(tab, resume, nextUp), shelves)
    }

    /** "2023 · PG-13 · 1 h 58 min · Drama, Romance" */
    fun metaLine(item: Item): String = listOfNotNull(
        item.productionYear?.toString(),
        item.officialRating?.takeIf { it.isNotBlank() },
        runtime(item.runTimeTicks).takeIf { it.isNotEmpty() },
        item.genres.take(3).joinToString(", ").takeIf { it.isNotEmpty() },
    ).joinToString(" · ")

    /** "1 h 58 min"; empty under 60 s (trailers and test clips), as on Apple clients. */
    fun runtime(ticks: Long): String {
        if (ticks < 60L * 10_000_000) return ""
        val min = maxOf(1L, Math.round(ticks / 6e8))
        return if (min >= 60) "${min / 60} h" + (if (min % 60 != 0L) " ${min % 60} min" else "") else "$min min"
    }
}

/** The Home requests of docs/native-clients.md § 4, composed off-main for [tab]. */
suspend fun loadHome(api: CorrosionApi, tab: HomeTab, date: LocalDate): Home = coroutineScope {
    val type = tab.itemType
    val az = async { api.items("Recursive" to "true", "IncludeItemTypes" to type, "SortBy" to "SortName", "SortOrder" to "Ascending", "Limit" to "60").items }
    val recent = async { api.items("Recursive" to "true", "IncludeItemTypes" to type, "SortBy" to "DateCreated", "SortOrder" to "Descending", "Limit" to "60").items }
    val pool = async { api.items("Recursive" to "true", "IncludeItemTypes" to "Movie,Series", "SortBy" to "SortName", "Limit" to "100").items }
    val latest = async { api.latest("Movie") }
    val resume = async { api.resume().items }
    val next = async { if (tab == HomeTab.Shows) api.nextUp().items else emptyList() }
    val azItems = az.await()
    val recentItems = recent.await()
    val poolItems = pool.await()
    val latestItems = latest.await()
    val resumeItems = resume.await()
    val nextItems = next.await()
    withContext(Dispatchers.Default) {
        HomeComposer.compose(tab, azItems, recentItems, poolItems, latestItems, resumeItems, nextItems, date)
    }
}
