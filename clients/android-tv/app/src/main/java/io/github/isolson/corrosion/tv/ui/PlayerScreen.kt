package io.github.isolson.corrosion.tv.ui

import android.net.Uri
import android.view.KeyEvent
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Slider
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import android.os.SystemClock
import android.view.View
import androidx.annotation.OptIn
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.VolumeOff
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ClosedCaption
import androidx.compose.material.icons.filled.ClosedCaptionOff
import androidx.compose.material.icons.filled.Forward10
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Replay10
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.LongState
import androidx.compose.runtime.movableContentOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.HttpDataSource
import androidx.media3.ui.PlayerView
import androidx.tv.material3.Text
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.DevicePosture
import io.github.isolson.corrosion.tv.domain.HomeComposer
import io.github.isolson.corrosion.tv.domain.INCOMPATIBLE
import io.github.isolson.corrosion.tv.domain.LocalDevicePosture
import io.github.isolson.corrosion.tv.domain.PLAYBACK_FAILED
import io.github.isolson.corrosion.tv.domain.PlaybackPlan
import io.github.isolson.corrosion.tv.domain.PlayerInfo
import io.github.isolson.corrosion.tv.domain.PlaybackReporter
import io.github.isolson.corrosion.tv.domain.PlaybackReporter.Companion.TICKS_PER_MS
import io.github.isolson.corrosion.tv.domain.StillWatching
import io.github.isolson.corrosion.tv.domain.StreamVariant
import io.github.isolson.corrosion.tv.domain.VodReconnect
import io.github.isolson.corrosion.tv.domain.hasUnsupportedRequiredTrack
import io.github.isolson.corrosion.tv.domain.isIncompatibleError
import io.github.isolson.corrosion.tv.domain.isTransientError
import io.github.isolson.corrosion.tv.domain.nextSecondTickDelayMs
import io.github.isolson.corrosion.tv.domain.nextToPlay
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private val VodTopScrim = Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.78f), 1f to Color.Transparent)
private val VodBottomScrim = Brush.verticalGradient(0f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.88f))

private sealed interface PlayerState {
    data object Loading : PlayerState
    data class Ready(val plan: PlaybackPlan.Vod) : PlayerState
    data class Failed(val message: String, val retry: Boolean) : PlayerState
}

/** Media3 PlayerView with default TV controls, foldable/duo posture decks, progress reporting and next-episode autoplay. */
@Composable
fun PlayerScreen(nav: Nav, item: Item, startOver: Boolean = false, ticks: Long? = null, autoAdvanced: Boolean = false) {
    var state by remember(item.id) { mutableStateOf<PlayerState>(PlayerState.Loading) }
    var attempt by remember(item.id) { mutableIntStateOf(0) }
    // Where to start instead of the server's position: a linked time, or where playback stopped.
    var startAt by remember(item.id) { mutableStateOf(ticks) }
    // Opening a player from the UI counts as an interaction; an autoplay advance does not.
    LaunchedEffect(item.id) { if (!autoAdvanced) nav.graph.stillWatching.interacted() }
    ExitOnStop { nav.back() }
    LaunchedEffect(item.id, attempt) {
        state = PlayerState.Loading
        state = try {
            // prepare() re-fetches the item, so search hits resume at the server position.
            when (val plan = nav.graph.playback.prepare(item, startOver = startOver)) {
                is PlaybackPlan.Vod -> PlayerState.Ready(startAt?.let { plan.copy(startTicks = it) } ?: plan)
                PlaybackPlan.Incompatible -> PlayerState.Failed(INCOMPATIBLE, retry = false)
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            PlayerState.Failed(PLAYBACK_FAILED, retry = true)
        }
    }
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        when (val s = state) {
            PlayerState.Loading -> Unit // black frame; the request has a timeout, so this never hangs
            is PlayerState.Failed -> ErrorCard(s.message, if (s.retry) ({ attempt++ }) else null) { nav.back() }
            is PlayerState.Ready -> VodPlayer(nav, item, s.plan) { code, position ->
                startAt = position
                state = if (isIncompatibleError(code)) PlayerState.Failed(INCOMPATIBLE, retry = false) else PlayerState.Failed(PLAYBACK_FAILED, retry = true)
            }
        }
    }
}

