package io.github.isolson.corrosion.tv.ui

import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable

/** TV keeps the original scroll and focus hierarchy. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TouchRefresh(refreshing: Boolean, refresh: () -> Unit, content: @Composable () -> Unit) {
    if (touchLayout) {
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = refresh) { content() }
    } else content()
}
