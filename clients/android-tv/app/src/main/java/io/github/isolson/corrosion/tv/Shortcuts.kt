package io.github.isolson.corrosion.tv

import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.drawable.Icon
import android.net.Uri
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.domain.DeepLink
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private data class Shortcut(val id: String, val label: Int, val icon: Int)

private val shortcuts = listOf(
    Shortcut("search", R.string.shortcut_search, android.R.drawable.ic_menu_search),
    Shortcut("live", R.string.shortcut_live, android.R.drawable.ic_media_play),
    Shortcut("movies", R.string.shortcut_movies, android.R.drawable.ic_menu_slideshow),
    Shortcut("shows", R.string.shortcut_shows, android.R.drawable.ic_menu_gallery),
)

/** Only publish section names. No profile names, artwork, search history or media identifiers. */
internal suspend fun updateShortcuts(context: Context, session: Session?) = withContext(Dispatchers.IO) {
    val manager = context.getSystemService(ShortcutManager::class.java) ?: return@withContext
    try {
        val available = shortcuts.filter { session != null && DeepLink.parse("corrosion://${it.id}")?.allowed(session) == true }
            .take(manager.maxShortcutCountPerActivity)
        val current = manager.dynamicShortcuts.sortedBy { it.rank }
        if (current.map { it.id } == available.map { it.id }) return@withContext
        if (available.isEmpty()) {
            manager.removeAllDynamicShortcuts()
        } else {
            manager.setDynamicShortcuts(available.mapIndexed { rank, shortcut ->
                val intent = Intent(context, MainActivity::class.java)
                    .setAction(Intent.ACTION_VIEW)
                    .setData(Uri.parse("corrosion://${shortcut.id}"))
                ShortcutInfo.Builder(context, shortcut.id)
                    .setShortLabel(context.getString(shortcut.label))
                    .setIcon(Icon.createWithResource(context, shortcut.icon))
                    .setRank(rank)
                    .setIntent(intent)
                    .build()
            })
        }
    } catch (_: IllegalStateException) {
        // The Android profile was locked during the update.
    }
}
