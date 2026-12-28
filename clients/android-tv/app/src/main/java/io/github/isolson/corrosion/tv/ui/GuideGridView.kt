package io.github.isolson.corrosion.tv.ui

import android.view.KeyEvent as AKeyEvent
import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.PlayerView
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.GridCell
import io.github.isolson.corrosion.tv.domain.GridRow
import io.github.isolson.corrosion.tv.domain.GuideComposer
import io.github.isolson.corrosion.tv.domain.GuideFilter
import io.github.isolson.corrosion.tv.domain.GuideGrid
import io.github.isolson.corrosion.tv.domain.GuidePreview
import io.github.isolson.corrosion.tv.domain.GuideRow
import io.github.isolson.corrosion.tv.domain.GuideSearch
import io.github.isolson.corrosion.tv.domain.LIVE_MAX_OFFSET_MS
import io.github.isolson.corrosion.tv.domain.LIVE_TARGET_OFFSET_MS
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

private const val VISIBLE_SLOTS = 4
private val ChannelColumn = 190.dp
private val RowHeight = 52.dp
private val Gap = 4.dp
private val dayFormat = DateTimeFormatter.ofPattern("EEE MMM d")
private val slotFormat = DateTimeFormatter.ofPattern("h:mm a")

private fun Instant.local(f: DateTimeFormatter) = atZone(ZoneId.systemDefault()).format(f)

/** The remote's Search key, or `/` on a keyboard. */
fun isGuideSearchKey(e: AKeyEvent): Boolean = e.keyCode == AKeyEvent.KEYCODE_SEARCH || e.unicodeChar == '/'.code

/**
 * The TV guide: a muted live preview with the focused programme and the group pills beside it, then
 * the time axis, channels down and half-hour slots across. Moving past the right edge pages the
 * window forward 30 minutes; moving past the left edge pages back, never before now. Same rules as
 * the Apple TV `GuideGridView`.
 *
 * [searchKey] fires when the remote's Search key or `/` is pressed; it opens a search field in the
 * pills row, as does moving up from the pills. Typing filters the grid in place. Back clears the
 * term, then closes the field and returns to the grid.
 */
