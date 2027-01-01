package io.github.isolson.corrosion.tv.domain

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Brings a VOD player back after a transient error. ExoPlayer keeps its position when it fails, so
 * [reload] only has to prepare it again. Runs on the player's thread, and [scope] ends with the player.
 */
class VodReconnect(
    private val scope: CoroutineScope,
    private val reload: () -> Unit,
    private val giveUp: () -> Unit,
    /** 12 s in total, enough for a server restart. */
    private val delaysMs: List<Long> = listOf(1_000, 3_000, 8_000),
    /** Steady playback that restores the full set of attempts. */
    private val steadyMs: Long = 60_000,
) {
    private var attempts = 0
    private var lost = false
    private var pending: Job? = null
    private var steady: Job? = null

    /** The player stopped on a transient error. While paused, it waits for Play. */
    fun failed(playWhenReady: Boolean) {
        reset(keepAttempts = true)
        lost = true
        if (!playWhenReady) return
        val wait = delaysMs.getOrNull(attempts) ?: return giveUp()
        attempts++
        pending = scope.launch {
            delay(wait)
            lost = false
            reload()
        }
    }

    /** A pause holds the reconnect. Play resumes it at once with a full set of attempts. */
    fun playWhenReadyChanged(playWhenReady: Boolean) {
        if (!lost) return
        reset()
        if (playWhenReady) reload() else lost = true
    }

    fun playingChanged(isPlaying: Boolean) {
        steady?.cancel()
        if (isPlaying && attempts > 0) steady = scope.launch {
            delay(steadyMs)
            attempts = 0
        }
    }

    /** Another file replaces the failed one. */
    fun reset(keepAttempts: Boolean = false) {
        pending?.cancel()
        steady?.cancel()
        lost = false
        if (!keepAttempts) attempts = 0
    }
}
