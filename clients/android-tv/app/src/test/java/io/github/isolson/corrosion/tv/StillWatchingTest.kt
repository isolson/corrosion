package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.StillWatching
import io.github.isolson.corrosion.tv.domain.StillWatching.EPISODE_LIMIT
import io.github.isolson.corrosion.tv.domain.StillWatching.IDLE_LIMIT_MS
import io.github.isolson.corrosion.tv.domain.StillWatchingTracker
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class StillWatchingTest {
    @Test fun limitsMatchTheSharedSpec() {
        assertEquals(3, EPISODE_LIMIT)
        assertEquals(90 * 60 * 1000L, IDLE_LIMIT_MS)
    }

    @Test fun asksAfterThreeEpisodesOrNinetyMinutesWhenEnabled() {
        assertFalse(StillWatching.shouldAsk(true, 2, IDLE_LIMIT_MS - 1))
        assertTrue(StillWatching.shouldAsk(true, 3, 0))
        assertTrue(StillWatching.shouldAsk(true, 1, IDLE_LIMIT_MS))
        assertTrue(StillWatching.shouldAsk(true, 7, IDLE_LIMIT_MS * 2))
    }

    @Test fun neverAsksWhenDisabled() {
        assertFalse(StillWatching.shouldAsk(false, 3, 0))
        assertFalse(StillWatching.shouldAsk(false, 0, IDLE_LIMIT_MS))
        assertFalse(StillWatching.shouldAsk(false, 99, IDLE_LIMIT_MS * 10))
    }

    @Test fun trackerAsksOnTheThirdUnattendedEpisode() {
        var now = 0L
        val tracker = StillWatchingTracker { now }
        now += 20 * 60_000L
        assertFalse(tracker.episodeEnded(enabled = true))
        now += 20 * 60_000L
        assertFalse(tracker.episodeEnded(enabled = true))
        now += 20 * 60_000L
        assertTrue(tracker.episodeEnded(enabled = true))
        assertEquals(3, tracker.episodes)
    }

    @Test fun trackerAsksAfterNinetyIdleMinutesEvenOnTheFirstEpisode() {
        var now = 1_000L
        val tracker = StillWatchingTracker { now }
        now += IDLE_LIMIT_MS - 1
        assertFalse(tracker.episodeEnded(enabled = true, nowMs = now))
        tracker.interacted(now)
        now += IDLE_LIMIT_MS
        assertTrue(tracker.episodeEnded(enabled = true, nowMs = now))
    }

    @Test fun interactionResetsCountAndClock() {
        var now = 0L
        val tracker = StillWatchingTracker { now }
        tracker.episodeEnded(enabled = true)
        tracker.episodeEnded(enabled = true)
        now = 80 * 60_000L
        tracker.interacted()
        assertEquals(0, tracker.episodes)
        now += 30 * 60_000L
        assertFalse(tracker.episodeEnded(enabled = true))
        assertFalse(tracker.episodeEnded(enabled = true))
        assertTrue(tracker.episodeEnded(enabled = true))
    }

    @Test fun disabledTrackerStillCountsButNeverAsks() {
        var now = 0L
        val tracker = StillWatchingTracker { now }
        repeat(5) {
            now += IDLE_LIMIT_MS
            assertFalse(tracker.episodeEnded(enabled = false))
        }
        assertEquals(5, tracker.episodes)
        // Turning it on mid-binge asks at the next episode end.
        assertTrue(tracker.episodeEnded(enabled = true))
    }

    @Test fun labelShowsEpisodeCodeAndName() {
        assertEquals("S2, E5 · Pilot", StillWatching.label(Item(id = "e", name = "Pilot", type = "Episode", parentIndexNumber = 2, indexNumber = 5)))
        assertEquals("Pilot", StillWatching.label(Item(id = "e", name = "Pilot", type = "Episode")))
        assertEquals("S1, E1", StillWatching.label(Item(id = "e", type = "Episode", parentIndexNumber = 1, indexNumber = 1)))
    }
}
