package io.github.isolson.corrosion.tv.domain

import androidx.compose.runtime.Immutable
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import java.time.Instant
import java.time.OffsetDateTime
import java.time.temporal.ChronoUnit

@Immutable
data class GuideRow(val channel: Item, val now: Item?, val next: Item?)

/** Pure guide composition: now/next per channel, progress, zap order. */
object GuideComposer {
    /** Fast zero-regex RFC 3339 parser (`YYYY-MM-DDTHH:MM:SS[.fff](Z|±HH:MM)`), falling back to `OffsetDateTime.parse`. */
    fun instant(s: String?): Instant? {
        if (s.isNullOrEmpty()) return null
        parseRfc3339Fast(s)?.let { return it }
        return runCatching { OffsetDateTime.parse(s).toInstant() }.getOrNull()
    }

    private fun parseRfc3339Fast(s: String): Instant? {
        val n = s.length
        if (n < 20) return null
        if (s[4] != '-' || s[7] != '-' || (s[10] != 'T' && s[10] != 't' && s[10] != ' ') || s[13] != ':' || s[16] != ':') {
            return null
        }
        fun num2(i: Int): Int {
            val a = s[i].code - 48
            val b = s[i + 1].code - 48
            if (a !in 0..9 || b !in 0..9) return -1
            return a * 10 + b
        }
        val y1 = num2(0); val y2 = num2(2)
        val month = num2(5); val day = num2(8)
        val hour = num2(11); val minute = num2(14); val second = num2(17)
        if (y1 < 0 || y2 < 0 || month !in 1..12 || day !in 1..31 || hour !in 0..23 || minute !in 0..59 || second !in 0..60) {
            return null
        }
        val year = y1 * 100 + y2
        var idx = 19
        var nanos = 0
        if (idx < n && s[idx] == '.') {
            idx++
            var scale = 100_000_000
            var digits = 0
            while (idx < n) {
                val d = s[idx].code - 48
                if (d !in 0..9) break
                if (scale > 0) {
                    nanos += d * scale
                    scale /= 10
                }
                digits++
                idx++
            }
            if (digits == 0) return null
        }
        if (idx >= n) return null
        val tz = s[idx]
        val tzOffsetSeconds = when (tz) {
            'Z', 'z' -> if (idx + 1 == n) 0 else return null
            '+', '-' -> {
                if (idx + 6 != n || s[idx + 3] != ':') return null
                val tzH = num2(idx + 1)
                val tzM = num2(idx + 4)
                if (tzH !in 0..23 || tzM !in 0..59) return null
                val sign = if (tz == '+') 1 else -1
                sign * (tzH * 3600 + tzM * 60)
            }
            else -> return null
        }
        val y = year - if (month <= 2) 1 else 0
        val era = (if (y >= 0) y else y - 399) / 400
        val yoe = y - era * 400
        val doy = (153 * (month + if (month > 2) -3 else 9) + 2) / 5 + day - 1
        val doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        val days = era.toLong() * 146_097L + doe.toLong() - 719_468L
        val epochSeconds = days * 86_400L + (hour * 3600 + minute * 60 + second - tzOffsetSeconds).toLong()
        return Instant.ofEpochSecond(epochSeconds, nanos.toLong())
    }

    private fun channelNumber(c: Item) = c.number?.toIntOrNull() ?: Int.MAX_VALUE

    fun sortChannels(channels: List<Item>) = channels.sortedBy { channelNumber(it) }

    private data class TimedProgram(val item: Item, val start: Instant?, val end: Instant?)

    /**
     * [airing] from `IsAiring=true`; [upcoming] from `MinStartDate=<now>`.
     * Groups programs by `channelId` and parses timestamps once: O(C log C + A + U).
     */
    fun rows(channels: List<Item>, airing: List<Item>, upcoming: List<Item>, now: Instant): List<GuideRow> {
        val airingByChannel = HashMap<String, MutableList<TimedProgram>>(channels.size * 2)
        for (p in airing) {
            val chId = p.channelId ?: continue
            airingByChannel.getOrPut(chId) { ArrayList(2) }.add(TimedProgram(p, instant(p.startDate), instant(p.endDate)))
        }
        val upcomingByChannel = HashMap<String, MutableList<TimedProgram>>(channels.size * 2)
        for (p in upcoming) {
            val chId = p.channelId ?: continue
            upcomingByChannel.getOrPut(chId) { ArrayList(4) }.add(TimedProgram(p, instant(p.startDate), instant(p.endDate)))
        }
        return sortChannels(channels).map { ch ->
            val chAiring = airingByChannel[ch.id]
            val current = chAiring?.firstOrNull { tp ->
                tp.start != null && tp.start <= now && tp.end != null && tp.end > now
            }
            val after = current?.end ?: now
            var bestNext: Item? = null
            var bestStart: Instant? = null
            fun consider(list: List<TimedProgram>?) {
                if (list == null) return
                for (tp in list) {
                    if (tp.item.id == current?.item?.id) continue
                    val start = tp.start ?: continue
                    if (start >= after && (bestStart == null || start < bestStart)) {
                        bestStart = start
                        bestNext = tp.item
                    }
                }
            }
            consider(chAiring)
            consider(upcomingByChannel[ch.id])
            GuideRow(ch, current?.item, bestNext)
        }
    }

    /** Elapsed fraction of the programme in 0..1. */
    fun progress(program: Item?, now: Instant): Float {
        val start = instant(program?.startDate) ?: return 0f
        val end = instant(program?.endDate) ?: return 0f
        val total = end.toEpochMilli() - start.toEpochMilli()
        if (total <= 0) return 0f
        return ((now.toEpochMilli() - start.toEpochMilli()).toFloat() / total).coerceIn(0f, 1f)
    }

    /** Channel [delta] steps from [currentId] in [order], wrapping at both ends. */
    fun zap(order: List<String>, currentId: String, delta: Int): String? {
        if (order.isEmpty()) return null
        val i = order.indexOf(currentId).coerceAtLeast(0)
        return order[Math.floorMod(i + delta, order.size)]
    }
}

/** Channels by number, airing programmes (concurrently), then the next programme per channel. */
suspend fun loadGuide(api: CorrosionApi, now: Instant = Instant.now()): List<GuideRow> = coroutineScope {
    val channelsDeferred = async { api.channels() }
    val airing = async { api.programsAiring() }
    val channels = channelsDeferred.await()
    val upcoming = async {
        api.programsUpcoming(now.truncatedTo(ChronoUnit.SECONDS).toString(), 4 * channels.size.coerceAtLeast(1))
    }
    val airingItems = airing.await()
    val upcomingItems = upcoming.await()
    withContext(Dispatchers.Default) {
        GuideComposer.rows(channels, airingItems, upcomingItems, now)
    }
}
