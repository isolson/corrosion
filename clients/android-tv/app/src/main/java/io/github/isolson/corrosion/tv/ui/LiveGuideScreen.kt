package io.github.isolson.corrosion.tv.ui

import androidx.compose.foundation.background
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
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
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
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import io.github.isolson.corrosion.tv.AppGraph
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.domain.GuideComposer
import io.github.isolson.corrosion.tv.domain.GuideRow
import io.github.isolson.corrosion.tv.domain.loadGuide
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

const val GUIDE_ERROR = "Couldn't refresh the guide."

@Immutable
data class GuideUi(
    val rows: List<GuideRow> = emptyList(),
    val now: Instant = Instant.now(),
    val loading: Boolean = true,
    val failed: Boolean = false,
)

class LiveGuideViewModel(private val graph: AppGraph) : ViewModel() {
    val ui = MutableStateFlow(GuideUi())

    /** Keeps stale rows on failure. */
    fun refresh() {
        viewModelScope.launch {
            val now = Instant.now()
            ui.value = try {
                GuideUi(loadGuide(graph.api, now), now = now, loading = false)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                ui.value.copy(loading = false, failed = true)
            }
        }
    }
}

private val clock = DateTimeFormatter.ofPattern("h:mm a")
fun timeOf(s: String?): String = GuideComposer.instant(s)?.atZone(ZoneId.systemDefault())?.format(clock).orEmpty()

@Composable
fun LiveGuideScreen(nav: Nav, session: Session) {
    val vm: LiveGuideViewModel = viewModel(key = "guide-${session.userId}") { LiveGuideViewModel(nav.graph) }
    val ui by vm.ui.collectAsState()
    val api = nav.graph.api
    // Refresh every 60 s while visible.
    LaunchedEffect(Unit) {
        while (true) {
            vm.refresh()
            delay(60_000)
        }
    }
    val compact = LocalConfiguration.current.screenWidthDp < 600
    val horizontalPad = if (compact) 16.dp else Tokens.SafeX
    Column(Modifier.fillMaxSize().padding(top = 70.dp)) {
        if (ui.failed) ErrorRow(GUIDE_ERROR, vm::refresh)
        when {
            ui.loading && ui.rows.isEmpty() -> Column(Modifier.padding(horizontal = horizontalPad), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                repeat(6) { Skeleton(Modifier.fillMaxWidth().height(58.dp)) }
            }
            !ui.loading && !ui.failed && ui.rows.isEmpty() ->
                EmptyLine(if (session.isAdmin) "No channels. Check the tuner on the server." else "No channels available.")
            else -> LazyColumn(contentPadding = PaddingValues(horizontal = horizontalPad, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                items(ui.rows, key = { it.channel.id }, contentType = { "channel" }) { row ->
                    ChannelRow(row, api, ui.now) { nav.push(Route.LivePlayer(row.channel.id)) }
                }
            }
        }
    }
}

@Composable
fun ChannelLogo(channel: Item, api: CorrosionApi, size: Int = 48) {
    val logoUrl = api.channelLogoUrl(channel, size * 3)
    val shape = RoundedCornerShape(8.dp)
    Box(
        Modifier
            .width((size * 1.25f).dp)
            .height(size.dp)
            .clip(shape)
            .background(Tokens.Glass, shape),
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
    Surface(
        onClick = onClick,
        modifier = Modifier.fillMaxWidth(),
        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(12.dp)),
        colors = ClickableSurfaceDefaults.colors(containerColor = Tokens.Glass, focusedContainerColor = Tokens.GlassStrong),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1.02f),
        border = ClickableSurfaceDefaults.border(focusedBorder = Tokens.FocusBorder),
    ) {
        if (compact) {
            Row(Modifier.padding(horizontal = 10.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                ChannelLogo(row.channel, api, 40)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        val number = row.channel.number.orEmpty()
                        if (number.isNotEmpty()) Text(number, style = Tokens.MonoCaption, color = Tokens.Text3)
                        Text(row.channel.name, style = Tokens.Label, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
                    Text(row.channel.name, style = Tokens.Label, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
