package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.ApiException
import io.github.isolson.corrosion.tv.data.ClientInfo
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.data.isCleartextRisk
import io.github.isolson.corrosion.tv.domain.LIBRARY_PAGE
import io.github.isolson.corrosion.tv.domain.libraryQuery
import io.github.isolson.corrosion.tv.ui.passwordError
import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class ApiTest {
    @Test fun headerSanitizesNonAsciiQuotesAndControls() = runBlocking {
        val c = ClientInfo(device = "Living Room’s \"Big\" TVé\n\\x", deviceId = "d1", version = "1")
        val h = c.header("tok")
        assertEquals(
            "MediaBrowser Client=\"Corrosion Android TV\", Device=\"Living Room's 'Big' TV/x\", " +
                "DeviceId=\"d1\", Version=\"1\", Token=\"tok\"",
            h,
        )
        assertTrue(h.all { it in ' '..'~' })
        assertEquals("Device=\"Android TV\"", ClientInfo(device = "テレビ", deviceId = "d", version = "1").header(null).split(", ")[1])
        assertSame("anonymousHeaders reuses precomputed map", c.anonymousHeaders(), c.anonymousHeaders())
        assertEquals(mapOf("Authorization" to c.header(null)), c.anonymousHeaders())
        // OkHttp accepts it on a real request.
        val server = MockWebServer().apply { start() }
        server.enqueue(json("""{"Id":"u1"}"""))
        CorrosionApi(server.base(), c, { "tok" }).me()
        assertEquals(h, server.takeRequest().getHeader("Authorization"))
        server.shutdown()
    }

    @Test fun withApiKeyHandlesQueryAndPathPrefix() {
        val api = CorrosionApi("https://tv.example.com/corrosion/", CLIENT, { "tok" })
        assertEquals("https://tv.example.com/corrosion/Videos/1/stream?Static=true&api_key=tok", api.withApiKey("/Videos/1/stream?Static=true"))
        assertEquals("https://tv.example.com/corrosion/Videos/1/a.vtt?api_key=tok", api.withApiKey("/Videos/1/a.vtt"))
        assertEquals("https://tv.example.com/corrosion/Videos/1/a.vtt?api_key=tok", api.withApiKey("/Videos/1/a.vtt?api_key=tok"))
        assertEquals(
            "https://tv.example.com/corrosion/Items/9/Images/Primary?maxWidth=300&format=jpg&tag=t",
            api.imageUrl("9", "Primary", "t", 300),
        )
    }

    @Test fun jellyfinFlatSearchHintsFieldsAndCanonicalPlayedRoutes() = runBlocking {
        val server = MockWebServer().apply { start() }
        try {
            server.enqueue(json("""{"Items":[],"TotalRecordCount":0}"""))
            server.enqueue(
                json(
                    """{"SearchHints":[
                    {"ItemId":"m1","Name":"Harbor Lights","Type":"Movie","PrimaryImageTag":"p1","BackdropImageTag":"b1","BackdropImageItemId":"m1"},
                    {"ItemId":"e1","Name":"Pilot","Type":"Episode","Series":"Tides","BackdropImageTag":"sb1","BackdropImageItemId":"s1"}
                    ],"TotalRecordCount":2}""",
                ),
            )
            server.enqueue(json("{}"))
            server.enqueue(json("", 404))
            server.enqueue(json("{}"))
            val api = server.api()
            api.items("IncludeItemTypes" to "Movie")
            assertTrue(server.takeRequest().path!!.contains("Fields=Overview%2CGenres%2CDateCreated"))
            val hints = api.search("harbor")
            assertEquals("m1", hints[0].id)
            assertEquals("p1", hints[0].imageTags["Primary"])
            assertEquals(listOf("b1"), hints[0].backdropImageTags)
            assertEquals("Tides", hints[1].seriesName)
            assertEquals("s1", hints[1].parentBackdropItemId)
            assertEquals(listOf("sb1"), hints[1].parentBackdropImageTags)
            server.takeRequest()
            api.setPlayed("u1", "m1", true)
            assertEquals("/UserPlayedItems/m1", server.takeRequest().path)
            api.setFavorite("u1", "m1", false)
            assertEquals("/UserFavoriteItems/m1", server.takeRequest().path)
            assertEquals("/Users/u1/FavoriteItems/m1", server.takeRequest().path)
        } finally {
            server.shutdown()
        }
    }

    @Test fun libraryQueryParams() {
        val all = libraryQuery("Movie", "All", 0).toMap()
        assertEquals("0", all["StartIndex"])
        assertEquals("$LIBRARY_PAGE", all["Limit"])
        assertEquals("SortName", all["SortBy"])
        assertFalse("NameStartsWith" in all || "NameLessThan" in all)
        val b = libraryQuery("Series", "B", 120).toMap()
        assertEquals("B", b["NameStartsWith"])
        assertEquals("120", b["StartIndex"])
        assertEquals("Series", b["IncludeItemTypes"])
        val hash = libraryQuery("Movie", "#", 60).toMap()
        assertEquals("A", hash["NameLessThan"])
        assertFalse("NameStartsWith" in hash)
    }

    @Test fun cleartextRisk() {
        // Synthetic addresses built from octets; no real host appears in the repo.
        fun ip(vararg o: Int) = "http://" + o.joinToString(".")
        assertTrue(isCleartextRisk("http://tv.example.com"))
        assertFalse(isCleartextRisk("tv.example.com")) // becomes https
        assertFalse(isCleartextRisk(ip(192, 168, 0, 2) + ":8096"))
        assertFalse(isCleartextRisk(ip(10, 0, 0, 2)))
        assertFalse(isCleartextRisk(ip(172, 20, 0, 2)))
        assertTrue(isCleartextRisk(ip(172, 32, 0, 2)))
        assertFalse(isCleartextRisk("http://tv.local"))
        assertTrue(isCleartextRisk(ip(203, 0, 113, 7))) // TEST-NET-3, public range
    }

    @Test fun passwordErrors() {
        assertEquals("Wrong user name or app password.", passwordError(ApiException(401)))
        assertEquals("Too many attempts. Try again in a minute.", passwordError(ApiException(429)))
        assertEquals("Couldn't reach the server.", passwordError(ApiException(500)))
        assertEquals("Couldn't reach the server.", passwordError(java.io.IOException("x")))
    }

    @Test fun secretsStayOutOfToString() {
        val s = Session("https://a", "u", "Alex", "SECRET-TOKEN")
        assertFalse(s.toString().contains("SECRET"))
    }
}
