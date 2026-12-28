package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.domain.GuidePreview
import io.github.isolson.corrosion.tv.domain.LiveTune
import io.github.isolson.corrosion.tv.domain.LiveTuner
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Each lease rule of the guide preview against a scripted transport. */
@OptIn(ExperimentalCoroutinesApi::class)
class GuidePreviewTest {
    /** Scripted server: `c1`..`c3` tune to `lease-N`; anything else is a dead channel. */
    private class ScriptedTuner : LiveTuner {
        val calls = mutableListOf<String>()
        val gates = mutableMapOf<String, CompletableDeferred<Unit>>()
        override suspend fun tune(channelId: String): LiveTune {
            calls += "tune $channelId"
            gates[channelId]?.await()
            val n = channelId.removePrefix("c").toIntOrNull()?.takeIf { it in 1..3 } ?: throw IllegalStateException("dead")
            return LiveTune(channelId, "lease-$n", "/Videos/$channelId/live.m3u8?LiveStreamId=lease-$n", null)
        }
        override suspend fun close(liveStreamId: String) {
            calls += "close $liveStreamId"
        }
        val tunes get() = calls.filter { it.startsWith("tune") }
        val closes get() = calls.filter { it.startsWith("close") }
    }

    private fun TestScope.preview(t: ScriptedTuner, delayMs: Long = 2_000) = GuidePreview(t, backgroundScope, delayMs)

    @Test fun scrollingPastChannelsTunesOnlyWhereFocusRests() = runTest(StandardTestDispatcher()) {
        val t = ScriptedTuner()
        val p = preview(t)
        p.focus("c1")
        advanceTimeBy(500)
        p.focus("c2")
        advanceTimeBy(1_999)
        assertTrue("nothing tunes before focus rests 2 s", t.tunes.isEmpty())
        advanceTimeBy(2)
        runCurrent()
        assertEquals("the channel focus passed over is never tuned", listOf("tune c2"), t.tunes)
        assertEquals("lease-2", p.ui.value.tune?.liveStreamId)
        p.stop()
        assertEquals(listOf("close lease-2"), t.closes)
    }

    @Test fun eachTuneClosesThePreviousLeaseFirstAndStopClosesOnce() = runTest {
        val t = ScriptedTuner()
        val p = preview(t)
        p.tune("c1")
        p.tune("c2")
        assertEquals("the old lease closes before the next tune", listOf("tune c1", "close lease-1", "tune c2"), t.calls)
        p.stop()
        p.stop()
        assertEquals("each lease closes once", listOf("close lease-1", "close lease-2"), t.closes)
        assertNull(p.ui.value.tune)
    }

    @Test fun atMostOneLeaseAndASupersededTuneClosesItsLease() = runTest(StandardTestDispatcher()) {
        val t = ScriptedTuner()
        t.gates["c1"] = CompletableDeferred()
        val p = preview(t)
        launch { p.tune("c1") }
        runCurrent()
        assertEquals(listOf("tune c1"), t.calls)
        // Focus moved on while PlaybackInfo for c1 is in flight.
        launch { p.tune("c2") }
        runCurrent()
        t.gates.getValue("c1").complete(Unit)
        advanceUntilIdle()
        assertEquals(listOf("tune c1", "close lease-1", "tune c2"), t.calls)
        assertEquals("lease-2", p.ui.value.tune?.liveStreamId)
        p.stop()
        assertEquals(listOf("close lease-1", "close lease-2"), t.closes)
    }

    @Test fun handOffGivesTheLeaseAwayWithoutClosingIt() = runTest {
        val t = ScriptedTuner()
        val p = preview(t)
        p.tune("c1")
        assertEquals("lease-1", p.handOff()?.liveStreamId)
        p.stop()
        assertTrue("the full-screen player owns the lease now", t.closes.isEmpty())
        assertEquals("no second tune for full screen", 1, t.tunes.size)
        assertNull(p.ui.value.tune)
    }

    @Test fun repeatedSelectWhileTuningHandsOffOnceAndDoesNotStartAnotherPreview() = runTest {
        val t = ScriptedTuner()
        val p = preview(t)
        t.gates["c1"] = CompletableDeferred()
        launch { p.tune("c1") }
        runCurrent()
        val accepted = mutableListOf<String?>()
        repeat(2) { p.open("c1") { accepted.add(it?.liveStreamId) } }
        p.focus("c2")
        runCurrent()
        t.gates.getValue("c1").complete(Unit)
        advanceTimeBy(3_000)
        assertEquals(listOf("lease-1"), accepted)
        assertEquals(listOf("tune c1"), t.calls)
        assertNull(p.ui.value.tune)
    }

    @Test fun leavingDuringHandoffClosesTheLeaseAndAnotherChannelClosesBeforeOpening() = runTest {
        val t = ScriptedTuner()
        val p = preview(t)
        p.tune("c1")
        p.open("c1") { false }
        runCurrent()
        p.tune("c2")
        p.open("c3") { handed ->
            assertNull(handed)
            t.calls.add("open c3")
        }
        runCurrent()
        assertEquals(listOf("tune c1", "close lease-1", "tune c2", "close lease-2", "open c3"), t.calls)
        assertNull(p.ui.value.tune)
    }

    @Test fun stopDuringTheDelayTunesNothing() = runTest(StandardTestDispatcher()) {
        val t = ScriptedTuner()
        val p = preview(t)
        p.focus("c1")
        advanceTimeBy(1_000)
        p.stop()
        advanceTimeBy(5_000)
        runCurrent()
        assertTrue(t.tunes.isEmpty())
        assertTrue(t.closes.isEmpty())
    }

    @Test fun stopDuringATuneClosesTheLeaseItReceives() = runTest(StandardTestDispatcher()) {
        val t = ScriptedTuner()
        t.gates["c1"] = CompletableDeferred()
        val p = preview(t)
        launch { p.tune("c1") }
        runCurrent()
        // The guide closes or the app goes to the background mid-tune.
        val stopped = launch { p.stop() }
        runCurrent()
        t.gates.getValue("c1").complete(Unit)
        advanceUntilIdle()
        assertTrue(stopped.isCompleted)
        assertEquals(listOf("tune c1", "close lease-1"), t.calls)
        assertNull(p.ui.value.tune)
    }

    @Test fun aFailedTuneHoldsNoLease() = runTest {
        val t = ScriptedTuner()
        val p = preview(t)
        p.tune("c9")
        assertTrue(p.ui.value.failed)
        assertNull(p.ui.value.tune)
        p.stop()
        assertTrue(t.closes.isEmpty())
    }
}
