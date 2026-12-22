package io.github.isolson.corrosion.tv

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.CHANNEL_UNAVAILABLE
import io.github.isolson.corrosion.tv.domain.LiveTune
import io.github.isolson.corrosion.tv.domain.LiveTuner
import io.github.isolson.corrosion.tv.ui.LivePlayerViewModel
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class LivePlayerViewModelTest {
    private class FakeTuner : LiveTuner {
        val events = mutableListOf<String>()
        var closeGate: CompletableDeferred<Unit>? = null
        var tuneGate: CompletableDeferred<Unit>? = null
        override suspend fun tune(channelId: String): LiveTune {
            events += "tune:$channelId"
            tuneGate?.await()
            return LiveTune(channelId, "L$channelId", "url-$channelId", null)
        }
        override suspend fun close(liveStreamId: String) {
            events += "close:$liveStreamId"
            closeGate?.await()
            events += "closed:$liveStreamId"
        }
    }

    private val channels = listOf(Item("b", number = "2"), Item("a", number = "1"), Item("c", number = "3"))

    @Before fun main() = Dispatchers.setMain(Dispatchers.Unconfined)
    @After fun reset() = Dispatchers.resetMain()

    private fun vm(t: FakeTuner, start: String = "a") =
        LivePlayerViewModel(t, { channels }, { emptyList() }, start, CoroutineScope(Dispatchers.Unconfined))

    @Test fun zapClosesOldLeaseAndWaitsBeforeTuningNext() {
        val t = FakeTuner()
        val vm = vm(t)
        assertEquals("url-a", vm.ui.value.url)
        assertEquals(listOf("a", "b", "c"), vm.ui.value.order) // zap order without any guide

        t.closeGate = CompletableDeferred()
        vm.zap(1)
        // The player URL is dropped before the close goes out, and the next tune waits for the reply.
        assertNull(vm.ui.value.url)
        assertTrue(vm.ui.value.tuning)
        assertEquals(listOf("tune:a", "close:La"), t.events)

        // The old stream's player error while tuning is ignored.
        vm.playerFailed("url-a")
        assertNull(vm.ui.value.error)

        t.closeGate!!.complete(Unit)
        assertEquals(listOf("tune:a", "close:La", "closed:La", "tune:b"), t.events)
        assertEquals("url-b", vm.ui.value.url)
        assertEquals("b", vm.ui.value.channelId)

        // A late error from the previous URL is still ignored; one for the current URL is not.
        vm.playerFailed("url-a")
        assertNull(vm.ui.value.error)
        vm.playerFailed("url-b")
        assertEquals(CHANNEL_UNAVAILABLE, vm.ui.value.error)
        assertEquals("close:Lb", t.events.last { it.startsWith("close:") })
    }

    @Test fun zapWrapsAndLastChannel() {
        val t = FakeTuner()
        val vm = vm(t)
        assertNull(vm.ui.value.lastChannelId)
        vm.zap(-1)
        assertEquals("c", vm.ui.value.channelId)
        assertEquals("a", vm.ui.value.lastChannelId)
        vm.lastChannel()
        assertEquals("a", vm.ui.value.channelId)
        assertEquals("c", vm.ui.value.lastChannelId)
        assertEquals("url-a", vm.ui.value.url)
    }

    @Test fun handedLeaseFromThePreviewIsAdoptedWithoutASecondTune() {
        val t = FakeTuner()
        val handed = LiveTune("a", "Lpreview", "url-preview", null)
        val vm = LivePlayerViewModel(t, { channels }, { emptyList() }, "a", CoroutineScope(Dispatchers.Unconfined), handed = handed)
        assertEquals("url-preview", vm.ui.value.url)
        assertTrue("no second tune for full screen", t.events.isEmpty())
        // The adopted lease is this player's: a zap closes it before tuning the next channel.
        vm.zap(1)
        assertEquals(listOf("close:Lpreview", "closed:Lpreview", "tune:b"), t.events)
    }

    @Test fun handedLeaseForAnotherChannelClosesBeforeTheTune() {
        val t = FakeTuner()
        LivePlayerViewModel(t, { channels }, { emptyList() }, "a", CoroutineScope(Dispatchers.Unconfined), handed = LiveTune("c", "Lc", "url-c", null))
        assertEquals(listOf("close:Lc", "closed:Lc", "tune:a"), t.events)
    }

    @Test fun clearingMidTuneClosesInFlightLease() {
        val t = FakeTuner()
        t.tuneGate = CompletableDeferred()
        val store = ViewModelStore()
        val factory = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T =
                LivePlayerViewModel(t, { channels }, { emptyList() }, "a", CoroutineScope(Dispatchers.Unconfined)) as T
        }
        // Starts tuning "a" and suspends on tuneGate while PlaybackInfo is in flight.
        ViewModelProvider(store, factory)[LivePlayerViewModel::class.java]
        assertEquals(listOf("tune:a"), t.events)

        // User leaves the player mid-tune: ViewModelStore.clear() cancels viewModelScope and calls onCleared().
        store.clear()

        // Server responds with lease La; the ViewModel MUST still receive and close La.
        t.tuneGate!!.complete(Unit)
        assertEquals(listOf("tune:a", "close:La", "closed:La"), t.events)
    }
}
