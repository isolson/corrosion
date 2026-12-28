package io.github.isolson.corrosion.tv.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.tv.material3.Text
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.HomeTab
import io.github.isolson.corrosion.tv.domain.LETTERS
import io.github.isolson.corrosion.tv.domain.libraryQuery
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch

@Immutable
data class LibraryUi(
    val letter: String = "All",
    val items: List<Item> = emptyList(),
    val total: Int = Int.MAX_VALUE,
    val loading: Boolean = false,
    val failed: Boolean = false,
    val refreshing: Boolean = false,
    val refreshFailed: Boolean = false,
)

/** A–Z grid, paged 60 at a time with `StartIndex`. */
class LibraryViewModel(private val api: () -> CorrosionApi, private val type: String) : ViewModel() {
    val ui = MutableStateFlow(LibraryUi())
    private var job: Job? = null

    init { loadMore() }

    fun pick(letter: String) {
        job?.cancel()
        ui.value = LibraryUi(letter = letter)
        loadMore()
    }

    fun loadMore() {
        val u = ui.value
        if (!u.loading && u.items.size < u.total) fetch(u, refresh = false)
    }

    fun refresh() {
        val u = ui.value
        if (u.refreshing) return
        job?.cancel()
        fetch(u, refresh = true)
    }

    private fun fetch(u: LibraryUi, refresh: Boolean) {
        val start = if (refresh) 0 else u.items.size
        ui.value = u.copy(loading = true, refreshing = refresh, failed = false, refreshFailed = false)
        job = viewModelScope.launch {
            try {
                val page = api().items(*libraryQuery(type, u.letter, start).toTypedArray())
                val items = if (refresh) page.items else u.items + page.items
                ui.value = LibraryUi(u.letter, items, page.total)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                ui.value = u.copy(loading = false, refreshing = false, failed = true, refreshFailed = refresh)
            }
        }
    }
}

@Composable
fun LibraryScreen(nav: Nav, tab: HomeTab) {
    val vm: LibraryViewModel = viewModel(key = "library-$tab") { LibraryViewModel({ nav.graph.api }, tab.itemType) }
    val ui by vm.ui.collectAsStateWithLifecycle()
    Column(Modifier.fillMaxSize().padding(top = Tokens.SafeY)) {
        Text("All ${tab.title}", style = Tokens.DetailTitle, color = Tokens.Text, modifier = Modifier.padding(start = Tokens.SafeX))
        val first = initialFocus()
        LazyRow(
            contentPadding = PaddingValues(horizontal = Tokens.SafeX, vertical = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            items(LETTERS, key = { it }) { l ->
                Chip(
                    l, { vm.pick(l) },
                    if (l == "All") Modifier.focusRequester(first) else Modifier,
                    selected = l == ui.letter, focusKey = "letter-$l",
                )
            }
        }
        when {
            ui.failed -> ErrorRow(LIBRARY_ERROR, if (ui.refreshFailed) vm::refresh else vm::loadMore)
            !ui.loading && ui.items.isEmpty() && ui.total == 0 -> EmptyLine("Nothing here.")
        }
        TouchRefresh(ui.refreshing, vm::refresh) {
            LazyVerticalGrid(
                columns = GridCells.Adaptive(Tokens.PosterWidth),
                contentPadding = PaddingValues(horizontal = Tokens.SafeX, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(Tokens.RailGap),
                verticalArrangement = Arrangement.spacedBy(Tokens.RailGap),
            ) {
                itemsIndexed(ui.items, key = { _, it -> it.id }, contentType = { _, _ -> "poster" }) { i, item ->
                    // Fetch the next page when the user nears the end.
                    if (i >= ui.items.size - 12 && !ui.failed) LaunchedEffect(ui.items.size, ui.refreshing) { vm.loadMore() }
                    PosterCard(item, nav) { nav.open(item) }
                }
            }
        }
    }
}
