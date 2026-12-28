package io.github.isolson.corrosion.tv.ui

import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DecoderCounters
import androidx.media3.exoplayer.analytics.AnalyticsListener

/** Benchmark builds only. Never log media metadata, errors, the timeline or event objects. */
@OptIn(UnstableApi::class)
internal class PlaybackMetrics(private val mode: String, private var playRequested: Boolean) : AnalyticsListener {
    private var started = false
    private var bufferingSince: Long? = null
    private var firstBuffer: Long? = null
    private var ready = false

    private fun reset() {
        ready = false
        started = false
        firstBuffer = null
        bufferingSince = null
    }

    override fun onMediaItemTransition(eventTime: AnalyticsListener.EventTime, mediaItem: MediaItem?, reason: Int) {
        reset()
    }

    override fun onPlayWhenReadyChanged(eventTime: AnalyticsListener.EventTime, playWhenReady: Boolean, reason: Int) {
        playRequested = playWhenReady
        if (!playWhenReady) bufferingSince = null
    }

    override fun onPositionDiscontinuity(
        eventTime: AnalyticsListener.EventTime,
        oldPosition: Player.PositionInfo,
        newPosition: Player.PositionInfo,
        reason: Int,
    ) {
        if (reason == Player.DISCONTINUITY_REASON_SEEK || reason == Player.DISCONTINUITY_REASON_SEEK_ADJUSTMENT) {
            bufferingSince = null
            ready = false
        }
    }

    override fun onRenderedFirstFrame(eventTime: AnalyticsListener.EventTime, output: Any, renderTimeMs: Long) {
        firstBuffer?.let { start ->
            Log.i(TAG, "$mode firstFrameMs=${(renderTimeMs - start).coerceAtLeast(0)}")
            firstBuffer = null
        }
    }

    override fun onPlaybackStateChanged(eventTime: AnalyticsListener.EventTime, state: Int) {
        if (state == Player.STATE_BUFFERING) {
            if (!ready && firstBuffer == null && !started) firstBuffer = eventTime.realtimeMs
            if (ready && playRequested) bufferingSince = eventTime.realtimeMs
        }
        if (state == Player.STATE_READY) {
            bufferingSince?.let { start ->
                Log.i(TAG, "$mode rebufferMs=${eventTime.realtimeMs - start}")
            }
            bufferingSince = null
            ready = true
            started = true
        }
        if (state == Player.STATE_IDLE || state == Player.STATE_ENDED) reset()
    }

    override fun onVideoDisabled(eventTime: AnalyticsListener.EventTime, decoderCounters: DecoderCounters) {
        decoderCounters.ensureUpdated()
        Log.i(
            TAG,
            "$mode rendered=${decoderCounters.renderedOutputBufferCount} dropped=${decoderCounters.droppedBufferCount}" +
                " maxConsecutiveDrops=${decoderCounters.maxConsecutiveDroppedBufferCount}",
        )
    }

    private companion object {
        const val TAG = "CorrosionFrames"
    }
}
