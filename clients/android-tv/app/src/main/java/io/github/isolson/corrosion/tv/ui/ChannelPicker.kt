package io.github.isolson.corrosion.tv.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.isolson.corrosion.tv.domain.GuideComposer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** D-pad browsing never opens a tuner until the selection settles or the viewer presses Select. */
internal class ChannelPicker(private val scope: CoroutineScope, private val tune: (String) -> Unit) {
    var target by mutableStateOf<String?>(null)
        private set
    private var timeout: Job? = null
    private var origin: String? = null

    fun step(current: String, order: List<String>, delta: Int) {
        if (order.size < 2 || current !in order) return cancel()
        val previous = target
        if (previous == null) origin = current
        target = if (previous == null) current else GuideComposer.zap(order, previous, delta) ?: previous
        timeout?.cancel()
        timeout = scope.launch {
            delay(if (previous == null) 3_000 else 1_200)
            commit()
        }
    }

    fun commit() {
        val selected = target?.takeUnless { it == origin }
        cancel()
        selected?.let(tune)
    }

    fun cancel() {
        timeout?.cancel()
        timeout = null
        target = null
        origin = null
    }
}
