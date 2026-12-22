package io.github.isolson.corrosion.tv.domain

/** Letters of the A–Z jump row. `#` is everything that sorts before "A". */
val LETTERS = listOf("All", "#") + ('A'..'Z').map { it.toString() }

const val LIBRARY_PAGE = 60

/** `/Items` query for one page of the A–Z library grid. */
fun libraryQuery(type: String, letter: String, start: Int): List<Pair<String, String>> = buildList {
    add("Recursive" to "true")
    add("IncludeItemTypes" to type)
    add("SortBy" to "SortName")
    add("SortOrder" to "Ascending")
    add("StartIndex" to "$start")
    add("Limit" to "$LIBRARY_PAGE")
    when (letter) {
        "All" -> Unit
        "#" -> add("NameLessThan" to "A")
        else -> add("NameStartsWith" to letter)
    }
}
