package io.github.isolson.corrosion.tv.ui

import android.view.KeyEvent as AKeyEvent
import androidx.activity.compose.BackHandler
import androidx.annotation.OptIn
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.automirrored.filled.Undo
import androidx.compose.material.icons.automirrored.filled.VolumeOff
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.LiveTv
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.runtime.Composable
import io.github.isolson.corrosion.tv.domain.DeepLink
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.getValue
import androidx.compose.runtime.movableContentOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.media3.common.ForwardingPlayer
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.PlayerView
import io.github.isolson.corrosion.tv.MainActivity
import androidx.tv.material3.Border
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.Icon
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.domain.DevicePosture
import io.github.isolson.corrosion.tv.domain.GuideComposer
import io.github.isolson.corrosion.tv.domain.GuideGrid
import io.github.isolson.corrosion.tv.domain.GuideRow
import io.github.isolson.corrosion.tv.domain.LiveErrorAction
import io.github.isolson.corrosion.tv.domain.LiveTune
import io.github.isolson.corrosion.tv.domain.LocalDevicePosture
import io.github.isolson.corrosion.tv.domain.liveErrorAction
import io.github.isolson.corrosion.tv.domain.loadGuide
import kotlinx.coroutines.delay
import java.time.Instant
import kotlin.math.abs
import kotlin.math.hypot

private val LiveHudScrim = Brush.verticalGradient(0f to Color.Transparent, 1f to Color.Black.copy(alpha = .85f))

