package io.github.isolson.corrosion.tv.domain

import androidx.compose.runtime.Immutable
import androidx.media3.common.PlaybackException
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.MediaSource
import io.github.isolson.corrosion.tv.data.PictureOffer
import io.github.isolson.corrosion.tv.data.Chapter
import io.github.isolson.corrosion.tv.data.isTransientStatus
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject

@Immutable
data class Subtitle(val url: String, val language: String?, val label: String?) {
    /** The URL carries `api_key`. */
    override fun toString() = "Subtitle(language=$language, label=$label)"
}

@Immutable
data class StreamVariant(
    val id: String,
    val label: String,
    val bitrate: Long? = null,
    val url: String,
    val subtitles: List<Subtitle> = emptyList(),
    val hasVideo: Boolean = true,
    val hasAudio: Boolean = true,
) {
    /** The URL carries `api_key`. */
    override fun toString() = "StreamVariant(id=$id, label=$label, bitrate=$bitrate)"
}

@Immutable
sealed interface PlaybackPlan {
    @Immutable
    data class Vod(
        val itemId: String,
        val url: String,
        val subtitles: List<Subtitle>,
        val mediaSourceId: String?,
        val playSessionId: String?,
        val startTicks: Long,
        val variants: List<StreamVariant> = emptyList(),
        val chapters: List<Chapter> = emptyList(),
    ) : PlaybackPlan {
        /** The URL carries `api_key`. */
        override fun toString() = "Vod(itemId=$itemId, mediaSourceId=$mediaSourceId, startTicks=$startTicks)"

        /** Next lower-bitrate variant after [currentId] not already in [failedIds]. */
        fun nextFallback(currentId: String?, failedIds: Set<String>): StreamVariant? {
            if (variants.size < 2) return null
            val idx = currentId?.let { id -> variants.indexOfFirst { it.id == id } } ?: 0
            val start = if (idx >= 0) idx + 1 else 1
            if (start >= variants.size) return null
            return variants.subList(start, variants.size).firstOrNull { it.id !in failedIds }
        }
    }

    /** `NoCompatibleStream`: "Can't play this title on this device." */
    data object Incompatible : PlaybackPlan
}

@Immutable
data class LiveTune(val channelId: String, val liveStreamId: String, val url: String, val playSessionId: String?) {
    /** The URL may carry `api_key` on Jellyfin servers. */
    override fun toString() = "LiveTune(channelId=$channelId)"
}

/** What the TV player shows for a title above the controls. Same fields as the Apple `PlayerInfo`. */
@Immutable
data class PlayerInfo(
    val title: String,
    /** "S2 E3 · Undertow" for an episode, "2023 · PG-13" for anything else. */
    val subtitle: String?,
    val description: String?,
    val rating: String?,
    val genre: String?,
) {
    companion object {
        fun of(item: Item): PlayerInfo {
            val episode = item.type == "Episode"
            val parts = if (episode) {
                val code = if (item.parentIndexNumber != null && item.indexNumber != null) "S${item.parentIndexNumber} E${item.indexNumber}" else null
                listOfNotNull(code, item.name.takeIf { it.isNotBlank() })
            } else {
                listOfNotNull(item.productionYear?.toString(), item.officialRating?.takeIf { it.isNotBlank() })
            }
            return PlayerInfo(
                title = if (episode) item.seriesName?.takeIf { it.isNotBlank() } ?: item.name else item.name,
                subtitle = parts.joinToString(" · ").ifEmpty { null },
                description = item.overview?.takeIf { it.isNotBlank() },
                rating = item.officialRating?.takeIf { it.isNotBlank() },
                genre = item.genres.take(3).joinToString(", ").ifEmpty { null },
            )
        }
    }
}

const val INCOMPATIBLE = "Can't play this title on this device."
const val CHANNEL_UNAVAILABLE = "Channel unavailable right now."
const val PLAYBACK_FAILED = "Playback stopped. Check the connection and try again."

/** Media3 error codes that mean "this device can't decode it" (not network or server trouble). */
fun isIncompatibleError(errorCode: Int): Boolean =
    errorCode in 4000..4999 || errorCode == 3003 // ERROR_CODE_DECODING_*, PARSING_CONTAINER_UNSUPPORTED

/**
 * True when the network or a 502, 503 or 504 stopped playback, so the same file can play again.
 * [httpStatus] is set for a bad HTTP status.
 */
fun isTransientError(errorCode: Int, httpStatus: Int?): Boolean = when (errorCode) {
    PlaybackException.ERROR_CODE_IO_UNSPECIFIED,
    PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
    PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT -> true
    PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS -> httpStatus != null && isTransientStatus(httpStatus)
    else -> false
}

