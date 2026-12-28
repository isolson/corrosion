package io.github.isolson.corrosion.tv.e2e

import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import io.github.isolson.corrosion.tv.FakeCipher
import io.github.isolson.corrosion.tv.data.ApiException
import io.github.isolson.corrosion.tv.data.Auth
import io.github.isolson.corrosion.tv.data.ClientInfo
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.CorrosionJson
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.data.SessionStore
import io.github.isolson.corrosion.tv.domain.DeviceProfile
import io.github.isolson.corrosion.tv.domain.GuideComposer
import io.github.isolson.corrosion.tv.domain.GuideGrid
import io.github.isolson.corrosion.tv.domain.GuidePreview
import io.github.isolson.corrosion.tv.domain.HomeComposer
import io.github.isolson.corrosion.tv.domain.HomeTab
import io.github.isolson.corrosion.tv.domain.Playback
import io.github.isolson.corrosion.tv.domain.PlaybackPlan
import io.github.isolson.corrosion.tv.domain.PlaybackReporter
import io.github.isolson.corrosion.tv.domain.libraryQuery
import io.github.isolson.corrosion.tv.domain.loadGuide
import io.github.isolson.corrosion.tv.domain.loadHome
import io.github.isolson.corrosion.tv.domain.nextToPlay
import io.github.isolson.corrosion.tv.ui.LivePlayerViewModel
import io.github.isolson.corrosion.tv.ui.groupHints
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import org.junit.AfterClass
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.BeforeClass
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runners.MethodSorters
import java.io.File
import java.nio.file.Files
import java.time.Instant
import java.time.LocalDate
import java.util.concurrent.TimeUnit

/**
 * Real-server end-to-end suite: the app's own CorrosionApi, Auth, composers, Playback, reporter
 * and LivePlayerViewModel against a live `corrosion` binary. Run: ./gradlew testDebugUnitTest --tests '*e2e*'
 */
