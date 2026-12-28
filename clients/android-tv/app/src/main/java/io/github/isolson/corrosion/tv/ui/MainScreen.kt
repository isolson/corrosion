package io.github.isolson.corrosion.tv.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Tab
import androidx.tv.material3.TabDefaults
import androidx.tv.material3.TabRow
import androidx.tv.material3.TabRowDefaults
import androidx.tv.material3.Icon
import androidx.tv.material3.Text
import androidx.compose.ui.graphics.vector.ImageVector
import io.github.isolson.corrosion.tv.R
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.domain.DeepLink
import io.github.isolson.corrosion.tv.domain.HomeTab
import kotlinx.coroutines.flow.MutableSharedFlow

private enum class TopTab(val label: String, val icon: ImageVector) {
    Movies("Movies", Icons.Filled.Movie),
    Shows("Shows", Icons.Filled.Tv),
    Live("Live TV", Icons.Filled.LiveTv),
    Search("Search", Icons.Filled.Search),
    Settings("Settings", Icons.Filled.Settings),
}

/** Floating glass pill nav over full-bleed content. Only activation changes tabs. */
@Composable
fun MainScreen(nav: Nav, session: Session) {
    val tabs = TopTab.entries.filter {
        when (it) {
            TopTab.Movies, TopTab.Shows -> !session.liveOnly
            TopTab.Live -> session.liveTv
            TopTab.Search -> !session.liveOnly || session.liveTv
            TopTab.Settings -> true
        }
    }
    var selected by rememberSaveable(session.liveOnly, session.liveTv) { mutableIntStateOf(0) }
    val destination = nav.pendingLink
    LaunchedEffect(destination) {
        if (destination == null) return@LaunchedEffect
        val target = when (destination) {
            DeepLink.Section.Live -> TopTab.Live
            DeepLink.Section.Shows -> TopTab.Shows
            DeepLink.Section.Settings -> TopTab.Settings
            is DeepLink.Search -> TopTab.Search
            else -> TopTab.Movies
        }
        selected = tabs.indexOf(target).coerceAtLeast(0)
        if (destination !is DeepLink.Search) nav.consume(destination)
    }
    val tab = tabs[selected.coerceIn(0, tabs.lastIndex)]
    // The remote's Search key and `/` open the guide's own search while Live TV shows. A focused text
    // field consumes `/` first, so this bubbling handler only sees it when nobody is typing.
    val liveSearch = remember { MutableSharedFlow<Unit>(extraBufferCapacity = 1) }
    Box(
        Modifier.fillMaxSize().onKeyEvent { e ->
            if (tab != TopTab.Live || liveSearch.subscriptionCount.value == 0 || !isGuideSearchKey(e.nativeKeyEvent)) return@onKeyEvent false
            if (e.type == KeyEventType.KeyDown) liveSearch.tryEmit(Unit)
            true
        },
    ) {
        val content: @Composable () -> Unit = {
            when (tab) {
                TopTab.Movies -> HomeScreen(nav, HomeTab.Movies, session)
                TopTab.Shows -> HomeScreen(nav, HomeTab.Shows, session)
                TopTab.Live -> LiveGuideScreen(nav, session, liveSearch)
                TopTab.Search -> SearchScreen(nav)
                TopTab.Settings -> SettingsScreen(nav, session)
            }
        }
        if (touchLayout) {
            TouchNavigation(tabs, tab, { selected = tabs.indexOf(it) }, content)
            return@Box
        }
        content()
        val compact = LocalConfiguration.current.screenWidthDp < 680
        Row(
            Modifier.fillMaxWidth().padding(top = 14.dp, start = if (compact) 12.dp else Tokens.SafeX, end = if (compact) 12.dp else Tokens.SafeX),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Image(painterResource(R.drawable.corrosion_mark), null, Modifier.size(22.dp))
            if (!compact) {
                Spacer(Modifier.width(8.dp))
                Text("Corrosion", style = Tokens.Label, color = Tokens.Text)
                Spacer(Modifier.weight(1f))
            } else {
                Spacer(Modifier.width(10.dp))
            }
            // TabRow owns horizontal scrolling and needs a finite viewport.
            Box(if (compact) Modifier.weight(1f) else Modifier) {
                TabRow(
                    selectedTabIndex = selected,
                    modifier = Modifier.background(Tokens.Glass, RoundedCornerShape(50)).padding(4.dp),
                    containerColor = Color.Transparent,
                    indicator = { positions, focused ->
                        positions.getOrNull(selected)?.let {
                            TabRowDefaults.PillIndicator(
                                currentTabPosition = it, doesTabRowHaveFocus = focused,
                                activeColor = Color.White, inactiveColor = Color.White.copy(alpha = .85f),
                            )
                        }
                    },
                ) {
                    tabs.forEachIndexed { i, t ->
                        Tab(
                            selected = i == selected,
                            // Select on click: passing over tabs must not load screens or start the guide poll.
                            onFocus = {},
                            onClick = { selected = i },
                            colors = TabDefaults.pillIndicatorTabColors(
                                contentColor = Tokens.Text2, selectedContentColor = Tokens.Ink,
                                focusedContentColor = Tokens.Ink, focusedSelectedContentColor = Tokens.Ink,
                            ),
                        ) {
                            Icon(t.icon, contentDescription = null, modifier = Modifier.padding(start = 12.dp).size(14.dp))
                            Text(t.label, style = Tokens.Label, modifier = Modifier.padding(start = 6.dp, end = 14.dp, top = 6.dp, bottom = 6.dp))
                        }
                    }
                }
            }
            if (!compact) {
                Spacer(Modifier.weight(1f))
                Spacer(Modifier.width(96.dp))
            }
        }
    }
}

@Composable
private fun TouchNavigation(
    tabs: List<TopTab>,
    current: TopTab,
    select: (TopTab) -> Unit,
    content: @Composable () -> Unit,
) {
    val config = LocalConfiguration.current
    // The root already consumes safe drawing and IME insets.
    val noInsets = WindowInsets(0, 0, 0, 0)
    if (config.screenWidthDp >= 600 && config.screenHeightDp >= 360) {
        Row(Modifier.fillMaxSize()) {
            NavigationRail(windowInsets = noInsets, containerColor = Tokens.Surface) {
                tabs.forEach { tab ->
                    NavigationRailItem(
                        selected = current == tab, onClick = { select(tab) },
                        icon = { androidx.compose.material3.Icon(tab.icon, null) },
                        label = { androidx.compose.material3.Text(tab.label, maxLines = 1) },
                    )
                }
            }
            Box(Modifier.weight(1f)) { content() }
        }
    } else {
        Column(Modifier.fillMaxSize()) {
            Box(Modifier.weight(1f)) { content() }
            NavigationBar(windowInsets = noInsets, containerColor = Tokens.Surface) {
                tabs.forEach { tab ->
                    NavigationBarItem(
                        selected = current == tab, onClick = { select(tab) },
                        icon = { androidx.compose.material3.Icon(tab.icon, null) },
                        label = { androidx.compose.material3.Text(tab.label, maxLines = 1) },
                    )
                }
            }
        }
    }
}