/**
 * Detects audio-only or video-only playback on frame 0 when the container has video/audio tracks
 * that ExoPlayer could not decode (`isSupported == false` for every group of that type).
 */
fun hasUnsupportedRequiredTrack(
    tracks: androidx.media3.common.Tracks,
    expectsVideo: Boolean,
    expectsAudio: Boolean,
): Boolean {
    if (tracks.groups.isEmpty()) return false
    val videoGroups = tracks.groups.filter { it.type == androidx.media3.common.C.TRACK_TYPE_VIDEO }
    if (expectsVideo && videoGroups.isNotEmpty() && videoGroups.none { it.isSupported }) return true
    val audioGroups = tracks.groups.filter { it.type == androidx.media3.common.C.TRACK_TYPE_AUDIO }
    if (expectsAudio && audioGroups.isNotEmpty() && audioGroups.none { it.isSupported }) return true
    return false
}

/** What the live player does with an ExoPlayer error. */
enum class LiveErrorAction { Recover, Fail }

/**
 * Falling behind the server's short HLS window is routine: jump back to the live edge and keep the
 * lease. Everything else is "Channel unavailable right now." and closes the lease.
 */
fun liveErrorAction(errorCode: Int): LiveErrorAction =
    if (errorCode == androidx.media3.common.PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW) LiveErrorAction.Recover
    else LiveErrorAction.Fail

/** Live offset: about two short segments behind the edge, like hls.js `liveSyncDurationCount=2`. */
const val LIVE_TARGET_OFFSET_MS = 3_000L
const val LIVE_MAX_OFFSET_MS = 6_000L

/** Delay in ms until the next whole-second playback position boundary, clamped to avoid tight wakeups. */
fun nextSecondTickDelayMs(positionMs: Long): Long {
    val remainder = positionMs.coerceAtLeast(0L) % 1_000L
    return (1_000L - remainder).coerceIn(100L, 1_000L)
}

/** Live leases. An interface so the zapping logic is testable without a server. */
interface LiveTuner {
    suspend fun tune(channelId: String): LiveTune
    suspend fun close(liveStreamId: String)
}

interface PictureTuner : LiveTuner {
    suspend fun pictureOffer(lease: String): PictureOffer?
    suspend fun openPicture(channelId: String, token: String): LiveTune
}