@Composable
fun GuideGridView(
    nav: Nav,
    guideRows: List<GuideRow>,
    searchKey: Flow<Unit> = emptyFlow(),
    preview: GuidePreview? = null,
    initialChannel: String? = null,
    onCollapse: (() -> Unit)? = null,
    onPlay: (String) -> Unit,
) {
    val vm = viewModel<ProgramGridViewModel>(viewModelStoreOwner = nav.mainOwner) {
        ProgramGridViewModel(nav.graph.api)
    }
    val grid by vm.grid.collectAsStateWithLifecycle()
    val now by tickingNow(30_000)
    var savedStart by rememberSaveable { mutableStateOf(GuideGrid.slotStart(Instant.now()).epochSecond) }
    val windowStart = maxOf(Instant.ofEpochSecond(savedStart), GuideGrid.slotStart(now))
    val windowEnd = windowStart.plusSeconds(VISIBLE_SLOTS * GuideGrid.SLOT_SECONDS)
    val channels = remember(guideRows) { guideRows.map { it.channel } }
    val allRows = remember(channels, grid.programs, windowStart) { GuideGrid.rows(channels, grid.programs, windowStart, windowEnd) }
    // Group pills and search narrow the grid in place; the preview and the programme info keep the focused channel.
    var pickedGroup by rememberSaveable { mutableStateOf<String?>(null) }
    var searchOpen by rememberSaveable { mutableStateOf(false) }
    var searchTerm by rememberSaveable { mutableStateOf("") }
    val search = GuideSearch(searchOpen, searchTerm)
    fun setSearch(s: GuideSearch) {
        searchOpen = s.open
        searchTerm = s.term
    }
    val groups = remember(guideRows) { GuideFilter.groups(guideRows) }
    val group = GuideFilter.selectedGroup(pickedGroup, groups)
    val shownIds = remember(guideRows, group, search.term) {
        GuideFilter.filter(guideRows, group, search.term).mapTo(HashSet()) { it.channel.id }
    }
    val rows = remember(allRows, shownIds) { allRows.filter { it.channel.id in shownIds } }
    var selectedChannel by remember { mutableStateOf<String?>(null) }
    var selectedCell by remember { mutableStateOf<String?>(null) }
    // After paging: the row and time whose cell takes focus once the new window is drawn.
    var refocus by remember { mutableStateOf<Pair<String, Instant>?>(null) }

    // Every guide refresh (60 s) and every page re-checks coverage; programmes refetch after 5 min.
    LaunchedEffect(windowStart, now.epochSecond / 60) { vm.ensureGrid(windowStart, windowEnd) }
    if (preview != null) PreviewLifecycle(nav, preview) { selectedChannel }

    fun page(row: GridRow, forward: Boolean) {
        val edge = if (forward) windowEnd else windowStart.minusSeconds(1)
        val next = if (forward) windowStart.plusSeconds(GuideGrid.SLOT_SECONDS)
        else maxOf(GuideGrid.slotStart(Instant.now()), windowStart.minusSeconds(GuideGrid.SLOT_SECONDS))
        savedStart = next.epochSecond
        refocus = row.channel.id to edge
    }

    fun choose(cell: GridCell, row: GridRow) {
        val program = cell.program
        val start = GuideComposer.instant(program?.startDate)
        if (program != null && start != null && start > Instant.now()) {
            nav.toast("${program.name} starts at ${timeOf(program.startDate)}.")
        } else {
            onPlay(row.channel.id)
        }
    }

    val allRowById = remember(allRows) { allRows.associateBy { it.channel.id } }
    val selectionRow = selectedChannel?.let { allRowById[it] }
    val selection = selectionRow?.let { r -> r to (r.cells.firstOrNull { it.id == selectedCell } ?: GuideGrid.cell(r, now)) }
    val canPageBack = windowStart > GuideGrid.slotStart(now)

    val fieldFocus = remember { FocusRequester() }
    val pillFocus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    // Focus moves to the field once it is drawn, and the on-screen keyboard opens for remotes.
    LaunchedEffect(searchOpen) {
        if (!searchOpen) return@LaunchedEffect
        withFrameNanos { }
        runCatching { fieldFocus.requestFocus() }
        keyboard?.show()
    }
    LaunchedEffect(searchKey) { searchKey.collect { searchOpen = true } }

    // Focus the channel column, which stays attached as empty cells fill with programme data.
    val start = remember { initialChannel?.let { id -> rows.indexOfFirst { it.channel.id == id }.coerceAtLeast(0) } }
    val firstChannel = remember { start?.let { rows.getOrNull(it)?.channel?.id } }
    val listState = rememberLazyListState(start ?: 0)
    val firstFocus = if (firstChannel != null) initialFocus() else null
    val scope = rememberCoroutineScope()

    /** Hands focus back to the grid: the focused channel if still shown, else the first row. */
    fun toGrid() {
        scope.launch {
            val id = GuideSearch.returnRow(rows.map { it.channel.id }, selectedChannel) { index ->
                if (listState.layoutInfo.visibleItemsInfo.none { it.index == index }) {
                    listState.scrollToItem(index)
                }
            } ?: return@launch
            refocus = id to maxOf(Instant.now(), windowStart)
        }
    }

    Column(
        Modifier.fillMaxSize().padding(horizontal = Tokens.SafeX)
            // Back belongs to the search while it shows. Acting on key-up, as the player overlays do,
            // keeps Compose from spending the press on moving focus.
            .onPreviewKeyEvent { e ->
                if (initialChannel != null && isGuideSearchKey(e.nativeKeyEvent) && (!searchOpen || e.type == KeyEventType.KeyUp)) {
                    if (e.type == KeyEventType.KeyDown) searchOpen = true
                    return@onPreviewKeyEvent true
                }
                if (e.nativeKeyEvent.keyCode != AKeyEvent.KEYCODE_BACK) return@onPreviewKeyEvent false
                val next = search.back()
                if (next == null) {
                    if (onCollapse == null) return@onPreviewKeyEvent false
                    if (e.type == KeyEventType.KeyUp) onCollapse()
                    return@onPreviewKeyEvent true
                }
                if (e.type == KeyEventType.KeyUp) {
                    // Closing the focused field hands focus to the grid; clearing from the grid leaves focus put.
                    if (search.open && !next.shown) toGrid()
                    setSearch(next)
                }
                true
            },
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(Modifier.fillMaxWidth().height(170.dp), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
            if (preview != null) PreviewPane(nav, preview, selectionRow?.channel)
            Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                val bar = groups.isNotEmpty() || search.shown
                SelectionInfo(selection, now, Modifier.weight(1f), compact = bar)
                if (bar) {
                    FilterBar(
                        groups = groups,
                        group = group,
                        search = search,
                        fieldFocus = fieldFocus,
                        pillFocus = pillFocus,
                        onGroup = { pickedGroup = it },
                        onSearch = ::setSearch,
                        onDone = ::toGrid,
                    )
                }
            }
        }
        if (rows.isEmpty()) {
            Text("No matching channels.", style = Tokens.Body, color = Tokens.Text2, modifier = Modifier.padding(vertical = 16.dp))
            return@Column
        }
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val perMinute: Dp = ((maxWidth - ChannelColumn - Gap) / (VISIBLE_SLOTS * 30f)).coerceAtLeast(1.dp)
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                TimeHeader(windowStart, perMinute)
                LazyColumn(
                    state = listState,
                    contentPadding = PaddingValues(vertical = 4.dp, horizontal = 0.dp),
                    verticalArrangement = Arrangement.spacedBy(Gap),
                ) {
                    items(rows, key = { it.channel.id }, contentType = { "grid-row" }) { row ->
                        val top = row.channel.id == rows.first().channel.id
                        GridRowView(
                            nav = nav,
                            channelFocus = if (firstFocus != null && row.channel.id == firstChannel) Modifier.focusRequester(firstFocus) else Modifier,
                            row = row,
                            perMinute = perMinute,
                            now = now,
                            windowStart = windowStart,
                            windowEnd = windowEnd,
                            canPageBack = canPageBack,
                            refocus = refocus,
                            onRefocused = { refocus = null },
                            onFocusCell = { cell ->
                                selectedChannel = row.channel.id
                                selectedCell = cell?.id
                                preview?.focus(row.channel.id)
                            },
                            onPage = { forward -> page(row, forward) },
                            // Up from the top row: the shown search field, else the selected pill, else (no pills) open the search.
                            onUp = if (!top) null else {
                                {
                                    when (search.upFromTop(groups.isNotEmpty())) {
                                        GuideSearch.Up.Field -> runCatching { fieldFocus.requestFocus() }.isSuccess
                                        GuideSearch.Up.Pill -> runCatching { pillFocus.requestFocus() }.isSuccess
                                        GuideSearch.Up.OpenSearch -> {
                                            setSearch(search.opened())
                                            true
                                        }
                                    }
                                }
                            },
                            onChannel = { onPlay(row.channel.id) },
                            onCell = { choose(it, row) },
                        )
                    }
                }
            }
            val minutes = (now.epochSecond - windowStart.epochSecond) / 60f
            if (minutes >= 0 && minutes < VISIBLE_SLOTS * 30) {
                Box(
                    Modifier.offset(x = ChannelColumn + Gap + perMinute * minutes)
                        .width(2.dp).fillMaxHeight().background(Tokens.Accent),
                )
            }
        }
    }
}