@Composable
private fun ErrorCard(message: String, onRetry: (() -> Unit)?, onClose: () -> Unit) {
    val focus = initialFocus()
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(
            Modifier.background(Tokens.Glass, RoundedCornerShape(20.dp)).padding(28.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(message, style = Tokens.ShelfTitle, color = Tokens.Text)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                if (onRetry != null) Pill("Retry", Icons.Filled.Refresh, onRetry, Modifier.focusRequester(focus), primary = true)
                Pill("Close", Icons.Filled.Close, onClose, if (onRetry == null) Modifier.focusRequester(focus) else Modifier, primary = onRetry == null)
            }
        }
    }
}

private fun mediaItemFor(url: String, subtitles: List<io.github.isolson.corrosion.tv.domain.Subtitle>, item: Item): MediaItem {
    val subs = subtitles.map {
        val path = Uri.parse(it.url).path.orEmpty().lowercase()
        val mime = when {
            path.endsWith(".srt") -> MimeTypes.APPLICATION_SUBRIP
            path.endsWith(".ass") || path.endsWith(".ssa") -> MimeTypes.TEXT_SSA
            else -> MimeTypes.TEXT_VTT
        }
        MediaItem.SubtitleConfiguration.Builder(Uri.parse(it.url))
            .setMimeType(mime)
            .setLanguage(it.language)
            .setLabel(it.label)
            .build()
    }
    val info = PlayerInfo.of(item)
    val metadata = MediaMetadata.Builder()
        .setTitle(info.title)
        .setSubtitle(info.subtitle)
        .setDescription(info.description)
        .setGenre(info.genre)
        .build()
    return MediaItem.Builder().setUri(url).setSubtitleConfigurations(subs).setMediaMetadata(metadata).build()
}

