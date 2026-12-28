package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.ui.ChannelPicker
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ChannelPickerTest {
    private val order = listOf("1", "2", "3")

    @Test fun noInvisibleSelectionWithMissingOrSingleChannel() = runTest {
        val picker = ChannelPicker(this) { error("unexpected tune") }
        for (channels in listOf(emptyList(), listOf("1"), listOf("2", "3"))) {
            picker.step("1", channels, 1)
            assertNull(picker.target)
        }
    }

    @Test fun firstPressRevealsThenClosesWithoutTuning() = runTest {
        val picker = ChannelPicker(this) { error("unexpected tune") }
        picker.step("2", order, 1)
        advanceTimeBy(2_999)
        assertEquals("2", picker.target)
        advanceUntilIdle()
        assertNull(picker.target)
    }

    @Test fun wrapsAndTunesOnlyOnceAfterTheFinalStep() = runTest {
        val tunes = mutableListOf<String>()
        val picker = ChannelPicker(this) { tunes.add(it) }
        picker.step("3", order, 1)
        picker.step("3", order, 1)
        assertEquals("1", picker.target)
        advanceTimeBy(1_000)
        picker.step("3", order, 1)
        advanceTimeBy(1_199)
        assertTrue(tunes.isEmpty())
        advanceUntilIdle()
        assertEquals(listOf("2"), tunes)
        assertNull(picker.target)
    }

    @Test fun backCancelsAndSelectCommitsImmediatelyWithoutASecondTune() = runTest {
        val tunes = mutableListOf<String>()
        val picker = ChannelPicker(this) { tunes.add(it) }
        repeat(2) { picker.step("1", order, -1) }
        picker.cancel()
        advanceUntilIdle()
        assertTrue(tunes.isEmpty())
        repeat(2) { picker.step("1", order, -1) }
        picker.commit()
        assertEquals(listOf("3"), tunes)
        advanceUntilIdle()
        assertEquals(listOf("3"), tunes)
    }
}