@OptIn(UnstableApi::class)
@Composable
fun LivePlayerScreen(nav: Nav, channelId: String, handed: LiveTune? = null) {
    val graph = nav.graph
    val context = LocalContext.current
    val vm: LivePlayerViewModel = viewModel(key = "live-$channelId") {
        LivePlayerViewModel(
            graph.playback, { graph.api.channels() }, { loadGuide(graph.api) }, channelId, graph.appScope,
            handed = handed,
            choices = if ((context.hostActivity() as? MainActivity)?.isTv == true) graph.pictureChoices() else null,
        )
    }
    val link = nav.pendingLink as? DeepLink.Tune
    LaunchedEffect(link) {
        if (link != null) {
            vm.select(link.id)
            nav.consume(link)
        }
    }
    val ui by vm.ui.collectAsStateWithLifecycle()
    val posture = LocalDevicePosture.current
    val picture = vm.picture
    val change = picture?.ui?.collectAsStateWithLifecycle()?.value
    var active by remember {
        mutableStateOf(buildLivePlayer(context, graph.memory, graph.client.anonymousHeaders()).apply { playWhenReady = true })
    }
    val player = active
    var isPlaying by remember { mutableStateOf(true) }
    var isMuted by remember { mutableStateOf(false) }
    var drawer by remember { mutableStateOf(false) }
    var strip by remember { mutableStateOf(false) }
    var selectPicture by remember { mutableStateOf(false) }
    var selectDown by remember { mutableStateOf(false) }
    var activity by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var hud by remember { mutableStateOf(true) }
    var banner by remember { mutableStateOf(false) }
    var channelFilter by rememberSaveable { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    ExitOnStop { nav.back() }

    val listener = remember(player) {
        object : Player.Listener {
            override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                picture?.setPlaying(playWhenReady)
                isPlaying = playWhenReady
                if (playWhenReady) vm.resumeSuspendedStream()
            }

            override fun onVolumeChanged(volume: Float) {
                isMuted = volume == 0f
            }

            override fun onPlayerError(error: PlaybackException) {
                when (liveErrorAction(error.errorCode)) {
                    LiveErrorAction.Recover -> {
                        player.seekToDefaultPosition()
                        player.prepare()
                    }
                    LiveErrorAction.Fail -> vm.playerFailed(
                        player.currentMediaItem?.localConfiguration?.uri?.toString(), player.playWhenReady,
                    )
                }
            }
        }
    }
    // Keep the paused item's metadata and Play action available. System Play normally prepares
    // an idle player first, but the old lease is invalid. Only a fresh tune can prepare it.
    val controls = remember(player, vm) {
        object : ForwardingPlayer(player) {
            override fun prepare() {
                if (!vm.ui.value.suspended) super.prepare()
            }
        }
    }
    var playerView by remember(player) { mutableStateOf<PlayerView?>(null) }
    val inPip = playbackIntegration(
        controls, listener, live = true, surface = playerView?.videoSurfaceView,
        onTransfer = {
            player.setAudioAttributes(player.audioAttributes, true)
            player.setHandleAudioBecomingNoisy(true)
            player.volume = if (isMuted) 0f else 1f
        },
    ) {
        // Home can dispose the screen between a frame callback and session adoption.
        if (active !== player) active.release()
    }
    LaunchedEffect(inPip, isPlaying, ui.url) {
        if (inPip && !isPlaying && ui.url != null) {
            delay(5_000)
            if (!player.playWhenReady) vm.suspendPausedStream()
        }
    }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle, vm, inPip) {
        if (!inPip) lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { vm.refreshGuideWhileVisible() }
    }
    val channel = ui.row?.channel?.name
    val program = ui.row?.now?.name
    val metadata = remember(channel, program) {
        MediaMetadata.Builder().setTitle(program ?: channel ?: "Live TV").setArtist(channel).build()
    }
    // A picture swap changes the URL on an already prepared player. Only ordinary tunes prepare.
    LaunchedEffect(ui.url == null, ui.tuneCount) {
        val url = ui.url
        if (url == null) {
            player.stop()
            if (!ui.suspended) player.clearMediaItems()
        } else {
            player.setPlaybackSpeed(1f)
            player.setMediaItem(liveItem(url, metadata))
            player.prepare()
        }
    }
    LaunchedEffect(player, ui.url, ui.tuneCount) {
        val url = ui.url ?: return@LaunchedEffect
        if (url.endsWith("&LiveSync=1")) followLive(player, graph.api, url, ui.freshTune)
    }
    // Media3 updates metadata in place for an unchanged HLS source.
    LaunchedEffect(metadata, player) {
        val current = player.currentMediaItem ?: return@LaunchedEffect
        if (current.mediaMetadata != metadata) {
            player.replaceMediaItem(0, current.buildUpon().setMediaMetadata(metadata).build())
        }
    }
    LaunchedEffect(ui.error) {
        if (ui.error != null) {
            drawer = false
            strip = false
        }
    }
    LaunchedEffect(ui.zapCount) {
        if (ui.zapCount == 0) return@LaunchedEffect
        player.playWhenReady = true
        banner = true
        delay(2_400)
        banner = false
    }
    // Chrome hides after 3 s unless the drawer or strip is open (or paused in Tent mode).
    LaunchedEffect(activity, drawer, strip, posture, isPlaying) {
        if (posture is DevicePosture.Normal) {
            hud = true
            if (!drawer && !strip) {
                delay(3_000)
                hud = false
            }
        } else if (posture is DevicePosture.Tent) {
            if (hud && !drawer && isPlaying) {
                delay(3_000)
                hud = false
            }
        }
    }
    LaunchedEffect(drawer, strip, posture, ui.error, inPip) {
        if (!inPip && ui.error == null && posture is DevicePosture.Normal && !drawer && !strip) {
            withFrameNanos { }
            runCatching { focus.requestFocus() }
        }
    }
    BackHandler(drawer && (posture is DevicePosture.Normal || posture is DevicePosture.Tent)) { drawer = false }
    BackHandler(strip && posture is DevicePosture.Normal) { strip = false }

    // Keep the single PlayerView instance smoothly preserved across posture transitions
    // so folding/unfolding never drops the Live TV lease or restarts playback.
    val videoSurface = remember(player) {
        movableContentOf<Modifier> { mod ->
            AndroidView(
                factory = {
                    PlayerView(it).apply {
                        playerView = this
                        useController = false
                        setKeepContentOnPlayerReset(true)
                        keepScreenOn = true
                        this.player = player
                    }
                },
                onRelease = { view ->
                    view.player = null
                    if (playerView === view) playerView = null
                },
                update = { view ->
                    if (view.player !== player) view.player = player
                },
                modifier = mod,
            )
        }
    }

    if (inPip) {
        videoSurface(Modifier.fillMaxSize())
        return
    }
    if (ui.suspended) {
        Box(Modifier.fillMaxSize().background(Color.Black), contentAlignment = Alignment.Center) {
            Pill("Resume live TV", Icons.Filled.PlayArrow, {
                player.play()
                vm.resumeSuspendedStream()
            }, primary = true)
        }
        return
    }
    if (ui.error != null) {
        val retryFocus = initialFocus()
        Box(Modifier.fillMaxSize().background(Color.Black), contentAlignment = Alignment.Center) {
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(ui.error.orEmpty(), color = Tokens.Text, style = Tokens.ShelfTitle)
                Pill("Retry", Icons.Filled.Refresh, {
                    player.playWhenReady = true
                    vm.retry()
                }, Modifier.focusRequester(retryFocus), primary = true)
            }
        }
        return
    }
    val allRows = remember(ui.rows, ui.channels) {
        ui.rows.ifEmpty { ui.channels.map { GuideRow(it, null, null) } }
    }
    val togglePlayPause = {
        player.playWhenReady = !player.playWhenReady
        activity = System.currentTimeMillis()
    }
    val goLive = {
        player.seekToDefaultPosition()
        player.play()
        activity = System.currentTimeMillis()
    }
    val toggleMute = {
        player.volume = if (player.volume == 0f) 1f else 0f
        activity = System.currentTimeMillis()
    }

    var editingFilter by remember(posture) { mutableStateOf(false) }
    PlayerKeys(
        enabled = !drawer && !editingFilter, playPause = togglePlayPause,
        mute = toggleMute, close = { nav.back() },
    )
    when (posture) {
        DevicePosture.Normal -> {
            val scope = rememberCoroutineScope()
            val order = remember(allRows) { allRows.map { it.channel.id } }
            val picker = remember(vm, scope) { ChannelPicker(scope, vm::select) }
            ExitOnStop { picker.cancel() }
            LaunchedEffect(ui.channelId) { picker.cancel() }
            LaunchedEffect(order) {
                if (picker.target?.let { it !in order } == true) picker.cancel()
            }
            BackHandler(picker.target != null, onBack = picker::cancel)
            Box(
                Modifier.fillMaxSize().background(Color.Black)
                    .focusRequester(focus)
                    .onPreviewKeyEvent { e ->
                        if (drawer || strip) return@onPreviewKeyEvent false
                        val code = e.nativeKeyEvent.keyCode
                        if (code == AKeyEvent.KEYCODE_DPAD_CENTER || code == AKeyEvent.KEYCODE_ENTER) {
                            if (e.type == KeyEventType.KeyDown) {
                                if (e.nativeKeyEvent.repeatCount == 0) {
                                    selectDown = picker.target == null
                                    selectPicture = hud || change?.visible == true
                                    if (!selectDown) picker.commit()
                                } else if (selectDown) {
                                    selectDown = false
                                    drawer = true
                                }
                            } else if (e.type == KeyEventType.KeyUp && selectDown) {
                                selectDown = false
                                if (change?.quality == null) togglePlayPause()
                                else if (selectPicture) picture?.press()
                            }
                            activity = System.currentTimeMillis()
                            return@onPreviewKeyEvent true
                        }
                        if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                        activity = System.currentTimeMillis()
                        if (code == AKeyEvent.KEYCODE_DPAD_UP || code == AKeyEvent.KEYCODE_DPAD_DOWN) {
                            picker.step(ui.channelId, order, if (code == AKeyEvent.KEYCODE_DPAD_UP) 1 else -1)
                            return@onPreviewKeyEvent true
                        }
                        when (code) {
                            AKeyEvent.KEYCODE_CHANNEL_UP -> vm.zap(1)
                            AKeyEvent.KEYCODE_CHANNEL_DOWN -> vm.zap(-1)
                            AKeyEvent.KEYCODE_DPAD_LEFT, AKeyEvent.KEYCODE_LAST_CHANNEL -> vm.lastChannel()
                            AKeyEvent.KEYCODE_DPAD_RIGHT -> if (allRows.isNotEmpty()) strip = true
                            AKeyEvent.KEYCODE_MEDIA_FAST_FORWARD -> goLive()
                            AKeyEvent.KEYCODE_GUIDE, AKeyEvent.KEYCODE_MENU -> drawer = true
                            else -> return@onPreviewKeyEvent false
                        }
                        picker.cancel()
                        true
                    }
                    .focusable(),
            ) {
                if (picture == null) {
                    videoSurface(Modifier.fillMaxSize())
                } else {
                    PictureVideo(graph, picture, player, change?.incoming, metadata, isPlaying) { next ->
                        active = next
                    }
                }
                val row = ui.row
                picker.target?.let { id ->
                    ChannelPickerPanel(allRows, id, Modifier.align(Alignment.CenterStart))
                }
                AnimatedVisibility(!drawer && !strip && picker.target == null && (hud || banner || change?.visible == true || ui.error != null), enter = fadeIn(), exit = fadeOut(), modifier = Modifier.align(Alignment.BottomStart)) {
                    LiveHud(nav, row, ui.error, change)
                }
                AnimatedVisibility(
                    strip,
                    enter = fadeIn() + slideInVertically { it },
                    exit = fadeOut() + slideOutVertically { it },
                    modifier = Modifier.align(Alignment.BottomStart).closeOnBack { strip = false },
                ) {
                    ChannelStrip(graph.api, allRows, ui.channelId, isPlaying) {
                        strip = false
                        if (it == ui.channelId) togglePlayPause() else vm.select(it)
                    }
                }
                if (drawer) {
                    GuideDrawer(nav, allRows, ui.channelId, onClose = { drawer = false }) {
                        vm.select(it)
                        drawer = false
                    }
                }
            }
        }

        is DevicePosture.Clamshell, is DevicePosture.Book -> HingeSplit(
            posture,
            video = {
                videoSurface(Modifier.fillMaxSize())
                UnobstructedVideoStatus(ui.tuning && ui.url == null, ui.error, Modifier.align(Alignment.Center))
            },
            deck = {
                LiveCompanionDeck(
                    api = graph.api,
                    row = ui.row,
                    rows = allRows,
                    currentChannelId = ui.channelId,
                    hasLastChannel = ui.lastChannelId != null,
                    isPlaying = isPlaying,
                    isMuted = isMuted,
                    tuning = ui.tuning,
                    error = ui.error,
                    filter = channelFilter,
                    onFilterChange = { channelFilter = it },
                    onEditing = { editingFilter = it },
                    onBack = { nav.back() },
                    onPlayPause = togglePlayPause,
                    onGoLive = goLive,
                    onPrevChannel = { vm.zap(-1) },
                    onNextChannel = { vm.zap(1) },
                    onLastChannel = { vm.lastChannel() },
                    onToggleMute = toggleMute,
                    onSelectChannel = { vm.select(it) },
                )
            },
        )

        DevicePosture.Tent -> {
            Box(Modifier.fillMaxSize().background(Color.Black)) {
                videoSurface(Modifier.fillMaxSize())
                if (!drawer) {
                    Box(
                        Modifier.fillMaxSize().pointerInput(Unit) {
                            val thresholdPx = 48.dp.toPx()
                            val slop = viewConfiguration.touchSlop
                            awaitEachGesture {
                                val down = awaitFirstDown(requireUnconsumed = false)
                                var totalDx = 0f
                                var totalDy = 0f
                                var gestureHandled = false
                                var movedBeyondSlop = false
                                while (true) {
                                    val event = awaitPointerEvent()
                                    val change = event.changes.firstOrNull { it.id == down.id } ?: break
                                    if (!change.pressed) {
                                        if (!movedBeyondSlop && !gestureHandled) {
                                            hud = !hud
                                            if (hud) activity = System.currentTimeMillis()
                                        }
                                        break
                                    }
                                    val delta = change.positionChange()
                                    totalDx += delta.x
                                    totalDy += delta.y
                                    if (hypot(totalDx, totalDy) > slop) {
                                        movedBeyondSlop = true
                                    }
                                    if (!gestureHandled) {
                                        if (abs(totalDy) >= thresholdPx && abs(totalDy) > abs(totalDx)) {
                                            gestureHandled = true
                                            change.consume()
                                            if (totalDy < 0f) vm.zap(1) else vm.zap(-1)
                                            activity = System.currentTimeMillis()
                                        } else if (totalDx <= -thresholdPx && abs(totalDx) > abs(totalDy)) {
                                            gestureHandled = true
                                            change.consume()
                                            drawer = true
                                            activity = System.currentTimeMillis()
                                        }
                                    } else {
                                        change.consume()
                                    }
                                }
                            }
                        },
                    )
                }
                AnimatedVisibility(
                    visible = !drawer && (hud || banner || !isPlaying || ui.error != null),
                    enter = fadeIn(),
                    exit = fadeOut(),
                    modifier = Modifier.align(Alignment.BottomStart),
                ) {
                    TentLiveHud(
                        api = graph.api,
                        row = ui.row,
                        error = ui.error,
                        isPlaying = isPlaying,
                        isMuted = isMuted,
                        onBack = { nav.back() },
                        onPlayPause = togglePlayPause,
                        onGoLive = goLive,
                        onPrevChannel = { vm.zap(-1); activity = System.currentTimeMillis() },
                        onNextChannel = { vm.zap(1); activity = System.currentTimeMillis() },
                        onLastChannel = if (ui.lastChannelId == null) null else vm::lastChannel,
                        onOpenGuide = { drawer = true; activity = System.currentTimeMillis() },
                        onToggleMute = toggleMute,
                    )
                }
                AnimatedVisibility(drawer, enter = fadeIn(), exit = fadeOut(), modifier = Modifier.fillMaxSize()) {
                    Box(Modifier.fillMaxSize()) {
                        Box(
                            Modifier.fillMaxSize()
                                .background(Color.Black.copy(alpha = 0.5f))
                                .clickable(
                                    interactionSource = remember { MutableInteractionSource() },
                                    indication = null,
                                ) { drawer = false },
                        )
                        TentGuideDrawer(
                            api = graph.api,
                            rows = allRows,
                            current = ui.channelId,
                            onClose = { drawer = false },
                            onPick = {
                                vm.select(it)
                                drawer = false
                            },
                            modifier = Modifier.align(Alignment.CenterEnd),
                        )
                    }
                }
            }
        }
    }
}