@OptIn(ExperimentalCoroutinesApi::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class ServerE2ETest {
    companion object {
        private var harness: Harness? = null
        lateinit var h: HarnessInfo
        val client = ClientInfo(device = "E2E Android TV", deviceId = "e2e-android-tv", version = "0.1.0")
        private val http = OkHttpClient.Builder().readTimeout(20, TimeUnit.SECONDS).build()
        lateinit var auth: Auth
        lateinit var admin: Session
        lateinit var kid: Session
        lateinit var preview: JsonObject

        fun api(s: Session) = CorrosionApi(s.server, client, { s.token }, http)
        fun apiFor(server: String, token: String?) = CorrosionApi(server, client, { token }, http)

        @BeforeClass @JvmStatic fun boot() {
            harness = Harness.start()
            h = harness!!.info
            auth = Auth(SessionStore(Files.createTempDirectory("e2e").toFile(), FakeCipher()), ::apiFor, pollMs = 200)
            runBlocking {
                // Kid via Quick Connect: initiate, web preview, authorize, poll, exchange.
                val qc = auth.initiate(h.baseURL)
                preview = json(web("GET", "/account/quickconnect/${qc.code}"))
                web("POST", "/QuickConnect/Authorize", """{"code":"${qc.code}","user_id":"${h.kidId}"}""").close()
                auth.awaitApproval(h.baseURL, qc.secret)
                kid = auth.exchange(h.baseURL, qc.secret)
                // Admin via an app password minted with the web session.
                val pw = json(web("POST", "/account/passwords", """{"Label":"E2E Android TV","UserId":"${h.adminId}"}"""))["Password"]!!.jsonPrimitive.content
                admin = auth.signInWithPassword(h.baseURL, h.adminName, pw)
            }
        }

        @AfterClass @JvmStatic fun shutdown() {
            harness?.close()
        }

        /** Web-session call (cookie, no MediaBrowser header), as the phone's browser would make it. */
        fun web(method: String, path: String, body: String? = null): Response = http.newCall(
            Request.Builder().url(h.baseURL + path).header("Cookie", h.cookie)
                .method(method, body?.toRequestBody("application/json".toMediaType()) ?: if (method == "POST") "".toRequestBody() else null)
                .build(),
        ).execute()

        /** Coil/ExoPlayer-style request: no token, only the client header. */
        fun anon(url: String, vararg extra: Pair<String, String>): Response {
            val b = Request.Builder().url(if (url.startsWith("http")) url else h.baseURL + url)
            client.anonymousHeaders().forEach { (k, v) -> b.header(k, v) }
            extra.forEach { (k, v) -> b.header(k, v) }
            return http.newCall(b.build()).execute()
        }

        fun withToken(url: String, token: String): Response = http.newCall(
            Request.Builder().url(h.baseURL + url).header("Authorization", client.header(token)).build(),
        ).execute()

        fun json(r: Response): JsonObject = r.use {
            check(it.isSuccessful) { "HTTP ${it.code}" }
            CorrosionJson.parseToJsonElement(it.body!!.string()).jsonObject
        }

        fun liveStatus(): JsonObject = json(web("GET", "/LiveTv/Status"))
        fun used() = liveStatus()["Used"]!!.jsonPrimitive.int

        suspend fun movies(s: Session) = api(s).items(*libraryQuery("Movie", "All", 0).toTypedArray()).items
        suspend fun movie(name: String) = movies(admin).first { it.name == name }

        fun eventually(timeoutMs: Long = 10_000, what: String, check: () -> Boolean) {
            val end = System.currentTimeMillis() + timeoutMs
            while (System.currentTimeMillis() < end) {
                if (runCatching(check).getOrDefault(false)) return
                Thread.sleep(200)
            }
            fail("timed out: $what")
        }
    }

    @Test fun t01_quickConnectSignsInTheKid() = runBlocking {
        val info = json(anon("/System/Info/Public"))
        assertEquals("Corrosion", info["ServerName"]!!.jsonPrimitive.content)
        assertEquals("Corrosion Android TV", preview["AppName"]!!.jsonPrimitive.content)
        assertEquals("E2E Android TV", preview["DeviceName"]!!.jsonPrimitive.content)
        val me = api(kid).me()
        assertEquals(h.kidName, me.name)
        assertFalse(me.policy.enableLiveTvAccess)
        assertFalse(me.policy.isAdministrator)
        assertFalse(kid.liveTv)
        assertFalse(kid.toString().contains(kid.token))
    }

    @Test fun t02_appPasswordSignsInTheAdmin() = runBlocking {
        val me = api(admin).me()
        assertEquals(h.adminName, me.name)
        assertTrue(me.policy.isAdministrator)
        assertTrue(me.policy.enableLiveTvAccess)
        try {
            auth.signInWithPassword(h.baseURL, h.adminName, "aaaa-bbbb-cccc-dddd")
            fail("wrong password accepted")
        } catch (e: ApiException) {
            assertEquals(401, e.code)
        }
    }

    @Test fun t03_homeCompositionOnRealData() = runBlocking {
        val a = api(admin)
        // Put 9 Lives in progress first: the hero must skip it and Up Next must show it.
        val nine = movie("9 Lives")
        val half = nine.runTimeTicks / 2
        PlaybackReporter(nine.id, "e2e-hero", nine.id, a::report, { 0L }).apply { start(0); stop(half) }

        val home = loadHome(a, HomeTab.Movies, LocalDate.now())
        val movies = home.shelves.first { it.title == "Movies" }.items
        assertEquals(setOf("Harbor Lights", "Blue Night", "Deep Field", "Alpha Rising", "9 Lives"), movies.map { it.name }.toSet())
        assertTrue(home.hero.isNotEmpty())
        assertTrue(home.hero.size <= 6)
        assertTrue("hero excludes in-progress", home.hero.none { it.id == nine.id })
        assertTrue(home.hero.all { it.backdropTag != null })
        assertEquals(listOf(nine.id), home.upNext.map { it.id })
        val genres = home.shelves.filter { it.title !in setOf("Movies", "Recently Added") }
        assertEquals(listOf("Drama"), genres.map { it.title })
        assertEquals(setOf("Harbor Lights", "Blue Night", "Deep Field"), genres[0].items.map { it.name }.toSet())
        // RunTimeTicks is the probed file length (1 s fixture), not the NFO runtime; under 60 s it is omitted.
        val harbor = movies.first { it.name == "Harbor Lights" }
        assertTrue(harbor.runTimeTicks < 60L * 10_000_000)
        assertEquals("2023 · PG-13 · Drama, Romance", HomeComposer.metaLine(harbor))
        assertEquals("2023 · PG-13 · 1 h 58 min · Drama, Romance", HomeComposer.metaLine(harbor.copy(runTimeTicks = 118L * 60 * 10_000_000)))

        val shows = loadHome(a, HomeTab.Shows, LocalDate.now())
        assertEquals(setOf("Tides", "Sprouts"), shows.shelves.first { it.title == "Shows" }.items.map { it.name }.toSet())
    }

    @Test fun t04_alphabetJumpPagingAndSearch() = runBlocking {
        val a = api(admin)
        assertEquals(listOf("Alpha Rising"), a.items(*libraryQuery("Movie", "A", 0).toTypedArray()).items.map { it.name })
        assertEquals(listOf("9 Lives"), a.items(*libraryQuery("Movie", "#", 0).toTypedArray()).items.map { it.name })
        val q = libraryQuery("Movie", "All", 3).filter { it.first != "Limit" } + ("Limit" to "2")
        val page = a.items(*q.toTypedArray())
        assertEquals(2, page.items.size)
        assertEquals(5, page.total)

        assertEquals("Harbor Lights", a.search("harbr lihgts").first().name)
        val news = a.search("news")
        assertTrue(news.any { it.type == "TvChannel" })
        assertTrue(groupHints(news).any { g -> g.title in setOf("Top Result", "Live TV") && g.items.any { it.type == "TvChannel" } })
        assertTrue(api(kid).search("news").none { it.type == "TvChannel" })
    }

    @Test fun t05_artworkAuthorizesByTag() = runBlocking {
        val a = api(admin)
        val harbor = movie("Harbor Lights")
        for (type in listOf("Primary", "Backdrop", "Logo")) {
            val tag = harbor.imageTags[type]
            assertNotNull("$type tag", tag)
            anon(a.imageUrl(harbor.id, type, tag, 320)).use {
                assertEquals("$type with tag", 200, it.code)
                assertTrue(it.header("Content-Type")!!.startsWith("image/"))
            }
            anon(a.imageUrl(harbor.id, type, null, 320)).use { assertEquals("$type without tag", 401, it.code) }
            anon(a.imageUrl(harbor.id, type, "0000", 320)).use { assertEquals("$type wrong tag", 401, it.code) }
        }
        val blue = movie("Blue Night")
        withToken("/Items/${blue.id}/Images/Primary?tag=${blue.imageTags["Primary"]}", kid.token).use {
            assertTrue("kid on R poster: ${it.code}", it.code == 403 || it.code == 404)
        }
    }

    @Test fun t06_vodPlaybackReportingAndToggles() = runBlocking {
        val a = api(admin)
        val playback = Playback(a, DeviceProfile.build())
        val harbor = movie("Harbor Lights")
        val plan = playback.prepare(harbor) as PlaybackPlan.Vod
        anon(plan.url, "Range" to "bytes=0-99").use {
            assertEquals(206, it.code)
            assertTrue(it.header("Content-Range")!!.startsWith("bytes 0-99/"))
            assertEquals(100, it.body!!.bytes().size)
        }
        anon(plan.subtitles.single().url).use {
            assertEquals(200, it.code)
            assertTrue(it.header("Content-Type")!!.startsWith("text/vtt"))
            assertTrue(it.body!!.string().contains("Hello from Harbor Lights"))
        }

        var now = 0L
        val tenth = harbor.runTimeTicks / 10
        val reporter = PlaybackReporter(plan.itemId, plan.playSessionId, plan.mediaSourceId, a::report, { now })
        reporter.start(0)
        now = 15_000; reporter.tick(tenth, false)
        reporter.stop(tenth)
        assertEquals(tenth, a.item(harbor.id).userData.positionTicks)
        assertTrue(a.resume().items.any { it.id == harbor.id })
        // Resume reaches the next plan.
        assertEquals(tenth, (playback.prepare(harbor) as PlaybackPlan.Vod).startTicks)

        val near = harbor.runTimeTicks * 95 / 100
        PlaybackReporter(harbor.id, "e2e-end", harbor.id, a::report, { 0L }).apply { start(near); stop(near) }
        a.item(harbor.id).userData.let {
            assertTrue(it.played)
            assertEquals(0L, it.positionTicks)
        }
        a.setPlayed(admin.userId, harbor.id, false)
        assertFalse(a.item(harbor.id).userData.played)
        a.setFavorite(admin.userId, harbor.id, true)
        assertTrue(a.item(harbor.id).userData.isFavorite)
        a.setFavorite(admin.userId, harbor.id, false)
        assertFalse(a.item(harbor.id).userData.isFavorite)

        // MKV + DTS direct-plays with the Android profile; an mp4-only profile gets NoCompatibleStream.
        val deep = movie("Deep Field")
        assertTrue(playback.vod(deep) is PlaybackPlan.Vod)
        val mp4Only = buildJsonObject {
            put("DeviceProfile", buildJsonObject {
                put("DirectPlayProfiles", buildJsonArray {
                    add(buildJsonObject { put("Type", "Video"); put("Container", "mp4"); put("VideoCodec", "h264"); put("AudioCodec", "aac") })
                })
            })
        }
        assertEquals(PlaybackPlan.Incompatible, Playback(a, mp4Only).vod(deep))
    }

    @Test fun t07_finishingPilotMakesUndertowNextUp() = runBlocking {
        val a = api(admin)
        val tides = a.items(*libraryQuery("Series", "All", 0).toTypedArray()).items.first { it.name == "Tides" }
        val eps = a.episodes(tides.id).items.filter { it.type == "Episode" }
        val pilot = eps.first { it.name == "Pilot" }
        val end = pilot.runTimeTicks * 95 / 100
        PlaybackReporter(pilot.id, "e2e-pilot", pilot.id, a::report, { 0L }).apply { start(end); stop(end) }
        assertEquals("Undertow", a.nextUp(tides.id).items.first().name)
        assertTrue(HomeComposer.upNext(HomeTab.Shows, a.resume().items, a.nextUp().items).any { it.name == "Undertow" })
        // Autoplay order, including across seasons.
        val undertow = eps.first { it.name == "Undertow" }
        assertEquals("Undertow", nextToPlay(pilot, true) { a.episodes(it).items }?.name)
        assertEquals("Slack Water", nextToPlay(undertow, true) { a.episodes(it).items }?.name)
    }

    @Test fun t08_liveGuideTuneSegmentsAndZap() = runBlocking {
        val a = api(admin)
        val channels = GuideComposer.sortChannels(a.channels())
        assertEquals(listOf("News", "Sports Net"), channels.map { it.name })
        for (c in channels) {
            anon(a.imageUrl(c.id, "Primary", c.imageTags["Primary"], 144)).use {
                assertEquals(200, it.code)
                assertTrue(it.header("Content-Type")!!.startsWith("image/"))
            }
        }
        val rows = loadGuide(a, Instant.now())
        assertEquals(listOf("Today", "Match Day"), rows.map { it.now?.name })
        assertEquals(listOf("Late Edition", "Highlights"), rows.map { it.next?.name })
        assertTrue(rows.all { GuideComposer.progress(it.now, Instant.now()) in 0.05f..0.95f })

        // Tune through the app's Playback, then read the playlist and a segment as ExoPlayer would.
        val playback = Playback(a, DeviceProfile.build())
        val tune = playback.tune(channels[0].id)
        assertTrue(tune.url.contains("/live.m3u8?LiveStreamId=${tune.liveStreamId}"))
        var segment: String? = null
        eventually(15_000, "first HLS segment") {
            anon(tune.url).use { r ->
                val body = r.body!!.string()
                check(body.startsWith("#EXTM3U"))
                segment = body.lines().firstOrNull { it.isNotBlank() && !it.startsWith("#") }
                segment != null
            }
        }
        anon(a.absolute(segment!!)).use {
            assertEquals(200, it.code)
            val bytes = it.body!!.bytes()
            assertEquals(0x47, bytes[0].toInt())
            assertEquals(0, bytes.size % 188)
        }
        assertEquals(1, used())
        playback.close(tune.liveStreamId)
        assertEquals(0, used())

        // Zap with the app's LivePlayerViewModel: close-before-tune keeps one lease.
        Dispatchers.setMain(Dispatchers.Unconfined)
        try {
            val store = ViewModelStore()
            val vm = ViewModelProvider.create(store, viewModelFactory {
                initializer { LivePlayerViewModel(playback, { a.channels() }, { loadGuide(a) }, channels[0].id, CoroutineScope(Dispatchers.IO)) }
            })[LivePlayerViewModel::class]
            eventually(what = "tuned News") { vm.ui.value.url != null && vm.ui.value.order.size == 2 }
            assertEquals(1, used())
            vm.zap(1)
            eventually(what = "tuned Sports Net") { vm.ui.value.channelId == channels[1].id && vm.ui.value.url != null }
            assertEquals(1, used())
            assertEquals(channels[1].id, liveStatus()["Viewers"]!!.jsonArray.single().jsonObject["ChannelId"]!!.jsonPrimitive.content)
            store.clear() // leaving the screen closes the lease
            eventually(what = "lease closed") { used() == 0 }
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test fun t08b_timeGridAndPreviewHandOffKeepOneLease() = runBlocking {
        val a = api(admin)
        val channels = GuideComposer.sortChannels(a.channels())
        // The grid window from now: both channels' current and next programmes, clipped and gap-filled.
        val start = GuideGrid.slotStart(Instant.now())
        val end = start.plusSeconds(6 * 3600)
        val programs = a.programs(start.toString(), end.toString(), pageSize = 1)
        assertEquals(setOf("Today", "Late Edition", "Match Day", "Highlights"), programs.map { it.name }.toSet())
        val grid = GuideGrid.rows(channels, programs, start, end)
        assertEquals(listOf("News", "Sports Net"), grid.map { it.channel.name })
        for (row in grid) {
            assertEquals(start, row.cells.first().start)
            assertEquals(end, row.cells.last().end)
            assertTrue(GuideGrid.cell(row, Instant.now())!!.isAiring(Instant.now()))
        }

        // Preview News, then Sports Net: one lease throughout. Full screen adopts it without a second tune.
        val playback = Playback(a, DeviceProfile.build())
        val preview = GuidePreview(playback, CoroutineScope(Dispatchers.IO))
        preview.tune(channels[0].id)
        assertEquals(1, used())
        preview.tune(channels[1].id)
        assertEquals(1, used())
        assertEquals(channels[1].id, liveStatus()["Viewers"]!!.jsonArray.single().jsonObject["ChannelId"]!!.jsonPrimitive.content)
        val handed = preview.handOff()!!
        preview.stop()
        assertEquals("the hand-off keeps the lease open", 1, used())
        Dispatchers.setMain(Dispatchers.Unconfined)
        try {
            val store = ViewModelStore()
            val vm = ViewModelProvider.create(store, viewModelFactory {
                initializer {
                    LivePlayerViewModel(playback, { a.channels() }, { loadGuide(a) }, channels[1].id, CoroutineScope(Dispatchers.IO), handed = handed)
                }
            })[LivePlayerViewModel::class]
            assertEquals(handed.url, vm.ui.value.url)
            assertEquals(1, used())
            store.clear()
            eventually(what = "handed lease closed") { used() == 0 }
        } finally {
            Dispatchers.resetMain()
        }
        // A preview the guide leaves closes its lease.
        preview.tune(channels[0].id)
        assertEquals(1, used())
        preview.stop()
        assertEquals(0, used())
    }

    @Test fun t08c_betterPictureOpensBesideTheCurrentStream() = runBlocking {
        val a = api(admin)
        val sports = a.channels().single { it.name == "Sports Net" }.id
        val playback = Playback(a, DeviceProfile.build())
        val standard = playback.tune(sports)
        val offer = checkNotNull(playback.pictureOffer(standard.liveStreamId))
        assertEquals("1080p60", offer.name)
        assertEquals(1, used())
        val sharp = playback.openPicture(sports, checkNotNull(offer.token))
        assertEquals(2, used())
        val back = "standard.${sharp.liveStreamId}"
        try {
            playback.openPicture(sports, back)
            fail("Opening a third stream should fail")
        } catch (e: ApiException) {
            assertEquals(429, e.code)
        }
        assertEquals(2, used())
        playback.close(standard.liveStreamId)
        val next = playback.openPicture(sports, back)
        assertEquals(2, used())
        playback.close(sharp.liveStreamId)
        assertEquals(1, used())
        assertNotNull(playback.pictureOffer(next.liveStreamId))
        playback.close(next.liveStreamId)
        assertEquals(0, used())
    }

    @Test fun t09_kidIsolation() = runBlocking {
        val k = api(kid)
        assertEquals(setOf("Deep Field", "Alpha Rising", "9 Lives"), movies(kid).map { it.name }.toSet())
        assertEquals(setOf("Sprouts"), k.items(*libraryQuery("Series", "All", 0).toTypedArray()).items.map { it.name }.toSet())
        val blue = movie("Blue Night")
        try {
            k.item(blue.id)
            fail("kid read an R title")
        } catch (e: ApiException) {
            assertTrue(e.code == 403 || e.code == 404)
        }
        try {
            k.channels()
            fail("kid listed channels")
        } catch (e: ApiException) {
            assertEquals(403, e.code)
        }
        val news = api(admin).channels().first()
        withToken("/Items/${news.id}/Images/Primary?tag=${news.imageTags["Primary"]}", kid.token).use {
            assertTrue("kid channel logo: ${it.code}", it.code == 403 || it.code == 404)
        }
    }

    @Test fun t99_telemetryAttributesEveryClientRequest() {
        val harnessRoutes = setOf("/health", "/auth/{id}", "/account", "/QuickConnect/Authorize", "/LiveTv/Status", "/LiveTv/Channels", "/LiveTv/Programs")
        val log = File(h.requestsLog)
        eventually(what = "telemetry flushed") { log.readText().contains("\"client\":\"Corrosion Android TV\"") }
        val text = log.readText()
        assertFalse("API key in the request log", text.contains(h.apiKey))
        assertFalse("token in the request log", text.contains(admin.token) || text.contains(kid.token))
        val lines = text.lines().filter { it.isNotBlank() }.map { CorrosionJson.parseToJsonElement(it).jsonObject }.filter { "route" in it }
        assertTrue(lines.any { it["client"]?.jsonPrimitive?.content == "Corrosion Android TV" })
        val stray = lines.filter { it["client"]?.jsonPrimitive?.content == "other" }
            .map { it["route"]!!.jsonPrimitive.content }
            .filter { r -> r !in harnessRoutes && !r.startsWith("/account/") }
        assertEquals("routes logged as client other", emptyList<String>(), stray.distinct())
    }
}
