package io.github.isolson.corrosion.tv.ui

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.isolson.corrosion.tv.PictureChoices
import io.github.isolson.corrosion.tv.domain.PictureTuner
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.CHANNEL_UNAVAILABLE
import io.github.isolson.corrosion.tv.domain.GuideComposer
import io.github.isolson.corrosion.tv.domain.GuideRow
import io.github.isolson.corrosion.tv.domain.LiveTune
import io.github.isolson.corrosion.tv.domain.LiveTuner
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

@Immutable
data class LiveUi(
    /** Zap order from `/LiveTv/Channels`; independent of the guide. */
    val order: List<String> = emptyList(),
    val rows: List<GuideRow> = emptyList(),
    val channels: List<Item> = emptyList(),
    val channelId: String,
    val lastChannelId: String? = null,
    val url: String? = null,
    val tuning: Boolean = true,
    val suspended: Boolean = false,
    val error: String? = null,
    /** Bumps on each zap so the 2.4 s banner restarts. */
    val zapCount: Int = 0,
    // A server may hand back the same URL after a retune.
    val tuneCount: Int = 0,
    val freshTune: Boolean = true,
) {
    override fun toString() = "LiveUi(channelId=$channelId, tuning=$tuning)"

    private val rowById: Map<String, GuideRow> by lazy(LazyThreadSafetyMode.NONE) {
        rows.associateBy { it.channel.id }
    }

    val row: GuideRow?
        get() = rowById[channelId]
            ?: channels.firstOrNull { it.id == channelId }?.let { GuideRow(it, null, null) }
}

/**
 * One active lease plus a temporary TV picture change. A zap first drops the URL (the player stops), then closes the old lease and
 * waits for the reply, then tunes. Player errors during a tune or for an older URL are ignored.
 * If cleared while a tune is in flight, any lease obtained is still closed on [releaseScope].
 */
class LivePlayerViewModel(
    private val tuner: LiveTuner,
    private val channels: suspend () -> List<Item>,
    private val guide: suspend () -> List<GuideRow>,
    start: String,
    /** Outlives this ViewModel so the last lease still closes after the screen is gone. */
    private val releaseScope: CoroutineScope,
    private val guideRefreshMs: Long = 60_000,
    /** An open stream handed over by the guide preview; adopted instead of a second tune. */
    handed: LiveTune? = null,
    choices: PictureChoices? = null,
    private val clockMs: () -> Long = { android.os.SystemClock.elapsedRealtime() },
) : ViewModel() {
    val ui = MutableStateFlow(LiveUi(channelId = start))
    private val lock = Mutex()
    private var lease: String? = null
    private var target = start
    @Volatile private var generation = 0L
    private var lastRecoveryMs: Long? = null
    private var last: String? = null
    @Volatile private var cleared = false

    internal val picture = if (choices != null && tuner is PictureTuner) {
        BetterPicture(tuner, choices, viewModelScope, releaseScope, lock) { next ->
            generation++
            lease = next.liveStreamId
            ui.update { it.copy(url = next.url, freshTune = false) }
        }
    } else null

    init {
        // A handed lease for another channel is closed by the first tune, like any old lease.
        lease = handed?.liveStreamId
        if (handed != null && handed.channelId == start) {
            ui.update { it.copy(url = handed.url, tuning = false) }
            picture?.standard(handed)
        } else {
            // Tune on releaseScope so onCleared() cancelling viewModelScope never aborts an in-flight
            // PlaybackInfo before its issued LiveStreamId can be received and closed.
            requestTune(start)
        }
        viewModelScope.launch {
            runCatching { GuideComposer.sortChannels(channels()) }
                .onSuccess { list -> ui.update { it.copy(channels = list, order = list.map(Item::id)) } }
        }
    }

    suspend fun refreshGuideWhileVisible() {
        while (true) {
            try {
                val rows = guide()
                ui.update { it.copy(rows = rows) }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // Keep the last good guide until the next refresh.
            }
            delay(guideRefreshMs)
        }
    }

    private fun requestTune(id: String) {
        val request = ++generation
        releaseScope.launch { tune(id, request) }
    }

    private suspend fun tune(id: String, request: Long) = lock.withLock {
        if (cleared || request != generation) return@withLock // a newer zap or clear superseded this one
        ui.update { it.copy(channelId = id, url = null, error = null, tuning = true, suspended = false) }
        release()
        if (cleared || request != generation) return@withLock
        try {
            val t = tuner.tune(id)
            if (cleared) {
                runCatching { tuner.close(t.liveStreamId) }
                return@withLock
            }
            lease = t.liveStreamId // set even if superseded, so the next tune closes it
            if (request == generation) {
                ui.update { it.copy(url = t.url, tuning = false, tuneCount = it.tuneCount + 1) }
                picture?.standard(t)
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            if (!cleared && request == generation) ui.update { it.copy(error = CHANNEL_UNAVAILABLE, tuning = false) }
        }
    }

    private suspend fun release() {
        lease?.let {
            lease = null
            runCatching { tuner.close(it) }
        }
    }

    fun select(id: String) {
        if (cleared) return
        if (id == target) {
            if (ui.value.suspended) resumeSuspendedStream() else retry()
            return
        }
        picture?.reset()
        lastRecoveryMs = null
        val prev = target
        last = prev
        target = id
        ui.update { it.copy(channelId = id, lastChannelId = prev, url = null, tuning = true, suspended = false, zapCount = it.zapCount + 1, freshTune = true) }
        requestTune(id)
    }

    fun zap(delta: Int) {
        val order = ui.value.order.ifEmpty { ui.value.rows.map { it.channel.id } }
        GuideComposer.zap(order, target, delta)?.let(::select)
    }

    fun lastChannel() { last?.let(::select) }

    /** Player error for [url]. Ignored while tuning or when it belongs to an older stream. */
    fun playerFailed(url: String?, playing: Boolean = false) {
        val now = ui.value
        if (cleared || now.tuning || url == null || url != now.url) return
        val time = clockMs()
        val sharp = picture?.ui?.value?.sharp == true
        if (playing && sharp) picture?.dropped() else picture?.reset()
        if (playing && (sharp || lastRecoveryMs?.let { time - it < 60_000 } != true)) {
            lastRecoveryMs = time
            retune()
            return
        }
        ui.update { it.copy(error = CHANNEL_UNAVAILABLE, url = null) }
        releaseCurrent()
    }

    private fun releaseCurrent() {
        val request = generation
        releaseScope.launch { lock.withLock { if (generation == request) release() } }
    }

    /** A long pause in the floating window must not reserve a tuner until the app is reopened. */
    fun suspendPausedStream() {
        if (cleared || ui.value.url == null) return
        picture?.reset()
        generation++
        ui.update { it.copy(url = null, suspended = true) }
        releaseCurrent()
    }

    fun resumeSuspendedStream() {
        if (!cleared && ui.value.suspended) retune()
    }

    fun retry() {
        if (cleared || ui.value.error == null) return
        lastRecoveryMs = null
        retune()
    }

    private fun retune() {
        val id = target
        ui.update { it.copy(tuning = true, suspended = false, url = null, error = null, freshTune = false) }
        requestTune(id)
    }

    override fun onCleared() {
        cleared = true
        picture?.reset()
        releaseScope.launch { lock.withLock { release() } }
    }
}
