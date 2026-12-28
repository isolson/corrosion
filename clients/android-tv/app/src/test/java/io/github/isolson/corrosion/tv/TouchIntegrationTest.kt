package io.github.isolson.corrosion.tv

import android.view.KeyEvent
import io.github.isolson.corrosion.tv.domain.DeepLink
import io.github.isolson.corrosion.tv.ui.Connection
import io.github.isolson.corrosion.tv.ui.connection
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TouchIntegrationTest {
    @Test fun localNetworksNeedNoPublicInternetAndMeteredWarningsAreLimitedToPlayback() {
        val lan = connection(cellular = false, metered = false)
        assertNull(lan.notice(false))
        assertNull(lan.notice(true))
        assertNull(connection(cellular = true, metered = false).notice(true))
        val cell = connection(cellular = true, metered = true)
        assertNull(cell.notice(false))
        assertEquals("Streaming over cellular", cell.notice(true))
        assertEquals("Streaming on a metered network", connection(false, true).notice(true))
        assertEquals("No network connection", Connection.Offline.notice(false))
        assertEquals("No network connection", Connection.Offline.notice(true))
    }

    @Test fun controlShortcutsUseTheSameDestinationsAsProfileCheckedLinks() {
        assertEquals(DeepLink.Section.Movies, keyboardDestination(KeyEvent.KEYCODE_1))
        assertEquals(DeepLink.Section.Shows, keyboardDestination(KeyEvent.KEYCODE_2))
        assertEquals(DeepLink.Section.Live, keyboardDestination(KeyEvent.KEYCODE_3))
        assertEquals(DeepLink.Search(), keyboardDestination(KeyEvent.KEYCODE_F))
        assertEquals(DeepLink.Section.Settings, keyboardDestination(KeyEvent.KEYCODE_COMMA))
        assertNull(keyboardDestination(KeyEvent.KEYCODE_DPAD_CENTER))
        assertNull(keyboardDestination(KeyEvent.KEYCODE_BACK))
    }
}
