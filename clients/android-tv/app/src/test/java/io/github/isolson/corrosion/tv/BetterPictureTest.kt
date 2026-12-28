package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.ApiException
import io.github.isolson.corrosion.tv.data.PictureOffer
import io.github.isolson.corrosion.tv.domain.LiveTune
import io.github.isolson.corrosion.tv.domain.PictureTuner
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import io.github.isolson.corrosion.tv.ui.BetterPicture
import io.github.isolson.corrosion.tv.ui.LivePlayerViewModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class BetterPictureTest {
    private class Fake : PictureTuner, PictureChoices {
        val closed = mutableListOf<String>()
        val enabled = mutableSetOf<String>()
        var opens = 0
        var probes = 0
        var error: Int? = null
        var gate: CompletableDeferred<Unit>? = null
        var current = LiveTune("a", "primary", "initial", null)

        override fun enabled(id: String) = id in enabled
        override fun set(id: String, enabled: Boolean) {
            if (enabled) this.enabled.add(id) else this.enabled.remove(id)
        }
        override suspend fun tune(channelId: String) =
            LiveTune(channelId, "lease-$channelId", "url-$channelId", null).also { current = it }
        override suspend fun close(liveStreamId: String) { closed.add(liveStreamId) }
        override suspend fun pictureOffer(lease: String): PictureOffer {
            probes++
            return PictureOffer("1080p60", "better.$lease")
        }
        override suspend fun openPicture(channelId: String, token: String): LiveTune {
            check(token.substringAfter('.') == current.liveStreamId)
            opens++
            gate?.await()
            error?.let { throw ApiException(it) }
            return LiveTune(channelId, "next$opens", "feed$opens", null)
        }
    }

    private val fake = Fake()
    private fun TestScope.picture() =
        BetterPicture(fake, fake, this, this, Mutex()) { fake.current = it }.also {
            it.standard(fake.current)
            advanceTimeBy(3_000)
            assertEquals(0, fake.probes)
            runCurrent()
        }

    @Test fun frameGatesBothDirectionsAndReturnRefreshesTheOffer() = runTest {
        val picture = picture()
        assertEquals("Better Picture", picture.ui.value.label)
        assertEquals(0, fake.opens)
        picture.press()
        runCurrent()
        assertTrue(fake.enabled("a"))
        assertTrue(fake.closed.isEmpty())
        val first = picture.ui.value.incoming!!
        picture.setPlaying(false)
        assertFalse(picture.promote(first))
        picture.setPlaying(true)
        assertTrue(picture.promote(first))
        assertFalse(picture.promote(first))
        runCurrent()
        assertEquals(listOf("primary"), fake.closed)
        assertTrue(picture.ui.value.sharp)
        picture.press()
        runCurrent()
        assertTrue(picture.promote(picture.ui.value.incoming!!))
        runCurrent()
        assertEquals(2, fake.probes)
        assertFalse(fake.enabled("a"))
        assertFalse(picture.ui.value.sharp)
        assertEquals(listOf("primary", "next1"), fake.closed)
    }

    @Test fun longPauseFreesHiddenLeaseAndResumeRestartsExactlyOnce() = runTest {
        val picture = picture()
        picture.press()
        picture.setPlaying(false)
        advanceTimeBy(12_001)
        assertEquals(listOf("next1"), fake.closed)
        assertTrue(picture.ui.value.held)
        assertNull(picture.ui.value.incoming)
        repeat(2) { picture.setPlaying(true) }
        runCurrent()
        assertEquals(2, fake.opens)
        assertTrue(picture.promote(picture.ui.value.incoming!!))
    }

    @Test fun cancelWhileOpeningAndZapCloseStaleResultsBeforeReuse() = runTest {
        val picture = picture()
        fake.gate = CompletableDeferred()
        picture.press()
        runCurrent()
        picture.press()
        assertFalse(fake.enabled("a"))
        picture.press()
        runCurrent()
        assertEquals(1, fake.opens)
        fake.gate!!.complete(Unit)
        runCurrent()
        assertEquals(listOf("next1"), fake.closed)
        val late = picture.ui.value.incoming!!
        picture.reset()
        assertFalse(picture.promote(late))
        runCurrent()
        assertEquals(listOf("next1", "next2"), fake.closed)
    }

    @Test fun timeoutAndBusyKeepOriginalAndFailedReturnKeepsSharp() = runTest {
        val picture = picture()
        picture.press()
        advanceTimeBy(4_001)
        assertEquals("Still trying…", picture.ui.value.label)
        advanceTimeBy(8_000)
        assertEquals("Couldn't get better picture", picture.ui.value.label)
        assertEquals(listOf("next1"), fake.closed)
        fake.error = 429
        picture.press()
        runCurrent()
        assertEquals("All streams are in use", picture.ui.value.label)
        assertEquals("initial", fake.current.url)
        fake.error = null
        picture.press()
        runCurrent()
        assertTrue(picture.promote(picture.ui.value.incoming!!))
        for (code in listOf(429, 500)) {
            fake.error = code
            picture.press()
            runCurrent()
            assertEquals(if (code == 429) "All streams are in use" else "Couldn't go back", picture.ui.value.label)
            assertTrue(picture.ui.value.sharp)
            assertEquals("feed3", fake.current.url)
        }
    }

    @Test fun rememberedUpgradeIsSilentAndDropDoesNotLoop() = runTest {
        fake.set("a", true)
        val picture = picture()
        assertTrue(picture.ui.value.silent)
        assertTrue(picture.promote(picture.ui.value.incoming!!))
        picture.dropped()
        assertNull(picture.ui.value.label)
        picture.standard(LiveTune("a", "fallback", "fallback", null))
        assertEquals("Back to standard picture", picture.ui.value.label)
        advanceTimeBy(3_001)
        assertEquals(1, fake.opens)
        assertEquals("Better Picture", picture.ui.value.label)
    }

    @Test fun decoderFailureAndLateOpenAfterExitNeverReplaceThePicture() = runTest {
        val picture = picture()
        picture.press()
        runCurrent()
        val stale = picture.ui.value.incoming!!
        picture.decoderFailed(stale)
        fake.gate = CompletableDeferred()
        picture.press()
        runCurrent()
        picture.reset()
        fake.gate!!.complete(Unit)
        runCurrent()
        assertFalse(picture.promote(stale))
        assertEquals(listOf("next1", "next2"), fake.closed)
        assertEquals("initial", fake.current.url)
    }

    @Test fun zapDuringOpenClosesBothLeasesAndHomeClosesTheNewChannel() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        val store = ViewModelStore()
        val app = this
        try {
            val vm = ViewModelProvider.create(store, viewModelFactory {
                initializer {
                    LivePlayerViewModel(fake, { emptyList() }, { emptyList() }, "a", app, choices = fake)
                }
            })[LivePlayerViewModel::class]
            advanceTimeBy(3_001)
            fake.gate = CompletableDeferred()
            checkNotNull(vm.picture).press()
            runCurrent()
            vm.select("b")
            runCurrent()
            assertNull(vm.ui.value.url)
            fake.gate!!.complete(Unit)
            runCurrent()
            assertEquals("url-b", vm.ui.value.url)
            assertEquals(listOf("next1", "lease-a"), fake.closed)
            advanceTimeBy(3_001)
            checkNotNull(vm.picture).press()
            runCurrent()
            store.clear()
            runCurrent()
            assertEquals(listOf("next1", "lease-a", "next2", "lease-b"), fake.closed)
        } finally {
            store.clear()
            Dispatchers.resetMain()
        }
    }
}
