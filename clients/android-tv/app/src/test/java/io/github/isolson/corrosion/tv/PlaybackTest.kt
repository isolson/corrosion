package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.ClientInfo
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.ui.LiveSync
import io.github.isolson.corrosion.tv.ui.pipAspect
import io.github.isolson.corrosion.tv.domain.DeviceProfile
import io.github.isolson.corrosion.tv.domain.LiveTune
import io.github.isolson.corrosion.tv.domain.Playback
import io.github.isolson.corrosion.tv.domain.PlaybackPlan
import io.github.isolson.corrosion.tv.domain.PlaybackMemory
import io.github.isolson.corrosion.tv.domain.PlayerInfo
import io.github.isolson.corrosion.tv.domain.nextEpisode
import io.github.isolson.corrosion.tv.domain.nextToPlay
import io.github.isolson.corrosion.tv.domain.nextSecondTickDelayMs
import io.github.isolson.corrosion.tv.domain.LiveErrorAction
import io.github.isolson.corrosion.tv.domain.liveErrorAction
import androidx.media3.common.PlaybackException
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class PlaybackTest {
    private lateinit var server: MockWebServer

    @Before fun setUp() {
        server = MockWebServer().apply { start() }
    }

    @After fun tearDown() = server.shutdown()

    private fun playback() = Playback(server.api(), DeviceProfile.build())

    @Test fun onlyFreshTunesJumpHalfASecond() {
        val sync = LiveSync(freshTune = true)
        sync.sample(105_000, 0, 0)
        assertEquals(5_000L, sync.correction(0, 100_000, 4_500, 10_000).seek)
        assertNull(sync.correction(1000, 100_000, 4_500, 10_000).seek)
        val late = LiveSync(freshTune = true)
        late.correction(0, 100_000, 4_500, 10_000)
        late.sample(105_000, 11_000, 11_000)
        assertNull(late.correction(11_000, 100_000, 4_500, 10_000).seek)
    }

    @Test fun sharedClockCatchesUpAndBoundsSeeks() {
        val sync = LiveSync()
        var position = 4500.0
        for (ms in 0L until 120_000L step 500L) {
            if (ms % 8000 == 0L) sync.sample(105_000 + ms, ms - 10, ms + 10)
            val change = sync.correction(ms, 100_000, position.toLong(), 200_000)
            assertNull(change.seek)
            assertTrue(change.speed in 0.995f..1.005f)
            position += change.speed * 500
        }
        assertTrue(kotlin.math.abs(position - 125_000) <= 16)
        assertNull(sync.correction(120_000, 100_000, 120_000, 122_000).seek)
        assertNull(sync.correction(120_000, 100_000, 120_000, 200_000).seek)
        sync.sample(245_000, 140_000, 140_000)
        assertNull(sync.correction(140_000, 100_000, 140_000, 200_000).seek)
    }

    @Test fun longMidstreamRecovery() {
        for (offset in listOf(-2000L, 2000L)) {
            val sync = LiveSync(freshTune = true)
            var position = 5000.0
            for (ms in 0L..410_000L step 500L) {
                if (ms == 500L) position += offset
                if (ms % 8000 == 0L) sync.sample(105_000 + ms, ms, ms)
                val change = sync.correction(ms, 100_000, position.toLong(), 500_000)
                assertNull(change.seek)
                assertTrue(change.speed in 0.995f..1.005f)
                if (ms == 410_000L) {
                    assertTrue(kotlin.math.abs(position - 415_000) <= 16)
                    assertEquals(1f, change.speed)
                }
                position += change.speed * 500
            }
        }
    }

    @Test fun sharedClockIgnoresNoiseAndStopsUnproductiveCorrection() {
        val sync = LiveSync()
        for (ms in 0L..200_000L step 1000L) {
            sync.sample(105_000, ms, ms)
            val position = if (ms < 10_000) (if (ms % 2000 == 0L) 4960L else 5040L) else 4500L
            val expected = if (ms in 10_000L until 170_000L) 1.005f else 1f
            assertEquals(expected, sync.correction(ms, 100_000, position, 10_000).speed)
        }
    }

    @Test fun noCompatibleStreamMapsToIncompatible() = runBlocking {
        server.enqueue(json("""{"ErrorCode":"NoCompatibleStream","MediaSources":[]}"""))
        assertEquals(PlaybackPlan.Incompatible, playback().vod(Item(id = "m1")))
        val req = server.takeRequest()
        assertEquals("/Items/m1/PlaybackInfo", req.path)
        val root = Json.parseToJsonElement(req.body.readUtf8()).jsonObject
        assertEquals("true", root["AutoOpenLiveStream"]!!.jsonPrimitive.content)
        val profile = root["DeviceProfile"]!!.jsonObject
        val dp = profile["DirectPlayProfiles"]!!.jsonArray[0].jsonObject
        assertEquals("mp4,m4v,mov,mkv,webm,ts", dp["Container"]!!.jsonPrimitive.content)
        assertEquals("h264,hevc,vp9,av1", dp["VideoCodec"]!!.jsonPrimitive.content)
        assertEquals("aac,ac3,eac3,mp3,opus,vorbis,flac,dts", dp["AudioCodec"]!!.jsonPrimitive.content)
        val tp = profile["TranscodingProfiles"]!!.jsonArray[0].jsonObject
        assertEquals("hls", tp["Protocol"]!!.jsonPrimitive.content)
        val sp = profile["SubtitleProfiles"]!!.jsonArray[0].jsonObject
        assertEquals("vtt", sp["Format"]!!.jsonPrimitive.content)
        assertEquals("External", sp["Method"]!!.jsonPrimitive.content)
    }

    @Test fun jellyfinVodDirectPlayAndTranscodeFallback() = runBlocking {
        // Direct play on Jellyfin leaves DirectStreamUrl null and sets SupportsDirectPlay=true.
        server.enqueue(
            json(
                """{"PlaySessionId":"ps-jf","MediaSources":[{"Id":"src-1","Container":"mkv","SupportsDirectPlay":true,
                "MediaStreams":[{"Type":"Subtitle","Index":2,"Language":"eng","DeliveryMethod":"External",
                "DeliveryUrl":"/Videos/m1/src-1/Subtitles/2/0/Stream.vtt?api_key=tok"}]}]}""",
            ),
        )
        // Transcode fallback on Jellyfin sets SupportsDirectPlay=false and supplies TranscodingUrl.
        server.enqueue(
            json(
                """{"PlaySessionId":"ps-tr","MediaSources":[{"Id":"src-2","Container":"mkv","SupportsDirectPlay":false,
                "SupportsTranscoding":true,"TranscodingUrl":"/videos/m2/master.m3u8?PlaySessionId=ps-tr&api_key=tok"}]}""",
            ),
        )
        // Truly unplayable (transcoding disabled): SupportsDirectPlay=false, no TranscodingUrl.
        server.enqueue(
            json("""{"PlaySessionId":"ps-no","MediaSources":[{"Id":"src-3","SupportsDirectPlay":false,"SupportsTranscoding":false}]}"""),
        )
        val p1 = playback().vod(Item(id = "m1")) as PlaybackPlan.Vod
        assertEquals(
            server.base() + "/Videos/m1/stream?Static=true&MediaSourceId=src-1&DeviceId=dev123&PlaySessionId=ps-jf&api_key=tok",
            p1.url,
        )
        assertEquals(server.base() + "/Videos/m1/src-1/Subtitles/2/0/Stream.vtt?api_key=tok", p1.subtitles.single().url)

        val p2 = playback().vod(Item(id = "m2")) as PlaybackPlan.Vod
        assertEquals(server.base() + "/videos/m2/master.m3u8?PlaySessionId=ps-tr&api_key=tok", p2.url)

        assertEquals(PlaybackPlan.Incompatible, playback().vod(Item(id = "m3")))
    }

    @Test fun jellyfinLiveTunePrefersTranscodingUrlAndSendsLiveFlags() = runBlocking {
        server.enqueue(
            json(
                """{"PlaySessionId":"ps-live","MediaSources":[{"Id":"native_1","LiveStreamId":"live-7",
                "Path":"http://127.0.0.1:8096/LiveTv/LiveStreamFiles/raw.ts",
                "TranscodingUrl":"/videos/ch1/master.m3u8?LiveStreamId=live-7&api_key=tok"}]}""",
            ),
        )
        val tune = playback().tune("ch1")
        assertEquals("live-7", tune.liveStreamId)
        assertEquals(server.base() + "/videos/ch1/master.m3u8?LiveStreamId=live-7&api_key=tok", tune.url)
        val body = Json.parseToJsonElement(server.takeRequest().body.readUtf8()).jsonObject
        assertEquals("true", body["AutoOpenLiveStream"]!!.jsonPrimitive.content)
        assertEquals("false", body["EnableDirectPlay"]!!.jsonPrimitive.content)
        assertEquals("false", body["EnableDirectStream"]!!.jsonPrimitive.content)
    }

    @Test fun vodUrlCarriesApiKeyAndSubtitles() = runBlocking {
        server.enqueue(
            json(
                """{"PlaySessionId":"ps1","MediaSources":[{"Id":"src1","Container":"mkv",
                "DirectStreamUrl":"/Videos/m1/stream?Static=true","MediaStreams":[
                {"Type":"Video","Codec":"hevc","Index":0},
                {"Type":"Subtitle","Index":3,"IsExternal":true,"Language":"eng",
                 "DeliveryUrl":"/Videos/m1/m1/Subtitles/3/Stream.vtt"}]}]}""",
            ),
        )
        val plan = playback().vod(Item(id = "m1", userData = io.github.isolson.corrosion.tv.data.UserData(positionTicks = 50)))
        plan as PlaybackPlan.Vod
        assertEquals(server.base() + "/Videos/m1/stream?Static=true&api_key=tok", plan.url)
        assertEquals(server.base() + "/Videos/m1/m1/Subtitles/3/Stream.vtt?api_key=tok", plan.subtitles.single().url)
        assertEquals("src1", plan.mediaSourceId)
        assertEquals("ps1", plan.playSessionId)
        assertEquals(50L, plan.startTicks)
    }

    @Test fun everyDeliveredSubtitleIsListedEmbeddedToo() = runBlocking {
        server.enqueue(
            json(
                """{"PlaySessionId":"ps1","MediaSources":[{"Id":"src1","DirectStreamUrl":"/Videos/m1/stream?Static=true","MediaStreams":[
                {"Type":"Subtitle","Index":2,"IsExternal":false,"Language":"spa","DisplayTitle":"Spanish",
                 "DeliveryUrl":"/Videos/m1/m1/Subtitles/2/Stream.vtt"},
                {"Type":"Subtitle","Index":3,"IsExternal":true,"Language":"eng","DisplayTitle":"English",
                 "DeliveryUrl":"/Videos/m1/m1/Subtitles/3/Stream.vtt"},
                {"Type":"Subtitle","Index":4,"IsExternal":false,"Codec":"PGSSUB","Language":"fre"}]}]}""",
            ),
        )
        val plan = playback().vod(Item(id = "m1")) as PlaybackPlan.Vod
        // Embedded text tracks the server extracts to WebVTT are listed; image tracks without a URL are not.
        assertEquals(listOf("Spanish", "English"), plan.subtitles.map { it.label })
        assertEquals(server.base() + "/Videos/m1/m1/Subtitles/2/Stream.vtt?api_key=tok", plan.subtitles[0].url)
        assertFalse("toString hides api_key", plan.subtitles[0].toString().contains("api_key"))
    }

    @Test fun explicitStartOverOverridesFreshServerResumeOnlyForThisPlay() = runBlocking {
        repeat(2) {
            server.enqueue(MockResponse().setBody("""{"Id":"m","UserData":{"PlaybackPositionTicks":79000}}"""))
            server.enqueue(MockResponse().setBody("""{"MediaSources":[{"Id":"src","DirectStreamUrl":"/direct"}]}"""))
        }
        val client = playback()
        assertEquals(0L, (client.prepare(Item("m"), startOver = true) as PlaybackPlan.Vod).startTicks)
        assertEquals(79000L, (client.prepare(Item("m")) as PlaybackPlan.Vod).startTicks)
    }

    @Test fun chapterPickerUsesFreshOrderedChaptersAndSkipsNegativeTimes() = runBlocking {
        server.enqueue(MockResponse().setBody("""
            {"Id":"m","Chapters":[{"StartPositionTicks":350000000,"Name":" "},
            {"StartPositionTicks":-1},{"StartPositionTicks":0,"Name":"Opening"}]}
        """.trimIndent()))
        server.enqueue(MockResponse().setBody("""
            {"MediaSources":[{"Id":"src","DirectStreamUrl":"/direct"}]}
        """.trimIndent()))
        val plan = playback().prepare(Item("m")) as PlaybackPlan.Vod
        assertEquals(listOf(0L, 350000000L), plan.chapters.map { it.startTicks })
        assertEquals(listOf("Opening", "Chapter 2"), plan.chapters.mapIndexed { index, chapter -> chapter.title(index) })
    }

    @Test fun memoryBudgetLeavesHeadroomForDecodedFrames() {
        val mib = 1024 * 1024
        val tv = PlaybackMemory(192, constrained = true)
        assertEquals(16 * mib, tv.targetBytes(live = false, preview = false))
        assertEquals(8 * mib, tv.targetBytes(live = true, preview = false))
        assertEquals(4 * mib, tv.targetBytes(live = true, preview = true))
        assertEquals(6 * mib, PlaybackMemory(48, true).targetBytes(false, false))
        assertNull(PlaybackMemory(256, false).targetBytes(false, false))
    }

    @Test fun pipAspectStaysWithinPlatformBounds() {
        assertEquals(1778, pipAspect(0, 0, Float.NaN))
        assertEquals(1778, pipAspect(1920, 1080, 1f))
        assertEquals(1333, pipAspect(720, 480, 8f / 9f))
        assertEquals(420, pipAspect(100, 1000, 1f))
        assertEquals(2380, pipAspect(4000, 600, 1f))
    }

    @Test fun playerInfoFillsTheTitleLine() {
        val movie = Item(
            id = "m", name = "Harbor Lights", type = "Movie", productionYear = 2023, officialRating = "PG-13",
            overview = "A keeper's last summer.", genres = listOf("Drama", "Romance", "Noir", "Extra"),
        )
        assertEquals(PlayerInfo("Harbor Lights", "2023 · PG-13", "A keeper's last summer.", "PG-13", "Drama, Romance, Noir"), PlayerInfo.of(movie))
        val episode = Item(id = "e", name = "Undertow", type = "Episode", seriesName = "Tides", parentIndexNumber = 2, indexNumber = 3, overview = "")
        assertEquals(PlayerInfo("Tides", "S2 E3 · Undertow", null, null, null), PlayerInfo.of(episode))
    }

    @Test fun multiSourceVodPreservesVariantsAndFallbackChain() = runBlocking {
        server.enqueue(
            json(
                """{"PlaySessionId":"ps2","MediaSources":[
                {"Id":"unknown","DirectStreamUrl":"/Videos/m1/stream?Static=true&MediaSourceId=unknown"},
                {"Id":"fb1","Name":"720p","Bitrate":1800000,"Container":"mp4",
                 "DirectStreamUrl":"/Videos/m1/stream?Static=true&MediaSourceId=fb1",
                 "MediaStreams":[{"Type":"Video","Codec":"h264","Index":0},{"Type":"Audio","Codec":"aac","Index":1},
                   {"Type":"Subtitle","Index":2,"IsExternal":true,"Language":"eng",
                    "DeliveryUrl":"/Videos/m1/fb1/Subtitles/2/Stream.vtt"}]},
                {"Id":"src1","Name":"Film","Bitrate":12000000,"Container":"mp4",
                 "DirectStreamUrl":"/Videos/m1/stream?Static=true",
                 "MediaStreams":[{"Type":"Video","Codec":"hevc","Index":0},{"Type":"Audio","Codec":"eac3","Index":1}]}
                ]}""",
            ),
        )
        val plan = playback().vod(Item(id = "m1")) as PlaybackPlan.Vod
        assertEquals(listOf("src1", "fb1", "unknown"), plan.variants.map { it.id })
        assertEquals("src1", plan.mediaSourceId)
        assertEquals(plan.variants[0].url, plan.url)
        assertEquals("src1", plan.variants[0].id)
        assertEquals("fb1", plan.variants[1].id)
        assertEquals(server.base() + "/Videos/m1/stream?Static=true&MediaSourceId=fb1&api_key=tok", plan.variants[1].url)
        assertEquals(server.base() + "/Videos/m1/fb1/Subtitles/2/Stream.vtt?api_key=tok", plan.variants[1].subtitles.single().url)
        assertFalse("StreamVariant.toString hides api_key", plan.variants[1].toString().contains("api_key"))
        val next = plan.nextFallback("src1", setOf("src1"))
        assertEquals("fb1", next?.id)
        assertEquals("unknown", plan.nextFallback("fb1", setOf("src1", "fb1"))?.id)
        assertNull(plan.nextFallback("unknown", setOf("src1", "fb1", "unknown")))
    }

    @Test fun profileNarrowsWithRuntimeSupport() {
        val dp = DeviceProfile.build { it != "dts" && it != "av1" }["DeviceProfile"]!!.jsonObject["DirectPlayProfiles"]!!
            .jsonArray[0].jsonObject
        assertFalse(dp["AudioCodec"]!!.jsonPrimitive.content.contains("dts"))
        assertEquals("h264,hevc,vp9", dp["VideoCodec"]!!.jsonPrimitive.content)
    }

    @Test fun liveTuneExtractsLeaseAndPathThenCloses() = runBlocking {
        server.enqueue(
            json(
                """{"PlaySessionId":"lease9","MediaSources":[{"Id":"ch1","Container":"ts","LiveStreamId":"lease9",
                "Path":"/Videos/ch1/live.m3u8?LiveStreamId=lease9",
                "DirectStreamUrl":"/Videos/ch1/stream?LiveStreamId=lease9"}]}""",
            ),
        )
        server.enqueue(json("", 204))
        val p = playback()
        val tune = p.tune("ch1")
        assertEquals("lease9", tune.liveStreamId)
        assertEquals(server.base() + "/Videos/ch1/live.m3u8?LiveStreamId=lease9&LiveSync=1", tune.url)
        assertFalse("lease authorizes; no token on live URL", tune.url.contains("api_key"))
        p.close(tune.liveStreamId)
        assertEquals("/Items/ch1/PlaybackInfo", server.takeRequest().path)
        val close = server.takeRequest()
        assertEquals("POST", close.method)
        assertEquals("/LiveStreams/Close?LiveStreamId=lease9", close.path)
    }

    @Test fun prepareRefetchesSoResumeReachesThePlan() = runBlocking {
        server.enqueue(json("""{"Id":"m1","Type":"Movie","UserData":{"PlaybackPositionTicks":123450000}}"""))
        server.enqueue(json("""{"PlaySessionId":"ps","MediaSources":[{"Id":"s","DirectStreamUrl":"/Videos/m1/stream?Static=true"}]}"""))
        // A search hit carries no UserData.
        val plan = playback().prepare(Item(id = "m1", type = "Movie")) as PlaybackPlan.Vod
        assertEquals(123450000L, plan.startTicks)
        assertEquals("/Items/m1", server.takeRequest().path)
        assertEquals("/Items/m1/PlaybackInfo", server.takeRequest().path)
        assertFalse("toString hides api_key", plan.toString().contains("api_key"))
    }

    @Test fun autoplayOffAndAcrossSeasons() = runBlocking {
        fun ep(id: String, s: Int, e: Int) = Item(id = id, type = "Episode", seriesId = "show", parentIndexNumber = s, indexNumber = e,
            userData = io.github.isolson.corrosion.tv.data.UserData(positionTicks = 99))
        val eps = listOf(ep("s2e1", 2, 1), ep("s1e2", 1, 2), ep("s1e1", 1, 1))
        var fetched = 0
        val load: suspend (String) -> List<Item> = { fetched++; eps }
        assertNull(nextToPlay(eps[1], autoplay = false, episodes = load))
        assertEquals(0, fetched)
        val next = nextToPlay(eps[1], autoplay = true, episodes = load)!!
        assertEquals("s2e1", next.id)
        assertEquals(0L, next.userData.positionTicks) // the next episode starts at the beginning
        assertNull(nextToPlay(eps[0], autoplay = true, episodes = load))
        assertNull(nextToPlay(Item(id = "m", type = "Movie"), autoplay = true, episodes = load))
    }

    @Test fun behindLiveWindowRecoversOtherErrorsFail() {
        assertEquals(LiveErrorAction.Recover, liveErrorAction(PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW))
        for (code in listOf(
            PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS,
            PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
            PlaybackException.ERROR_CODE_PARSING_CONTAINER_MALFORMED,
            PlaybackException.ERROR_CODE_DECODING_FAILED,
            PlaybackException.ERROR_CODE_UNSPECIFIED,
        )) assertEquals("code $code", LiveErrorAction.Fail, liveErrorAction(code))
    }

    @Test fun nextEpisodeFollowsSeasonThenEpisode() {
        fun ep(id: String, s: Int, e: Int) = Item(id = id, type = "Episode", parentIndexNumber = s, indexNumber = e)
        val eps = listOf(ep("b", 2, 1), ep("a2", 1, 2), ep("a1", 1, 1))
        assertEquals("a2", nextEpisode(eps, eps[2])?.id)
        assertEquals("b", nextEpisode(eps, eps[1])?.id)
        assertNull(nextEpisode(eps, eps[0]))
    }

    @Test fun liveTuneClosesAllocatedLeaseWhenNoPlayableUrlResolves() = runBlocking {
        // Server returns a valid LiveStreamId with only an internal non-relative Path and no HLS/DirectStream URL.
        server.enqueue(
            json(
                """{"PlaySessionId":"ps1","MediaSources":[{"Id":"ch1","LiveStreamId":"lease-orphan","Path":"http://127.0.0.1:8096/internal"}]}""",
            ),
        )
        server.enqueue(json("", 204))
        var failed = false
        try {
            playback().tune("ch1")
        } catch (_: IllegalStateException) {
            failed = true
        }
        assertTrue(failed)
        assertEquals("/Items/ch1/PlaybackInfo", server.takeRequest().path)
        val close = server.takeRequest()
        assertEquals("POST", close.method)
        assertEquals("/LiveStreams/Close?LiveStreamId=lease-orphan", close.path)

        // Malformed non-empty TranscodingUrl (e.g. unsupported scheme) also closes the lease cleanly.
        server.enqueue(
            json(
                """{"PlaySessionId":"ps2","MediaSources":[{"Id":"ch1","LiveStreamId":"lease-bad-url","TranscodingUrl":"rtsp://bad.invalid/stream"}]}""",
            ),
        )
        server.enqueue(json("", 204))
        var badFailed = false
        try {
            playback().tune("ch1")
        } catch (_: IllegalStateException) {
            badFailed = true
        }
        assertTrue(badFailed)
        assertEquals("/Items/ch1/PlaybackInfo", server.takeRequest().path)
        val closeBad = server.takeRequest()
        assertEquals("POST", closeBad.method)
        assertEquals("/LiveStreams/Close?LiveStreamId=lease-bad-url", closeBad.path)
    }

    @Test fun withApiKeyRespectsSameOriginAndDeduplicatesReverseProxyPrefix() {
        val proxied = CorrosionApi("${server.base()}/jellyfin", ClientInfo(device = "t", deviceId = "d", version = "1"), { "secret-tok" })
        // Prefix already included in server-relative path is preserved once, not doubled.
        assertEquals("${server.base()}/jellyfin/Videos/m1/stream?api_key=secret-tok", proxied.withApiKey("/jellyfin/Videos/m1/stream"))
        assertEquals("${server.base()}/jellyfin/Videos/m1/stream?api_key=secret-tok", proxied.withApiKey("/Videos/m1/stream"))
        // Existing api_key query param is not duplicated.
        assertEquals("${server.base()}/jellyfin/Videos/m1/stream?api_key=other", proxied.withApiKey("/Videos/m1/stream?api_key=other"))
        // Same-origin absolute URL receives api_key.
        assertEquals("${server.base()}/Videos/m1/stream?api_key=secret-tok", proxied.withApiKey("${server.base()}/Videos/m1/stream"))
        // Cross-origin absolute URL MUST NOT receive the server's api_key.
        assertEquals("https://cdn.other.invalid/video.mp4", proxied.withApiKey("https://cdn.other.invalid/video.mp4"))
    }

    @Test fun vodRespectsExplicitIncompatibilityFlagsAndLiveTuneRedactsUrl() = runBlocking {
        // Explicitly incompatible direct play/stream with a DirectStreamUrl and no TranscodingUrl -> Incompatible.
        server.enqueue(
            json(
                """{"PlaySessionId":"ps","MediaSources":[{"Id":"s1","SupportsDirectPlay":false,"SupportsDirectStream":false,"DirectStreamUrl":"/Videos/m1/stream"}]}""",
            ),
        )
        assertEquals(PlaybackPlan.Incompatible, playback().vod(Item(id = "m1", type = "Movie")))

        // Explicitly incompatible direct play/stream with TranscodingUrl -> uses HLS fallback.
        server.enqueue(
            json(
                """{"PlaySessionId":"ps","MediaSources":[{"Id":"s1","SupportsDirectPlay":false,"SupportsDirectStream":false,"DirectStreamUrl":"/Videos/m1/stream","TranscodingUrl":"/videos/m1/master.m3u8"}]}""",
            ),
        )
        val plan = playback().vod(Item(id = "m1", type = "Movie")) as PlaybackPlan.Vod
        assertTrue(plan.url.contains("/videos/m1/master.m3u8"))

        val live = LiveTune("ch1", "lease1", "https://tv.test/master.m3u8?api_key=secret-tok", "ps")
        assertFalse(live.toString().contains("secret-tok"))
        assertFalse(live.toString().contains("api_key"))
    }

    @Test fun nextSecondTickDelayAlignsToWholeSecondBoundaries() {
        assertEquals(1_000L, nextSecondTickDelayMs(0L))
        assertEquals(750L, nextSecondTickDelayMs(250L))
        assertEquals(100L, nextSecondTickDelayMs(950L))
        assertEquals(1_000L, nextSecondTickDelayMs(1_000L))
        assertEquals(1_000L, nextSecondTickDelayMs(-50L))
    }

    @Test fun deviceProfileCodecSupportChecksDecodersAndSurroundPassthrough() {
        val mimes = setOf("video/avc", "audio/mp4a-latm")
        assertTrue(DeviceProfile.isCodecSupported("h264", mimes))
        assertFalse(DeviceProfile.isCodecSupported("hevc", mimes))
        assertFalse("passthrough never enables video codecs", DeviceProfile.isCodecSupported("hevc", emptySet()) { true })
        assertTrue(DeviceProfile.isCodecSupported("ac3", emptySet()) { it == "ac3" })
        assertFalse(DeviceProfile.isCodecSupported("eac3", emptySet()) { it == "ac3" })
        assertTrue(DeviceProfile.isCodecSupported("dts", emptySet()) { it == "dts" })
        assertFalse(DeviceProfile.isCodecSupported("unknown", mimes) { true })

        val dp = DeviceProfile.build { c -> DeviceProfile.isCodecSupported(c, mimes) { it == "ac3" } }["DeviceProfile"]!!
            .jsonObject["DirectPlayProfiles"]!!.jsonArray[0].jsonObject
        assertEquals("h264", dp["VideoCodec"]!!.jsonPrimitive.content)
        assertEquals("aac,ac3", dp["AudioCodec"]!!.jsonPrimitive.content)
    }
}
