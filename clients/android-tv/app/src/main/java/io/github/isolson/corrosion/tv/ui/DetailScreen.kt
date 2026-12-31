package io.github.isolson.corrosion.tv.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.ui.focus.focusRequester
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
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
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.HomeComposer
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

private val DetailVerticalScrim = Brush.verticalGradient(.3f to Color.Transparent, .75f to Tokens.Canvas.copy(alpha = .9f), 1f to Tokens.Canvas)
private val DetailHorizontalScrim = Brush.horizontalGradient(0f to Tokens.Canvas.copy(alpha = .8f), .5f to Tokens.Canvas.copy(alpha = .3f), .8f to Color.Transparent)

@Immutable
data class DetailData(
    val item: Item,
    val seasons: List<Item> = emptyList(),
    val episodes: List<Item> = emptyList(),
    val seasonId: String? = null,
    val similar: List<Item> = emptyList(),
) {
    /** Match episodes by `ParentId`/`SeasonId`, else by season number. Cached per immutable instance. */
    val seasonEpisodes: List<Item> by lazy(LazyThreadSafetyMode.NONE) {
        val season = seasons.firstOrNull { it.id == seasonId } ?: return@lazy episodes
        episodes.filter { it.seasonId == season.id || it.parentId == season.id }
            .ifEmpty { episodes.filter { it.parentIndexNumber == season.indexNumber } }
    }
}

class DetailViewModel(private val graph: AppGraph, private val id: String) : ViewModel() {
    val state = MutableStateFlow<Load<DetailData>>(Load.Loading)

    init { load() }

    fun load() {
        viewModelScope.launch {
            state.value = Load.Loading
            state.value = try {
                Load.Ready(fetch())
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Load.Failed
            }
        }
    }

    private suspend fun fetch(): DetailData = coroutineScope {
        val api = graph.api
        val itemDeferred = async { api.item(id) }
        val similar = async { runCatching { api.similar(id).items }.getOrDefault(emptyList()) }
        val item = itemDeferred.await()
        if (item.type == "Series") {
            val seasons = async { api.seasons(id).items }
            val episodes = async { api.episodes(id).items }
            val s = seasons.await()
            val eps = episodes.await()
            // Open on the season of the first unwatched episode.
            val first = eps.firstOrNull { !it.userData.played }
            val season = s.firstOrNull { it.id == first?.seasonId || it.id == first?.parentId } ?: s.firstOrNull()
            DetailData(item, s, eps, season?.id, similar.await())
        } else {
            DetailData(item, similar = similar.await())
        }
    }

    val refreshing = MutableStateFlow(false)
    private var refreshJob: kotlinx.coroutines.Job? = null

