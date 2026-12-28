package io.github.isolson.corrosion.tv.domain

import androidx.compose.runtime.Immutable
import io.github.isolson.corrosion.tv.data.Item
import java.time.Duration
import java.time.Instant

/** One block in a guide grid row, clipped to the window. [program] is null for a gap without guide data. */
@Immutable
data class GridCell(
    val id: String,
    val program: Item?,
    val start: Instant,
    val end: Instant,
    /** The programme started before the window; the grid shows it cut at the left edge. */
    val continued: Boolean,
    /** Pre-parsed programme bounds so [isAiring] avoids re-parsing RFC 3339 strings during recomposition. */
    val programStart: Instant? = null,
    val programEnd: Instant? = null,
) {
    val minutes: Double get() = Duration.between(start, end).seconds / 60.0

    /** On now at [at]. */
    fun isAiring(at: Instant): Boolean {
        val p = program ?: return false
        val s = programStart ?: GuideComposer.instant(p.startDate) ?: start
        val e = programEnd ?: GuideComposer.instant(p.endDate) ?: end
        return s <= at && at < e
    }
}

@Immutable
data class GridRow(val channel: Item, val cells: List<GridCell>)

/** The classic time grid: channels down, half-hour slots across. Same rules as the Apple `GuideGrid`. */
object GuideGrid {
    const val SLOT_SECONDS = 30L * 60

    /** The half hour at or before [at]. */
    fun slotStart(at: Instant): Instant = Instant.ofEpochSecond(Math.floorDiv(at.epochSecond, SLOT_SECONDS) * SLOT_SECONDS)

    /** [count] slot starts from [start]. */
    fun slots(start: Instant, count: Int): List<Instant> = (0 until maxOf(0, count)).map { start.plusSeconds(it * SLOT_SECONDS) }

    private class Timed(val item: Item, val start: Instant, val end: Instant)

    /**
     * One row per channel in the given order. Programmes are clipped to [[start], [end]); overlaps are
     * cut at the earlier programme's end; holes become gap cells, so every row covers the whole window
     * and focus can move along it.
     */
    fun rows(channels: List<Item>, programs: List<Item>, start: Instant, end: Instant): List<GridRow> {
        val byChannel = HashMap<String, MutableList<Timed>>()
        for (p in programs) {
            val ch = p.channelId ?: continue
            val s = GuideComposer.instant(p.startDate) ?: continue
            val e = GuideComposer.instant(p.endDate) ?: continue
            if (e > start && s < end && e > s) byChannel.getOrPut(ch) { ArrayList() }.add(Timed(p, s, e))
        }
        return channels.map { channel ->
            val timed = byChannel[channel.id].orEmpty().sortedWith(compareBy<Timed>({ it.start }, { it.end }))
            val cells = ArrayList<GridCell>()
            var cursor = start
            fun gap(stop: Instant) {
                if (stop <= cursor) return
                cells += GridCell("${channel.id}|gap|${cursor.epochSecond}", null, cursor, stop, continued = false)
                cursor = stop
            }
            for (t in timed) {
                val s = maxOf(t.start, cursor)
                val e = minOf(t.end, end)
                if (e <= s) continue
                gap(s)
                cells += GridCell(
                    id = "${channel.id}|${t.item.id}|${s.epochSecond}",
                    program = t.item,
                    start = s,
                    end = e,
                    continued = t.start < s,
                    programStart = t.start,
                    programEnd = t.end,
                )
                cursor = e
            }
            gap(end)
            GridRow(channel, cells)
        }
    }

    /** The cell in [row] that covers [at], else the last cell. */
    fun cell(row: GridRow, at: Instant): GridCell? = row.cells.firstOrNull { it.start <= at && at < it.end } ?: row.cells.lastOrNull()

    private val countryTag = Regex("^[A-Z]{2,3}\\s*[:|]\\s*")

    /**
     * "ESPN" for "US: ESPN". Drops a leading two- or three-letter country tag followed by ":" or "|",
     * which IPTV playlists put on every channel.
     */
    fun displayName(name: String): String {
        val trimmed = name.trim()
        val match = countryTag.find(trimmed) ?: return trimmed
        val rest = trimmed.substring(match.range.last + 1)
        return rest.ifEmpty { trimmed }
    }
}
