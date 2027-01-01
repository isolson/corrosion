package io.github.isolson.corrosion.tv.ui

import android.os.SystemClock
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.common.Timeline
import io.github.isolson.corrosion.tv.data.CorrosionApi
import kotlinx.coroutines.delay
import kotlin.math.abs

/** Media time of the shared feed against elapsedRealtime(), independent of device clock skew. */
internal class LiveSync(freshTune: Boolean = false) {
    private var offset = 0L
    private var sampled = -16_000L
    private var threshold: Long? = if (freshTune) 120L else 750L
    private var firstPlaying: Long? = null
    private var speed = 1f
    private var progressAt = 0L
    private var progressGap = 0L
    private var suspended = false

    fun sample(date: Long?, sent: Long, received: Long) {
        if (date == null || received - sent > 250) return
        sampled = (sent + received) / 2
        offset = date - sampled
    }

    data class Correction(val speed: Float = 1f, val seek: Long? = null)

    fun correction(now: Long, start: Long, position: Long, duration: Long): Correction {
        val began = firstPlaying ?: now.also { firstPlaying = it }
        val previous = speed
        speed = 1f
        if (start == C.TIME_UNSET || now - sampled >= 16_000) return Correction()
        val target = now + offset - start
        if (target !in 0 until duration) return Correction()
        val error = target - position
        val gap = abs(error)
        // A later clock change must never cause another jump while playing.
        val initial = threshold
        threshold = null
        if (initial != null && now - began < 10_000 && gap > initial) return Correction(seek = target)
        if (gap <= 15) {
            suspended = false
            return Correction()
        }
        // Ignore clock noise once aligned and abandon a correction that never converges.
        if (suspended) return Correction()
        val direction = if (error > 0) 1.005f else 0.995f
        if ((previous == 1f && gap > 50) || previous == direction) {
            if (previous == 1f || progressGap - gap >= 50) {
                progressAt = now
                progressGap = gap
            }
            if (now - progressAt >= 160_000) suspended = true else speed = direction
        }
        return Correction(speed)
    }
}

internal suspend fun followLive(player: Player, api: CorrosionApi, url: String, freshTune: Boolean) {
    var sync = LiveSync(freshTune)
    val window = Timeline.Window()
    var next = 0L
    while (true) {
        delay(500)
        if (!player.playWhenReady) {
            sync = LiveSync()
            next = 0
            if (player.playbackParameters.speed != 1f) player.setPlaybackSpeed(1f)
            continue
        }
        if (!player.isPlaying || player.currentMediaItem?.localConfiguration?.uri?.toString() != url) continue
        val sent = SystemClock.elapsedRealtime()
        if (sent >= next) {
            val date = api.playoutDate(url)
            sync.sample(date, sent, SystemClock.elapsedRealtime())
            next = sent + if (date == null) 2_000 else 8_000
        }
        if (!player.isPlaying || player.currentMediaItem?.localConfiguration?.uri?.toString() != url) continue
        val timeline = player.currentTimeline
        if (timeline.isEmpty) continue
        timeline.getWindow(player.currentMediaItemIndex, window)
        val change = sync.correction(SystemClock.elapsedRealtime(), window.windowStartTimeMs, player.currentPosition, window.durationMs)
        if (player.playbackParameters.speed != change.speed) player.setPlaybackSpeed(change.speed)
        if (change.seek != null && window.isSeekable) player.seekTo(change.seek)
    }
}
