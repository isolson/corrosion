package io.github.isolson.corrosion.tv.domain

/** Budget compressed sample queues separately from decoded frames, artwork and the UI heap. */
internal data class PlaybackMemory(val heapMiB: Int, val constrained: Boolean) {
    fun targetBytes(live: Boolean, preview: Boolean): Int? {
        if (!constrained) return null
        val limitMiB = when {
            preview -> 4
            live -> 8
            else -> 16
        }
        return (heapMiB / 8).coerceIn(2, limitMiB) * 1024 * 1024
    }
}
