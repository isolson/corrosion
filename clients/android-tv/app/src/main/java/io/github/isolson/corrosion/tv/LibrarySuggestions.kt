package io.github.isolson.corrosion.tv

import android.app.SearchManager
import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.DeepLink
import io.github.isolson.corrosion.tv.domain.HomeTab

internal data class Suggestion(val title: String, val year: Int?, val durationMs: Long, val destination: String)

/** A system search can start a cold process. Never start a session or fetch anything for it. */
internal object LibrarySuggestions {
    @Volatile private var titles = emptyMap<HomeTab, List<Suggestion>>()

    fun clear() { titles = emptyMap() }

    fun replace(tab: HomeTab, items: Sequence<Item>) {
        val batch = items.filter { (it.type == "Movie" || it.type == "Episode" || it.type == "Series") && it.name.isNotBlank() }
            .distinctBy(Item::id)
            .mapNotNull { item ->
                val destination = "corrosion://item/${item.id}"
                if (DeepLink.parse(destination) !is DeepLink.Detail) return@mapNotNull null
                val title = listOfNotNull(item.seriesName, item.name).filter(String::isNotBlank).joinToString(" · ")
                Suggestion(title.take(256), item.productionYear, item.runTimeTicks.coerceAtLeast(0) / 10_000, destination)
            }
            .take(20).toList()
        titles = titles + (tab to batch)
    }

    fun matches(query: String): List<Suggestion> {
        if (query.length !in 1..256 || query.isBlank() || query.any(Char::isISOControl)) return emptyList()
        val term = query.trim()
        return titles.values.asSequence().flatten().filter { it.title.contains(term, ignoreCase = true) }
            .distinctBy { it.destination }.take(8).toList()
    }
}

class SuggestionProvider : ContentProvider() {
    override fun onCreate() = true
    override fun getType(uri: Uri) = SearchManager.SUGGEST_MIME_TYPE

    override fun query(
        uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?,
    ): Cursor {
        val result = MatrixCursor(arrayOf("_id", SearchManager.SUGGEST_COLUMN_TEXT_1,
            SearchManager.SUGGEST_COLUMN_PRODUCTION_YEAR, SearchManager.SUGGEST_COLUMN_DURATION,
            SearchManager.SUGGEST_COLUMN_INTENT_DATA))
        val path = uri.pathSegments
        if (path.firstOrNull() != SearchManager.SUGGEST_URI_PATH_QUERY || path.size > 2) return result
        val term = selectionArgs?.singleOrNull() ?: path.getOrNull(1) ?: return result
        LibrarySuggestions.matches(term).forEachIndexed { index, entry ->
            result.addRow(arrayOf(index, entry.title, entry.year, entry.durationMs, entry.destination))
        }
        return result
    }

    override fun insert(uri: Uri, values: ContentValues?): Nothing = throw UnsupportedOperationException()
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Nothing =
        throw UnsupportedOperationException()
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Nothing =
        throw UnsupportedOperationException()
}
