package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.CorrosionJson
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.ItemsPage
import io.github.isolson.corrosion.tv.domain.BlurHash
import io.github.isolson.corrosion.tv.domain.BlurHashPixelCache
import io.github.isolson.corrosion.tv.domain.GuideComposer
import io.github.isolson.corrosion.tv.domain.LiveTune
import io.github.isolson.corrosion.tv.domain.LiveTuner
import io.github.isolson.corrosion.tv.domain.loadGuide
import io.github.isolson.corrosion.tv.domain.playableFor
import io.github.isolson.corrosion.tv.ui.LivePlayerViewModel
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.json.decodeFromStream
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.time.Instant
import java.util.concurrent.TimeUnit

class PerformanceBenchmarkTest {
    companion object {
        val SAMPLE_HASHES = listOf(
            "LEHV6nWB2yk8pyo0adR*.7kCMdnj",
            "LGF5]+Yk^6#M@-5c,1J5@[or[Q6.",
            "L6PZfSi_.AyE_3t7t7R**0o#DgR4",
            "LKN]Rv%2Tw=w]~RBVZRi};RPxuwH",
        )

        fun largeCatalogJson(count: Int): String = buildString(count * 500) {
            append("""{"Items":[""")
            for (i in 0 until count) {
                if (i > 0) append(',')
                val hash = SAMPLE_HASHES[i % SAMPLE_HASHES.size]
                val pos = if (i % 5 == 0) 12_000_000_000L else 0L
                val played = if (i % 3 == 0) "true" else "false"
                val fav = if (i % 7 == 0) "true" else "false"
                append(
                    """{"Id":"m$i","Name":"Feature Film Number $i","Type":"Movie",""" +
                        """"Overview":"A sweeping story about item $i in the catalog.",""" +
                        """"ProductionYear":${1980 + (i % 46)},"OfficialRating":"PG-13",""" +
                        """"RunTimeTicks":${60_000_000_000L + (i % 60) * 600_000_000L},""" +
                        """"Genres":["Drama","Action","Sci-Fi"],""" +
                        """"ImageTags":{"Primary":"p$i","Logo":"l$i"},""" +
                        """"BackdropImageTags":["b$i"],""" +
                        """"ImageBlurHashes":{"Primary":{"p$i":"$hash"},"Backdrop":{"b$i":"$hash"}},""" +
                        """"UserData":{"PlaybackPositionTicks":$pos,"Played":$played,"IsFavorite":$fav},""" +
                        """"MediaSources":[{"Id":"m$i","Container":"mp4","MediaStreams":[{"Index":0,"Type":"Video","Codec":"hevc"},{"Index":1,"Type":"Audio","Codec":"aac","Language":"eng"}]}],""" +
                        """"IsFolder":false,"DateCreated":"2026-12-19T10:15:30.000Z"}""",
                )
            }
            append("""],"TotalRecordCount":$count}""")
        }
    }

    @Test fun benchmarkBlurHash1000Decodes() {
        repeat(200) { i ->
            BlurHash.decode(SAMPLE_HASHES[i % SAMPLE_HASHES.size], 32, 20)
        }
        var checksum = 0
        val start = System.nanoTime()
        for (i in 0 until 1000) {
            val px = BlurHash.decode(SAMPLE_HASHES[i % SAMPLE_HASHES.size], 32, 20)!!
            checksum += px[0]
        }
        val ms32x20 = (System.nanoTime() - start) / 1_000_000.0

        val startSmall = System.nanoTime()
        for (i in 0 until 1000) {
            val wide = (i and 1) == 0
            val px = BlurHash.decode(SAMPLE_HASHES[i % SAMPLE_HASHES.size], if (wide) 20 else 12, if (wide) 12 else 18)!!
            checksum += px[0]
        }
        val ms20x12 = (System.nanoTime() - startSmall) / 1_000_000.0
        println("[BENCH-ANDROID] BlurHash 1000x 32x20: %.2f ms (%.3f ms/decode) | 20x12/12x18: %.2f ms (%.3f ms/decode) checksum=%d".format(ms32x20, ms32x20 / 1000.0, ms20x12, ms20x12 / 1000.0, checksum))
        assertTrue(checksum != 0)
        assertTrue("Expected optimized 1000x 20x12/12x18 BlurHash decode under 25 ms, got $ms20x12 ms", ms20x12 < 25.0)
    }

