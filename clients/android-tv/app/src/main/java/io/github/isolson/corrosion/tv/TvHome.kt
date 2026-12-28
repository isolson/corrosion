package io.github.isolson.corrosion.tv

import android.content.ContentProviderOperation
import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.media.tv.TvContract
import android.media.tv.TvContract.Channels
import android.media.tv.TvContract.PreviewPrograms
import android.net.Uri
import androidx.core.content.FileProvider
import androidx.core.graphics.drawable.toBitmap
import coil.request.CachePolicy
import coil.request.ImageRequest
import coil.size.Precision
import coil.size.Scale
import io.github.isolson.corrosion.tv.data.ApiException
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.ui.poster
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import java.io.File
import java.util.UUID

class PosterProvider : FileProvider()

internal fun tvTitles(items: List<Item>) = widgetItems(items, upNext = false).filter {
    it.name.isNotBlank() && !it.imageTags["Primary"].isNullOrBlank()
}

internal fun Session.shelfOwner(): String? =
    if (liveOnly) null else cacheKey("$server\u0000$userId")

private fun cacheKey(value: String) = UUID.nameUUIDFromBytes(value.toByteArray()).toString()

/** The default TV channel survives sign-out so the launcher's channel visibility choice survives too.
 * Only its programs and their individually granted, local artwork belong to a profile. */
internal class TvHome(private val context: Context, private val graph: AppGraph) {
    private val publishing = Mutex()
    private var update: Job? = null
    private val resolver get() = context.contentResolver
    private val posters get() = context.cacheDir.resolve("tv-posters")
    private val marker get() = context.noBackupFilesDir.resolve("tv-home-owner")

    fun refresh(session: Session?) {
        if (session !== graph.session) return
        val owner = session?.shelfOwner()
        val api = owner?.let { graph.api }
        update?.cancel()
        update = graph.appScope.launch(Dispatchers.IO) {
            publishing.withLock {
                try {
                    if (owner == null || !marker.isFile || marker.readText() != owner) {
                        clear()
                        if (owner == null) return@withLock
                        marker.writeText(owner)
                    }
                    if (api != null) publish(api, owner)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: ApiException) {
                    if (e.code == 401) runCatching { clear() }
                } catch (_: Exception) {
                    // TV providers are optional. An unavailable launcher must never block the app.
                }
            }
        }
    }

    private fun clear() {
        marker.delete()
        prune(emptySet())
        // TvProvider limits unprivileged callers to their own rows. Check ownership explicitly
        // as well, including programs the launcher copied into Watch Next.
        for (uri in listOf(PreviewPrograms.CONTENT_URI, TvContract.WatchNextPrograms.CONTENT_URI)) {
            runCatching {
                resolver.query(uri, arrayOf("_id", "package_name"), null, null, null)?.use { cursor ->
                    while (cursor.moveToNext()) {
                        if (cursor.getString(1) == context.packageName) {
                            resolver.delete(ContentUris.withAppendedId(uri, cursor.getLong(0)), null, null)
                        }
                    }
                }
            }
        }
    }

    private fun posterUri(file: File) = FileProvider.getUriForFile(context, "${context.packageName}.posters", file)

    private fun prune(keep: Set<File>) {
        for (file in posters.listFiles().orEmpty()) {
            if (file in keep) continue
            runCatching { context.revokeUriPermission(posterUri(file), Intent.FLAG_GRANT_READ_URI_PERMISSION) }
            file.delete()
        }
    }

    private suspend fun poster(owner: String, url: String): File? {
        val file = posters.resolve(cacheKey("$owner/$url") + ".jpg")
        if (file.length() > 0) return file
        val request = ImageRequest.Builder(context).data(url).size(240, 360)
            .precision(Precision.EXACT).scale(Scale.FIT).allowHardware(false)
            .memoryCachePolicy(CachePolicy.DISABLED).diskCachePolicy(CachePolicy.DISABLED).build()
        val bitmap = graph.imageLoader.execute(request).drawable?.toBitmap() ?: return null
        posters.mkdirs()
        val temp = File.createTempFile("poster", ".tmp", posters)
        try {
            if (!temp.outputStream().use { bitmap.compress(Bitmap.CompressFormat.JPEG, 85, it) }) return null
            return file.takeIf { temp.renameTo(it) }
        } finally {
            temp.delete()
        }
    }