/**
 * Back closes the overlay at once. Without this, Compose spends the first Back moving focus out of
 * the overlay's list, so the overlay stayed open until a second press.
 */
private fun Modifier.closeOnBack(close: () -> Unit) = onPreviewKeyEvent { e ->
    if (e.nativeKeyEvent.keyCode != AKeyEvent.KEYCODE_BACK) return@onPreviewKeyEvent false
    if (e.type == KeyEventType.KeyUp) close()
    true
}

@Composable
private fun UnobstructedVideoStatus(tuning: Boolean, error: String?, modifier: Modifier = Modifier) {
    val message = when {
        error != null -> error
        tuning -> "Tuning…"
        else -> null
    } ?: return
    Box(
        modifier
            .background(Color.Black.copy(alpha = 0.72f), RoundedCornerShape(50))
            .padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        Text(message, style = Tokens.Label, color = Tokens.Text)
    }
}

@Composable
private fun LiveCompanionDeck(
    api: CorrosionApi,
    row: GuideRow?,
    rows: List<GuideRow>,
    currentChannelId: String,
    hasLastChannel: Boolean,
    isPlaying: Boolean,
    isMuted: Boolean,
    tuning: Boolean,
    error: String?,
    filter: String,
    onFilterChange: (String) -> Unit,
    onEditing: (Boolean) -> Unit,
    onBack: () -> Unit,
    onPlayPause: () -> Unit,
    onGoLive: () -> Unit,
    onPrevChannel: () -> Unit,
    onNextChannel: () -> Unit,
    onLastChannel: () -> Unit,
    onToggleMute: () -> Unit,
    onSelectChannel: (String) -> Unit,
) {
    val now by tickingNow()
    val filteredRows = remember(rows, filter) { filterGuideRows(rows, filter) }
    Column(
        Modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        // Now-playing channel summary
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            row?.let { ChannelLogo(it.channel, api, 40) }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    val number = row?.channel?.number.orEmpty()
                    if (number.isNotEmpty()) {
                        Text(number, style = Tokens.MonoCaption, color = Tokens.Text2)
                    }
                    Text(
                        row?.channel?.name ?: "Live TV",
                        style = Tokens.ShelfTitle,
                        color = Tokens.Text,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    LiveBadge()
                }
                when {
                    error != null -> Text(error, style = Tokens.Caption, color = Tokens.Accent, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    tuning && row?.now == null -> Text("Tuning…", style = Tokens.Caption, color = Tokens.Text2, maxLines = 1)
                    row?.now != null -> {
                        Text(row.now.name, style = Tokens.Label, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Row(
                            Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(timeOf(row.now.startDate), style = Tokens.Caption, color = Tokens.Text3)
                            ProgressBar(GuideComposer.progress(row.now, now), Modifier.weight(1f), fill = Tokens.Accent)
                            Text(timeOf(row.now.endDate), style = Tokens.Caption, color = Tokens.Text3)
                        }
                    }
                    else -> Text("Live stream", style = Tokens.Caption, color = Tokens.Text3, maxLines = 1)
                }
            }
        }

        // Tactile touch control bar
        Row(
            Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DeckActionButton(Icons.AutoMirrored.Filled.ArrowBack, "Back", onBack)
            DeckActionButton(
                if (isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                if (isPlaying) "Pause" else "Play",
                onPlayPause,
                primary = true,
            )
            DeckActionButton(Icons.Filled.LiveTv, "Go live", onGoLive)
            OutputButton()
            DeckActionButton(Icons.Filled.SkipPrevious, "Prev Ch", onPrevChannel)
            DeckActionButton(Icons.Filled.SkipNext, "Next Ch", onNextChannel)
            if (hasLastChannel) {
                DeckActionButton(Icons.AutoMirrored.Filled.Undo, "Last Ch", onLastChannel)
            }
            DeckActionButton(
                if (isMuted) Icons.AutoMirrored.Filled.VolumeOff else Icons.AutoMirrored.Filled.VolumeUp,
                if (isMuted) "Unmute" else "Mute",
                onToggleMute,
                active = isMuted,
            )
        }

        // Quick search / filter input for all Live TV channels
        ChannelFilterField(
            value = filter,
            onValueChange = onFilterChange,
            modifier = Modifier.fillMaxWidth().onFocusChanged { onEditing(it.hasFocus) },
        )

        // Filterable Live TV channel list (2-column grid on wide Clamshell bottom screen, 1-column on narrow panes)
        BoxWithConstraints(Modifier.fillMaxWidth().weight(1f)) {
            if (filteredRows.isEmpty()) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text(
                        if (rows.isEmpty()) "Loading channels…" else "No channels match \"$filter\".",
                        style = Tokens.Body,
                        color = Tokens.Text3,
                    )
                }
            } else if (maxWidth >= 560.dp) {
                LazyVerticalGrid(
                    columns = GridCells.Fixed(2),
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(filteredRows, key = { it.channel.id }, contentType = { "companion-channel" }) { itemRow ->
                        CompanionChannelCard(
                            row = itemRow,
                            api = api,
                            now = now,
                            active = itemRow.channel.id == currentChannelId,
                            onClick = { onSelectChannel(itemRow.channel.id) },
                        )
                    }
                }
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(filteredRows, key = { it.channel.id }, contentType = { "companion-channel" }) { itemRow ->
                        CompanionChannelCard(
                            row = itemRow,
                            api = api,
                            now = now,
                            active = itemRow.channel.id == currentChannelId,
                            onClick = { onSelectChannel(itemRow.channel.id) },
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun LiveBadge() {
    Box(Modifier.background(Tokens.Accent, RoundedCornerShape(50)).padding(horizontal = 8.dp, vertical = 2.dp)) {
        Text("LIVE", style = Tokens.Caption, color = Tokens.Ink)
    }
}

@Composable
internal fun ChannelFilterField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        singleLine = true,
        textStyle = Tokens.Label.copy(color = Tokens.Text),
        cursorBrush = SolidColor(Color.White),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search, autoCorrectEnabled = false),
        modifier = modifier,
        decorationBox = { inner ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .background(Tokens.Glass, RoundedCornerShape(10.dp))
                    .border(1.dp, Color.White.copy(alpha = 0.14f), RoundedCornerShape(10.dp))
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(Icons.Filled.Search, contentDescription = null, tint = Tokens.Text3, modifier = Modifier.size(16.dp))
                Box(Modifier.weight(1f)) {
                    if (value.isEmpty()) {
                        Text("Filter channels or shows…", style = Tokens.Label, color = Tokens.Text3)
                    }
                    inner()
                }
                if (value.isNotEmpty()) {
                    Icon(
                        Icons.Filled.Close,
                        contentDescription = "Clear filter",
                        tint = Tokens.Text2,
                        modifier = Modifier.size(18.dp).clickable { onValueChange("") },
                    )
                }
            }
        },
    )
}

@Composable
private fun CompanionChannelCard(
    row: GuideRow,
    api: CorrosionApi,
    now: Instant,
    active: Boolean,
    onClick: () -> Unit,
) {
    androidx.compose.material3.Surface(
        onClick = onClick,
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(12.dp),
        color = if (active) Tokens.Accent.copy(alpha = 0.16f) else Tokens.Glass,
        border = if (active) BorderStroke(1.5.dp, Tokens.Accent) else null,
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            ChannelLogo(row.channel, api, 40)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    val num = row.channel.number.orEmpty()
                    if (num.isNotEmpty()) {
                        Text(num, style = Tokens.MonoCaption, color = Tokens.Text3)
                    }
                    Text(
                        row.channel.name,
                        style = Tokens.Label,
                        color = Tokens.Text,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (active) {
                        LiveBadge()
                    }
                }
                Text(
                    row.now?.name ?: "No guide data",
                    style = Tokens.Caption,
                    color = Tokens.Text2,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (row.now != null) {
                    ProgressBar(GuideComposer.progress(row.now, now), Modifier.fillMaxWidth(), fill = Tokens.Accent)
                }
            }
        }
    }
}