/** Stops the preview (closing its lease) when the guide leaves or the app goes to the background. */
@Composable
private fun PreviewLifecycle(nav: Nav, preview: GuidePreview, focused: () -> String?) {
    val owner = LocalLifecycleOwner.current
    val stop = { nav.graph.appScope.launch { preview.stop() }; Unit }
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, e ->
            when (e) {
                Lifecycle.Event.ON_STOP -> stop()
                Lifecycle.Event.ON_START -> focused()?.let(preview::focus)
                else -> Unit
            }
        }
        owner.lifecycle.addObserver(obs)
        onDispose {
            owner.lifecycle.removeObserver(obs)
            stop()
        }
    }
}

@OptIn(UnstableApi::class)
@Composable
private fun PreviewPane(nav: Nav, preview: GuidePreview, channel: Item?) {
    val context = LocalContext.current
    val headers = remember(nav.graph.client) { nav.graph.client.anonymousHeaders() }
    val state by preview.ui.collectAsStateWithLifecycle()
    val player = remember { buildLivePlayer(context, nav.graph.memory, headers, preview = true).apply { playWhenReady = true } }
    DisposableEffect(player) { onDispose { player.release() } }
    LaunchedEffect(state.tune?.url) {
        val url = state.tune?.url
        if (url == null) {
            player.stop()
            player.clearMediaItems()
        } else {
            player.setMediaItem(
                MediaItem.Builder().setUri(url).setMimeType(MimeTypes.APPLICATION_M3U8)
                    .setLiveConfiguration(
                        MediaItem.LiveConfiguration.Builder()
                            .setTargetOffsetMs(LIVE_TARGET_OFFSET_MS)
                            .setMaxOffsetMs(LIVE_MAX_OFFSET_MS)
                            .build(),
                    )
                    .build(),
            )
            player.prepare()
        }
    }
    val shape = RoundedCornerShape(12.dp)
    Box(Modifier.fillMaxHeight().aspectRatio(16f / 9f).clip(shape).background(Color.Black, shape), contentAlignment = Alignment.Center) {
        AndroidView(
            factory = { PlayerView(it).apply { useController = false; this.player = player } },
            modifier = Modifier.fillMaxSize(),
        )
        if (state.tune == null) {
            when {
                state.failed -> Text("Channel unavailable", style = Tokens.Caption, color = Tokens.Text2)
                state.tuning -> Text("Tuning…", style = Tokens.Caption, color = Tokens.Text2)
                channel != null -> ChannelLogo(channel, nav.graph.api, 64)
            }
        }
    }
}

