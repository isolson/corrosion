package io.github.isolson.corrosion.tv.ui

import android.os.SystemClock
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.common.Timeline
import io.github.isolson.corrosion.tv.data.CorrosionApi
import kotlinx.coroutines.delay
import kotlin.math.abs

/** Media time of the shared feed against elapsedRealtime(), independent of device clock skew. */
internal class LiveSync {
    private var offset = 0L
    private var sampled = -16_000L
    private var sought = -16_000L

    fun sample(date: Long?, sent: Long, received: Long) {
        if (date == null || received - sent > 250) return
        sampled = (sent + received) / 2
        offset = date - sampled
    }

    data class Correction(val speed: Float = 1f, val seek: Long? = null)

    fun correction(now: Long, start: Long, position: Long, duration: Long): Correction {
        if (start == C.TIME_UNSET || now - sampled >= 16_000) return Correction()
        val target = now + offset - start
        val error = target - position
        if (target !in 0 until duration || abs(error) <= 15) return Correction()
        if (abs(error) > 750) {
            if (now - sought <= 15_000) return Correction()
            sought = now
            return Correction(seek = target)
        }
        return Correction(if (error > 0) 1.02f else 0.98f)
    }
}

internal suspend fun followLive(player: Player, api: CorrosionApi, url: String) {
    val sync = LiveSync()
    val window = Timeline.Window()
    var next = 0L
    while (true) {
        delay(500)
        if (!player.isPlaying || player.currentMediaItem?.localConfiguration?.uri?.toString() != url) continue
        val sent = SystemClock.elapsedRealtime()
        if (sent >= next) {
            sync.sample(api.playoutDate(url), sent, SystemClock.elapsedRealtime())
            next = sent + 8_000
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
