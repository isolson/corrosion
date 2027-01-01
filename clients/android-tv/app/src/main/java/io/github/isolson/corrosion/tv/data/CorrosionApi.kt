package io.github.isolson.corrosion.tv.data

import androidx.compose.runtime.Stable
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.decodeFromStream
import kotlinx.serialization.json.put
import kotlinx.serialization.serializer
import okhttp3.ConnectionPool
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.io.InterruptedIOException
import java.net.UnknownHostException
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLException

/** Identity sent in every `Authorization: MediaBrowser ...` header. */
data class ClientInfo(
    val client: String = "Corrosion Android TV",
    val device: String,
    val deviceId: String,
    val version: String,
) {
    private val baseHeader: String =
        "MediaBrowser Client=\"${headerValue(client)}\", Device=\"${headerValue(device)}\", " +
            "DeviceId=\"${headerValue(deviceId)}\", Version=\"${headerValue(version)}\""

    private val anonymousHeaderMap: Map<String, String> = mapOf("Authorization" to baseHeader)

    fun header(token: String?): String =
        if (token.isNullOrEmpty()) baseHeader else "$baseHeader, Token=\"${headerValue(token)}\""

    /**
     * Headers for Coil and ExoPlayer. Auth rides in `?tag=` or `api_key`/`LiveStreamId`; the
     * token-less header only names the client, so the server can attribute these requests.
     */
    fun anonymousHeaders(): Map<String, String> = anonymousHeaderMap
}

private val MULTI_SPACE = Regex(" {2,}")

/**
 * Header-safe value. The server does not percent-decode, so map typographic quotes to ASCII,
 * drop other non-ASCII and control characters (OkHttp rejects them), and avoid `"` and `\`.
 */
fun headerValue(v: String): String {
    val s = buildString {
        for (c in v) when (c) {
            '\u2018', '\u2019', '\u201C', '\u201D', '"' -> append('\'')
            '\\' -> append('/')
            else -> if (c in ' '..'~') append(c)
        }
    }.replace(MULTI_SPACE, " ").trim()
    return s.ifEmpty { "Android TV" }
}

/**
 * True for `http://` servers outside private, link-local and `.local`/`.lan` ranges: the token
 * (`api_key=` on stream URLs) would cross the internet in clear text. Sign-in warns on these.
 */
fun isCleartextRisk(server: String): Boolean {
    val url = normalizeServer(server).toHttpUrlOrNull() ?: return false
    if (url.scheme != "http") return false
    val h = url.host.lowercase()
    if (h == "localhost" || listOf(".local", ".lan", ".home.arpa", ".internal").any { h.endsWith(it) }) return false
    if (':' in h) return !(h.startsWith("fc") || h.startsWith("fd") || h.startsWith("fe80") || h == "::1")
    val ip = h.split('.').mapNotNull { it.toIntOrNull() }
    if (ip.size != 4) return true
    val (a, b) = ip
    return !(a == 10 || a == 127 || (a == 172 && b in 16..31) || (a == 192 && b == 168) ||
        (a == 169 && b == 254) || (a == 100 && b in 64..127))
}

/** HTTP status error. The message never carries the URL, so it cannot leak a token. */
class ApiException(val code: Int) : IOException("HTTP $code")

/** A server restart or a proxy without its server: a later attempt can clear it. */
fun isTransientStatus(code: Int): Boolean = code in 502..504

/** Offline, DNS, TLS and timeout errors fail at once: a retry only delays the answer. */
private fun isTransient(e: IOException): Boolean = when (e) {
    is ApiException -> isTransientStatus(e.code)
    is InterruptedIOException, is UnknownHostException, is SSLException -> false
    else -> true
}

/** Waits before each retry of a request that is safe to send twice. */
private val RETRY_DELAYS_MS = listOf(500L, 1_000L, 2_000L)

/** Normalize what a user types ("tv.example.com") into a base URL. */
fun normalizeServer(input: String): String {
    val t = input.trim().trimEnd('/')
    return if (t.startsWith("http://") || t.startsWith("https://")) t else "https://$t"
}

private val JSON_TYPE = "application/json".toMediaType()

/** Shared HTTP client with connection pooling and OkHttp transparent gzip. */
fun defaultHttpClient(): OkHttpClient = OkHttpClient.Builder()
    .connectionPool(ConnectionPool(8, 5, TimeUnit.MINUTES))
    .connectTimeout(10, TimeUnit.SECONDS)
    .readTimeout(30, TimeUnit.SECONDS)
    .writeTimeout(15, TimeUnit.SECONDS)
    .build()