@Composable
private fun TentLiveHud(
    api: CorrosionApi,
    row: GuideRow?,
    error: String?,
    isPlaying: Boolean,
    isMuted: Boolean,
    onBack: () -> Unit,
    onPlayPause: () -> Unit,
    onGoLive: () -> Unit,
    onPrevChannel: () -> Unit,
    onNextChannel: () -> Unit,
    onLastChannel: (() -> Unit)?,
    onOpenGuide: () -> Unit,
    onToggleMute: () -> Unit,
) {
    val now by tickingNow()
    Column(
        Modifier.fillMaxWidth()
            .background(LiveHudScrim)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom))
            .padding(start = 20.dp, end = 20.dp, top = 40.dp, bottom = 16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            row?.let { ChannelLogo(it.channel, api, 40) }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    val number = row?.channel?.number.orEmpty()
                    if (number.isNotEmpty()) Text(number, style = Tokens.MonoLabel, color = Tokens.Text2)
                    Text(
                        row?.channel?.name.orEmpty(),
                        style = Tokens.ShelfTitle,
                        color = Tokens.Text,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    LiveBadge()
                }
                if (error != null) {
                    Text(error, style = Tokens.Label, color = Tokens.Accent)
                } else {
                    row?.now?.let { p ->
                        Text(p.name, style = Tokens.Label, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Row(
                            Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(timeOf(p.startDate), style = Tokens.Caption, color = Tokens.Text2)
                            ProgressBar(GuideComposer.progress(p, now), Modifier.weight(1f), fill = Tokens.Accent)
                            Text(timeOf(p.endDate), style = Tokens.Caption, color = Tokens.Text2)
                        }
                    }
                }
            }
        }
        // Bottom-reachable 48 dp touch control bar
        Row(
            Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DeckActionButton(Icons.AutoMirrored.Filled.ArrowBack, "Back", onBack)
            DeckActionButton(
                if (isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                if (isPlaying) "Pause" else "Play",
                onPlayPause,
                primary = true,
            )
            DeckActionButton(Icons.Filled.LiveTv, "Go live", onGoLive)
            OutputButton()
            DeckActionButton(Icons.Filled.SkipPrevious, "Prev", onPrevChannel)
            DeckActionButton(Icons.Filled.SkipNext, "Next", onNextChannel)
            DeckActionButton(Icons.AutoMirrored.Filled.List, "Guide", onOpenGuide)
            if (onLastChannel != null) DeckActionButton(Icons.AutoMirrored.Filled.Undo, "Last Ch", onLastChannel)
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
private fun TentGuideDrawer(
    api: CorrosionApi,
    rows: List<GuideRow>,
    current: String,
    onClose: () -> Unit,
    onPick: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val now by tickingNow()
    val start = remember(rows, current) { rows.indexOfFirst { it.channel.id == current }.coerceAtLeast(0) }
    val state = rememberLazyListState(start)
    Column(
        modifier
            .widthIn(min = 300.dp, max = 420.dp)
            .fillMaxWidth(0.72f)
            .fillMaxHeight()
            .background(Tokens.Canvas.copy(alpha = 0.94f))
            .safeDrawingPadding()
            .padding(horizontal = 14.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text("Live TV Guide", style = Tokens.ShelfTitle, color = Tokens.Text)
            DeckActionButton(Icons.Filled.Close, "Close", onClose, showLabel = false)
        }
        val filtered = channelFilters(rows)
        if (filtered.isEmpty()) EmptyLine("No matching channels.")
        LazyColumn(
            state = state,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(bottom = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            items(filtered, key = { it.channel.id }, contentType = { "tent-drawer-channel" }) { row ->
                CompanionChannelCard(
                    row = row,
                    api = api,
                    now = now,
                    active = row.channel.id == current,
                    onClick = { onPick(row.channel.id) },
                )
            }
        }
    }
}

@Composable
private fun LiveHud(nav: Nav, row: GuideRow?, error: String?, change: PictureUi?) {
    val now by tickingNow()
    Column(
        Modifier.fillMaxWidth()
            .background(LiveHudScrim)
            .padding(start = Tokens.SafeX, end = Tokens.SafeX, top = 60.dp, bottom = Tokens.SafeY),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            row?.let { ChannelLogo(it.channel, nav.graph.api, 44) }
            Text(row?.channel?.number.orEmpty(), style = Tokens.MonoLabel, color = Tokens.Text2)
            Text(GuideGrid.displayName(row?.channel?.name.orEmpty()), style = Tokens.ShelfTitle, color = Tokens.Text)
            LiveBadge()
            change?.label?.let { text ->
                Text(
                    text, style = Tokens.Label, color = Tokens.Ink,
                    modifier = Modifier.background(Tokens.Accent, RoundedCornerShape(50))
                        .padding(horizontal = 14.dp, vertical = 6.dp),
                )
            }
        }
        if (error != null) {
            Text(error, style = Tokens.Label, color = Tokens.Text)
        } else {
            row?.now?.let { p ->
                Text(p.name, style = Tokens.Label, color = Tokens.Text)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(timeOf(p.startDate), style = Tokens.Caption, color = Tokens.Text2)
                    ProgressBar(GuideComposer.progress(p, now), Modifier.width(320.dp), fill = Tokens.Accent)
                    Text(timeOf(p.endDate), style = Tokens.Caption, color = Tokens.Text2)
                }
            }
            row?.next?.let { Text("Next · ${timeOf(it.startDate)} · ${it.name}", style = Tokens.Caption, color = Tokens.Text3) }
        }
        val action = when {
            change?.quality == null -> "Play/Pause"
            change.loading && !change.silent -> "Cancel"
            change.sharp -> "Standard picture"
            else -> "Better Picture"
        }
        Text("▲ ▼ Channels   ▶ Channel strip   ◀ Last channel   OK $action   Hold OK Guide", style = Tokens.Caption, color = Tokens.Text3)
    }
}

@Composable
private fun GuideDrawer(
    nav: Nav,
    rows: List<GuideRow>,
    current: String,
    onClose: () -> Unit,
    onPick: (String) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    var focused by remember(current) { mutableStateOf(current) }
    if (expanded) {
        BackHandler { expanded = false }
        Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = .84f)).padding(vertical = 20.dp)) {
            GuideGridView(nav, rows, initialChannel = focused, onCollapse = { expanded = false }, onPlay = onPick)
        }
        return
    }
    val now by tickingNow()
    val start = remember(rows.isEmpty()) { rows.indexOfFirst { it.channel.id == focused }.coerceAtLeast(0) }
    val first = initialFocus(rows.isNotEmpty())
    Column(
        Modifier.width(520.dp).fillMaxHeight().background(Color.Black.copy(alpha = .82f))
            .closeOnBack(onClose)
            .onPreviewKeyEvent { e ->
                if (e.nativeKeyEvent.keyCode != AKeyEvent.KEYCODE_DPAD_LEFT || rows.isEmpty()) return@onPreviewKeyEvent false
                if (e.type == KeyEventType.KeyUp) expanded = true
                true
            }
            .padding(horizontal = 20.dp, vertical = 24.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (rows.isEmpty()) {
            Text("Loading channels…", style = Tokens.Body, color = Tokens.Text)
            return@Column
        }
        Pill("Full guide", Icons.AutoMirrored.Filled.List, { expanded = true })
        val state = rememberLazyListState(start)
        LazyColumn(state = state, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            items(rows, key = { it.channel.id }, contentType = { "drawer-channel" }) { row ->
                val target = if (row.channel.id == rows.getOrNull(start)?.channel?.id) Modifier.focusRequester(first) else Modifier
                Box(target.onFocusChanged { if (it.hasFocus) focused = row.channel.id }) {
                    ChannelRow(row, nav.graph.api, now) { onPick(row.channel.id) }
                }
            }
        }
    }
}

