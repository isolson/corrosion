package io.github.isolson.corrosion.tv.ui

import android.content.Context
import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.tv.material3.Text
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import io.github.isolson.corrosion.tv.BuildConfig
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import io.github.isolson.corrosion.tv.domain.PlaybackMemory
import io.github.isolson.corrosion.tv.domain.DevicePosture
import io.github.isolson.corrosion.tv.domain.GuideRow
import kotlinx.coroutines.delay
import java.time.Instant
import kotlin.math.roundToInt

/** Tuned VOD ExoPlayer with decoder fallback, balanced buffering, audio focus, and client telemetry header. */
@OptIn(UnstableApi::class)
internal fun buildPlayer(context: Context, memory: PlaybackMemory, headers: Map<String, String>): ExoPlayer {
    val loadControl = DefaultLoadControl.Builder()
        .setBufferDurationsMs(
            /* minBufferMs = */ if (memory.constrained) 8_000 else 15_000,
            /* maxBufferMs = */ if (memory.constrained) 20_000 else 50_000,
            /* bufferForPlaybackMs = */ 1_500,
            /* bufferForPlaybackAfterRebufferMs = */ 3_000,
        )
        .apply { memory.targetBytes(live = false, preview = false)?.let { setTargetBufferBytes(it) } }
        .setPrioritizeTimeOverSizeThresholds(!memory.constrained)
        .build()
    return ExoPlayer.Builder(context, DefaultRenderersFactory(context).setEnableDecoderFallback(true))
        .setMediaSourceFactory(
            DefaultMediaSourceFactory(
                DefaultDataSource.Factory(context, DefaultHttpDataSource.Factory().setDefaultRequestProperties(headers)),
            ),
        )
        .setLoadControl(loadControl)
        .setHandleAudioBecomingNoisy(true)
        .setAudioAttributes(
            AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(),
            /* handleAudioFocus = */ true,
        )
        .build()
        .apply {
            if (BuildConfig.BUILD_TYPE == "benchmark") addAnalyticsListener(PlaybackMetrics("vod", playWhenReady))
        }
}

/**
 * Give a cold HLS playlist room to publish a second short segment before playback.
 * Media3 can shorten the startup threshold near the live edge. Preview keeps a smaller queue.
 */
@OptIn(UnstableApi::class)
internal fun buildLivePlayer(context: Context, memory: PlaybackMemory, headers: Map<String, String>, preview: Boolean = false, standby: Boolean = false): ExoPlayer {
    val loadControl = DefaultLoadControl.Builder()
        .setBufferDurationsMs(
            /* minBufferMs = */ 4_000,
            /* maxBufferMs = */ if (preview) 6_000 else 15_000,
            /* bufferForPlaybackMs = */ 1_500,
            /* bufferForPlaybackAfterRebufferMs = */ 1_500,
        )
        .apply { memory.targetBytes(live = true, preview = preview)?.let { setTargetBufferBytes(it) } }
        .setPrioritizeTimeOverSizeThresholds(!memory.constrained)
        .build()
    return ExoPlayer.Builder(context, DefaultRenderersFactory(context).setEnableDecoderFallback(!standby))
        .setMediaSourceFactory(
            DefaultMediaSourceFactory(
                DefaultDataSource.Factory(context, DefaultHttpDataSource.Factory().setDefaultRequestProperties(headers)),
            ),
        )
        .setLoadControl(loadControl)
        .setHandleAudioBecomingNoisy(!preview && !standby)
        .setAudioAttributes(
            AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(),
            /* handleAudioFocus = */ !preview && !standby,
        )
        .build()
        .apply {
            if (BuildConfig.BUILD_TYPE == "benchmark") {
                addAnalyticsListener(PlaybackMetrics(if (preview) "preview" else "live", playWhenReady))
            }
            if (standby) volume = 0f
            // The guide hands off the lease, never this player. Skip unused decoders before prepare.
            if (preview) {
                volume = 0f
                trackSelectionParameters = trackSelectionParameters.buildUpon()
                    .setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, true)
                    .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
                    .build()
            }
        }
}

/**
 * A FocusRequester that takes focus one frame after [ready] turns true (lazy items are placed by then).
 * Does nothing when the screen came back via Back and is restoring an earlier focus.
 */
@Composable
fun initialFocus(ready: Boolean = true): FocusRequester {
    val fr = remember { FocusRequester() }
    val mem = LocalFocusMemory.current
    val restoring = remember { mem.restore != null }
    LaunchedEffect(ready) {
        if (ready && !restoring) {
            withFrameNanos { }
            runCatching { fr.requestFocus() }
        }
    }
    return fr
}

