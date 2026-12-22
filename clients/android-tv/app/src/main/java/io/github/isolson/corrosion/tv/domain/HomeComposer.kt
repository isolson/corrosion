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

    /**
     * Fisher-Yates driven by SplitMix64 seeded with the FNV-1a hash of [seed]'s UTF-8 bytes.
     * Bit-identical to the Apple `HomeComposer.seededShuffle`, so genre shelves match across clients.
     */
    fun <T> seededShuffle(list: List<T>, seed: String): List<T> {
        var state = 0xcbf29ce484222325UL
        for (b in seed.toByteArray(Charsets.UTF_8)) state = (state xor b.toUByte().toULong()) * 0x100000001b3UL
        val out = list.toMutableList()
        for (i in out.size - 1 downTo 1) {
            state += 0x9e3779b97f4a7c15UL
            var z = state
            z = (z xor (z shr 30)) * 0xbf58476d1ce4e5b9UL
            z = (z xor (z shr 27)) * 0x94d049bb133111ebUL
            z = z xor (z shr 31)
            val j = (z % (i + 1).toULong()).toInt()
            val tmp = out[i]; out[i] = out[j]; out[j] = tmp
        }
        return out
    }

    /**
     * One shelf per genre with at least [minimum] titles, sorted by name. Each shelf has its own
     * order for the [day]. A title already in the first [lead] places of [featured] or of an earlier
     * shelf moves behind the titles not yet shown, so the first cards of stacked shelves do not repeat.
     * Titles are ordered by Id before the shuffle: the random sample arrives in a new order on every
     * fetch, and the day's order must not depend on it.
     */
    fun genreShelves(items: List<Item>, day: String, featured: List<Item> = emptyList(), lead: Int = 6, minimum: Int = 3): List<Shelf> {
        val buckets = LinkedHashMap<String, MutableList<Item>>()
        for (i in items.sortedBy { it.id }) for (g in i.genres) if (g.isNotEmpty()) buckets.getOrPut(g) { mutableListOf() }.add(i)
        val shown = featured.mapTo(HashSet()) { it.id }
        return buckets.filter { it.value.size >= minimum }.entries
            .sortedWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.key })
            .map { (genre, titles) ->
                val (fresh, seen) = seededShuffle(titles, "$day|$genre").partition { it.id !in shown }
                val ordered = fresh + seen
                ordered.take(lead).forEach { shown += it.id }
                Shelf(genre, ordered)
            }
    }

    /** Folders are never titles, except a series. */
    fun titles(items: List<Item>): List<Item> = items.filter { !it.isFolder || it.type == "Series" }

    fun compose(
        tab: HomeTab,
        alphabetical: List<Item>,
        recentlyAdded: List<Item>,
        pool: List<Item>,
        latest: List<Item>,
        resume: List<Item>,
        nextUp: List<Item>,
        date: LocalDate,
        sample: List<Item> = emptyList(),
    ): Home {
        val hero = hero(pool, latest, date)
        val upNext = upNext(tab, resume, nextUp)
        // The shelves above the genres show their first six cards on screen.
        val featured = hero + upNext + alphabetical.take(6) + recentlyAdded.take(6)
        val seen = HashSet<String>()
        val source = (titles(sample) + recentlyAdded).filter { seen.add(it.id) }
        val shelves = buildList {
            if (alphabetical.isNotEmpty()) add(Shelf(tab.title, alphabetical))
            if (recentlyAdded.isNotEmpty()) add(Shelf("Recently Added", recentlyAdded))
            addAll(genreShelves(source, dayKey(date), featured))
        }
        return Home(hero, upNext, shelves)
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

/** A random library sample for the genre shelves, fetched once a day so shelves stay put between loads. */
class GenrePool {
    @Volatile var day: String? = null
    @Volatile var items: List<Item> = emptyList()
}

/** The Home requests of docs/native-clients.md § 4, composed off-main for [tab]. */
suspend fun loadHome(api: CorrosionApi, tab: HomeTab, date: LocalDate, genrePool: GenrePool = GenrePool()): Home = coroutineScope {
    val type = tab.itemType
    val day = HomeComposer.dayKey(date)
    val sample = async {
        if (genrePool.day != day) {
            runCatching {
                api.items("Recursive" to "true", "IncludeItemTypes" to type, "SortBy" to "Random", "Limit" to "300").items
            }.onSuccess { genrePool.items = it; genrePool.day = day }
        }
        genrePool.items
    }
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
    val sampleItems = sample.await()
    withContext(Dispatchers.Default) {
        HomeComposer.compose(tab, azItems, recentItems, poolItems, latestItems, resumeItems, nextItems, date, sampleItems)
    }
}
