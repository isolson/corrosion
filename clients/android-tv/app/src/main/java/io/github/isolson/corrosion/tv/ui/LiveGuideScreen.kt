package io.github.isolson.corrosion.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.material3.FilterChip
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import io.github.isolson.corrosion.tv.domain.GuideFilter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import io.github.isolson.corrosion.tv.AppGraph
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.domain.DevicePosture
import io.github.isolson.corrosion.tv.domain.LocalDevicePosture
import io.github.isolson.corrosion.tv.domain.GuideComposer
import io.github.isolson.corrosion.tv.domain.GuideGrid
import io.github.isolson.corrosion.tv.domain.GuidePreview
import io.github.isolson.corrosion.tv.domain.GuideRow
import io.github.isolson.corrosion.tv.domain.loadGuide
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.time.Duration
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit

const val GUIDE_ERROR = "Couldn't refresh the guide."

@Immutable
data class GuideUi(
    val rows: List<GuideRow> = emptyList(),
    val now: Instant = Instant.now(),
    val loading: Boolean = true,
    val failed: Boolean = false,
    val refreshing: Boolean = false,
)

/** Programmes for the time grid, any channel, covering [[start], [end]]. */
@Immutable
data class GridData(
    val programs: List<Item> = emptyList(),
    val start: Instant? = null,
    val end: Instant? = null,
    val fetchedAt: Instant? = null,
)

/** Share the schedule between the main guide and the player without sharing a tuner. */
internal class ProgramGridViewModel(private val api: CorrosionApi) : ViewModel() {
    val grid = MutableStateFlow(GridData())
    private var gridLoading = false

    /**
     * Fetches programmes so [[start], [end]] is covered, at least six hours ahead. Refetches after
     * five minutes so late guide edits appear. Keeps the last programmes on failure.
     */
    fun ensureGrid(start: Instant, end: Instant) {
        val g = grid.value
        val now = Instant.now()
        val fresh = g.fetchedAt?.let { Duration.between(it, now) < GRID_REFETCH } ?: false
        if (fresh && g.start != null && g.end != null && g.start <= start && g.end >= end) return
        if (gridLoading) return
        gridLoading = true
        viewModelScope.launch {
            try {
                val from = minOf(start, GuideGrid.slotStart(now))
                val until = maxOf(end, start.plus(GRID_AHEAD))
                val list = api.programs(rfc3339(from), rfc3339(until))
                grid.value = GridData(list, from, until, now)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // Stale programmes stay; the next tick retries.
            } finally {
                gridLoading = false
            }
        }
    }
}

class LiveGuideViewModel(private val graph: AppGraph) : ViewModel() {
    val ui = MutableStateFlow(GuideUi())
    val preview = GuidePreview(graph.playback, graph.appScope)

    override fun onCleared() {
        graph.appScope.launch { preview.stop() }
    }

    private var refreshing = false

    /** Scheduled and manual refreshes share one request. Only a pull shows the indicator. */
    fun refresh(manual: Boolean = false) {
        if (manual || ui.value.failed) ui.value = ui.value.copy(refreshing = manual, failed = false)
        if (refreshing) return
        refreshing = true
        viewModelScope.launch {
            val now = Instant.now()
            ui.value = try {
                GuideUi(loadGuide(graph.api, now), now = now, loading = false)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                ui.value.copy(loading = false, failed = true, refreshing = false)
            } finally {
                refreshing = false
            }
        }
    }
}

private val GRID_REFETCH: Duration = Duration.ofMinutes(5)
private val GRID_AHEAD: Duration = Duration.ofHours(6)

private fun rfc3339(t: Instant) = t.truncatedTo(ChronoUnit.SECONDS).toString()

private val clock = DateTimeFormatter.ofPattern("h:mm a")
fun timeOf(s: String?): String = GuideComposer.instant(s)?.atZone(ZoneId.systemDefault())?.format(clock).orEmpty()

