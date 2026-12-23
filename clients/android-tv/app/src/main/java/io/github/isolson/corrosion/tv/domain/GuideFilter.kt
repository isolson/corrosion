package io.github.isolson.corrosion.tv.domain

import androidx.compose.runtime.Immutable
import io.github.isolson.corrosion.tv.data.Item

/** Category pills from the M3U `group-title` and the in-guide search. Same rules as the Apple `GuideComposer` and the web guide. */
object GuideFilter {
    /** The channel's M3U group: its first non-blank tag, trimmed. */
    fun primaryGroup(channel: Item): String? = channel.tags?.asSequence()?.map { it.trim() }?.firstOrNull { it.isNotEmpty() }

    private fun key(name: String) = name.lowercase()

    /**
     * Distinct groups in channel order, first spelling wins, compared without case.
     * Empty when fewer than two groups exist, so a flat playlist shows no pills.
     */
    fun groups(rows: List<GuideRow>): List<String> {
        val seen = HashSet<String>()
        val groups = ArrayList<String>()
        for (row in rows) {
            val group = primaryGroup(row.channel) ?: continue
            if (seen.add(key(group))) groups += group
        }
        return if (groups.size >= 2) groups else emptyList()
    }

    /** The current pill's spelling of [selection], or null (All) when that group no longer exists. */
    fun selectedGroup(selection: String?, groups: List<String>): String? {
        val wanted = key(selection ?: return null)
        return groups.firstOrNull { key(it) == wanted }
    }

    /** Rows in [group] (null for All) whose channel name, number, current or next programme contains [query]. */
    fun filter(rows: List<GuideRow>, group: String?, query: String): List<GuideRow> {
        val needle = query.trim()
        if (group == null && needle.isEmpty()) return rows
        val selected = group?.let(::key)
        return rows.filter { row ->
            if (selected != null && primaryGroup(row.channel)?.let(::key) != selected) return@filter false
            needle.isEmpty() || listOf(row.channel.name, row.channel.number, row.now?.name, row.next?.name)
                .any { it?.contains(needle, ignoreCase = true) == true }
        }
    }
}

/**
 * The guide's search field. It shows while it has focus ([open]) or holds a [term].
 * Back clears the term first, then closes the field.
 */
@Immutable
data class GuideSearch(val open: Boolean = false, val term: String = "") {
    val shown: Boolean get() = open || term.isNotEmpty()

    fun opened() = copy(open = true)

    fun typed(text: String) = copy(term = text)

    fun fieldFocusChanged(focused: Boolean) = copy(open = focused)

    /** The state after Back, or null when Back is not the search's to handle. */
    fun back(): GuideSearch? = when {
        term.isNotEmpty() -> copy(term = "")
        open -> copy(open = false)
        else -> null
    }

    /** Where Up from the grid's top row goes. */
    enum class Up { Field, Pill, OpenSearch }

    /**
     * Up from the top row: the shown search field, else the selected pill. Without pills there is
     * nothing to move up from, so it opens the search, which a remote whose Search key the
     * Assistant takes could not reach otherwise.
     */
    fun upFromTop(hasPills: Boolean): Up = when {
        shown -> Up.Field
        hasPills -> Up.Pill
        else -> Up.OpenSearch
    }

    companion object {
        /** Bring the selected channel (or first match) into view before its cell requests focus. */
        suspend fun returnRow(results: List<String>, focused: String?, bringIntoView: suspend (Int) -> Unit): String? {
            if (results.isEmpty()) return null
            val index = results.indexOf(focused).coerceAtLeast(0)
            bringIntoView(index)
            return results[index]
        }
    }
}
