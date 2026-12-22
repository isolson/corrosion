package io.github.isolson.corrosion.tv.ui

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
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
    val error: String? = null,
    /** Bumps on each zap so the 2.4 s banner restarts. */
    val zapCount: Int = 0,
) {
    private val rowById: Map<String, GuideRow> by lazy(LazyThreadSafetyMode.NONE) {
        rows.associateBy { it.channel.id }
    }

    val row: GuideRow?
        get() = rowById[channelId]
            ?: channels.firstOrNull { it.id == channelId }?.let { GuideRow(it, null, null) }
}

/**
 * One lease at a time. A zap first drops the URL (the player stops), then closes the old lease and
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
) : ViewModel() {
    val ui = MutableStateFlow(LiveUi(channelId = start))
    private val lock = Mutex()
    private var lease: String? = null
    private var target = start
    private var last: String? = null
    @Volatile private var cleared = false

    init {
        // A handed lease for another channel is closed by the first tune, like any old lease.
        lease = handed?.liveStreamId
        if (handed != null && handed.channelId == start) {
            ui.update { it.copy(url = handed.url, tuning = false) }
        } else {
            // Tune on releaseScope so onCleared() cancelling viewModelScope never aborts an in-flight
            // PlaybackInfo before its issued LiveStreamId can be received and closed.
            releaseScope.launch { tune(start) }
        }
        viewModelScope.launch {
            runCatching { GuideComposer.sortChannels(channels()) }
                .onSuccess { list -> ui.update { it.copy(channels = list, order = list.map(Item::id)) } }
        }
        viewModelScope.launch {
            while (true) {
                runCatching { guide() }.onSuccess { rows -> ui.update { it.copy(rows = rows) } }
                delay(guideRefreshMs)
            }
        }
    }

    private suspend fun tune(id: String) = lock.withLock {
        if (cleared || id != target) return@withLock // a newer zap or clear superseded this one
        ui.update { it.copy(channelId = id, url = null, error = null, tuning = true) }
        release()
        if (cleared || id != target) return@withLock
        try {
            val t = tuner.tune(id)
            if (cleared) {
                runCatching { tuner.close(t.liveStreamId) }
                return@withLock
            }
            lease = t.liveStreamId // set even if superseded, so the next tune closes it
            if (id == target) ui.update { it.copy(url = t.url, tuning = false) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            if (!cleared && id == target) ui.update { it.copy(error = CHANNEL_UNAVAILABLE, tuning = false) }
        }
    }

    private suspend fun release() {
        lease?.let {
            lease = null
            runCatching { tuner.close(it) }
        }
    }

    fun select(id: String) {
        if (cleared || id == target) return
        val prev = target
        last = prev
        target = id
        ui.update { it.copy(channelId = id, lastChannelId = prev, url = null, tuning = true, zapCount = it.zapCount + 1) }
        releaseScope.launch { tune(id) }
    }

    fun zap(delta: Int) {
        val order = ui.value.order.ifEmpty { ui.value.rows.map { it.channel.id } }
        GuideComposer.zap(order, target, delta)?.let(::select)
    }

    fun lastChannel() { last?.let(::select) }

    /** Player error for [url]. Ignored while tuning or when it belongs to an older stream. */
    fun playerFailed(url: String?) {
        val now = ui.value
        if (now.tuning || url == null || url != now.url) return
        ui.update { it.copy(error = CHANNEL_UNAVAILABLE, url = null) }
        releaseScope.launch { lock.withLock { release() } }
    }

    override fun onCleared() {
        cleared = true
        releaseScope.launch { lock.withLock { release() } }
    }
}
