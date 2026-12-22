package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.domain.BlurHash
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BlurHashTest {
    @Test fun decodesKnownHash() {
        val px = BlurHash.decode("LEHV6nWB2yk8pyo0adR*.7kCMdnj", 32, 20)!!
        assertEquals(32 * 20, px.size)
        assertTrue(px.all { (it ushr 24) == 0xff })
        assertTrue(px.any { (it and 0xffffff) != 0 })
        assertTrue("not a flat colour", px.toSet().size > 10)
    }

    @Test fun rejectsBadHash() {
        assertNull(BlurHash.decode("abc", 4, 4))
        assertNull(BlurHash.decode("LEHV6nWB2yk8pyo0adR*.7kCMdn", 4, 4))
    }
}