@Composable
private fun SelectionInfo(selection: Pair<GridRow, GridCell?>?, now: Instant, modifier: Modifier, compact: Boolean) {
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically)) {
        // Nothing above the grid but the preview and its programme: no screen title before focus lands.
        val (row, cell) = selection ?: return@Column
        val program = cell?.program
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            row.channel.number?.let { Text(it, style = Tokens.MonoCaption, color = Tokens.Text3) }
            Text(GuideGrid.displayName(row.channel.name), style = Tokens.Label, color = Tokens.Text2, maxLines = 1)
            if (cell?.isAiring(now) == true) LiveBadge()
        }
        Text(
            program?.name ?: "No guide information",
            style = Tokens.DetailTitle.copy(fontSize = Tokens.DetailTitle.fontSize * 0.7f),
            color = Tokens.Text, maxLines = if (compact) 1 else 2, overflow = TextOverflow.Ellipsis,
        )
        if (program?.startDate != null && program.endDate != null) {
            Text("${timeOf(program.startDate)} – ${timeOf(program.endDate)}", style = Tokens.Body, color = Tokens.Text2)
        }
        program?.overview?.takeIf { it.isNotBlank() }?.let {
            Text(it, style = Tokens.Body, color = Tokens.Text2, maxLines = if (compact) 1 else 3, overflow = TextOverflow.Ellipsis)
        }
    }
}

/**
 * The pills row under the programme: the search field while it shows, then All and one pill per M3U
 * group (none below two groups). Up from a pill opens the search.
 */
@Composable
private fun FilterBar(
    groups: List<String>,
    group: String?,
    search: GuideSearch,
    fieldFocus: FocusRequester,
    pillFocus: FocusRequester,
    onGroup: (String?) -> Unit,
    onSearch: (GuideSearch) -> Unit,
    onDone: () -> Unit,
) {
    var fieldFocused by remember { mutableStateOf(false) }
    val upOpensSearch = Modifier.onPreviewKeyEvent { e ->
        if (e.type != KeyEventType.KeyDown || e.nativeKeyEvent.keyCode != AKeyEvent.KEYCODE_DPAD_UP) return@onPreviewKeyEvent false
        if (search.shown) runCatching { fieldFocus.requestFocus() } else onSearch(search.opened())
        true
    }
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (search.shown) {
            GlassField(
                value = search.term,
                onValueChange = { onSearch(search.typed(it)) },
                placeholder = "Search channels and shows",
                width = 360.dp,
                onDone = onDone,
                modifier = Modifier.width(360.dp).focusRequester(fieldFocus).onFocusChanged {
                    if (fieldFocused != it.isFocused) {
                        fieldFocused = it.isFocused
                        onSearch(search.fieldFocusChanged(it.isFocused))
                    }
                },
            )
        }
        val pills = if (groups.isEmpty()) emptyList() else listOf<String?>(null) + groups
        pills.forEach { g ->
            val selected = g == group
            Chip(
                text = g ?: "All",
                onClick = { onGroup(g) },
                selected = selected,
                focusKey = "guide-group-${g.orEmpty()}",
                modifier = (if (selected) Modifier.focusRequester(pillFocus) else Modifier).then(upOpensSearch),
            )
        }
    }
}

