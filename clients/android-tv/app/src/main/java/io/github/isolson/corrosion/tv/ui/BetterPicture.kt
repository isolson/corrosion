package io.github.isolson.corrosion.tv.ui

import io.github.isolson.corrosion.tv.PictureChoices
import io.github.isolson.corrosion.tv.data.ApiException
import io.github.isolson.corrosion.tv.data.PictureOffer
import io.github.isolson.corrosion.tv.domain.LiveTune
import io.github.isolson.corrosion.tv.domain.PictureTuner
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

internal data class PictureUi(
    val quality: String? = null,
    val sharp: Boolean = false,
    val loading: Boolean = false,
    val silent: Boolean = false,
    val held: Boolean = false,
    val slow: Boolean = false,
    val notice: String? = null,
    val incoming: LiveTune? = null,
) {
    val visible get() = notice != null || (loading && !silent)
    val label get() = when {
        notice != null -> notice
        held -> "Play to resume picture change"
        loading && !silent -> when {
            sharp -> "Going back…"
            slow -> "Still trying…"
            else -> "Getting better picture…"
        }
        sharp -> quality
        quality != null -> "Better Picture"
        else -> null
    }
}

/**
 * Confined to Main like the active player. Probe without reserving a slot. Opens and closes
 * share the zap mutex and outlive the screen so even a late second lease is accounted for.
 */
internal class BetterPicture(
    private val tuner: PictureTuner,
    private val choices: PictureChoices,
    private val scope: CoroutineScope,
    private val releaseScope: CoroutineScope,
    private val lock: Mutex,
    private val adopt: (LiveTune) -> Unit,
) {
    val ui = MutableStateFlow(PictureUi())
    private var current: LiveTune? = null
    private var offer: PictureOffer? = null
    private var probe: Job? = null
    private var timer: Job? = null
    private var flash: Job? = null
    private var generation = 0L
    private var paused = false
    private var fallback = false
    private val failed = mutableSetOf<String>()

    fun reset() {
        probe?.cancel()
        flash?.cancel()
        cancelIncoming()
        fallback = false
        current = null
        offer = null
        ui.value = PictureUi()
    }

    fun standard(tune: LiveTune, delayMs: Long = 3_000) {
        probe?.cancel()
        current = tune
        if (fallback) {
            fallback = false
            notice("Back to standard picture")
        }
        probe = scope.launch {
            delay(delayMs)
            val found = try {
                tuner.pictureOffer(tune.liveStreamId)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                null // Optional endpoint, including on Jellyfin.
            } ?: return@launch
            if (current !== tune) return@launch
            offer = found
            ui.update { it.copy(quality = found.name) }
            if (!paused && tune.channelId !in failed && choices.enabled(tune.channelId)) start(silent = true)
        }
    }

    fun press() {
        val tune = current ?: return
        val state = ui.value
        if (state.quality == null) return
        flash?.cancel()
        when {
            state.loading && state.silent -> ui.update { it.copy(silent = false) }
            state.loading -> {
                choices.set(tune.channelId, state.sharp)
                cancelIncoming()
            }
            else -> {
                choices.set(tune.channelId, !state.sharp)
                start(silent = false)
            }
        }
    }

    fun setPlaying(playing: Boolean) {
        paused = !playing
        if (playing && ui.value.held) start(ui.value.silent)
    }

    private fun start(silent: Boolean) {
        val tune = current ?: return
        val token = if (ui.value.sharp) "standard.${tune.liveStreamId}" else offer?.token ?: return
        val request = ++generation
        ui.update { it.copy(loading = true, held = false, silent = silent, slow = false, notice = null) }
        timer = scope.launch {
            delay(4_000)
            ui.update { it.copy(slow = true) }
            delay(8_000)
            if (paused) {
                cancelIncoming()
                ui.update { it.copy(loading = true, held = true, silent = silent) }
            } else fail()
        }
        releaseScope.launch {
            lock.withLock {
                if (generation != request) return@withLock
                try {
                    val fresh = tuner.openPicture(tune.channelId, token)
                    if (generation == request) ui.update { it.copy(incoming = fresh) }
                    else runCatching { tuner.close(fresh.liveStreamId) }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    if (generation == request) fail(busy = e is ApiException && e.code == 429)
                }
            }
        }
    }

    private fun close(tune: LiveTune) {
        releaseScope.launch { lock.withLock { runCatching { tuner.close(tune.liveStreamId) } } }
    }

    private fun cancelIncoming() {
        generation++
        timer?.cancel()
        ui.value.incoming?.let(::close)
        ui.update { it.copy(loading = false, held = false, silent = false, slow = false, incoming = null) }
    }

    fun decoderFailed(tune: LiveTune) {
        if (ui.value.incoming === tune) fail()
    }

    private fun fail(busy: Boolean = false) {
        val state = ui.value
        cancelIncoming()
        if (!state.sharp) current?.let { failed.add(it.channelId) }
        if (!state.silent) notice(when {
            busy -> "All streams are in use"
            state.sharp -> "Couldn't go back"
            else -> "Couldn't get better picture"
        })
    }

    private fun notice(text: String?) {
        flash?.cancel()
        ui.update { it.copy(notice = text) }
        flash = scope.launch {
            delay(3_000)
            ui.update { it.copy(notice = null) }
        }
    }

    /** Called synchronously by the renderer, only after a decoded frame and STATE_READY. */
    fun promote(tune: LiveTune): Boolean {
        val old = current ?: return false
        val state = ui.value
        if (paused || state.incoming !== tune) return false
        generation++
        timer?.cancel()
        current = tune
        ui.value = if (state.sharp) PictureUi() else PictureUi(quality = state.quality, sharp = true)
        adopt(tune)
        close(old)
        if (state.sharp) {
            offer = null
            standard(tune, delayMs = 0)
        }
        if (!state.silent) notice(if (state.sharp) "Standard picture" else state.quality)
        return true
    }

    fun dropped() {
        current?.let { failed.add(it.channelId) }
        reset()
        fallback = true
    }
}
