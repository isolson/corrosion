package io.github.isolson.corrosion.tv.domain

import io.github.isolson.corrosion.tv.data.Session
import java.net.URI
import java.net.URLDecoder

/** Only local destinations. A link never supplies the server, credentials or a stream URI. */
sealed interface DeepLink {
    enum class Section : DeepLink { Movies, Shows, Live, Settings }
    data class Search(val query: String = "") : DeepLink
    data class Detail(val id: String) : DeepLink
    data class Play(val id: String, val ticks: Long? = null) : DeepLink
    data class Tune(val id: String) : DeepLink

    fun allowed(session: Session): Boolean = when (this) {
        Section.Live, is Tune -> session.liveTv
        Section.Movies, Section.Shows, is Detail, is Play -> !session.liveOnly
        is Search -> !session.liveOnly || session.liveTv
        Section.Settings -> true
    }

    companion object {
        private val itemId = Regex("[A-Za-z0-9_-]{1,128}")

        fun parse(value: String?): DeepLink? {
            if (value == null || value.length > 2048) return null
            val uri = runCatching { URI(value) }.getOrNull() ?: return null
            if (!uri.scheme.equals("corrosion", true) || uri.host == null || uri.rawAuthority != uri.host ||
                uri.rawFragment != null
            ) return null
            val path = uri.rawPath.removePrefix("/")
            val id = path.takeIf(itemId::matches)
            val query = uri.rawQuery
            val host = uri.host.lowercase()
            if (query != null && host != "search" && host != "play") return null
            return when (host) {
                "movies" -> Section.Movies.takeIf { path.isEmpty() }
                "shows" -> Section.Shows.takeIf { path.isEmpty() }
                "settings" -> Section.Settings.takeIf { path.isEmpty() }
                "live" -> if (path.isEmpty()) Section.Live else id?.let(::Tune)
                "tune" -> id?.let(::Tune)
                "item" -> id?.let(::Detail)
                "play" -> {
                    if (id == null) return null
                    if (query == null) return Play(id)
                    if (!query.startsWith("ticks=")) return null
                    val ticks = query.substringAfter('=').toLongOrNull() ?: return null
                    Play(id, ticks).takeIf { ticks > 0 }
                }
                "search" -> {
                    if (path.isNotEmpty()) return null
                    if (query == null) return Search()
                    if (!query.startsWith("q=") || '&' in query) return null
                    val term = runCatching { URLDecoder.decode(query.substringAfter('='), "UTF-8") }.getOrNull() ?: return null
                    Search(term.trim()).takeIf { term.length <= 256 && term.none(Char::isISOControl) }
                }
                else -> null
            }
        }
    }
}