@Composable
fun LiveGuideScreen(nav: Nav, session: Session, searchKey: Flow<Unit> = emptyFlow()) {
    val vm: LiveGuideViewModel = viewModel(key = "guide-${session.userId}") { LiveGuideViewModel(nav.graph) }
    val ui by vm.ui.collectAsStateWithLifecycle()
    val api = nav.graph.api
    // Refresh every 60 s while visible.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle, vm) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                vm.refresh()
                delay(60_000)
            }
        }
    }
    val compact = LocalConfiguration.current.screenWidthDp < 600
    val horizontalPad = if (compact) 16.dp else Tokens.SafeX
    Column(Modifier.fillMaxSize().padding(top = if (touchLayout) 8.dp else 70.dp)) {
        if (ui.failed) ErrorRow(GUIDE_ERROR, { vm.refresh() })
        when {
            ui.loading && ui.rows.isEmpty() -> Column(Modifier.padding(horizontal = horizontalPad), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                repeat(6) { Skeleton(Modifier.fillMaxWidth().height(58.dp)) }
            }
            !touchLayout && !ui.loading && !ui.failed && ui.rows.isEmpty() ->
                EmptyLine(if (session.isAdmin) "No channels. Check the tuner on the server." else "No channels available.")
            !compact && LocalDevicePosture.current is DevicePosture.Normal -> {
                val guideScope = rememberCoroutineScope()
                GuideGridView(nav, ui.rows, searchKey, preview = vm.preview) { id ->
                    vm.preview.open(id) { handed ->
                        val visible = guideScope.isActive && nav.top == Route.Main &&
                            lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
                        if (visible) nav.push(Route.LivePlayer(id, handed))
                        visible
                    }
                }
            }
            else -> {
                val rows = if (touchLayout) {
                    ChannelFilters(ui.rows, Modifier.padding(horizontal = horizontalPad))
                } else ui.rows
                TouchRefresh(ui.refreshing, { vm.refresh(manual = true) }) {
                    LazyColumn(
                        contentPadding = PaddingValues(horizontal = horizontalPad, vertical = 8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (rows.isEmpty() && !ui.failed) item {
                            EmptyLine(when {
                                ui.rows.isNotEmpty() -> "No matching channels."
                                session.isAdmin -> "No channels. Check the tuner on the server."
                                else -> "No channels available."
                            })
                        }
                        items(rows, key = { it.channel.id }, contentType = { "channel" }) { row ->
                            ChannelRow(row, api, ui.now) { nav.push(Route.LivePlayer(row.channel.id)) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun ChannelFilters(rows: List<GuideRow>, modifier: Modifier = Modifier): List<GuideRow> {
    var query by rememberSaveable { mutableStateOf("") }
    var selection by rememberSaveable { mutableStateOf<String?>(null) }
    val groups = remember(rows) { GuideFilter.groups(rows) }
    val selected = GuideFilter.selectedGroup(selection, groups)
    Column(modifier) {
        ChannelFilterField(query, { query = it }, Modifier.fillMaxWidth())
        if (groups.isNotEmpty()) {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                item { FilterChip(selected == null, { selection = null }, { Text("All") }) }
                items(groups, key = { it }) { group ->
                    FilterChip(selected == group, { selection = group }, { Text(group) })
                }
            }
        }
    }
    return remember(rows, selected, query) { GuideFilter.filter(rows, selected, query) }
}

private val ChannelLogoShape = RoundedCornerShape(8.dp)

@Composable
fun ChannelLogo(channel: Item, api: CorrosionApi, size: Int = 48) {
    val primaryTag = channel.imageTags["Primary"]
    val logoUrl = remember(channel.id, primaryTag, api, size) { api.channelLogoUrl(channel, size * 3) }
    Box(
        Modifier
            .width((size * 1.25f).dp)
            .height(size.dp)
            .clip(ChannelLogoShape)
            .background(Tokens.Glass, ChannelLogoShape),
        contentAlignment = Alignment.Center,
    ) {
        if (logoUrl != null) {
            AsyncImage(
                logoUrl,
                channel.name,
                contentScale = ContentScale.Fit,
                modifier = Modifier.fillMaxSize().padding(horizontal = 6.dp, vertical = 5.dp),
            )
        } else {
            Text(channel.number.orEmpty(), style = Tokens.MonoLabel, color = Tokens.Text)
        }
    }
}

@Composable
fun ChannelRow(row: GuideRow, api: CorrosionApi, now: Instant, onClick: () -> Unit) {
    val compact = LocalConfiguration.current.screenWidthDp < 600
    MediaRow(
        onClick = onClick,
        modifier = Modifier.fillMaxWidth(),
    ) {
        if (compact) {
            Row(Modifier.padding(horizontal = 10.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                ChannelLogo(row.channel, api, 40)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        val number = row.channel.number.orEmpty()
                        if (number.isNotEmpty()) Text(number, style = Tokens.MonoCaption, color = Tokens.Text3)
                        Text(GuideGrid.displayName(row.channel.name), style = Tokens.Label, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    Text(row.now?.name ?: "No guide data", style = Tokens.Caption, color = Tokens.Text2, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (row.now != null) ProgressBar(GuideComposer.progress(row.now, now), Modifier.fillMaxWidth(), fill = Tokens.Accent)
                }
                Box(Modifier.size(28.dp).background(Color.White.copy(alpha = .12f), RoundedCornerShape(50)), contentAlignment = Alignment.Center) {
                    Text("▶", style = Tokens.Caption, color = Tokens.Text)
                }
            }
        } else {
            Row(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                ChannelLogo(row.channel, api)
                Column(Modifier.width(150.dp)) {
                    Text(row.channel.number.orEmpty(), style = Tokens.MonoCaption, color = Tokens.Text3)
                    Text(GuideGrid.displayName(row.channel.name), style = Tokens.Label, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(row.now?.name ?: "No guide data", style = Tokens.Label, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (row.now != null) ProgressBar(GuideComposer.progress(row.now, now), Modifier.width(220.dp), fill = Tokens.Accent)
                    row.next?.let { Text("Next · ${timeOf(it.startDate)} · ${it.name}", style = Tokens.Caption, color = Tokens.Text3, maxLines = 1) }
                }
                Text(
                    row.now?.let { "${timeOf(it.startDate)} – ${timeOf(it.endDate)}" }.orEmpty(),
                    style = Tokens.Caption, color = Tokens.Text2,
                )
                Box(Modifier.size(28.dp).background(Color.White.copy(alpha = .12f), RoundedCornerShape(50)), contentAlignment = Alignment.Center) {
                    Text("▶", style = Tokens.Caption, color = Tokens.Text)
                }
            }
        }
    }
}
