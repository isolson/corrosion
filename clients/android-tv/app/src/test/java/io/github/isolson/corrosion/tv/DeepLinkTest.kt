package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.domain.DeepLink
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DeepLinkTest {
    @Test fun shortcutsAndMediaLinks() {
        for (section in DeepLink.Section.entries) {
            assertEquals(section, DeepLink.parse("corrosion://${section.name.lowercase()}"))
        }
        assertEquals(DeepLink.Search(), DeepLink.parse("corrosion://search"))
        assertEquals(DeepLink.Search("A & B"), DeepLink.parse("corrosion://search?q=A%20%26%20B"))
        assertEquals(DeepLink.Detail("movie-4"), DeepLink.parse("corrosion://item/movie-4"))
        assertEquals(DeepLink.Play("ep_2", 900L), DeepLink.parse("corrosion://play/ep_2?ticks=900"))
        assertEquals(DeepLink.Tune("4"), DeepLink.parse("corrosion://tune/4"))
        assertEquals(DeepLink.Tune("4"), DeepLink.parse("corrosion://live/4"))
    }

    @Test fun rejectsExternalAddressesAmbiguousPathsAndInvalidParameters() {
        for (link in listOf(
            "https://play/1", "corrosion://host@play/1", "corrosion://play:80/1", "corrosion://item",
            "corrosion://tune/a/b", "corrosion://item/%2F", "corrosion://item/..", "corrosion://play/1#2",
            "corrosion://play/1?ticks=-1", "corrosion://play/1?ticks=99999999999999999999",
            "corrosion://live?server=elsewhere", "corrosion://search?q=%00", "corrosion://search?q=a&q=b",
            "corrosion://search?q=%", "corrosion://search?q=" + "x".repeat(257),
        )) assertNull(link, DeepLink.parse(link))
    }

    @Test fun respectsTheCurrentProfilesLibraryAndLiveAccess() {
        val library = Session("test", "a", "a", "")
        val live = library.copy(liveOnly = true, liveTv = true)
        assertFalse(DeepLink.Section.Live.allowed(library))
        assertFalse(DeepLink.Tune("news").allowed(library))
        assertTrue(DeepLink.Tune("news").allowed(live))
        assertFalse(DeepLink.Section.Shows.allowed(live))
        assertFalse(DeepLink.Play("1").allowed(live))
        assertTrue(DeepLink.Search().allowed(live))
    }
}
