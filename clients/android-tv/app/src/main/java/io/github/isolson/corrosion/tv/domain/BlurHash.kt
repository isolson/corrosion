package io.github.isolson.corrosion.tv.domain

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.pow

/**
 * Fast, allocation-lean BlurHash decoder (https://blurha.sh) with precomputed 1D cosine tables,
 * ASCII base-83 LUT, and sRGB/linear LUTs. Returns ARGB pixels, or null for any malformed input.
 */
object BlurHash {
    private const val CHARS =
        "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz#$%*+,-.:;=?@[]^_{|}~"

    private const val LINEAR_LUT_SIZE = 4096
    private const val MAX_DIM = 1024

    private val DECODE_TABLE = IntArray(128) { -1 }.apply {
        for (i in CHARS.indices) {
            this[CHARS[i].code] = i
        }
    }

    private val SRGB_TO_LINEAR = FloatArray(256) { i ->
        val v = i / 255.0
        (if (v <= 0.04045) v / 12.92 else ((v + 0.055) / 1.055).pow(2.4)).toFloat()
    }

    private val LINEAR_TO_SRGB = IntArray(LINEAR_LUT_SIZE + 1) { i ->
        val c = i.toDouble() / LINEAR_LUT_SIZE
        val s = if (c <= 0.0031308) c * 12.92 else 1.055 * c.pow(1.0 / 2.4) - 0.055
        (s * 255.0 + 0.5).toInt().coerceIn(0, 255)
    }

    private fun decode83(s: String, from: Int, to: Int): Int {
        var v = 0
        for (i in from until to) {
            val code = s[i].code
            if (code >= 128) return -1
            val d = DECODE_TABLE[code]
            if (d < 0) return -1
            v = v * 83 + d
        }
        return v
    }

    private fun linearToSrgb(v: Float): Int {
        if (v <= 0f) return 0
        if (v >= 1f) return 255
        return LINEAR_TO_SRGB[(v * LINEAR_LUT_SIZE + 0.5f).toInt()]
    }

    private fun signPow2(v: Float): Float = v * abs(v)

    fun decode(hash: String, width: Int, height: Int, punch: Double = 1.0): IntArray? {
        if (width !in 1..MAX_DIM || height !in 1..MAX_DIM || hash.length < 6) return null
        val size = decode83(hash, 0, 1)
        if (size < 0) return null
        val nx = size % 9 + 1
        val ny = size / 9 + 1
        val count = nx * ny
        if (hash.length != 4 + 2 * count) return null
        val quant = decode83(hash, 1, 2)
        if (quant < 0) return null
        val maxAc = ((quant + 1) / 166.0 * punch).toFloat()
        val dc = decode83(hash, 2, 6)
        if (dc < 0) return null

        val colors = FloatArray(count * 3)
        colors[0] = SRGB_TO_LINEAR[(dc ushr 16) and 255]
        colors[1] = SRGB_TO_LINEAR[(dc ushr 8) and 255]
        colors[2] = SRGB_TO_LINEAR[dc and 255]

        val inv9 = 1f / 9f
        for (i in 1 until count) {
            val v = decode83(hash, 4 + i * 2, 6 + i * 2)
            if (v < 0) return null
            val o = i * 3
            colors[o] = signPow2(((v / 361) - 9) * inv9) * maxAc
            colors[o + 1] = signPow2((((v / 19) % 19) - 9) * inv9) * maxAc
            colors[o + 2] = signPow2(((v % 19) - 9) * inv9) * maxAc
        }

        // Precompute 1D cosine basis tables: O(width*nx + height*ny) instead of O(width*height*nx*ny).
        val cosX = FloatArray(width * nx)
        val piOverW = PI / width
        for (x in 0 until width) {
            val row = x * nx
            val base = piOverW * x
            for (i in 0 until nx) {
                cosX[row + i] = cos(base * i).toFloat()
            }
        }
        val cosY = FloatArray(height * ny)
        val piOverH = PI / height
        for (y in 0 until height) {
            val row = y * ny
            val base = piOverH * y
            for (j in 0 until ny) {
                cosY[row + j] = cos(base * j).toFloat()
            }
        }

        val out = IntArray(width * height)
        for (y in 0 until height) {
            val yRow = y * ny
            val outRow = y * width
            for (x in 0 until width) {
                val xRow = x * nx
                var r = 0f
                var g = 0f
                var b = 0f
                for (j in 0 until ny) {
                    val cy = cosY[yRow + j]
                    val cRow = j * nx
                    for (i in 0 until nx) {
                        val basis = cosX[xRow + i] * cy
                        val o = (cRow + i) * 3
                        r += colors[o] * basis
                        g += colors[o + 1] * basis
                        b += colors[o + 2] * basis
                    }
                }
                out[outRow + x] = (0xff shl 24) or (linearToSrgb(r) shl 16) or (linearToSrgb(g) shl 8) or linearToSrgb(b)
            }
        }
        return out
    }
}

/**
 * Bounded, thread-safe LRU cache for decoded BlurHash pixel buffers.
 * Pure Kotlin so cache eviction and hit-rate behavior are directly unit-testable on the JVM.
 */
class BlurHashPixelCache(private val maxEntries: Int = 512) {
    private val map = object : LinkedHashMap<String, IntArray>(maxEntries, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, IntArray>?): Boolean =
            size > maxEntries
    }

    @Volatile var hits: Long = 0
        private set

    @Volatile var misses: Long = 0
        private set

    val size: Int get() = synchronized(map) { map.size }

    fun getOrDecode(hash: String, width: Int, height: Int): IntArray? {
        val key = "$hash:${width}x$height"
        synchronized(map) {
            map[key]?.let {
                hits++
                return it
            }
        }
        val decoded = BlurHash.decode(hash, width, height) ?: return null
        synchronized(map) {
            misses++
            map[key] = decoded
        }
        return decoded
    }

    fun getIfPresent(hash: String, width: Int, height: Int): IntArray? {
        val key = "$hash:${width}x$height"
        return synchronized(map) {
            map[key]?.also { hits++ }
        }
    }

    fun clear() = synchronized(map) {
        map.clear()
        hits = 0
        misses = 0
    }
}
