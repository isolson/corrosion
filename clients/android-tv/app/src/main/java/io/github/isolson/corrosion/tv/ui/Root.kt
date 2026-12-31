package io.github.isolson.corrosion.tv.ui

import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.key
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.staticCompositionLocalOf
import io.github.isolson.corrosion.tv.domain.HomeTab
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import io.github.isolson.corrosion.tv.AppGraph
import io.github.isolson.corrosion.tv.R
import io.github.isolson.corrosion.tv.updateShortcuts
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.domain.DevicePosture
import io.github.isolson.corrosion.tv.domain.LiveTune
import io.github.isolson.corrosion.tv.domain.LocalDevicePosture
import io.github.isolson.corrosion.tv.domain.playableFor
import io.github.isolson.corrosion.tv.domain.DeepLink
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

@Immutable
sealed interface Route {
    data object Main : Route
    data class Detail(val id: String) : Route
    data class Player(val item: Item, val startOver: Boolean = false, val ticks: Long? = null, val autoAdvanced: Boolean = false) : Route
    /** [handed] is the guide preview's open stream for this channel, adopted without a second tune. */
    data class LivePlayer(val channelId: String, val handed: LiveTune? = null) : Route
    data class Library(val tab: HomeTab) : Route
}

/** Last focused element per back-stack entry, so Back lands where the user left. */
class FocusMemory {
    var key: String? = null
    /** Set when the entry returns to the top; the matching element claims focus once. */
    var restore: String? = null
}

val LocalFocusMemory = staticCompositionLocalOf { FocusMemory() }

/** A back-stack entry owns its ViewModels; popping it clears them (closing leases, stopping polls). */
class Entry(val route: Route) : ViewModelStoreOwner {
    override val viewModelStore = ViewModelStore()
    val id: String = java.util.UUID.randomUUID().toString()
    val focus = FocusMemory()
    var actions by mutableStateOf<Item?>(null)
    var libraryVersion by mutableStateOf(0)
    var pendingLink by mutableStateOf<DeepLink?>(null)
}

/** Back stack plus the few app-wide actions screens need. */
@Stable
class Nav(
    val graph: AppGraph,
    private val stack: SnapshotStateList<Entry>,
    private val toast: (String) -> Unit,
    private val onSignOut: () -> Unit,
    private val onPop: (Entry) -> Unit,
) {
    val mainOwner: ViewModelStoreOwner get() = stack.first()
    val top: Route get() = stack.last().route
    val libraryVersion get() = stack.last().libraryVersion
    fun showActions(item: Item) { stack.last().actions = item }
    val pendingLink get() = stack.last().pendingLink
    fun consume(link: DeepLink) {
        if (pendingLink == link) stack.last().pendingLink = null
    }
    fun push(r: Route) { stack.add(Entry(r)) }
    fun back() { if (stack.size > 1) drop(stack.removeAt(stack.lastIndex)) }
    fun replace(r: Route) {
        val old = stack[stack.lastIndex]
        stack[stack.lastIndex] = Entry(r)
        drop(old)
    }
    private fun drop(e: Entry) {
        e.viewModelStore.clear()
        onPop(e)
    }
    fun toast(msg: String) = toast.invoke(msg)
    fun signOut() {
        graph.auth.signOut()
        graph.session = null
        stack.forEach(::drop)
        stack.clear(); stack.add(Entry(Route.Main))
        onSignOut()
    }

    suspend fun follow(link: DeepLink, session: Session) {
        if (session !== graph.session || !link.allowed(session)) return
        val source = stack.last()
        source.actions = null
        val route = when (link) {
            is DeepLink.Detail -> Route.Detail(link.id)
            is DeepLink.Tune -> {
                if (top is Route.LivePlayer) {
                    // Reuse the player's serialized close-before-tune path.
                    source.pendingLink = link
                    return
                }
                Route.LivePlayer(link.id)
            }
            is DeepLink.Play -> {
                val api = graph.api
                val item = try {
                    api.playableFor(api.item(link.id))
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    null
                }
                if (stack.last() !== source || session !== graph.session) return
                if (item == null || item.type !in listOf("Movie", "Episode", "Video")) {
                    toast("This title is unavailable.")
                    return
                }
                Route.Player(item, ticks = link.ticks?.takeIf {
                    item.id == link.id && (item.runTimeTicks <= 0 || it < item.runTimeTicks)
                })
            }
            is DeepLink.Section, is DeepLink.Search -> Route.Main
        }
        if (top == route && route !is Route.Main) return
        while (stack.size > 1) back()
        if (route == Route.Main) stack.last().pendingLink = link else push(route)
    }

    /** Posters and search hits: channels tune, everything else opens its detail screen. */
    fun open(item: Item) = when (item.type) {
        "TvChannel" -> push(Route.LivePlayer(item.id))
        "Episode" -> play(item)
        else -> push(Route.Detail(item.id))
    }

    /** Plays at once; a series resolves to its Resume, Next Up or first episode. */
    fun play(item: Item) {
        if (item.type != "Series") return push(Route.Player(item))
        graph.appScope.launch {
            runCatching { graph.api.playableFor(item) }
                .onSuccess { ep -> if (ep != null) push(Route.Player(ep)) else toast("No episodes yet.") }
                .onFailure { toast("Couldn't load your library.") }
        }
    }
}

