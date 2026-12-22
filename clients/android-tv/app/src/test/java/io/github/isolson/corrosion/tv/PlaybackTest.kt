package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.DeviceProfile
import io.github.isolson.corrosion.tv.domain.Playback
import io.github.isolson.corrosion.tv.domain.PlaybackPlan
import io.github.isolson.corrosion.tv.domain.PlayerInfo
import io.github.isolson.corrosion.tv.domain.nextEpisode
import io.github.isolson.corrosion.tv.domain.nextToPlay
import io.github.isolson.corrosion.tv.domain.LiveErrorAction
import io.github.isolson.corrosion.tv.domain.liveErrorAction
import androidx.media3.common.PlaybackException
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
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

    @Test fun noCompatibleStreamMapsToIncompatible() = runBlocking {
        server.enqueue(json("""{"ErrorCode":"NoCompatibleStream","MediaSources":[]}"""))
        assertEquals(PlaybackPlan.Incompatible, playback().vod(Item(id = "m1")))
        val req = server.takeRequest()
        assertEquals("/Items/m1/PlaybackInfo", req.path)
        val profile = Json.parseToJsonElement(req.body.readUtf8()).jsonObject["DeviceProfile"]!!.jsonObject
        val dp = profile["DirectPlayProfiles"]!!.jsonArray[0].jsonObject
        assertEquals("mp4,m4v,mov,mkv,webm,ts", dp["Container"]!!.jsonPrimitive.content)
        assertEquals("h264,hevc,vp9,av1", dp["VideoCodec"]!!.jsonPrimitive.content)
        assertEquals("aac,ac3,eac3,mp3,opus,vorbis,flac,dts", dp["AudioCodec"]!!.jsonPrimitive.content)
        assertTrue(profile["TranscodingProfiles"]!!.jsonArray.isEmpty())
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

    @Test fun playerInfoFillsTheTitleLine() {
        val movie = Item(
            id = "m", name = "Harbor Lights", type = "Movie", productionYear = 2023, officialRating = "PG-13",
            overview = "A keeper's last summer.", genres = listOf("Drama", "Romance", "Noir", "Extra"),
        )
        assertEquals(PlayerInfo("Harbor Lights", "2023 · PG-13", "A keeper's last summer.", "PG-13", "Drama, Romance, Noir"), PlayerInfo.of(movie))
        val episode = Item(id = "e", name = "Undertow", type = "Episode", seriesName = "Tides", parentIndexNumber = 2, indexNumber = 3, overview = "")
        assertEquals(PlayerInfo("Tides", "S2 E3 · Undertow", null, null, null), PlayerInfo.of(episode))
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
        assertEquals(server.base() + "/Videos/ch1/live.m3u8?LiveStreamId=lease9", tune.url)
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
}