    @Test fun blurHashRejectsMalformedInputsAndBoundedCacheEvicts() {
        // Malformed inputs: bad dims, bad base-83 chars in quant/dc/ac, non-ASCII
        assertNull(BlurHash.decode(SAMPLE_HASHES[0], 0, 12))
        assertNull(BlurHash.decode(SAMPLE_HASHES[0], 20, -1))
        assertNull(BlurHash.decode(SAMPLE_HASHES[0], 2048, 12))
        assertNull(BlurHash.decode("L!HV6nWB2yk8pyo0adR*.7kCMdnj", 20, 12)) // invalid char at quant pos 1
        assertNull(BlurHash.decode("LE!V6nWB2yk8pyo0adR*.7kCMdnj", 20, 12)) // invalid char in DC
        assertNull(BlurHash.decode("L\u00FFHV6nWB2yk8pyo0adR*.7kCMdnj", 20, 12)) // non-ASCII

        val cache = BlurHashPixelCache(maxEntries = 3)
        // Populate 4 distinct hashes -> bounded at 3
        for (h in SAMPLE_HASHES) {
            assertTrue(cache.getOrDecode(h, 20, 12) != null)
        }
        assertEquals(3, cache.size)
        assertEquals(4L, cache.misses)
        assertEquals(0L, cache.hits)

        // Repeated access on hot entries hits cache 100%
        repeat(100) { i ->
            assertTrue(cache.getOrDecode(SAMPLE_HASHES[1 + (i % 3)], 20, 12) != null)
        }
        assertEquals(100L, cache.hits)
        assertEquals(4L, cache.misses)
    }

    @OptIn(ExperimentalSerializationApi::class)
    @Test fun benchmarkJsonDecode500And2000Items() {
        val bytes500 = largeCatalogJson(500).toByteArray()
        val bytes2000 = largeCatalogJson(2000).toByteArray()
        repeat(5) { CorrosionJson.decodeFromStream<ItemsPage>(ByteArrayInputStream(bytes500)) }

        val t0 = System.nanoTime()
        repeat(10) {
            val page = CorrosionJson.decodeFromStream<ItemsPage>(ByteArrayInputStream(bytes500))
            assertEquals(500, page.items.size)
        }
        val ms500 = (System.nanoTime() - t0) / 10_000_000.0

        val t1 = System.nanoTime()
        repeat(5) {
            val page = CorrosionJson.decodeFromStream<ItemsPage>(ByteArrayInputStream(bytes2000))
            assertEquals(2000, page.items.size)
        }
        val ms2000 = (System.nanoTime() - t1) / 5_000_000.0
        println("[BENCH-ANDROID] JSON decodeFromStream 500 items: %.2f ms | 2000 items: %.2f ms".format(ms500, ms2000))
    }

    @Test fun benchmarkGuideComposer100Channels500Programs() {
        val now = Instant.parse("2026-12-20T20:15:00Z")
        val channels = (0 until 100).map { i ->
            Item(id = "ch-$i", name = "Channel $i", type = "TvChannel", number = "${100 - i}")
        }
        val airing = (0 until 100).map { i ->
            Item(
                id = "air-$i", name = "Live Show $i", type = "Program", channelId = "ch-$i",
                startDate = now.minusSeconds(1800).toString(),
                endDate = now.plusSeconds(1800).toString(),
            )
        }
        val upcoming = buildList(400) {
            for (i in 0 until 100) {
                for (k in 1..4) {
                    add(
                        Item(
                            id = "up-$i-$k", name = "Next $i-$k", type = "Program", channelId = "ch-$i",
                            startDate = now.plusSeconds(k * 1800L).toString(),
                            endDate = now.plusSeconds((k + 1) * 1800L).toString(),
                        ),
                    )
                }
            }
        }
        repeat(5) { GuideComposer.rows(channels, airing, upcoming, now) }
        val t0 = System.nanoTime()
        var rowCount = 0
        repeat(20) {
            rowCount = GuideComposer.rows(channels, airing, upcoming, now).size
        }
        val ms = (System.nanoTime() - t0) / 20_000_000.0
        println("[BENCH-ANDROID] GuideComposer (100ch x 500prog): %.2f ms/run (rows=%d)".format(ms, rowCount))
        assertEquals(100, rowCount)
    }