@Composable
fun CorrosionRoot(graph: AppGraph, links: Flow<DeepLink>) {
    CorrosionTheme {
        val context = LocalContext.current
        var launching by remember { mutableStateOf(true) }
        var session by remember { mutableStateOf<Session?>(null) }
        val stack = remember { mutableStateListOf(Entry(Route.Main)) }
        // Per-entry saveable state: Back restores the tab, scroll positions and rail offsets.
        DisposableEffect(stack) {
            onDispose { stack.forEach { it.viewModelStore.clear() } }
        }
        val holder = rememberSaveableStateHolder()
        val nav = remember {
            Nav(
                graph, stack, { Toast.makeText(context, it, Toast.LENGTH_SHORT).show() },
                onSignOut = { session = null },
                onPop = { holder.removeState(it.id) },
            )
        }
        LaunchedEffect(Unit) {
            session = graph.auth.validate()
            graph.session = session
            launching = false
        }
        val touch = touchLayout
        LaunchedEffect(launching, session, touch) {
            if (!launching && touch) updateShortcuts(context.applicationContext, session)
        }
        val lifecycle = LocalLifecycleOwner.current.lifecycle
        LaunchedEffect(launching, session, touch, lifecycle) {
            if (!launching) lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
                if (touch) graph.widgets.refresh(session)
                else if (session != null) graph.tvHome?.refresh(session)
            }
        }
        LaunchedEffect(launching, session, links, lifecycle) {
            if (launching) return@LaunchedEffect
            lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
                links.collectLatest { link -> session?.let { nav.follow(link, it) } }
            }
        }
        // Touch postures draw edge-to-edge: keep app screens clear of system bars, cutouts, and the IME.
        // Players inset their own controls. TV (Normal) keeps its overscan padding only.
        val insets = if (LocalDevicePosture.current is DevicePosture.Normal) Modifier else Modifier.safeDrawingPadding()
        Box(Modifier.fillMaxSize().background(Tokens.Canvas)) {
            val s = session
            when {
                launching -> Image(
                    painterResource(R.drawable.corrosion_mark), null,
                    Modifier.size(96.dp).align(Alignment.Center),
                )
                s == null -> {
                    val owner = remember { Entry(Route.Main) }
                    DisposableEffect(owner) { onDispose { owner.viewModelStore.clear() } }
                    CompositionLocalProvider(LocalViewModelStoreOwner provides owner) {
                        Box(insets) {
                            SignInScreen(graph) {
                                graph.session = it
                                graph.history.remember(it.server, it.userName)
                                session = it
                            }
                        }
                    }
                }
                else -> {
                    BackHandler(stack.size > 1) { nav.back() }
                    val entry = stack.last()
                    val focus = remember(entry) { entry.focus.apply { restore = key } }
                    CompositionLocalProvider(LocalViewModelStoreOwner provides entry, LocalFocusMemory provides focus) {
                        key(entry) {
                            holder.SaveableStateProvider(entry.id) {
                                when (val r = entry.route) {
                                    Route.Main -> Box(insets) { MainScreen(nav, s) }
                                    is Route.Detail -> Box(insets) { DetailScreen(nav, r.id) }
                                    is Route.Player -> PlayerScreen(nav, r.item, r.startOver, r.ticks, r.autoAdvanced)
                                    is Route.LivePlayer -> LivePlayerScreen(nav, r.channelId, r.handed)
                                    is Route.Library -> Box(insets) { LibraryScreen(nav, r.tab) }
                                }
                                entry.actions?.let { TitleActions(nav, entry, it) }
                            }
                        }
                    }
                }
            }
            if (touch && !launching) {
                val route = stack.lastOrNull()?.route
                NetworkNotice(
                    playing = route is Route.Player || route is Route.LivePlayer,
                    modifier = Modifier.align(Alignment.TopCenter).safeDrawingPadding(),
                )
            }
        }
    }
}
