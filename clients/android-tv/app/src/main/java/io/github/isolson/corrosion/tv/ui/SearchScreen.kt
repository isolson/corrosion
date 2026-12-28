package io.github.isolson.corrosion.tv.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import io.github.isolson.corrosion.tv.domain.DeepLink
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Immutable
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import io.github.isolson.corrosion.tv.AppGraph
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.Shelf
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

@Immutable
data class SearchUi(val query: String = "", val groups: List<Shelf> = emptyList(), val searched: Boolean = false, val failed: Boolean = false)

/** Group hints: Top Result, Movies, TV Shows, Episodes, Live TV. */
fun groupHints(hints: List<Item>): List<Shelf> = buildList {
    if (hints.isEmpty()) return@buildList
    add(Shelf("Top Result", hints.take(1)))
    val rest = hints.drop(1)
    for ((title, type) in listOf("Movies" to "Movie", "TV Shows" to "Series", "Episodes" to "Episode", "Live TV" to "TvChannel")) {
        rest.filter { it.type == type }.takeIf { it.isNotEmpty() }?.let { add(Shelf(title, it)) }
    }
}

@OptIn(FlowPreview::class)
class SearchViewModel(private val graph: AppGraph) : ViewModel() {
    val ui = MutableStateFlow(SearchUi())
    private val query = MutableStateFlow("" to 0)

    init {
        // Debounce 180 ms; collectLatest cancels a stale request, so out-of-order replies are dropped.
        viewModelScope.launch {
            query.debounce(180).distinctUntilChanged().collectLatest { (q, _) ->
                if (q.isBlank()) {
                    ui.value = ui.value.copy(groups = emptyList(), searched = false, failed = false)
                    return@collectLatest
                }
                try {
                    val hints = graph.api.search(q.trim())
                    ui.value = ui.value.copy(groups = groupHints(hints), searched = true, failed = false)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    ui.value = ui.value.copy(failed = true)
                }
            }
        }
    }

    fun setQuery(q: String) {
        ui.value = ui.value.copy(query = q)
        query.value = q to query.value.second
    }

    fun retry() {
        query.value = query.value.copy(second = query.value.second + 1)
    }
}

@Composable
fun SearchScreen(nav: Nav) {
    val vm: SearchViewModel = viewModel(key = "search") { SearchViewModel(nav.graph) }
    val link = nav.pendingLink as? DeepLink.Search
    LaunchedEffect(link) {
        if (link != null) {
            vm.setQuery(link.query)
            nav.consume(link)
        }
    }
    val ui by vm.ui.collectAsStateWithLifecycle()
    val api = nav.graph.api
    Column(Modifier.fillMaxSize().padding(top = if (touchLayout) 16.dp else 80.dp)) {
        GlassField(
            ui.query, vm::setQuery, "Movies, shows, episodes, channels",
            modifier = Modifier.padding(start = Tokens.SafeX, end = 16.dp).focusRequester(initialFocus()), width = 480.dp,
        )
        when {
            ui.query.isBlank() -> EmptyLine("Search for movies, shows, episodes and Live TV channels.")
            ui.failed -> ErrorRow("Couldn't search right now.", vm::retry)
            ui.searched && ui.groups.isEmpty() -> EmptyLine("Nothing matches.")
        }
        LazyColumn(contentPadding = PaddingValues(bottom = 48.dp)) {
            items(ui.groups, key = { it.title }) { g ->
                Rail(g.title, g.items) { item ->
                    when (item.type) {
                        "Movie", "Series" -> PosterCard(item, api) { nav.open(item) }
                        else -> UpNextCard(item, api) { nav.open(item) }
                    }
                }
            }
        }
    }
}
