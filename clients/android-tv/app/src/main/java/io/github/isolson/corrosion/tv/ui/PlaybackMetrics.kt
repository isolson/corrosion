package io.github.isolson.corrosion.tv.ui

import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DecoderCounters
import androidx.media3.exoplayer.analytics.AnalyticsListener

/** Benchmark builds only. Never log media metadata, errors, the timeline or event objects. */
@OptIn(UnstableApi::class)
internal class PlaybackMetrics(private val mode: String) : AnalyticsListener {
    private var ready = false
    private var bufferingSince: Long? = null

    override fun onPlaybackStateChanged(eventTime: AnalyticsListener.EventTime, state: Int) {
        if (ready && state == Player.STATE_BUFFERING) bufferingSince = eventTime.realtimeMs
        if (state == Player.STATE_READY) {
            bufferingSince?.let { start ->
                Log.i(TAG, "$mode rebufferMs=${eventTime.realtimeMs - start}")
            }
            bufferingSince = null
            ready = true
        }
        if (state == Player.STATE_IDLE || state == Player.STATE_ENDED) {
            ready = false
            bufferingSince = null
        }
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