/** Wall clock that ticks at [intervalMs], scoped to visible HUD/Guide composables so playback stays idle. */
@Composable
fun tickingNow(intervalMs: Long = 15_000): State<Instant> {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val now = remember { mutableStateOf(Instant.now()) }
    LaunchedEffect(lifecycle, intervalMs) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                now.value = Instant.now()
                delay(intervalMs)
            }
        }
    }
    return now
}

/**
 * Tactile 48 dp+ touch control button shared by the Clamshell, Book, and Tent player controls.
 */
@Composable
fun DeckActionButton(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    active: Boolean = false,
    showLabel: Boolean = true,
) {
    val container = when {
        primary -> Color.White.copy(alpha = 0.94f)
        active -> Tokens.Accent.copy(alpha = 0.28f)
        else -> Tokens.Glass
    }
    val content = when {
        primary -> Tokens.Ink
        active -> Tokens.Accent
        else -> Tokens.Text
    }
    androidx.compose.material3.Surface(
        onClick = onClick,
        modifier = modifier.defaultMinSize(minWidth = 48.dp, minHeight = 48.dp),
        shape = RoundedCornerShape(14.dp),
        color = container,
        contentColor = content,
    ) {
        Row(
            modifier = Modifier.padding(horizontal = if (showLabel) 14.dp else 12.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        ) {
            androidx.compose.material3.Icon(icon, contentDescription = if (showLabel) null else label, modifier = Modifier.size(20.dp))
            if (showLabel) androidx.compose.material3.Text(label, maxLines = 1)
        }
    }
}

/** Format media milliseconds as `MM:SS` or `H:MM:SS`. */
fun formatDurationMs(ms: Long): String {
    val totalSeconds = (ms.coerceAtLeast(0L)) / 1_000L
    val hours = totalSeconds / 3_600L
    val minutes = (totalSeconds % 3_600L) / 60L
    val seconds = totalSeconds % 60L
    return if (hours > 0L) "%d:%02d:%02d".format(hours, minutes, seconds) else "%d:%02d".format(minutes, seconds)
}

/** Case-insensitive channel filter across channel number, channel name, and airing programme name. */
fun filterGuideRows(rows: List<GuideRow>, query: String): List<GuideRow> {
    val q = query.trim()
    if (q.isEmpty()) return rows
    return rows.filter { row ->
        row.channel.name.contains(q, ignoreCase = true) ||
            (row.channel.number?.contains(q, ignoreCase = true) == true) ||
            (row.now?.name?.contains(q, ignoreCase = true) == true)
    }
}

/**
 * Clamshell / Book split: [video] on the top or left pane, a black band over the hinge, [deck] on the
 * other pane. Fold bounds are in window coordinates, so the split subtracts this layout's own window
 * offset. The deck pads for system bars, display cutouts, and the IME. Other postures render nothing.
 */
@Composable
fun HingeSplit(posture: DevicePosture, video: @Composable BoxScope.() -> Unit, deck: @Composable BoxScope.() -> Unit) {
    val density = LocalDensity.current
    var origin by remember { mutableStateOf(IntOffset.Zero) }
    val root = Modifier.fillMaxSize().background(Color.Black).onGloballyPositioned {
        val p = it.positionInWindow()
        origin = IntOffset(p.x.roundToInt(), p.y.roundToInt())
    }
    when (posture) {
        is DevicePosture.Clamshell -> Column(root) {
            val top = with(density) { (posture.topHeightPx - origin.y).coerceAtLeast(0).toDp() }
            Box(Modifier.fillMaxWidth().height(top), content = video)
            Spacer(Modifier.height(with(density) { posture.hingeHeightPx.toDp() }))
            Box(
                Modifier.fillMaxWidth().weight(1f).background(Tokens.Canvas)
                    .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom)),
                content = deck,
            )
        }
        is DevicePosture.Book -> Row(root) {
            val left = with(density) { (posture.leftWidthPx - origin.x).coerceAtLeast(0).toDp() }
            Box(Modifier.fillMaxHeight().width(left), content = video)
            Spacer(Modifier.width(with(density) { posture.hingeWidthPx.toDp() }))
            Box(
                Modifier.fillMaxHeight().weight(1f).background(Tokens.Canvas)
                    .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Vertical + WindowInsetsSides.End)),
                content = deck,
            )
        }
        else -> Unit
    }
}
