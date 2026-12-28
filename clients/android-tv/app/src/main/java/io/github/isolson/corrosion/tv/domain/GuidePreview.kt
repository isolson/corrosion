package io.github.isolson.corrosion.tv.domain

import androidx.compose.runtime.Immutable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicInteger

@Immutable
data class PreviewUi(
    /** The open stream the muted preview plays. */
    val tune: LiveTune? = null,
    /** The channel the preview shows or is about to show. */
    val targetId: String? = null,
    val tuning: Boolean = false,
    val failed: Boolean = false,
)

/**
 * The muted live preview above the guide grid. It tunes the focused channel once focus rests for
 * [delayMs], and holds at most one lease: every tune closes the previous lease first, and a
 * superseded tune closes the lease it receives. Same rules as the Apple `GuidePreview`.
 *
 * Tunes and closes run on [scope], which outlives the guide screen, so a lease issued while the
 * screen goes away is still closed.
 */
class GuidePreview(
    private val tuner: LiveTuner,
    private val scope: CoroutineScope,
    private val delayMs: Long = 2_000,
) {
    private val state = MutableStateFlow(PreviewUi())
    val ui: StateFlow<PreviewUi> = state

    private val lock = Mutex()
    private val generation = AtomicInteger()
    private var lease: LiveTune? = null
    private var pending: Job? = null
    private var opening = false

    /** Focus moved to [channelId]. Tunes it after the delay unless focus moves again. */
    fun focus(channelId: String) {
        if (opening || channelId == state.value.targetId) return
        state.update { it.copy(targetId = channelId) }
        pending?.cancel()
        pending = scope.launch {
            delay(delayMs)
            tune(channelId)
        }
    }

    /** Tunes [channelId] now, after the previous lease is closed. */
    suspend fun tune(channelId: String) {
        val mine = generation.incrementAndGet()
        state.update { it.copy(tuning = true) }
        lock.withLock {
            // PlaybackInfo must not be abandoned after the server allocated a lease.
            withContext(NonCancellable) {
                if (generation.get() != mine) return@withContext
                release()
                if (generation.get() != mine) return@withContext
                try {
                    val fresh = tuner.tune(channelId)
                    if (generation.get() != mine) {
                        runCatching { tuner.close(fresh.liveStreamId) }
                        return@withContext
                    }
                    lease = fresh
                    state.update { it.copy(tune = fresh, failed = false, tuning = false) }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    if (generation.get() == mine) state.update { it.copy(failed = true, tuning = false) }
                }
            }
        }
    }

    /** Ignore repeated Select while closing the outgoing stream. The caller can decline a stale navigation. */
    fun open(channelId: String, accept: (LiveTune?) -> Boolean) {
        if (opening) return
        opening = true
        pending?.cancel()
        pending = null
        if (state.value.targetId?.let { it != channelId } == true) generation.incrementAndGet()
        scope.launch {
            try {
                lock.withLock {
                    withContext(NonCancellable) {
                        if (lease?.channelId != channelId) release()
                        val handed = detach()
                        if (!accept(handed) && handed != null) runCatching { tuner.close(handed.liveStreamId) }
                    }
                }
            } finally {
                opening = false
            }
        }
    }

    private fun detach(): LiveTune? {
        val out = lease
        lease = null
        state.value = PreviewUi()
        return out
    }

    /** Gives the open stream to the full-screen player. The preview no longer owns the lease. */
    suspend fun handOff(): LiveTune? {
        pending?.cancel()
        return lock.withLock { detach() }
    }

    /** Stops the preview and closes its lease, once. */
    suspend fun stop() {
        pending?.cancel()
        pending = null
        generation.incrementAndGet()
        lock.withLock {
            withContext(NonCancellable) { release() }
            state.value = PreviewUi()
        }
    }

    private suspend fun release() {
        val open = lease ?: return
        lease = null
        state.update { it.copy(tune = null) }
        runCatching { tuner.close(open.liveStreamId) }
    }
}