    private fun channel(create: Boolean): Long? {
        val columns = arrayOf("_id", "package_name", Channels.COLUMN_INTERNAL_PROVIDER_ID)
        resolver.query(Channels.CONTENT_URI, columns, null, null, null)?.use { cursor ->
            while (cursor.moveToNext()) {
                if (cursor.getString(1) == context.packageName && cursor.getString(2) == "recent") {
                    return cursor.getLong(0)
                }
            }
        } ?: return null
        if (!create) return null
        val open = Intent(context, TvActivity::class.java).setAction(Intent.ACTION_MAIN)
        val values = ContentValues().apply {
            put(Channels.COLUMN_TYPE, Channels.TYPE_PREVIEW)
            put(Channels.COLUMN_INTERNAL_PROVIDER_ID, "recent")
            put(Channels.COLUMN_DISPLAY_NAME, context.getString(R.string.recent_titles))
            put(Channels.COLUMN_APP_LINK_INTENT_URI, open.toUri(Intent.URI_INTENT_SCHEME))
        }
        val uri = resolver.insert(Channels.CONTENT_URI, values) ?: return null
        val id = ContentUris.parseId(uri)
        try {
            val logo = checkNotNull(context.getDrawable(R.drawable.corrosion_mark)).toBitmap(80, 80)
            checkNotNull(resolver.openOutputStream(TvContract.buildChannelLogoUri(id))).use {
                check(logo.compress(Bitmap.CompressFormat.PNG, 100, it))
            }
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            throw e
        }
        TvContract.requestChannelBrowsable(context, id)
        return id
    }

    private suspend fun publish(api: CorrosionApi, owner: String) {
        val home = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
        val launcher = context.packageManager.resolveActivity(home, PackageManager.MATCH_DEFAULT_ONLY)
            ?.activityInfo?.packageName ?: return
        if (launcher == "android") return // No default Home app selected.
        val titles = tvTitles(api.recentTitles())
        val cards = titles.mapNotNull { item ->
            val url = api.poster(item, 240).url ?: return@mapNotNull null
            poster(owner, url)?.let { item to it }
        }
        currentCoroutineContext().ensureActive()
        val channelId = channel(create = cards.isNotEmpty()) ?: return
        val uri = TvContract.buildPreviewProgramsUriForChannel(channelId)
        val columns = arrayOf(
            "_id", PreviewPrograms.COLUMN_INTERNAL_PROVIDER_ID, PreviewPrograms.COLUMN_TITLE,
            PreviewPrograms.COLUMN_TYPE, PreviewPrograms.COLUMN_WEIGHT, PreviewPrograms.COLUMN_INTENT_URI,
            PreviewPrograms.COLUMN_POSTER_ART_URI, PreviewPrograms.COLUMN_POSTER_ART_ASPECT_RATIO,
        )
        val previous = mutableMapOf<Long, Map<String, String?>>()
        resolver.query(uri, columns, null, null, null)?.use { cursor ->
            while (cursor.moveToNext()) {
                previous[cursor.getLong(0)] = columns.indices.associate { columns[it] to cursor.getString(it) }
            }
        } ?: return
        val changes = arrayListOf<ContentProviderOperation>()
        for ((index, card) in cards.withIndex()) {
            val (item, file) = card
            val art = posterUri(file)
            context.grantUriPermission(launcher, art, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            val detail = Intent(context, TvActivity::class.java).setAction(Intent.ACTION_VIEW)
                .setData(Uri.parse("corrosion://item/${item.id}"))
            val program = ContentValues().apply {
                put(PreviewPrograms.COLUMN_INTERNAL_PROVIDER_ID, item.id)
                put(PreviewPrograms.COLUMN_TITLE, item.name)
                put(PreviewPrograms.COLUMN_TYPE, if (item.type == "Movie") PreviewPrograms.TYPE_MOVIE else PreviewPrograms.TYPE_TV_SERIES)
                put(PreviewPrograms.COLUMN_WEIGHT, cards.size - index)
                put(PreviewPrograms.COLUMN_INTENT_URI, detail.toUri(Intent.URI_INTENT_SCHEME))
                put(PreviewPrograms.COLUMN_POSTER_ART_URI, art.toString())
                put(PreviewPrograms.COLUMN_POSTER_ART_ASPECT_RATIO, PreviewPrograms.ASPECT_RATIO_2_3)
            }
            val old = previous.entries.firstOrNull { it.value[PreviewPrograms.COLUMN_INTERNAL_PROVIDER_ID] == item.id }
            val change = if (old == null) {
                program.put(PreviewPrograms.COLUMN_CHANNEL_ID, channelId)
                ContentProviderOperation.newInsert(PreviewPrograms.CONTENT_URI)
            } else {
                val id = old.key
                val row = previous.remove(id) ?: continue
                if (program.keySet().all { row[it] == program.getAsString(it) }) continue
                ContentProviderOperation.newUpdate(TvContract.buildPreviewProgramUri(id))
            }
            changes.add(change.withValues(program).build())
        }
        for (id in previous.keys) {
            changes.add(ContentProviderOperation.newDelete(TvContract.buildPreviewProgramUri(id)).build())
        }
        currentCoroutineContext().ensureActive()
        if (changes.isNotEmpty()) resolver.applyBatch(TvContract.AUTHORITY, changes)
        prune(cards.map { it.second }.toSet())
    }
}
