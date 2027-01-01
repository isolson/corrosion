package io.github.isolson.corrosion.tv.ui

import androidx.annotation.OptIn
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView
import io.github.isolson.corrosion.tv.AppGraph
import io.github.isolson.corrosion.tv.domain.LIVE_MAX_OFFSET_MS
import io.github.isolson.corrosion.tv.domain.LIVE_TARGET_OFFSET_MS
import io.github.isolson.corrosion.tv.domain.LiveTune

internal fun liveItem(url: String, metadata: MediaMetadata): MediaItem =
    MediaItem.Builder().setUri(url).setMediaMetadata(metadata)
        .setLiveConfiguration(
            MediaItem.LiveConfiguration.Builder()
                .setTargetOffsetMs(LIVE_TARGET_OFFSET_MS)
                .setMaxOffsetMs(LIVE_MAX_OFFSET_MS)
                .apply {
                    // Let the shared clock own speed corrections on Corrosion playlists.
                    if (url.endsWith("&LiveSync=1")) setMinPlaybackSpeed(1f).setMaxPlaybackSpeed(1f)
                }
                .build(),
        )
        .apply { if (url.contains(".m3u8", ignoreCase = true)) setMimeType(MimeTypes.APPLICATION_M3U8) }
        .build()

/** Keep each decoder on its own SurfaceView. Move the prepared view into place without
 * reconnecting a codec to a different output surface or opening the HLS item twice. */
@OptIn(UnstableApi::class)
@Composable
internal fun PictureVideo(
    graph: AppGraph,
    picture: BetterPicture,
    current: ExoPlayer,
    incoming: LiveTune?,
    metadata: MediaMetadata,
    playing: Boolean,
    adopt: (ExoPlayer) -> Unit,
) {
    val context = LocalContext.current
    var standby by remember { mutableStateOf<ExoPlayer?>(null) }
    DisposableEffect(incoming) {
        if (incoming == null) return@DisposableEffect onDispose {}
        val next = buildLivePlayer(context, graph.memory, graph.client.anonymousHeaders(), standby = true)
        var frame = false
        var promoted = false
        val listener = object : Player.Listener {
            override fun onRenderedFirstFrame() {
                frame = true
            }

            override fun onEvents(player: Player, events: Player.Events) {
                if (!promoted && frame && current.playWhenReady && next.playWhenReady &&
                    next.playbackState == Player.STATE_READY && picture.promote(incoming)
                ) {
                    promoted = true
                    next.removeListener(this)
                    adopt(next)
                }
            }

            override fun onPlayerError(error: PlaybackException) = picture.decoderFailed(incoming)
        }
        next.addListener(listener)
        standby = next
        next.setMediaItem(liveItem(incoming.url, metadata))
        next.playWhenReady = playing
        next.prepare()
        onDispose {
            standby = null
            if (!promoted) {
                next.removeListener(listener)
                next.release()
            }
        }
    }
    LaunchedEffect(standby, playing) {
        standby?.takeUnless { it === current }?.playWhenReady = playing
    }
    val hidden = standby?.takeUnless { it === current || incoming == null }
    for (output in listOfNotNull(current, hidden)) {
        key(output) {
            AndroidView(
                factory = {
                    PlayerView(it).apply {
                        useController = false
                        keepScreenOn = true
                        setKeepContentOnPlayerReset(true)
                        player = output
                    }
                },
                onRelease = { it.player = null },
                modifier = Modifier.fillMaxSize().layout { measurable, constraints ->
                    val view = measurable.measure(constraints)
                    layout(view.width, view.height) {
                        view.place(if (output === current) 0 else view.width, 0)
                    }
                },
            )
        }
    }
}