/** PlaybackInfo negotiation and live leases. */
class Playback(
    private val api: CorrosionApi,
    private val profile: JsonObject,
    private val liveProfile: JsonObject = DeviceProfile.build(forLive = true),
) : PictureTuner {
    /**
     * Re-fetch the item first: search hits and stale lists may lack the current `UserData`,
     * so resume would start at 0.
     */
    suspend fun prepare(item: Item, startOver: Boolean = false): PlaybackPlan {
        val fresh = runCatching { api.item(item.id) }.getOrElse { item }
        return vod(if (startOver) fresh.copy(userData = fresh.userData.copy(positionTicks = 0)) else fresh)
    }

    suspend fun vod(item: Item): PlaybackPlan {
        val info = api.playbackInfo(item.id, profile, retry = true)
        if (info.errorCode != null || info.mediaSources.isEmpty()) return PlaybackPlan.Incompatible
        val variants = info.mediaSources.mapIndexedNotNull { idx, source ->
            val directAllowed = when {
                source.supportsDirectPlay == true || source.supportsDirectStream == true -> true
                source.supportsDirectPlay == false || source.supportsDirectStream == false -> false
                else -> true // Both omitted (Corrosion direct-play response).
            }
            val path = when {
                !source.directStreamUrl.isNullOrEmpty() && directAllowed -> source.directStreamUrl
                source.supportsDirectPlay == true -> buildString {
                    append("/Videos/").append(item.id).append("/stream?Static=true")
                    append("&MediaSourceId=").append(source.id ?: item.id)
                    append("&DeviceId=").append(api.deviceId)
                    if (!info.playSessionId.isNullOrEmpty()) append("&PlaySessionId=").append(info.playSessionId)
                }
                !source.transcodingUrl.isNullOrEmpty() -> source.transcodingUrl
                else -> return@mapIndexedNotNull null
            }
            val subs = source.mediaStreams
                .filter { it.type == "Subtitle" && !it.deliveryUrl.isNullOrEmpty() }
                .map { Subtitle(api.withApiKey(it.deliveryUrl!!), it.language, it.displayTitle) }
            val base = if (idx == 0) "Original" else (source.name ?: "Fallback")
            val label = source.bitrate?.let { "$base · ${"%.1f".format(it / 1_000_000.0)} Mbps" } ?: base
            val hasVideo = source.mediaStreams.isEmpty() || source.mediaStreams.any { it.type == "Video" }
            val hasAudio = source.mediaStreams.any { it.type == "Audio" }
            StreamVariant(
                id = source.id ?: item.id,
                label = label,
                bitrate = source.bitrate,
                url = api.withApiKey(path),
                subtitles = subs,
                hasVideo = hasVideo,
                hasAudio = hasAudio,
            )
        }.sortedByDescending { it.bitrate } // Missing bitrates follow known ones; ties keep server order.
        val first = variants.firstOrNull() ?: return PlaybackPlan.Incompatible
        return PlaybackPlan.Vod(
            itemId = item.id,
            url = first.url,
            subtitles = first.subtitles,
            mediaSourceId = info.mediaSources.first { (it.id ?: item.id) == first.id }.id,
            playSessionId = info.playSessionId,
            startTicks = item.userData.positionTicks,
            variants = variants,
            chapters = item.chapters.orEmpty().filter { it.startTicks >= 0 }.sortedBy { it.startTicks },
        )
    }

    /**
     * Tune a channel. Corrosion returns a lease-authorized `/Videos/{id}/live.m3u8` in `TranscodingUrl`
     * and `Path`; Jellyfin returns an HLS `TranscodingUrl` when direct play/stream are disabled.
     */
    override suspend fun tune(channelId: String): LiveTune {
        val info = api.playbackInfo(channelId, liveProfile)
        return resolveLive(channelId, info.mediaSources.firstOrNull(), info.playSessionId)
    }

    override suspend fun pictureOffer(lease: String) = api.pictureOffer(lease)

    override suspend fun openPicture(channelId: String, token: String) =
        resolveLive(channelId, api.openPicture(token), null)

    private suspend fun resolveLive(channelId: String, source: MediaSource?, session: String?): LiveTune {
        val lease = source?.liveStreamId ?: throw IllegalStateException(CHANNEL_UNAVAILABLE)
        val url = when {
            !source.transcodingUrl.isNullOrEmpty() ->
                if (source.transcodingUrl.contains("/live.m3u8")) api.resolveUrlOrNull(source.transcodingUrl)
                else api.withApiKeyOrNull(source.transcodingUrl)
            !source.path.isNullOrEmpty() && source.path.startsWith("/") -> api.resolveUrlOrNull(source.path)
            !source.directStreamUrl.isNullOrEmpty() ->
                if (source.directStreamUrl.contains("LiveStreamId=")) api.resolveUrlOrNull(source.directStreamUrl)
                else api.withApiKeyOrNull(source.directStreamUrl)
            else -> null
        }
        if (url == null) {
            withContext(NonCancellable) { runCatching { api.closeLiveStream(lease) } }
            throw IllegalStateException(CHANNEL_UNAVAILABLE)
        }
        return LiveTune(channelId, lease, url, session)
    }

    override suspend fun close(liveStreamId: String) = api.closeLiveStream(liveStreamId)
}

/** Next episode in series order (season, then episode), or null at the end. */
fun nextEpisode(episodes: List<Item>, current: Item): Item? {
    val sorted = episodes.filter { it.type == "Episode" }
        .sortedWith(compareBy({ it.parentIndexNumber ?: 0 }, { it.indexNumber ?: 0 }))
    val i = sorted.indexOfFirst { it.id == current.id }
    return if (i >= 0) sorted.getOrNull(i + 1) else null
}

/** What plays after [item] ends: the next episode when autoplay is on, else null. */
suspend fun nextToPlay(item: Item, autoplay: Boolean, episodes: suspend (seriesId: String) -> List<Item>): Item? {
    val series = item.seriesId
    if (!autoplay || item.type != "Episode" || series == null) return null
    return nextEpisode(episodes(series), item)?.let { it.copy(userData = it.userData.copy(positionTicks = 0)) }
}

/** Play on a series plays its Resume item, else Next Up, else the first episode. Other items play as is. */
suspend fun CorrosionApi.playableFor(item: Item): Item? {
    if (item.type != "Series") return item
    return coroutineScope {
        val resumeDeferred = async { runCatching { resume().items }.getOrDefault(emptyList()) }
        val nextUpDeferred = async { runCatching { nextUp(item.id).items }.getOrDefault(emptyList()) }
        resumeDeferred.await().firstOrNull { it.seriesId == item.id }?.let { return@coroutineScope it }
        nextUpDeferred.await().firstOrNull()?.let { return@coroutineScope it }
        episodes(item.id).items.filter { it.type == "Episode" }
            .minWithOrNull(compareBy({ it.parentIndexNumber ?: 0 }, { it.indexNumber ?: 0 }))
    }
}