/** Jellyfin-compatible API of one Corrosion server. */
@Stable
class CorrosionApi(
    server: String,
    private val client: ClientInfo,
    private val token: () -> String?,
    private val http: OkHttpClient = defaultHttpClient(),
    private val retryDelaysMs: List<Long> = RETRY_DELAYS_MS,
) {
    val baseUrl: String = normalizeServer(server)
    val deviceId: String get() = client.deviceId
    private val base: HttpUrl = baseUrl.toHttpUrl()

    private fun url(path: String, query: List<Pair<String, String>>): HttpUrl {
        val b = base.newBuilder()
        path.trim('/').split('/').filter { it.isNotEmpty() }.forEach { b.addPathSegment(it) }
        query.forEach { (k, v) -> b.addQueryParameter(k, v) }
        return b.build()
    }

    private fun buildRequest(
        method: String,
        path: String,
        query: List<Pair<String, String>>,
        body: JsonElement?,
    ): Request {
        val reqBody = when {
            body != null -> body.toString().toRequestBody(JSON_TYPE)
            method == "POST" -> "".toRequestBody(JSON_TYPE)
            else -> null
        }
        return Request.Builder()
            .url(url(path, query))
            .header("Authorization", client.header(token()))
            .header("Accept", "application/json")
            .method(method, reqBody)
            .build()
    }

    /** Repeats [block] after a dropped connection or a 502, 503 or 504. Only for requests that are safe to send twice. */
    private suspend fun <T> retrying(enabled: Boolean, block: suspend () -> T): T {
        if (enabled) for (wait in retryDelaysMs) {
            try {
                return block()
            } catch (e: IOException) {
                if (!isTransient(e)) throw e
            }
            delay(wait)
        }
        return block()
    }

    private suspend fun send(
        method: String,
        path: String,
        query: List<Pair<String, String>> = emptyList(),
        body: JsonElement? = null,
        retry: Boolean = method == "GET",
    ): String = retrying(retry) {
        withContext(Dispatchers.IO) {
            val req = buildRequest(method, path, query, body)
            http.newCall(req).execute().use { res ->
                if (!res.isSuccessful) throw ApiException(res.code)
                res.body?.string().orEmpty()
            }
        }
    }

    /** Executes the HTTP call and streams JSON decoding directly on Dispatchers.IO without a giant String copy. */
    @OptIn(ExperimentalSerializationApi::class)
    private suspend fun <T> sendAndDecode(
        deserializer: DeserializationStrategy<T>,
        method: String,
        path: String,
        query: List<Pair<String, String>> = emptyList(),
        body: JsonElement? = null,
        retry: Boolean = method == "GET",
    ): T = retrying(retry) {
        withContext(Dispatchers.IO) {
            val req = buildRequest(method, path, query, body)
            http.newCall(req).execute().use { res ->
                if (!res.isSuccessful) throw ApiException(res.code)
                val stream = res.body?.byteStream() ?: throw IOException("Empty response body")
                CorrosionJson.decodeFromStream(deserializer, stream)
            }
        }
    }

    private suspend inline fun <reified T> get(path: String, vararg q: Pair<String, String>): T =
        sendAndDecode(CorrosionJson.serializersModule.serializer(), "GET", path, q.toList())

    // ---- auth ----
    suspend fun publicInfo(): PublicInfo = get("/System/Info/Public")

    suspend fun quickConnectEnabled(): Boolean =
        send("GET", "/QuickConnect/Enabled").trim().equals("true", ignoreCase = true)

    suspend fun initiateQuickConnect(): QuickConnectState =
        sendAndDecode(QuickConnectState.serializer(), "POST", "/QuickConnect/Initiate")

    suspend fun quickConnectState(secret: String): QuickConnectState =
        get("/QuickConnect/Connect", "secret" to secret)

    suspend fun authenticateWithQuickConnect(secret: String): AuthResult =
        sendAndDecode(
            AuthResult.serializer(),
            "POST",
            "/Users/AuthenticateWithQuickConnect",
            body = buildJsonObject { put("Secret", secret) },
        )

    suspend fun authenticateByName(username: String, password: String): AuthResult =
        sendAndDecode(
            AuthResult.serializer(),
            "POST",
            "/Users/AuthenticateByName",
            body = buildJsonObject {
                put("Username", username)
                put("Pw", password)
            },
        )

    suspend fun passkeyLoginStart(username: String? = null): PasskeyLoginStart =
        sendAndDecode(
            PasskeyLoginStart.serializer(),
            "POST",
            "/auth/passkey/login",
            body = buildJsonObject {
                if (!username.isNullOrEmpty()) put("Username", username)
            },
        )

    suspend fun passkeyLoginFinish(flow: String, credential: JsonObject): AuthResult =
        sendAndDecode(
            AuthResult.serializer(),
            "POST",
            "/auth/passkey/finish",
            body = buildJsonObject {
                put("flow", flow)
                put("native", true)
                put("credential", credential)
            },
        )

    suspend fun me(): User = get("/Users/Me")

    // ---- catalog ----
    private val catalogFields = "Overview,Genres,DateCreated"

    suspend fun items(vararg q: Pair<String, String>): ItemsPage {
        val params = if (q.any { it.first.equals("Fields", ignoreCase = true) }) q.toList()
        else q.toList() + ("Fields" to catalogFields)
        return sendAndDecode(CorrosionJson.serializersModule.serializer(), "GET", "/Items", params)
    }
    suspend fun latestTitles(limit: Int = 20): List<Item> =
        get("/Items/Latest", "IncludeItemTypes" to "Movie,Series", "GroupItems" to "true", "Limit" to "$limit", "Fields" to catalogFields)
    suspend fun resume(): ItemsPage = get("/UserItems/Resume", "Fields" to catalogFields)
    suspend fun nextUp(seriesId: String? = null): ItemsPage =
        if (seriesId == null) get("/Shows/NextUp", "Fields" to catalogFields)
        else get("/Shows/NextUp", "SeriesId" to seriesId, "Fields" to catalogFields)
    suspend fun item(id: String): Item = get("/Items/$id")
    suspend fun seasons(seriesId: String): ItemsPage = get("/Shows/$seriesId/Seasons")
    suspend fun episodes(seriesId: String): ItemsPage = get("/Shows/$seriesId/Episodes", "Fields" to catalogFields)
    suspend fun similar(id: String): ItemsPage = get("/Items/$id/Similar", "Limit" to "12", "Fields" to catalogFields)
    suspend fun search(term: String): List<Item> =
        get<SearchHints>("/Search/Hints", "SearchTerm" to term, "Limit" to "36").hints.mapNotNull { it.toItem() }

    suspend fun setPlayed(userId: String, id: String, played: Boolean) {
        val method = if (played) "POST" else "DELETE"
        try {
            send(method, "/UserPlayedItems/$id")
        } catch (e: ApiException) {
            if (e.code == 404) send(method, "/Users/$userId/PlayedItems/$id") else throw e
        }
    }

    suspend fun setFavorite(userId: String, id: String, favorite: Boolean) {
        val method = if (favorite) "POST" else "DELETE"
        try {
            send(method, "/UserFavoriteItems/$id")
        } catch (e: ApiException) {
            if (e.code == 404) send(method, "/Users/$userId/FavoriteItems/$id") else throw e
        }
    }

    // ---- playback ----
    /** [retry] only for VOD: a second Live TV tune could hold a second lease. */
    suspend fun playbackInfo(id: String, profile: JsonObject, retry: Boolean = false): PlaybackInfo =
        sendAndDecode(PlaybackInfo.serializer(), "POST", "/Items/$id/PlaybackInfo", body = profile, retry = retry)

    /** Progress never retries: a late copy would overwrite a newer position, and the next report comes in 15 s. */
    suspend fun report(path: String, report: PlaybackReport) {
        send(
            "POST", path, body = CorrosionJson.encodeToJsonElement(PlaybackReport.serializer(), report),
            retry = !path.endsWith("/Progress"),
        )
    }

    // ---- live ----
    suspend fun channels(): List<Item> = get<ItemsPage>("/LiveTv/Channels").items
    suspend fun programsAiring(): List<Item> = get<ItemsPage>("/LiveTv/Programs", "IsAiring" to "true", "Fields" to "Overview").items
    suspend fun programsUpcoming(minStart: String, limit: Int): List<Item> =
        get<ItemsPage>("/LiveTv/Programs", "MinStartDate" to minStart, "Limit" to "$limit", "Fields" to "Overview").items

    /** Every programme on any channel that overlaps [[start], [end]], fetched in pages. */
    suspend fun programs(start: String, end: String, pageSize: Int = 1000): List<Item> {
        val out = ArrayList<Item>()
        while (true) {
            val page = get<ItemsPage>(
                "/LiveTv/Programs",
                "MinEndDate" to start, "MaxStartDate" to end, "StartIndex" to "${out.size}",
                "Limit" to "$pageSize", "Fields" to "Overview",
            )
            out += page.items
            if (page.items.isEmpty() || out.size >= page.total) return out
        }
    }

    suspend fun pictureOffer(lease: String): PictureOffer? {
        val json = send("GET", "/LiveStreams/Better", listOf("LiveStreamId" to lease))
        if (json.isBlank()) return null
        return CorrosionJson.decodeFromString(PictureOffer.serializer(), json)
            .takeIf { !it.name.isNullOrBlank() && !it.token.isNullOrBlank() }
    }

    suspend fun openPicture(token: String): MediaSource =
        sendAndDecode(
            LiveOpenResponse.serializer(), "POST", "/LiveStreams/Open",
            body = buildJsonObject { put("OpenToken", token) },
        ).source

    suspend fun closeLiveStream(liveStreamId: String) {
        send("POST", "/LiveStreams/Close", listOf("LiveStreamId" to liveStreamId))
    }

    // ---- URLs ----
    /**
     * Resolve a server-relative path ("/Videos/...") or absolute URL against the base,
     * preserving any reverse-proxy path prefix at most once. Returns `null` if invalid.
     */
    fun resolveUrlOrNull(path: String): String? = resolveHttpUrl(path)?.toString()

    /**
     * Resolve a server-relative path ("/Videos/...") or absolute URL against the base,
     * preserving any reverse-proxy path prefix at most once.
     */
    fun absolute(path: String): String =
        resolveUrlOrNull(path) ?: (baseUrl + "/" + path.trimStart('/'))

    /**
     * System players send no headers, so the token rides in `api_key` — only for same-origin
     * destinations and only when `api_key` is not already present as a query parameter.
     * Returns `null` if [path] is not a valid HTTP(S) URL.
     */
    fun withApiKeyOrNull(path: String): String? {
        val resolved = resolveHttpUrl(path) ?: return null
        val base = baseUrl.toHttpUrlOrNull() ?: return resolved.toString()
        val sameOrigin = resolved.scheme.equals(base.scheme, ignoreCase = true) &&
            resolved.host.equals(base.host, ignoreCase = true) &&
            resolved.port == base.port
        val t = token().orEmpty()
        if (!sameOrigin || t.isEmpty()) return resolved.toString()
        if (resolved.queryParameterNames.any { it.equals("api_key", ignoreCase = true) }) {
            return resolved.toString()
        }
        return resolved.newBuilder().addQueryParameter("api_key", t).build().toString()
    }

    /** System players send no headers, so the token rides in `api_key` for same-origin URLs. */
    fun withApiKey(path: String): String = withApiKeyOrNull(path) ?: absolute(path)

    private fun resolveHttpUrl(path: String): HttpUrl? {
        if (path.isBlank()) return null
        if (path.contains("://")) {
            return if (path.startsWith("http://", ignoreCase = true) || path.startsWith("https://", ignoreCase = true)) {
                path.toHttpUrlOrNull()
            } else {
                null
            }
        }
        val base = baseUrl.toHttpUrlOrNull() ?: return null
        val prefix = base.encodedPath.trimEnd('/')
        val normalized = if (path.startsWith("/")) path else "/$path"
        val joined = when {
            prefix.isEmpty() -> normalized
            normalized == prefix || normalized.startsWith("$prefix/") || normalized.startsWith("$prefix?") -> normalized
            else -> prefix + normalized
        }
        return base.resolve(joined)
    }

    fun imageUrl(
        id: String,
        type: String,
        tag: String?,
        maxWidth: Int? = null,
        maxHeight: Int? = null,
        format: String = if (type == "Logo") "png" else "jpg",
    ): String {
        val q = mutableListOf<Pair<String, String>>()
        if (maxWidth != null) q += "maxWidth" to "$maxWidth"
        if (maxHeight != null) q += "maxHeight" to "$maxHeight"
        q += "format" to format
        if (tag != null) q += "tag" to tag
        return url("/Items/$id/Images/$type", q).toString()
    }

    /** Transparent PNG channel logo with explicit height cap. */
    fun channelLogoUrl(channel: Item, maxHeight: Int = 160): String? {
        val tag = channel.imageTags["Primary"] ?: return null
        return imageUrl(channel.id, "Primary", tag, maxHeight = maxHeight, format = "png")
    }
}