    @Test fun artworkUrlsUsePngForLogosAndJpgForPosters() {
        val api = CorrosionApi("https://tv.example.com", CLIENT, { "tok" })
        assertEquals(
            "https://tv.example.com/Items/m1/Images/Logo?maxWidth=600&format=png&tag=lt",
            api.imageUrl("m1", "Logo", "lt", 600),
        )
        assertEquals(
            "https://tv.example.com/Items/m1/Images/Primary?maxWidth=320&format=jpg&tag=pt",
            api.imageUrl("m1", "Primary", "pt", 320),
        )
        val ch = Item(id = "c1", name = "News", type = "TvChannel", imageTags = mapOf("Primary" to "ct"))
        assertEquals(
            "https://tv.example.com/Items/c1/Images/Primary?maxHeight=144&format=png&tag=ct",
            api.channelLogoUrl(ch, 144),
        )
    }

    @Test fun concurrentGuideAndPlayableForBeatSequentialLatency() = runBlocking {
        val delayMs = 80L
        val inFlight = java.util.concurrent.atomic.AtomicInteger(0)
        val maxInFlight = java.util.concurrent.atomic.AtomicInteger(0)
        val server = MockWebServer()
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val nowActive = inFlight.incrementAndGet()
                maxInFlight.accumulateAndGet(nowActive, Math::max)
                try {
                    Thread.sleep(delayMs)
                    val path = request.path.orEmpty()
                    val body = when {
                        path.startsWith("/LiveTv/Channels") -> """{"Items":[{"Id":"c1","Name":"Ch 1","Type":"TvChannel","Number":"1"}]}"""
                        path.startsWith("/LiveTv/Programs") -> """{"Items":[]}"""
                        path.startsWith("/UserItems/Resume") -> """{"Items":[]}"""
                        path.startsWith("/Shows/NextUp") -> """{"Items":[{"Id":"e2","Name":"Ep 2","Type":"Episode","SeriesId":"s1"}]}"""
                        else -> """{"Items":[]}"""
                    }
                    return MockResponse().setBody(body)
                } finally {
                    inFlight.decrementAndGet()
                }
            }
        }
        server.start()
        try {
            val api = CorrosionApi(server.base(), CLIENT, { "tok" })

            maxInFlight.set(0)
            val tGuide = System.nanoTime()
            val rows = loadGuide(api)
            val guideMs = (System.nanoTime() - tGuide) / 1_000_000.0
            assertEquals(1, rows.size)
            assertTrue("Expected channels + airing to overlap (maxInFlight >= 2), got ${maxInFlight.get()}", maxInFlight.get() >= 2)

            maxInFlight.set(0)
            val tPlay = System.nanoTime()
            val ep = api.playableFor(Item(id = "s1", name = "Show", type = "Series"))
            val playMs = (System.nanoTime() - tPlay) / 1_000_000.0
            assertEquals("e2", ep?.id)
            assertTrue("Expected resume + nextUp to overlap (maxInFlight >= 2), got ${maxInFlight.get()}", maxInFlight.get() >= 2)
            println("[BENCH-ANDROID] Concurrent fanout (80ms/req): loadGuide=%.1f ms (vs 240ms seq) | playableFor=%.1f ms (vs 160ms seq)".format(guideMs, playMs))
        } finally {
            server.shutdown()
        }
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test fun rapidZapSkipsIntermediateChannelsAndNeverLeaksLeases() {
        Dispatchers.setMain(Dispatchers.Unconfined)
        try {
            val events = mutableListOf<String>()
            val closeGate = CompletableDeferred<Unit>()
            val tuner = object : LiveTuner {
                override suspend fun tune(channelId: String): LiveTune {
                    events += "tune:$channelId"
                    return LiveTune(channelId, "L-$channelId", "url-$channelId", null)
                }
                override suspend fun close(liveStreamId: String) {
                    events += "close:$liveStreamId"
                    if (liveStreamId == "L-a") closeGate.await()
                }
            }
            val channels = listOf(Item("a", number = "1"), Item("b", number = "2"), Item("c", number = "3"), Item("d", number = "4"))
            val vm = LivePlayerViewModel(tuner, { channels }, { emptyList() }, "a", CoroutineScope(Dispatchers.Unconfined))
            // Rapidly zap a -> b -> c -> d while closing L-a is still in flight
            vm.zap(1) // b
            vm.zap(1) // c
            vm.zap(1) // d
            closeGate.complete(Unit)

            assertEquals("d", vm.ui.value.channelId)
            assertEquals("url-d", vm.ui.value.url)
            // Intermediate b and c were NEVER tuned!
            assertEquals(listOf("tune:a", "close:L-a", "tune:d"), events)
        } finally {
            Dispatchers.resetMain()
        }
    }
}