    /** Silent refetch after playback (Resume label, Watched state); keeps the screen on failure. */
    fun refreshQuiet(manual: Boolean = false) {
        if (state.value !is Load.Ready) return
        if (manual) refreshing.value = true
        if (refreshJob?.isActive == true) return
        refreshJob = viewModelScope.launch {
            try {
                val fresh = fetch()
                update { current ->
                    val selected = current.seasonId?.takeIf { id -> fresh.seasons.any { it.id == id } }
                    fresh.copy(seasonId = selected ?: fresh.seasonId)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // Keep the last good title, episodes and selection.
            } finally {
                refreshing.value = false
            }
        }
    }

    fun selectSeason(id: String) = update { it.copy(seasonId = id) }

    fun togglePlayed() = toggle { i, uid -> graph.api.setPlayed(uid, i.id, !i.userData.played); i.copy(userData = i.userData.copy(played = !i.userData.played)) }
    fun toggleFavorite() = toggle { i, uid -> graph.api.setFavorite(uid, i.id, !i.userData.isFavorite); i.copy(userData = i.userData.copy(isFavorite = !i.userData.isFavorite)) }

    private fun update(f: (DetailData) -> DetailData) =
        state.update { (it as? Load.Ready)?.let { r -> Load.Ready(f(r.value)) } ?: it }

    private fun toggle(op: suspend (Item, String) -> Item) {
        val d = (state.value as? Load.Ready)?.value ?: return
        val uid = graph.session?.userId ?: return
        refreshJob?.cancel()
        viewModelScope.launch {
            runCatching { op(d.item, uid) }.onSuccess { i -> update { it.copy(item = i) } }
        }
    }
}

@Composable
fun DetailScreen(nav: Nav, id: String) {
    val vm: DetailViewModel = viewModel(key = "detail-$id") { DetailViewModel(nav.graph, id) }
    val state by vm.state.collectAsStateWithLifecycle()
    val api = nav.graph.api
    // Runs again each time this entry returns to the top (e.g. back from the player).
    LaunchedEffect(nav.libraryVersion) { vm.refreshQuiet() }
    val play = initialFocus(state is Load.Ready)
    when (val s = state) {
        Load.Loading -> Column {
            Skeleton(Modifier.fillMaxWidth().height(320.dp))
        }
        Load.Failed -> Column(Modifier.padding(top = 60.dp)) { ErrorRow(LIBRARY_ERROR, vm::load) }
        is Load.Ready -> {
            val d = s.value
            val item = d.item
            val refreshing by vm.refreshing.collectAsStateWithLifecycle()
            TouchRefresh(refreshing, { vm.refreshQuiet(manual = true) }) {
                LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 48.dp)) {
                    item("hero") {
                        Box(Modifier.fillMaxWidth().height(340.dp)) {
                            ArtImage(api.backdrop(item), Modifier.fillMaxSize())
                            Box(Modifier.fillMaxSize().background(DetailVerticalScrim))
                            Box(Modifier.fillMaxSize().background(DetailHorizontalScrim))
                            Column(
                                Modifier.align(Alignment.BottomStart).padding(start = Tokens.SafeX, end = 16.dp, bottom = 8.dp).widthIn(max = 520.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                val logo = item.imageTags["Logo"]
                                if (logo != null) {
                                    AsyncImage(
                                        api.imageUrl(item.id, "Logo", logo, 600), item.name, contentScale = ContentScale.Fit,
                                        alignment = Alignment.CenterStart, modifier = Modifier.heightIn(max = 60.dp).widthIn(max = 300.dp),
                                    )
                                } else {
                                    Text(item.name, style = Tokens.DetailTitle, color = Tokens.Text, maxLines = 2)
                                }
                                val extra = if (item.type == "Series" && d.seasons.isNotEmpty()) "${d.seasons.size} Seasons" else null
                                Text(listOfNotNull(HomeComposer.metaLine(item), extra).joinToString(" · ").uppercase(), style = Tokens.Meta, color = Tokens.Text2)
                                item.overview?.let { Text(it, style = Tokens.Body, color = Tokens.Text2, maxLines = 4, overflow = TextOverflow.Ellipsis) }
                                Row(
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                    modifier = Modifier.padding(top = 4.dp).horizontalScroll(rememberScrollState()),
                                ) {
                                    Pill(if (item.progress > 0f) "Resume" else "Play", Icons.Filled.PlayArrow, { nav.play(item) }, Modifier.focusRequester(play), primary = true, focusKey = "play")
                                    if (item.progress > 0f && item.type != "Series") {
                                        Pill("Start over", Icons.Filled.Replay, { nav.push(Route.Player(item, startOver = true)) }, focusKey = "restart")
                                    }
                                    Pill(if (item.userData.played) "Watched" else "Mark as Watched", Icons.Filled.Check, vm::togglePlayed, focusKey = "played")
                                    Pill("Favorite", if (item.userData.isFavorite) Icons.Filled.Favorite else Icons.Outlined.FavoriteBorder, vm::toggleFavorite, focusKey = "favorite")
                                }
                            }
                        }
                    }
                    if (item.type == "Series") {
                        item("seasons") {
                            LazyRow(
                                contentPadding = PaddingValues(horizontal = Tokens.SafeX, vertical = 16.dp),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                items(d.seasons, key = { it.id }) { season ->
                                    Chip(season.name, { vm.selectSeason(season.id) }, selected = season.id == d.seasonId)
                                }
                            }
                        }
                        val eps = d.seasonEpisodes
                        if (eps.isEmpty()) item("noeps") { EmptyLine("No episodes in this season.") }
                        items(eps, key = { "ep-" + it.id }) { ep -> EpisodeRow(ep, nav) }
                    }
                    if (d.similar.isNotEmpty()) {
                        // The open movie sits in its place within its set; selecting it stays here.
                        item("similar") {
                            Rail("You Might Also Like", d.similar) {
                                PosterCard(it, nav) { if (it.id != d.item.id) nav.open(it) }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun EpisodeRow(ep: Item, nav: Nav) {
    val compact = LocalConfiguration.current.screenWidthDp < 500
    MediaRow(
        onClick = { nav.play(ep) },
        title = nav to ep,
        modifier = Modifier.padding(horizontal = if (compact) 16.dp else Tokens.SafeX, vertical = 6.dp).fillMaxWidth().rememberFocus(ep.id),
        background = Color.Transparent,
        focused = Tokens.Glass,
    ) {
        Row(Modifier.padding(8.dp), horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.width(if (compact) 120.dp else 176.dp).aspectRatio(16f / 9f)) {
                ArtImage(nav.graph.api.landscape(ep, 400), Modifier.fillMaxSize(), fallback = ep.name)
                if (ep.progress > 0f) ProgressBar(ep.progress, Modifier.align(Alignment.BottomStart))
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    listOfNotNull(ep.indexNumber?.let { "E$it" }, ep.name).joinToString(" · ") + if (ep.userData.played) "  ✓" else "",
                    style = Tokens.Label, color = Tokens.Text,
                )
                Text(HomeComposer.runtime(ep.runTimeTicks), style = Tokens.Caption, color = Tokens.Text3)
                ep.overview?.let { Text(it, style = Tokens.Body, color = Tokens.Text2, maxLines = 2, overflow = TextOverflow.Ellipsis) }
            }
        }
    }
}
