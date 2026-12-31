package io.github.isolson.corrosion.tv

import android.app.ActivityManager
import android.content.Context
import android.media.MediaCodecList
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.audio.AudioCapabilities
import coil.ImageLoader
import coil.disk.DiskCache
import coil.memory.MemoryCache
import io.github.isolson.corrosion.tv.data.Auth
import io.github.isolson.corrosion.tv.data.ClientInfo
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.KeystoreCipher
import io.github.isolson.corrosion.tv.data.ServerHistory
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.data.SessionStore
import io.github.isolson.corrosion.tv.data.defaultHttpClient
import io.github.isolson.corrosion.tv.data.deviceId
import io.github.isolson.corrosion.tv.domain.DeviceProfile
import io.github.isolson.corrosion.tv.domain.Playback
import io.github.isolson.corrosion.tv.domain.PlaybackMemory
import io.github.isolson.corrosion.tv.domain.StillWatchingTracker
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.serialization.json.JsonObject

interface PictureChoices {
    fun enabled(id: String): Boolean
    fun set(id: String, enabled: Boolean)
}

/** Hand-wired dependencies. One per process; no DI framework. */
class AppGraph(private val context: Context) {
    private val http = defaultHttpClient()
    val client = ClientInfo(
        device = Settings.Global.getString(context.contentResolver, "device_name") ?: Build.MODEL,
        deviceId = deviceId(context.noBackupFilesDir),
        version = BuildConfig.VERSION_NAME,
    )
    val store = SessionStore(context.noBackupFilesDir, KeystoreCipher())
    val history = ServerHistory(context.getSharedPreferences(ServerHistory.FILE, Context.MODE_PRIVATE))
    private val settings = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    internal fun pictureChoices(): PictureChoices {
        val profile = checkNotNull(session)
        val prefix = "better/${profile.server}/${profile.userId}/"
        return object : PictureChoices {
            override fun enabled(id: String) = settings.getBoolean(prefix + id, false)
            override fun set(id: String, enabled: Boolean) {
                val edit = settings.edit()
                if (enabled) edit.putBoolean(prefix + id, true) else edit.remove(prefix + id)
                edit.apply()
            }
        }
    }

    /** Outlives screens, so `/Stopped` and lease closes still send while a screen is torn down. */
    val appScope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    internal val tvHome by lazy {
        if (context.packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_LEANBACK)) {
            TvHome(context, this)
        } else null
    }

    internal val widgets by lazy { HomeWidgets(context, this) }

    internal val memory by lazy {
        val manager = context.getSystemService(ActivityManager::class.java)
        val info = ActivityManager.MemoryInfo().also(manager::getMemoryInfo)
        PlaybackMemory(
            manager.memoryClass,
            manager.isLowRamDevice || manager.memoryClass <= 128 || info.totalMem <= 2L * 1024 * 1024 * 1024,
        )
    }

    val imageLoader: ImageLoader by lazy {
        val imageHttp = http.newBuilder()
            .addInterceptor { chain ->
                val b = chain.request().newBuilder()
                client.anonymousHeaders().forEach { (k, v) -> b.header(k, v) }
                chain.proceed(b.build())
            }
            .build()
        ImageLoader.Builder(context)
            .okHttpClient(imageHttp)
            .memoryCache {
                MemoryCache.Builder(context)
                    .maxSizePercent(if (memory.constrained) 0.125 else 0.25)
                    .build()
            }
            .diskCache {
                DiskCache.Builder()
                    .directory(context.cacheDir.resolve("image_cache"))
                    .maxSizeBytes(200L * 1024 * 1024)
                    .build()
            }
            .crossfade(if (memory.constrained) 0 else 150)
            .respectCacheHeaders(true)
            .build()
    }

    fun apiFor(server: String, token: String?) = CorrosionApi(server, client, { token }, http)
    val auth = Auth(store, ::apiFor)

    @Volatile private var cachedSession: Session? = null
    @Volatile private var cachedApi: CorrosionApi? = null
    @Volatile private var cachedPlayback: Playback? = null

    var session: Session? = null
        set(value) {
            if (field !== value) LibrarySuggestions.clear()
            field = value
            if (value == null) {
                tvHome?.refresh(null)
                cachedSession = null
                cachedApi = null
                cachedPlayback = null
            } else if (value != cachedSession) {
                val freshApi = apiFor(value.server, value.token)
                cachedSession = value
                cachedApi = freshApi
                cachedPlayback = null
            }
        }

    val api: CorrosionApi
        get() {
            val s = session!!
            if (s == cachedSession) cachedApi?.let { return it }
            return apiFor(s.server, s.token).also {
                cachedSession = s
                cachedApi = it
                cachedPlayback = null
            }
        }

    val playback: Playback
        get() {
            val currentApi = api
            cachedPlayback?.let { return it }
            return Playback(currentApi, profile, liveProfile).also { cachedPlayback = it }
        }

    var autoplayNext: Boolean
        get() = settings.getBoolean("autoplay_next", true)
        set(v) = settings.edit().putBoolean("autoplay_next", v).apply()

    var askStillWatching: Boolean
        get() = settings.getBoolean("ask_still_watching", false)
        set(v) = settings.edit().putBoolean("ask_still_watching", v).apply()

    val stillWatching = StillWatchingTracker(SystemClock::elapsedRealtime)

    val profile: JsonObject by lazy { DeviceProfile.build(supports = ::supported) }
    val liveProfile: JsonObject by lazy { DeviceProfile.build(forLive = true, supports = ::supported) }

    private val decoderMimes: Set<String> by lazy {
        buildSet {
            for (info in MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos) {
                if (info.isEncoder) continue
                for (type in info.supportedTypes) add(type.lowercase())
            }
        }
    }

    @OptIn(UnstableApi::class)
    @Suppress("DEPRECATION")
    private val audioCapabilities: AudioCapabilities by lazy { AudioCapabilities.getCapabilities(context) }

    @OptIn(UnstableApi::class)
    private fun supported(codec: String): Boolean = DeviceProfile.isCodecSupported(codec, decoderMimes) { c ->
        // Surround formats often play by HDMI passthrough with no decoder on the device.
        val encoding = when (c) {
            "ac3" -> C.ENCODING_AC3
            "eac3" -> C.ENCODING_E_AC3
            "dts" -> C.ENCODING_DTS
            else -> return@isCodecSupported false
        }
        audioCapabilities.supportsEncoding(encoding)
    }
}