@Composable
private fun TimeHeader(windowStart: Instant, perMinute: Dp) {
    Row {
        Text(windowStart.local(dayFormat), style = Tokens.Caption, color = Tokens.Text2, modifier = Modifier.width(ChannelColumn + Gap))
        GuideGrid.slots(windowStart, VISIBLE_SLOTS).forEach { slot ->
            Text(slot.local(slotFormat), style = Tokens.Caption, color = Tokens.Text2, modifier = Modifier.width(perMinute * 30f))
        }
    }
}

@Composable
private fun GridRowView(
    nav: Nav,
    channelFocus: Modifier,
    row: GridRow,
    perMinute: Dp,
    now: Instant,
    windowStart: Instant,
    windowEnd: Instant,
    canPageBack: Boolean,
    refocus: Pair<String, Instant>?,
    onRefocused: () -> Unit,
    onFocusCell: (GridCell?) -> Unit,
    onPage: (forward: Boolean) -> Unit,
    onUp: (() -> Boolean)?,
    onChannel: () -> Unit,
    onCell: (GridCell) -> Unit,
) {
    val up = Modifier.onPreviewKeyEvent { e ->
        e.type == KeyEventType.KeyDown && e.nativeKeyEvent.keyCode == AKeyEvent.KEYCODE_DPAD_UP && onUp?.invoke() == true
    }
    val target = refocus?.takeIf { it.first == row.channel.id }?.let { GuideGrid.cell(row, it.second)?.id }
    Row(Modifier.height(RowHeight), horizontalArrangement = Arrangement.spacedBy(Gap)) {
        GridBlock(
            onClick = onChannel,
            live = false,
            modifier = channelFocus.width(ChannelColumn).fillMaxHeight()
                .rememberFocus("grid-ch-${row.channel.id}")
                .onFocusChanged { if (it.isFocused) onFocusCell(null) }
                .then(up),
        ) {
            Row(Modifier.padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ChannelLogo(row.channel, nav.graph.api, 32)
                Column {
                    row.channel.number?.let { Text(it, style = Tokens.MonoCaption) }
                    Text(GuideGrid.displayName(row.channel.name), style = Tokens.Label, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        row.cells.forEach { cell ->
            key(cell.id) {
                val fr = remember { FocusRequester() }
                val isTarget = cell.id == target
                LaunchedEffect(isTarget, refocus) {
                    if (!isTarget) return@LaunchedEffect
                    withFrameNanos { }
                    runCatching { fr.requestFocus() }
                    onRefocused()
                }
                val first = cell.start == windowStart
                val last = cell.end == windowEnd
                GridBlock(
                    onClick = { onCell(cell) },
                    live = cell.isAiring(now),
                    modifier = Modifier.width((perMinute * cell.minutes.toFloat() - Gap).coerceAtLeast(8.dp)).fillMaxHeight()
                        .focusRequester(fr)
                        .rememberFocus("grid-${cell.id}")
                        .onFocusChanged { if (it.isFocused) onFocusCell(cell) }
                        .then(up)
                        .onPreviewKeyEvent { e ->
                            if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                            when (e.nativeKeyEvent.keyCode) {
                                AKeyEvent.KEYCODE_DPAD_RIGHT -> if (last) { onPage(true); true } else false
                                AKeyEvent.KEYCODE_DPAD_LEFT -> if (first && canPageBack) { onPage(false); true } else false
                                else -> false
                            }
                        },
                ) {
                    Column(Modifier.padding(horizontal = 10.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(
                            (if (cell.continued) "‹ " else "") + (cell.program?.name ?: "No information"),
                            style = Tokens.Label, maxLines = 1, overflow = TextOverflow.Ellipsis,
                        )
                        cell.program?.startDate?.let { startStr ->
                            Text(remember(startStr) { timeOf(startStr) }, style = Tokens.Caption, maxLines = 1)
                        }
                    }
                }
            }
        }
    }
}

/** Flat guide block: brighter when airing, white when focused. */
@Composable
private fun GridBlock(onClick: () -> Unit, live: Boolean, modifier: Modifier, content: @Composable () -> Unit) {
    Surface(
        onClick = onClick,
        modifier = modifier,
        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(8.dp)),
        colors = ClickableSurfaceDefaults.colors(
            containerColor = if (live) Tokens.GlassStrong else Tokens.Glass,
            contentColor = Tokens.Text,
            focusedContainerColor = Color.White,
            focusedContentColor = Tokens.Ink,
        ),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1f),
    ) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { content() }
    }
}