/** Higher channel numbers appear above the selection, matching Channel Up on a TV remote. */
@Composable
private fun ChannelPickerPanel(rows: List<GuideRow>, target: String, modifier: Modifier) {
    val index = rows.indexOfFirst { it.channel.id == target }
    if (index < 0) return
    Column(
        modifier.padding(start = Tokens.SafeX).width(280.dp)
            .background(Tokens.Surface.copy(alpha = .95f), Tokens.CardShape).padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        for (offset in 1 downTo -1) {
            val row = rows[Math.floorMod(index + offset, rows.size)]
            val selected = offset == 0
            if (!selected && (rows.size == 1 || (rows.size == 2 && offset < 0))) continue
            Column(
                Modifier.fillMaxWidth()
                    .background(if (selected) Tokens.Accent else Color.Transparent, Tokens.CardShape)
                    .padding(12.dp),
            ) {
                Text(
                    listOfNotNull(row.channel.number, GuideGrid.displayName(row.channel.name)).joinToString("  "),
                    color = if (selected) Tokens.Ink else Tokens.Text2,
                    style = Tokens.ShelfTitle, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                row.now?.name?.let {
                    Text(it, color = if (selected) Tokens.Ink else Tokens.Text2,
                        style = Tokens.Body, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/** Channel logos along the bottom: Left and Right browse, Select tunes, Back closes. Opens on the playing channel. */
@Composable
private fun ChannelStrip(api: CorrosionApi, rows: List<GuideRow>, current: String, isPlaying: Boolean, onPick: (String) -> Unit) {
    val index = remember(rows) { rows.indexOfFirst { it.channel.id == current }.coerceAtLeast(0) }
    val state = rememberLazyListState((index - 2).coerceAtLeast(0))
    val first = initialFocus()
    LazyRow(
        state = state,
        modifier = Modifier.fillMaxWidth().background(LiveHudScrim),
        contentPadding = PaddingValues(start = Tokens.SafeX, end = Tokens.SafeX, top = 60.dp, bottom = Tokens.SafeY),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        items(rows, key = { it.channel.id }, contentType = { "strip-channel" }) { row ->
            val playing = row.channel.id == current
            Surface(
                onClick = { onPick(row.channel.id) },
                modifier = Modifier.width(180.dp).then(if (playing) Modifier.focusRequester(first) else Modifier),
                shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(14.dp)),
                colors = ClickableSurfaceDefaults.colors(containerColor = Tokens.Glass, focusedContainerColor = Tokens.GlassStrong),
                scale = ClickableSurfaceDefaults.scale(focusedScale = 1.06f),
                border = ClickableSurfaceDefaults.border(focusedBorder = Tokens.FocusBorder),
            ) {
                Column(
                    Modifier.fillMaxWidth().padding(vertical = 12.dp, horizontal = 10.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    ChannelLogo(row.channel, api, 56)
                    Text(
                        listOfNotNull(row.channel.number, GuideGrid.displayName(row.channel.name)).joinToString(" "),
                        style = Tokens.Label, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        if (playing) (if (isPlaying) "Pause" else "Play") else row.now?.name ?: " ",
                        style = Tokens.Caption, color = if (playing) Tokens.Accent else Tokens.Text2,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}