@OptIn(UnstableApi::class)
@Composable
private fun VodPlayer(nav: Nav, item: Item, plan: PlaybackPlan.Vod, onError: (errorCode: Int, ticks: Long) -> Unit) {
    val context = LocalContext.current
    val graph = nav.graph
    val posture = LocalDevicePosture.current
    val reporter = remember(plan) {
        val api = graph.api
        val profile = graph.session
        PlaybackReporter(plan.itemId, plan.playSessionId, plan.mediaSourceId, { path, report ->
            api.report(path, report)
            if (path == PlaybackReporter.STOPPED && posture != DevicePosture.Normal && graph.session === profile) {
                graph.widgets.refresh(profile)
            }
        }, SystemClock::elapsedRealtime)
    }
    val player = remember(plan) {
        buildPlayer(context, graph.memory, graph.client.anonymousHeaders()).apply {
            setMediaItem(
                mediaItemFor(plan.url, plan.subtitles, item),
                plan.startTicks / TICKS_PER_MS,
            )
            playWhenReady = true
            prepare()
        }
    }
    var activeVariantId by remember(player) { mutableStateOf(plan.variants.firstOrNull()?.id ?: plan.mediaSourceId) }
    var failedVariantIds by remember(player) { mutableStateOf(emptySet<String>()) }
    var advancing by remember(player) { mutableStateOf(player.isPlaying) }
    var isPlaying by remember(player) { mutableStateOf(player.playWhenReady) }
    var isMuted by remember(player) { mutableStateOf(player.volume == 0f) }
    val positionMs = remember(player) { mutableLongStateOf(plan.startTicks / TICKS_PER_MS) }
    var durationMs by remember(player) { mutableLongStateOf((item.runTimeTicks / TICKS_PER_MS).coerceAtLeast(0L)) }
    var hasSubtitles by remember(player) { mutableStateOf(plan.subtitles.isNotEmpty()) }
    var subtitlesOn by remember(player) { mutableStateOf(false) }
    var tentHudVisible by remember { mutableStateOf(true) }
    var tentActivity by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var isScrubbing by remember { mutableStateOf(false) }
    var controlsVisible by remember { mutableStateOf(false) }
    var stillWatchingNext by remember(player) { mutableStateOf<Item?>(null) }

    fun ticks() = player.currentPosition * TICKS_PER_MS
    // Reports run on the app scope so `/Stopped` still sends after this screen is gone.
    fun report(block: suspend PlaybackReporter.() -> Unit) = graph.appScope.launch { reporter.block() }

    val scope = rememberCoroutineScope()
    val reconnect = remember(player) {
        VodReconnect(scope, reload = { player.prepare() }, giveUp = {
            val t = ticks()
            report { stop(t) }
            onError(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED, t)
        })
    }

    fun switchTo(next: StreamVariant) {
        reconnect.reset()
        val resumeMs = player.currentPosition.coerceAtLeast(0L)
        val shouldPlay = player.playWhenReady
        activeVariantId = next.id
        reporter.mediaSourceId = next.id
        hasSubtitles = next.subtitles.isNotEmpty()
        // Overrides point at specific TrackGroups, which belong to the old media source.
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
            .clearOverridesOfType(C.TRACK_TYPE_TEXT)
            .clearOverridesOfType(C.TRACK_TYPE_AUDIO)
            .build()
        player.setMediaItem(mediaItemFor(next.url, next.subtitles, item), resumeMs)
        player.playWhenReady = shouldPlay
        player.prepare()
    }

    fun trySwitchFallback(): Boolean {
        val failed = activeVariantId?.let { failedVariantIds + it } ?: failedVariantIds
        failedVariantIds = failed
        val next = plan.nextFallback(activeVariantId, failed) ?: return false
        switchTo(next)
        return true
    }

    fun syncTracks(tracks: Tracks) {
        val active: StreamVariant? = plan.variants.firstOrNull { it.id == activeVariantId } ?: plan.variants.firstOrNull()
        if (hasUnsupportedRequiredTrack(tracks, active?.hasVideo ?: true, active?.hasAudio ?: false)) {
            if (trySwitchFallback()) return
        }
        val textGroups = tracks.groups.filter { it.type == C.TRACK_TYPE_TEXT }
        hasSubtitles = (active?.subtitles ?: plan.subtitles).isNotEmpty() || textGroups.isNotEmpty()
        subtitlesOn = textGroups.any { it.isSelected } &&
            !player.trackSelectionParameters.disabledTrackTypes.contains(C.TRACK_TYPE_TEXT)
    }

    val listener = remember(player) {
        object : Player.Listener {
            override fun onPlaybackStateChanged(state: Int) {
                val d = player.duration
                if (d != C.TIME_UNSET && d > 0) durationMs = d
                positionMs.longValue = player.currentPosition.coerceAtLeast(0L)
                when (state) {
                    Player.STATE_BUFFERING, Player.STATE_IDLE -> Unit
                    Player.STATE_READY -> {
                        val position = ticks()
                        report { start(position) }
                    }
                    Player.STATE_ENDED -> {
                        val end = ticks()
                        report { stop(end) }
                        playNext(nav, item, context.hostActivity()) { stillWatchingNext = it }
                    }
                }
            }

            override fun onIsPlayingChanged(isPlaying: Boolean) {
                advancing = isPlaying
                reconnect.playingChanged(isPlaying)
                positionMs.longValue = player.currentPosition.coerceAtLeast(0L)
            }

            override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                isPlaying = playWhenReady
                reconnect.playWhenReadyChanged(playWhenReady)
                if (reason == Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST) graph.stillWatching.interacted()
                val t = ticks()
                report { pauseChanged(t, !playWhenReady) }
            }

            override fun onVolumeChanged(volume: Float) {
                isMuted = volume == 0f
            }

            override fun onTracksChanged(tracks: Tracks) {
                syncTracks(tracks)
            }

            override fun onPositionDiscontinuity(old: Player.PositionInfo, new: Player.PositionInfo, reason: Int) {
                positionMs.longValue = new.positionMs.coerceAtLeast(0L)
                if (reason == Player.DISCONTINUITY_REASON_SEEK) {
                    graph.stillWatching.interacted()
                    val t = new.positionMs * TICKS_PER_MS
                    val paused = !player.playWhenReady
                    report { seeked(t, paused) }
                }
            }

            override fun onPlayerError(error: PlaybackException) {
                val status = generateSequence<Throwable>(error) { it.cause }
                    .filterIsInstance<HttpDataSource.InvalidResponseCodeException>().firstOrNull()?.responseCode
                if (isTransientError(error.errorCode, status)) return reconnect.failed(player.playWhenReady)
                if (isIncompatibleError(error.errorCode) && trySwitchFallback()) return
                val t = ticks()
                report { stop(t) }
                onError(error.errorCode, t)
            }
        }
    }
    var playerView by remember(player) { mutableStateOf<PlayerView?>(null) }
    val inPip = playbackIntegration(player, listener, live = false, surface = playerView?.videoSurfaceView) {
        val t = ticks()
        report { stop(t) }
    }
    LaunchedEffect(player) {
        syncTracks(player.currentTracks)
        while (true) {
            val waitMs = reporter.nextProgressDelayMs() ?: break
            delay(waitMs.coerceAtLeast(1L))
            reporter.tick(ticks(), !player.playWhenReady)
        }
    }
    // TV uses Media3 controls. Touch controls need position updates only while visible and moving.
    val showProgress = !inPip && when (posture) {
        DevicePosture.Normal -> false
        DevicePosture.Tent -> tentHudVisible || !isPlaying || isScrubbing
        else -> true
    }
    LaunchedEffect(player, showProgress, advancing, isScrubbing) {
        if (!showProgress || !advancing || isScrubbing) return@LaunchedEffect
        while (true) {
            val position = player.currentPosition.coerceAtLeast(0L)
            positionMs.longValue = position
            delay(nextSecondTickDelayMs(position))
        }
    }
    LaunchedEffect(tentActivity, tentHudVisible, isPlaying, isScrubbing, posture) {
        if (posture is DevicePosture.Tent && tentHudVisible && isPlaying && !isScrubbing) {
            delay(3_000)
            tentHudVisible = false
        }
    }

    // Preserve a single PlayerView across posture changes without dropping playback position.
    val videoSurface = remember(player) {
        movableContentOf<Modifier, Boolean> { mod, useDefaultController ->
            AndroidView(
                factory = {
                    PlayerView(it).apply {
                        playerView = this
                        this.player = player
                        setControllerVisibilityListener(
                            PlayerView.ControllerVisibilityListener { v ->
                                controlsVisible = v == View.VISIBLE
                                // The hidden controls drop focus to the Compose root; take it back so the next key shows them.
                                if (v != View.VISIBLE && useController) post { requestFocus() }
                            },
                        )
                        useController = useDefaultController
                        setShowSubtitleButton(true)
                        controllerShowTimeoutMs = 3_000
                        keepScreenOn = true
                        isFocusable = useDefaultController
                        if (useDefaultController) {
                            // Focus the view itself once attached, so D-pad keys reach the controller.
                            post { requestFocus() }
                        }
                    }
                },
                onRelease = { view ->
                    view.player = null
                    if (playerView === view) playerView = null
                },
                update = { view ->
                    if (view.player !== player) view.player = player
                    if (view.useController != useDefaultController) {
                        view.useController = useDefaultController
                        view.isFocusable = useDefaultController
                        if (useDefaultController) {
                            view.post { view.requestFocus() }
                        } else {
                            view.hideController()
                        }
                    }
                },
                modifier = mod,
            )
        }
    }

    val seekTo: (Long) -> Unit = { targetMs ->
        val clamped = if (durationMs > 0L) targetMs.coerceIn(0L, durationMs) else targetMs.coerceAtLeast(0L)
        player.seekTo(clamped)
        positionMs.longValue = clamped
        tentActivity = System.currentTimeMillis()
    }
    val seekBy: (Long) -> Unit = { deltaMs ->
        seekTo(player.currentPosition + deltaMs)
    }
    val togglePlayPause = {
        player.playWhenReady = !player.playWhenReady
        tentActivity = System.currentTimeMillis()
    }
    val toggleMute = {
        player.volume = if (player.volume == 0f) 1f else 0f
        tentActivity = System.currentTimeMillis()
    }
    val toggleSubtitles = {
        val turnOff = subtitlesOn
        player.trackSelectionParameters = player.trackSelectionParameters
            .buildUpon()
            .clearOverridesOfType(C.TRACK_TYPE_TEXT)
            .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, turnOff)
            .setSelectUndeterminedTextLanguage(!turnOff)
            .build()
        subtitlesOn = !turnOff
        tentActivity = System.currentTimeMillis()
    }

    var options by remember(player) { mutableStateOf(false) }
    var episodes by remember(item.id) { mutableStateOf<List<Item>?>(null) }
    LaunchedEffect(inPip) { if (inPip) options = false }
    if (inPip) {
        videoSurface(Modifier.fillMaxSize(), false)
        return
    }
    val asking = stillWatchingNext != null
    if (options && !asking) {
        PlaybackOptions(
            player, item, plan, activeVariantId, failedVariantIds, nav,
            episodes = episodes, onLoaded = { episodes = it },
            onVariant = ::switchTo, onDismiss = {
                options = false
                if (posture is DevicePosture.Normal) playerView?.let { it.post { it.requestFocus() } }
            },
        )
    }
    PlayerKeys(
        enabled = !options && !asking, playPause = togglePlayPause, mute = toggleMute,
        close = { nav.back() }, skip = seekBy, captions = toggleSubtitles.takeIf { hasSubtitles },
    )
    val openOptions = { options = true }
    when (posture) {
        DevicePosture.Normal -> Box(Modifier.fillMaxSize().onPreviewKeyEvent {
            val key = it.nativeKeyEvent
            if (key.action == KeyEvent.ACTION_DOWN) graph.stillWatching.interacted()
            if (asking) false
            else if (key.keyCode == KeyEvent.KEYCODE_MENU || (key.keyCode == KeyEvent.KEYCODE_DPAD_UP && !controlsVisible)) {
                if (key.action == KeyEvent.ACTION_DOWN && key.repeatCount == 0) options = true
                true
            } else false
        }) {
            videoSurface(Modifier.fillMaxSize(), !asking)
            // The title line shows with the system controls, whose subtitle button lists every text track.
            AnimatedVisibility(controlsVisible, enter = fadeIn(), exit = fadeOut(), modifier = Modifier.align(Alignment.TopStart)) {
                PlayerInfoBar(remember(item) { PlayerInfo.of(item) })
            }
            if (controlsVisible) {
                Pill("Options", Icons.Filled.Settings, openOptions,
                    Modifier.align(Alignment.TopEnd).padding(end = Tokens.SafeX, top = Tokens.SafeY))
            }
        }

        is DevicePosture.Clamshell, is DevicePosture.Book -> HingeSplit(
            posture,
            video = { videoSurface(Modifier.fillMaxSize(), false) },
            deck = {
                VodControlDeck(
                    item = item,
                    positionMs = positionMs,
                    durationMs = durationMs,
                    isPlaying = isPlaying,
                    isMuted = isMuted,
                    hasSubtitles = hasSubtitles,
                    subtitlesOn = subtitlesOn,
                    onBack = { nav.back() },
                    onRewind = { seekBy(-10_000L) },
                    onPlayPause = togglePlayPause,
                    onForward = { seekBy(10_000L) },
                    onSeekTo = seekTo,
                    onScrubbingChange = { isScrubbing = it },
                    onToggleSubtitles = toggleSubtitles,
                    onOptions = openOptions,
                    onToggleMute = toggleMute,
                )
            },
        )

        DevicePosture.Tent -> {
            Box(Modifier.fillMaxSize().background(Color.Black)) {
                videoSurface(Modifier.fillMaxSize(), false)
                Box(
                    Modifier.fillMaxSize().pointerInput(Unit) {
                        detectTapGestures {
                            tentHudVisible = !tentHudVisible
                            if (tentHudVisible) tentActivity = System.currentTimeMillis()
                        }
                    },
                )
                AnimatedVisibility(
                    visible = showProgress,
                    enter = fadeIn(),
                    exit = fadeOut(),
                    modifier = Modifier.fillMaxSize(),
                ) {
                    TentVodHud(
                        item = item,
                        positionMs = positionMs,
                        durationMs = durationMs,
                        isPlaying = isPlaying,
                        isMuted = isMuted,
                        hasSubtitles = hasSubtitles,
                        subtitlesOn = subtitlesOn,
                        onBack = { nav.back() },
                        onRewind = { seekBy(-10_000L) },
                        onPlayPause = togglePlayPause,
                        onForward = { seekBy(10_000L) },
                        onSeekTo = seekTo,
                        onScrubbingChange = {
                            isScrubbing = it
                            if (!it) tentActivity = System.currentTimeMillis()
                        },
                        onToggleSubtitles = toggleSubtitles,
                        onOptions = openOptions,
                        onToggleMute = toggleMute,
                    )
                }
            }
        }
    }
    stillWatchingNext?.let { next ->
        StillWatchingCard(
            next,
            onContinue = {
                graph.stillWatching.interacted()
                nav.replace(Route.Player(next, startOver = true, autoAdvanced = true))
            },
            onStop = { nav.back() },
        )
    }
}

