package io.github.isolson.corrosion.tv.ui

import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.ui.platform.LocalConfiguration
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import io.github.isolson.corrosion.tv.AppGraph
import io.github.isolson.corrosion.tv.LibrarySuggestions
import io.github.isolson.corrosion.tv.data.ApiException
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.domain.GenrePool
import io.github.isolson.corrosion.tv.domain.Home
import io.github.isolson.corrosion.tv.domain.HomeComposer
import io.github.isolson.corrosion.tv.domain.HomeTab
import io.github.isolson.corrosion.tv.domain.loadHome
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import java.time.LocalDate

@Immutable
sealed interface Load<out T> {
    data object Loading : Load<Nothing>
    data object Failed : Load<Nothing>
    @Immutable
    data class Ready<T>(val value: T) : Load<T>
}

private val HeroVerticalScrim = Brush.verticalGradient(
    0f to Color.Transparent,
    .32f to Tokens.Canvas.copy(alpha = .12f),
    .58f to Tokens.Canvas.copy(alpha = .55f),
    .82f to Tokens.Canvas.copy(alpha = .92f),
    1f to Tokens.Canvas,
)

private val HeroHorizontalScrim = Brush.horizontalGradient(
    0f to Tokens.Canvas.copy(alpha = .72f),
    .38f to Tokens.Canvas.copy(alpha = .35f),
    .7f to Color.Transparent,
)

const val LIBRARY_ERROR = "Couldn't load your library."

class HomeViewModel(private val graph: AppGraph, private val tab: HomeTab) : ViewModel() {
    val state = MutableStateFlow<Load<Home>>(Load.Loading)
    private val genrePool = GenrePool()
    val refreshing = MutableStateFlow(false)
    val refreshFailed = MutableStateFlow(false)

    private var libraryVersion = 0
    fun refreshAfterEdit(version: Int) {
        if (version == libraryVersion) return
        libraryVersion = version
        load()
    }

    init { load() }

