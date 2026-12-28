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
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.domain.DevicePosture
import io.github.isolson.corrosion.tv.domain.LiveTune
import io.github.isolson.corrosion.tv.domain.LocalDevicePosture
import io.github.isolson.corrosion.tv.domain.playableFor
import kotlinx.coroutines.launch

@Immutable
sealed interface Route {
    data object Main : Route
    data class Detail(val id: String) : Route
    data class Player(val item: Item, val startOver: Boolean = false) : Route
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
    val top: Route get() = stack.last().route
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
fun CorrosionRoot(graph: AppGraph) {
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
                    CompositionLocalProvider(LocalViewModelStoreOwner provides entry, LocalFocusMemory provides entry.focus) {
                        key(entry) {
                            remember { entry.focus.restore = entry.focus.key }
                            holder.SaveableStateProvider(entry.id) {
                                when (val r = entry.route) {
                                    Route.Main -> Box(insets) { MainScreen(nav, s) }
                                    is Route.Detail -> Box(insets) { DetailScreen(nav, r.id) }
                                    is Route.Player -> PlayerScreen(nav, r.item, r.startOver)
                                    is Route.LivePlayer -> LivePlayerScreen(nav, r.channelId, r.handed)
                                    is Route.Library -> Box(insets) { LibraryScreen(nav, r.tab) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