/** Shown instead of autoplay after several unattended episodes; waits for an answer with no timeout. */
@Composable
private fun StillWatchingCard(next: Item, onContinue: () -> Unit, onStop: () -> Unit) {
    val focus = initialFocus()
    val label = remember(next) { StillWatching.label(next) }
    Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.6f)), contentAlignment = Alignment.Center) {
        Column(
            Modifier.background(Tokens.Glass, RoundedCornerShape(20.dp)).padding(28.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text("Are you still watching?", style = Tokens.ShelfTitle, color = Tokens.Text)
            if (label.isNotEmpty()) {
                Text(label, style = Tokens.Body, color = Tokens.Text2, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 620.dp))
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Pill("Continue watching", Icons.Filled.PlayArrow, onContinue, Modifier.focusRequester(focus), primary = true)
                Pill("Stop", Icons.Filled.Close, onStop)
            }
        }
    }
}

@Composable
private fun VodControlDeck(
    item: Item,
    positionMs: LongState,
    durationMs: Long,
    isPlaying: Boolean,
    isMuted: Boolean,
    hasSubtitles: Boolean,
    subtitlesOn: Boolean,
    onBack: () -> Unit,
    onRewind: () -> Unit,
    onPlayPause: () -> Unit,
    onForward: () -> Unit,
    onSeekTo: (Long) -> Unit,
    onScrubbingChange: (Boolean) -> Unit,
    onToggleSubtitles: () -> Unit,
    onOptions: () -> Unit,
    onToggleMute: () -> Unit,
) {
    val subtitle = remember(item) {
        listOfNotNull(
            contextLine(item).takeIf { it.isNotEmpty() },
            HomeComposer.metaLine(item).takeIf { it.isNotEmpty() },
        ).distinct().joinToString(" · ")
    }
    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 18.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(item.name, style = Tokens.ShelfTitle, color = Tokens.Text, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (subtitle.isNotEmpty()) {
                Text(subtitle.uppercase(), style = Tokens.Meta, color = Tokens.Text2, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }

        TouchScrubBar(
            positionMs = positionMs,
            durationMs = durationMs,
            onSeekTo = onSeekTo,
            onScrubbingChange = onScrubbingChange,
            modifier = Modifier.fillMaxWidth(),
        )

        Row(
            Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DeckActionButton(Icons.AutoMirrored.Filled.ArrowBack, "Back", onBack)
            DeckActionButton(Icons.Filled.Replay10, "−10s", onRewind)
            DeckActionButton(
                if (isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                if (isPlaying) "Pause" else "Play",
                onPlayPause,
                primary = true,
            )
            DeckActionButton(Icons.Filled.Forward10, "+10s", onForward)
            DeckActionButton(Icons.Filled.Settings, "Options", onOptions)
            OutputButton()
            if (hasSubtitles) {
                DeckActionButton(
                    if (subtitlesOn) Icons.Filled.ClosedCaption else Icons.Filled.ClosedCaptionOff,
                    "Subtitles",
                    onToggleSubtitles,
                    active = subtitlesOn,
                )
            }
            DeckActionButton(
                if (isMuted) Icons.AutoMirrored.Filled.VolumeOff else Icons.AutoMirrored.Filled.VolumeUp,
                if (isMuted) "Unmute" else "Mute",
                onToggleMute,
                active = isMuted,
            )
        }
    }
}

@Composable
private fun TentVodHud(
    item: Item,
    positionMs: LongState,
    durationMs: Long,
    isPlaying: Boolean,
    isMuted: Boolean,
    hasSubtitles: Boolean,
    subtitlesOn: Boolean,
    onBack: () -> Unit,
    onRewind: () -> Unit,
    onPlayPause: () -> Unit,
    onForward: () -> Unit,
    onSeekTo: (Long) -> Unit,
    onScrubbingChange: (Boolean) -> Unit,
    onToggleSubtitles: () -> Unit,
    onOptions: () -> Unit,
    onToggleMute: () -> Unit,
) {
    val contextText = remember(item) { contextLine(item) }
    Box(Modifier.fillMaxSize()) {
        Column(
            Modifier
                .fillMaxWidth()
                .align(Alignment.TopStart)
                .background(VodTopScrim)
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top))
                .padding(horizontal = 20.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(item.name, style = Tokens.ShelfTitle, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (contextText.isNotEmpty()) {
                Text(contextText, style = Tokens.Caption, color = Tokens.Text2, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Column(
            Modifier
                .fillMaxWidth()
                .align(Alignment.BottomStart)
                .background(VodBottomScrim)
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom))
                .padding(start = 20.dp, end = 20.dp, top = 36.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            TouchScrubBar(
                positionMs = positionMs,
                durationMs = durationMs,
                onSeekTo = onSeekTo,
                onScrubbingChange = onScrubbingChange,
                modifier = Modifier.fillMaxWidth(),
            )
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                DeckActionButton(Icons.AutoMirrored.Filled.ArrowBack, "Back", onBack)
                DeckActionButton(Icons.Filled.Replay10, "−10s", onRewind)
                DeckActionButton(
                    if (isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                    if (isPlaying) "Pause" else "Play",
                    onPlayPause,
                    primary = true,
                )
                DeckActionButton(Icons.Filled.Forward10, "+10s", onForward)
                DeckActionButton(Icons.Filled.Settings, "Options", onOptions)
                OutputButton()
                if (hasSubtitles) {
                    DeckActionButton(
                        if (subtitlesOn) Icons.Filled.ClosedCaption else Icons.Filled.ClosedCaptionOff,
                        "Subtitles",
                        onToggleSubtitles,
                        active = subtitlesOn,
                    )
                }
                DeckActionButton(
                    if (isMuted) Icons.AutoMirrored.Filled.VolumeOff else Icons.AutoMirrored.Filled.VolumeUp,
                    if (isMuted) "Unmute" else "Mute",
                    onToggleMute,
                    active = isMuted,
                )
            }
        }
    }
}

/** Touch-friendly scrub/progress bar supporting both tap-to-seek and drag-to-scrub. */
@Composable
private fun TouchScrubBar(
    positionMs: LongState,
    durationMs: Long,
    onSeekTo: (Long) -> Unit,
    onScrubbingChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    var dragFraction by remember { mutableStateOf<Float?>(null) }
    val safeDuration = durationMs.coerceAtLeast(0L)
    val position = positionMs.longValue
    val liveFraction = if (safeDuration > 0L) (position.toFloat() / safeDuration.toFloat()).coerceIn(0f, 1f) else 0f
    val displayFraction = dragFraction ?: liveFraction
    val displayPositionMs = if (dragFraction != null) (displayFraction * safeDuration).toLong() else position
    val remainingMs = (safeDuration - displayPositionMs).coerceAtLeast(0L)

    Column(modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        DisposableEffect(safeDuration) {
            onDispose {
                if (dragFraction != null) {
                    dragFraction = null
                    onScrubbingChange(false)
                }
            }
        }
        Slider(
            value = displayFraction,
            enabled = safeDuration > 0,
            onValueChange = {
                if (dragFraction == null) onScrubbingChange(true)
                dragFraction = it
            },
            onValueChangeFinished = {
                dragFraction?.let { onSeekTo((it * safeDuration).toLong()) }
                dragFraction = null
                onScrubbingChange(false)
            },
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Playback position" },
        )
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(formatDurationMs(displayPositionMs), style = Tokens.MonoCaption, color = Tokens.Text2)
            Text(
                if (safeDuration > 0L) "-${formatDurationMs(remainingMs)}" else "--:--",
                style = Tokens.MonoCaption,
                color = Tokens.Text3,
            )
        }
    }
}

/** Episodes auto-advance in series order unless the setting is off, or the still-watching check asks first. */
private fun playNext(nav: Nav, item: Item, activity: android.app.Activity, askStillWatching: (next: Item) -> Unit) {
    val route = nav.top
    val graph = nav.graph
    graph.appScope.launch {
        val next = runCatching { nextToPlay(item, graph.autoplayNext) { graph.api.episodes(it).items } }.getOrNull()
        if (nav.top !== route || activity.isDestroyed) return@launch
        when {
            next != null && graph.stillWatching.episodeEnded(graph.askStillWatching) -> askStillWatching(next)
            next != null -> nav.replace(Route.Player(next, startOver = true, autoAdvanced = true))
            activity.isInPictureInPictureMode -> activity.finish()
            else -> nav.back()
        }
    }
}

/** Title, episode or year line, and description over the top of the video while the controls show. */
@Composable
private fun PlayerInfoBar(info: PlayerInfo) {
    Column(
        Modifier.fillMaxWidth().background(VodTopScrim)
            .padding(start = Tokens.SafeX, end = Tokens.SafeX, top = Tokens.SafeY, bottom = 40.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(info.title, style = Tokens.DetailTitle.copy(fontSize = Tokens.DetailTitle.fontSize * 0.75f), color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
        val meta = listOfNotNull(info.subtitle, info.genre).joinToString(" · ")
        if (meta.isNotEmpty()) Text(meta, style = Tokens.Label, color = Tokens.Text2, maxLines = 1, overflow = TextOverflow.Ellipsis)
        info.description?.let {
            Text(it, style = Tokens.Body, color = Tokens.Text2, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 620.dp))
        }
    }
}