    fun load() {
        if (refreshing.value) return
        val previous = state.value
        refreshing.value = true
        refreshFailed.value = false
        if (previous !is Load.Ready) state.value = Load.Loading
        viewModelScope.launch {
            try {
                val profile = graph.session ?: return@launch
                val home = loadHome(graph.api, tab, LocalDate.now(), genrePool)
                if (profile !== graph.session) return@launch
                if (!profile.liveOnly) {
                    val recent = home.shelves.firstOrNull { it.title == "Recently Added" }?.items.orEmpty()
                    LibrarySuggestions.replace(tab, home.upNext.asSequence() + recent.asSequence())
                }
                state.value = Load.Ready(home)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (e is ApiException && e.code == 401) LibrarySuggestions.clear()
                if (previous is Load.Ready) refreshFailed.value = true else state.value = Load.Failed
            } finally {
                refreshing.value = false
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(nav: Nav, tab: HomeTab, session: Session) {
    val vm: HomeViewModel = viewModel(key = "home-${session.userId}-$tab") { HomeViewModel(nav.graph, tab) }
    LaunchedEffect(nav.libraryVersion) { vm.refreshAfterEdit(nav.libraryVersion) }
    val state by vm.state.collectAsStateWithLifecycle()
    val api = nav.graph.api
    when (val s = state) {
        Load.Loading -> HomeSkeleton()
        Load.Failed -> Column(Modifier.padding(top = 90.dp)) { ErrorRow(LIBRARY_ERROR, vm::load) }
        is Load.Ready -> {
            val feed: @Composable () -> Unit = { HomeFeed(s.value, nav, tab, session, api) }
            if (touchLayout) {
                val refreshing by vm.refreshing.collectAsStateWithLifecycle()
                val failed by vm.refreshFailed.collectAsStateWithLifecycle()
                Column {
                    if (failed) ErrorRow(LIBRARY_ERROR, vm::load)
                    PullToRefreshBox(isRefreshing = refreshing, onRefresh = vm::load) { feed() }
                }
            } else feed()
        }
    }
}

@Composable
private fun HomeFeed(home: Home, nav: Nav, tab: HomeTab, session: Session, api: CorrosionApi) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 48.dp)) {
        if (home.hero.isNotEmpty()) {
            item("hero") { Hero(home.hero, api, onPlay = nav::play, onInfo = { nav.push(Route.Detail(it.id)) }, focusOnLoad = true) }
        } else {
            item("pad") { Spacer(Modifier.height(80.dp)) }
        }
        if (home.upNext.isNotEmpty()) {
            item("upnext") { Rail("Up Next", home.upNext) { UpNextCard(it, nav) { nav.play(it) } } }
        }
        if (home.shelves.isEmpty()) {
            item("empty") {
                EmptyLine(if (session.isAdmin) "No titles yet. Add a library on the server." else "No titles yet.")
            }
        }
        item("all") {
            Pill("All ${tab.title} A–Z", Icons.Filled.GridView, { nav.push(Route.Library(tab)) }, Modifier.padding(start = Tokens.SafeX, top = Tokens.SectionGap), focusKey = "all")
        }
        items(home.shelves, key = { "shelf-" + it.title }) { shelf ->
            Rail(shelf.title, shelf.items) { PosterCard(it, nav) { nav.open(it) } }
        }
    }
}

@Composable
private fun HomeSkeleton() {
    Column {
        Skeleton(Modifier.fillMaxWidth().height(380.dp))
        Row(Modifier.padding(start = Tokens.SafeX, top = Tokens.SectionGap), horizontalArrangement = Arrangement.spacedBy(Tokens.RailGap)) {
            repeat(3) { Skeleton(Modifier.width(Tokens.UpNextWidth).height(Tokens.UpNextWidth * 9 / 16)) }
        }
    }
}

/** Full-bleed hero: crossfading backdrop, bottom and side scrims, lockup, Play + More Info, pager dots. */
@Composable
fun Hero(items: List<Item>, api: CorrosionApi, onPlay: (Item) -> Unit, onInfo: (Item) -> Unit, focusOnLoad: Boolean = false) {
    // Initial focus on Play, unless Back is restoring focus elsewhere.
    val play = initialFocus(focusOnLoad)
    var index by remember(items) { mutableIntStateOf(0) }
    var focused by remember { mutableStateOf(false) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle, items, focused) {
        if (!focused && items.size > 1) lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (true) {
                delay(8_000)
                index = (index + 1) % items.size
            }
        }
    }
    val item = items[index % items.size]
    val height = if (touchLayout) (LocalConfiguration.current.screenHeightDp - 96).coerceIn(240, 380).dp else 380.dp
    Box(Modifier.fillMaxWidth().height(height).onFocusChanged { focused = it.hasFocus }) {
        Crossfade(item, animationSpec = tween(700), label = "hero") {
            ArtImage(api.backdrop(it), Modifier.fillMaxSize())
        }
        Box(Modifier.fillMaxSize().background(HeroVerticalScrim))
        Box(Modifier.fillMaxSize().background(HeroHorizontalScrim))
        Column(
            Modifier.align(Alignment.BottomStart).padding(start = Tokens.SafeX, end = 16.dp, bottom = 8.dp).widthIn(max = 440.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val logo = item.imageTags["Logo"]
            if (logo != null) {
                AsyncImage(
                    model = api.imageUrl(item.id, "Logo", logo, 600), contentDescription = item.name,
                    contentScale = ContentScale.Fit, alignment = Alignment.CenterStart,
                    modifier = Modifier.heightIn(max = 64.dp).widthIn(max = 320.dp),
                )
            } else {
                Text(item.name, style = Tokens.HeroTitle, color = Tokens.Text, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
            Text(HomeComposer.metaLine(item).uppercase(), style = Tokens.Meta, color = Tokens.Text2)
            item.overview?.let { Text(it, style = Tokens.Body, color = Tokens.Text2, maxLines = 3, overflow = TextOverflow.Ellipsis) }
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.padding(top = 4.dp)) {
                Pill("Play", Icons.Filled.PlayArrow, { onPlay(item) }, Modifier.focusRequester(play), primary = true, focusKey = "hero-play")
                Pill("More Info", Icons.Filled.Info, { onInfo(item) }, focusKey = "hero-info")
            }
            if (items.size > 1) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.padding(top = 4.dp)) {
                    items.indices.forEach { i ->
                        Box(
                            Modifier.size(6.dp).background(
                                if (i == index % items.size) Color.White else Color.White.copy(alpha = .35f), CircleShape,
                            ),
                        )
                    }
                }
            }
        }
    }
}
