package io.github.isolson.corrosion.tv.domain

import io.github.isolson.corrosion.tv.data.PlaybackReport

/**
 * Reports `/Sessions/Playing`, `/Progress` every 15 s and on pause or seek, and `/Stopped` on exit.
 * [clock] is injectable so tests control the cadence. Send failures never stop playback.
 */
class PlaybackReporter(
    private val itemId: String,
    private val playSessionId: String?,
    @Volatile var mediaSourceId: String?,
    private val send: suspend (path: String, report: PlaybackReport) -> Unit,
    private val clock: () -> Long,
    private val intervalMs: Long = 15_000,
) {
    private var last = 0L
    private var started = false
    private var stopped = false

    private suspend fun post(path: String, ticks: Long, paused: Boolean) {
        last = clock()
        runCatching { send(path, PlaybackReport(itemId, ticks, playSessionId, mediaSourceId, paused)) }
    }

    suspend fun start(ticks: Long) {
        if (started || stopped) return
        started = true
        post(START, ticks, false)
    }

    /** Call often (e.g. every second). Posts progress once per interval. */
    suspend fun tick(ticks: Long, paused: Boolean) {
        if (started && !stopped && clock() - last >= intervalMs) post(PROGRESS, ticks, paused)
    }

    suspend fun pauseChanged(ticks: Long, paused: Boolean) {
        if (started && !stopped) post(PROGRESS, ticks, paused)
    }

    suspend fun seeked(ticks: Long, paused: Boolean) = pauseChanged(ticks, paused)

    suspend fun stop(ticks: Long) {
        if (stopped) return
        stopped = true
        if (!started) return
        post(STOPPED, ticks, false)
    }

    companion object {
        const val START = "/Sessions/Playing"
        const val PROGRESS = "/Sessions/Playing/Progress"
        const val STOPPED = "/Sessions/Playing/Stopped"
        const val TICKS_PER_MS = 10_000L
    }
}
