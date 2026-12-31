package io.github.isolson.corrosion.tv.domain

import io.github.isolson.corrosion.tv.data.Item

/** Opt-in "Are you still watching?" rule, shared with the Apple and web clients. */
object StillWatching {
    const val EPISODE_LIMIT = 3
    const val IDLE_LIMIT_MS = 90 * 60 * 1000L

    fun shouldAsk(enabled: Boolean, episodesSinceInteraction: Int, msSinceInteraction: Long): Boolean =
        enabled && (episodesSinceInteraction >= EPISODE_LIMIT || msSinceInteraction >= IDLE_LIMIT_MS)

    /** "S1, E2 · Name" for the prompt; just the name when the numbers are unknown. */
    fun label(next: Item): String {
        val code = if (next.parentIndexNumber != null && next.indexNumber != null) "S${next.parentIndexNumber}, E${next.indexNumber}" else null
        return listOfNotNull(code, next.name.takeIf { it.isNotEmpty() }).joinToString(" · ")
    }
}

/**
 * Counts auto-advanced episodes and time since the last user interaction. Lives outside the
 * player screen because each episode gets a fresh screen.
 */
class StillWatchingTracker(private val clock: () -> Long) {
    var episodes = 0
        private set
    private var lastInteractionMs = clock()

    fun interacted(nowMs: Long = clock()) {
        episodes = 0
        lastInteractionMs = nowMs
    }

    /** Call when an episode ends and autoplay would advance. True means ask before playing the next one. */
    fun episodeEnded(enabled: Boolean, nowMs: Long = clock()): Boolean {
        episodes += 1
        return StillWatching.shouldAsk(enabled, episodes, nowMs - lastInteractionMs)
    }
}
