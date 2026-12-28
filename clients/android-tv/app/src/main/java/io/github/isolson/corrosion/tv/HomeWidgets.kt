package io.github.isolson.corrosion.tv

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.os.Bundle
import android.view.View
import android.widget.RemoteViews
import androidx.core.graphics.drawable.toBitmap
import coil.request.CachePolicy
import coil.request.ImageRequest
import coil.size.Precision
import coil.size.Scale
import io.github.isolson.corrosion.tv.data.ApiException
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.domain.DeepLink
import io.github.isolson.corrosion.tv.domain.HomeComposer
import io.github.isolson.corrosion.tv.domain.HomeTab
import io.github.isolson.corrosion.tv.ui.landscape
import io.github.isolson.corrosion.tv.ui.poster
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

class RecentWidget : HomeWidget()
class UpNextWidget : HomeWidget()

/** Receivers render from memory only. Open the app to populate a widget after a cold start. */
open class HomeWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val graph = (context.applicationContext as CorrosionApplication).graph
        val result = goAsync()
        graph.appScope.launch {
            try {
                graph.widgets.render(manager, ids, this@HomeWidget is UpNextWidget)
            } finally {
                result.finish()
            }
        }
    }

    override fun onDisabled(context: Context) {
        (context.applicationContext as CorrosionApplication).graph.widgets.forget(this is UpNextWidget)
    }

    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) {
        onUpdate(context, manager, intArrayOf(id))
    }
}

internal suspend fun CorrosionApi.recentTitles(): List<Item> =
    items("Recursive" to "true", "IncludeItemTypes" to "Movie,Series", "SortBy" to "DateCreated",
        "SortOrder" to "Descending", "Limit" to "8").items

internal fun widgetItems(items: List<Item>, upNext: Boolean): List<Item> =
    items.asSequence()
        .filter { it.type == "Movie" || it.type == (if (upNext) "Episode" else "Series") }
        .filter { DeepLink.parse("corrosion://item/${it.id}") is DeepLink.Detail }
        .distinctBy(Item::id)
        .take(if (upNext) 4 else 8)
        .toList()

internal fun widgetColumns(width: Int, upNext: Boolean): Int =
    if (upNext) (width / 144).coerceIn(1, 2) else (width / 78).coerceIn(1, 4)

private class WidgetCard(val title: String, val target: String, val artworkKey: String?, val bitmap: Bitmap?)

/** No scheduling or private widget files. Bound the decoded art and replace the entire remote
 * view on profile changes so no old click targets or images survive a sign-out. */
internal class HomeWidgets(private val context: Context, private val graph: AppGraph) {
    private val cards = mutableMapOf<Boolean, List<WidgetCard>>()
    private val publishing = Mutex()
    private var update: Job? = null
    private var profile: Pair<String, String>? = null
    private var pendingClear = false

    fun forget(upNext: Boolean) {
        cards.remove(upNext)
    }

    fun refresh(session: Session?) {
        val account = session?.takeUnless { it.liveOnly }?.let { it.server to it.userId }
        pendingClear = pendingClear || account == null || account != profile
        if (pendingClear) cards.clear()
        profile = account
        update?.cancel()
        update = graph.appScope.launch {
            val manager = AppWidgetManager.getInstance(context) ?: return@launch
            val targets = withContext(Dispatchers.IO) {
                listOf(RecentWidget::class.java, UpNextWidget::class.java).map { provider ->
                    (provider == UpNextWidget::class.java) to manager.getAppWidgetIds(ComponentName(context, provider))
                }.filter { it.second.isNotEmpty() }
            }
            cards.keys.retainAll(targets.map { it.first }.toSet())
            if (pendingClear) {
                for ((upNext, ids) in targets) render(manager, ids, upNext)
                pendingClear = false
            }
            if (session == null || account == null || targets.isEmpty() || graph.session !== session) return@launch
            val api = graph.api
            for ((upNext, ids) in targets) {
                try {
                    val fresh = load(api, upNext)
                    currentCoroutineContext().ensureActive()
                    if (graph.session !== session) return@launch
                    cards[upNext] = fresh
                    render(manager, ids, upNext)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    if (e is ApiException && e.code == 401) {
                        cards.clear()
                        for ((kind, bound) in targets) render(manager, bound, kind)
                        return@launch
                    }
                    // A temporary network failure keeps the same profile's last good view.
                }
            }
        }
    }

