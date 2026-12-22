package io.github.isolson.corrosion.tv.data

import androidx.compose.runtime.Immutable
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** Lenient JSON: the server adds fields freely and may send nulls. */
val CorrosionJson = Json {
    ignoreUnknownKeys = true
    coerceInputValues = true
    explicitNulls = false
    encodeDefaults = true
}

@Immutable
@Serializable
data class UserData(
    @SerialName("PlaybackPositionTicks") val positionTicks: Long = 0,
    @SerialName("Played") val played: Boolean = false,
    @SerialName("IsFavorite") val isFavorite: Boolean = false,
)

@Immutable
@Serializable
data class MediaStream(
    @SerialName("Type") val type: String? = null,
    @SerialName("Codec") val codec: String? = null,
    @SerialName("Index") val index: Int = 0,
    @SerialName("IsExternal") val isExternal: Boolean = false,
    @SerialName("DeliveryUrl") val deliveryUrl: String? = null,
    @SerialName("Language") val language: String? = null,
    @SerialName("DisplayTitle") val displayTitle: String? = null,
)

@Immutable
@Serializable
data class MediaSource(
    @SerialName("Id") val id: String? = null,
    @SerialName("Container") val container: String? = null,
    @SerialName("DirectStreamUrl") val directStreamUrl: String? = null,
    @SerialName("Path") val path: String? = null,
    @SerialName("LiveStreamId") val liveStreamId: String? = null,
    @SerialName("MediaStreams") val mediaStreams: List<MediaStream> = emptyList(),
)

/** One shape for movies, series, seasons, episodes, channels and programmes (Jellyfin BaseItemDto). */
@Immutable
@Serializable
data class Item(
    @SerialName("Id") val id: String,
    @SerialName("Name") val name: String = "",
    @SerialName("Type") val type: String = "",
    @SerialName("IsFolder") val isFolder: Boolean = false,
    @SerialName("Overview") val overview: String? = null,
    @SerialName("ProductionYear") val productionYear: Int? = null,
    @SerialName("OfficialRating") val officialRating: String? = null,
    @SerialName("RunTimeTicks") val runTimeTicks: Long = 0,
    @SerialName("Genres") val genres: List<String> = emptyList(),
    @SerialName("DateCreated") val dateCreated: String? = null,
    @SerialName("ImageTags") val imageTags: Map<String, String> = emptyMap(),
    @SerialName("BackdropImageTags") val backdropImageTags: List<String> = emptyList(),
    @SerialName("ImageBlurHashes") val imageBlurHashes: Map<String, Map<String, String>> = emptyMap(),
    @SerialName("ParentBackdropItemId") val parentBackdropItemId: String? = null,
    @SerialName("ParentBackdropImageTags") val parentBackdropImageTags: List<String> = emptyList(),
    @SerialName("UserData") val userData: UserData = UserData(),
    @SerialName("SeriesId") val seriesId: String? = null,
    @SerialName("SeriesName") val seriesName: String? = null,
    @SerialName("SeasonId") val seasonId: String? = null,
    @SerialName("ParentId") val parentId: String? = null,
    @SerialName("IndexNumber") val indexNumber: Int? = null,
    @SerialName("ParentIndexNumber") val parentIndexNumber: Int? = null,
    @SerialName("ChildCount") val childCount: Int? = null,
    // Live TV
    @SerialName("Number") val number: String? = null,
    @SerialName("ChannelId") val channelId: String? = null,
    @SerialName("StartDate") val startDate: String? = null,
    @SerialName("EndDate") val endDate: String? = null,
    @SerialName("MediaSources") val mediaSources: List<MediaSource> = emptyList(),
) {
    val backdropTag: String? get() = imageTags["Backdrop"] ?: backdropImageTags.firstOrNull()
    val progress: Float
        get() = if (runTimeTicks > 0 && userData.positionTicks > 0) {
            (userData.positionTicks.toFloat() / runTimeTicks).coerceIn(0f, 1f)
        } else 0f
}

@Immutable
@Serializable
data class ItemsPage(
    @SerialName("Items") val items: List<Item> = emptyList(),
    @SerialName("TotalRecordCount") val total: Int = 0,
)

@Immutable
@Serializable
data class SearchHints(@SerialName("SearchHints") val hints: List<Item> = emptyList())

@Immutable
@Serializable
data class Policy(
    @SerialName("IsAdministrator") val isAdministrator: Boolean = false,
    @SerialName("EnableLiveTvAccess") val enableLiveTvAccess: Boolean = false,
)

@Immutable
@Serializable
data class User(
    @SerialName("Id") val id: String,
    @SerialName("Name") val name: String = "",
    @SerialName("Policy") val policy: Policy = Policy(),
)

@Immutable
@Serializable
data class AuthResult(
    @SerialName("AccessToken") val accessToken: String,
    @SerialName("User") val user: User,
    @SerialName("ServerId") val serverId: String? = null,
) {
    override fun toString() = "AuthResult(user=${user.name})"
}

@Immutable
@Serializable
data class QuickConnectState(
    @SerialName("Secret") val secret: String,
    @SerialName("Code") val code: String = "",
    @SerialName("Authenticated") val authenticated: Boolean = false,
) {
    override fun toString() = "QuickConnectState(code=$code, authenticated=$authenticated)"
}

@Immutable
@Serializable
data class PlaybackInfo(
    @SerialName("MediaSources") val mediaSources: List<MediaSource> = emptyList(),
    @SerialName("PlaySessionId") val playSessionId: String? = null,
    @SerialName("ErrorCode") val errorCode: String? = null,
)

/** Body of `/Sessions/Playing`, `/Progress` and `/Stopped`. */
@Immutable
@Serializable
data class PlaybackReport(
    @SerialName("ItemId") val itemId: String,
    @SerialName("PositionTicks") val positionTicks: Long,
    @SerialName("PlaySessionId") val playSessionId: String?,
    @SerialName("MediaSourceId") val mediaSourceId: String?,
    @SerialName("IsPaused") val isPaused: Boolean,
)