    private suspend fun load(api: CorrosionApi, upNext: Boolean): List<WidgetCard> {
        val items = if (upNext) {
            val resume = api.resume().items
            resume + HomeComposer.upNext(HomeTab.Shows, resume, api.nextUp().items)
        } else {
            api.recentTitles()
        }
        val cached = cards[upNext].orEmpty()
        return widgetItems(items, upNext).map { item ->
            val art = if (upNext) api.landscape(item, 200) else api.poster(item, 120)
            // Reuse tagged images in this profile only. Never persist a second artwork cache.
            val bitmap = cached.firstOrNull { it.artworkKey == art.url }?.bitmap ?: art.url?.let { url ->
                val request = ImageRequest.Builder(context).data(url)
                    .size(if (upNext) 200 else 120, if (upNext) 112 else 180)
                    .allowHardware(false).precision(Precision.EXACT).scale(Scale.FIT)
                    .memoryCachePolicy(CachePolicy.DISABLED)
                    .diskCachePolicy(CachePolicy.DISABLED).build()
                graph.imageLoader.execute(request).drawable?.toBitmap()
            }
            val title = listOfNotNull(item.seriesName, item.name).filter(String::isNotBlank).joinToString(" · ")
            WidgetCard(title, "corrosion://${if (upNext) "play" else "item"}/${item.id}", art.url, bitmap)
        }
    }

    private fun intent(target: String? = null): PendingIntent {
        val open = Intent(context, MainActivity::class.java)
        if (target != null) open.setAction(Intent.ACTION_VIEW).setData(Uri.parse(target))
        return PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    suspend fun render(manager: AppWidgetManager, ids: IntArray, upNext: Boolean) = publishing.withLock {
        val list = cards[upNext]
        withContext(Dispatchers.IO) {
            for (id in ids) {
                ensureActive()
                try {
                    publish(manager, id, upNext, list)
                } catch (_: RuntimeException) {
                    // A removed widget or failed launcher transaction must not block other IDs.
                }
            }
        }
    }

    private fun publish(manager: AppWidgetManager, id: Int, upNext: Boolean, list: List<WidgetCard>?) {
        val options = manager.getAppWidgetOptions(id)
        val columns = widgetColumns(options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH), upNext)
        val rows = if (options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT) >= 260) 2 else 1
        val entries = list.orEmpty().take(columns * rows)
        val view = RemoteViews(context.packageName, R.layout.home_widget)
        view.setOnClickPendingIntent(R.id.widget_root, intent())
        view.setTextViewText(R.id.widget_heading, context.getString(if (upNext) R.string.up_next else R.string.recent_titles))
        view.setTextViewText(R.id.widget_message, context.getString(if (list == null) R.string.open_corrosion else R.string.empty_widget))
        view.setViewVisibility(R.id.widget_message, if (entries.isEmpty()) View.VISIBLE else View.GONE)
        for ((index, row) in listOf(R.id.widget_row, R.id.widget_more).withIndex()) {
            view.removeAllViews(row)
            view.setViewVisibility(row, if (index * columns < entries.size) View.VISIBLE else View.GONE)
            for (item in entries.drop(index * columns).take(columns)) {
                val card = RemoteViews(context.packageName, R.layout.widget_card)
                card.setTextViewText(R.id.widget_title, item.title)
                if (item.bitmap != null) card.setImageViewBitmap(R.id.widget_poster, item.bitmap)
                else card.setViewVisibility(R.id.widget_poster, View.GONE)
                card.setOnClickPendingIntent(R.id.widget_card, intent(item.target))
                view.addView(row, card)
            }
        }
        manager.updateAppWidget(id, view)
    }
}
