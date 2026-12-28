package io.github.isolson.corrosion.tv.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.FavoriteBorder
import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Button
import androidx.tv.material3.ButtonDefaults
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.tv.material3.Icon
import androidx.tv.material3.Text
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.foundation.layout.size
import coil.compose.AsyncImage
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.BlurHash
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Image URL with its BlurHash placeholder and aspect hint. */
@Immutable
data class Art(val url: String?, val blurHash: String?, val wide: Boolean = true)

private object BlurHashPainterCache {
    private val cache = LruCache<String, BitmapPainter>(256)

    fun get(hash: String, wide: Boolean): BitmapPainter? = cache.get(key(hash, wide))

    fun put(hash: String, wide: Boolean, painter: BitmapPainter) {
        cache.put(key(hash, wide), painter)
    }

    private fun key(hash: String, wide: Boolean) = if (wide) "W:$hash" else "P:$hash"
}

private fun CorrosionApi.art(id: String, type: String, tag: String?, item: Item, width: Int, wide: Boolean) =
    if (tag == null) null else Art(imageUrl(id, type, tag, width), item.imageBlurHashes[type]?.get(tag), wide)

fun CorrosionApi.backdrop(item: Item, width: Int = 1280): Art =
    art(item.id, "Backdrop", item.backdropTag, item, width, wide = true)
        ?: item.parentBackdropItemId?.let { art(it, "Backdrop", item.parentBackdropImageTags.firstOrNull(), item, width, wide = true) }
        ?: Art(null, null, wide = true)

fun CorrosionApi.poster(item: Item, width: Int = 320): Art =
    art(item.id, "Primary", item.imageTags["Primary"], item, width, wide = false) ?: Art(null, null, wide = false)

/** 16:9 art: Backdrop, else Thumb, else Primary (episodes fall back to the series backdrop). */
fun CorrosionApi.landscape(item: Item, width: Int = 560): Art =
    (if (item.type == "Episode") art(item.id, "Primary", item.imageTags["Primary"], item, width, wide = true) else null)
        ?: art(item.id, "Backdrop", item.backdropTag, item, width, wide = true)
        ?: art(item.id, "Thumb", item.imageTags["Thumb"], item, width, wide = true)
        ?: item.parentBackdropItemId?.let { art(it, "Backdrop", item.parentBackdropImageTags.firstOrNull(), item, width, wide = true) }
        ?: art(item.id, "Primary", item.imageTags["Primary"], item, width, wide = true)
        ?: Art(null, null, wide = true)

@Composable
fun ArtImage(art: Art, modifier: Modifier = Modifier, contentScale: ContentScale = ContentScale.Crop, fallback: String = "") {
    var placeholder by remember(art.blurHash, art.wide) {
        mutableStateOf(art.blurHash?.let { BlurHashPainterCache.get(it, art.wide) })
    }
    LaunchedEffect(art.blurHash, art.wide) {
        val hash = art.blurHash ?: return@LaunchedEffect
        if (placeholder != null) return@LaunchedEffect
        BlurHashPainterCache.get(hash, art.wide)?.let {
            placeholder = it
            return@LaunchedEffect
        }
        val w = if (art.wide) 20 else 12
        val h = if (art.wide) 12 else 18
        val decoded = withContext(Dispatchers.Default) {
            BlurHash.decode(hash, w, h)?.let { px ->
                BitmapPainter(Bitmap.createBitmap(px, w, h, Bitmap.Config.ARGB_8888).asImageBitmap())
            }
        }
        if (decoded != null) {
            BlurHashPainterCache.put(hash, art.wide, decoded)
        }
        placeholder = decoded
    }
    Box(modifier.background(Tokens.Surface), contentAlignment = Alignment.Center) {
        if (art.url == null) {
            Text(fallback.take(1).uppercase(), style = Tokens.DetailTitle, color = Tokens.Text3)
        } else {
            AsyncImage(
                model = art.url,
                contentDescription = null,
                placeholder = placeholder,
                error = placeholder,
                contentScale = contentScale,
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}

/**
 * Records focus under [key] in the entry's [FocusMemory] and takes focus back when the entry
 * returns to the top of the stack.
 */
@Composable
fun Modifier.rememberFocus(key: String?): Modifier {
    if (key == null) return this
    val mem = LocalFocusMemory.current
    val fr = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        if (mem.restore == key) {
            mem.restore = null
            withFrameNanos { }
            runCatching { fr.requestFocus() }
        }
    }
    return focusRequester(fr).onFocusChanged { if (it.isFocused) mem.key = key }
}

@Composable
internal fun MediaRow(
    onClick: () -> Unit,
    modifier: Modifier,
    background: Color = Tokens.Glass,
    focused: Color = Tokens.GlassStrong,
    title: Pair<Nav, Item>? = null,
    content: @Composable () -> Unit,
) {
    val shape = RoundedCornerShape(12.dp)
    if (touchLayout && title != null) {
        androidx.compose.material3.Surface(
            modifier = modifier.clip(shape).titleGestures(title.first, title.second, onClick),
            color = background, content = content,
        )
    } else if (touchLayout) {
        androidx.compose.material3.Surface(onClick = onClick, modifier = modifier, shape = shape, color = background, content = content)
    } else {
        androidx.tv.material3.Surface(
            onClick = onClick,
            modifier = modifier,
            shape = androidx.tv.material3.ClickableSurfaceDefaults.shape(shape),
            colors = androidx.tv.material3.ClickableSurfaceDefaults.colors(containerColor = background, focusedContainerColor = focused),
            scale = androidx.tv.material3.ClickableSurfaceDefaults.scale(focusedScale = 1.02f),
            border = androidx.tv.material3.ClickableSurfaceDefaults.border(focusedBorder = Tokens.FocusBorder),
        ) { content() }
    }
}

/** Only the art scales and glows on focus; the caption below stays put. */
@Composable
private fun ArtCard(item: Item, nav: Nav, onClick: () -> Unit, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    if (touchLayout) {
        androidx.compose.material3.Surface(
            modifier = modifier.clip(Tokens.CardShape).titleGestures(nav, item, onClick)
                .semantics { contentDescription = item.name },
            shape = Tokens.CardShape, color = Tokens.Surface, content = content,
        )
        return
    }
    Card(
        onClick = onClick,
        modifier = modifier.rememberFocus(item.id),
        shape = CardDefaults.shape(Tokens.CardShape),
        colors = CardDefaults.colors(containerColor = Tokens.Surface, focusedContainerColor = Tokens.Surface),
        scale = CardDefaults.scale(focusedScale = Tokens.FocusScale),
        border = CardDefaults.border(focusedBorder = Tokens.FocusBorder),
        glow = CardDefaults.glow(focusedGlow = Tokens.FocusGlow),
    ) { content() }
}

@Composable
fun PosterCard(item: Item, nav: Nav, onClick: () -> Unit) {
    val api = nav.graph.api
    Column(Modifier.width(Tokens.PosterWidth)) {
        ArtCard(item, nav, onClick, Modifier.fillMaxWidth().aspectRatio(2f / 3f)) {
            ArtImage(api.poster(item), Modifier.fillMaxSize(), fallback = item.name)
        }
        Spacer(Modifier.height(6.dp))
        Text(item.name, style = Tokens.Caption, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
        item.productionYear?.let { Text("$it", style = Tokens.Caption, color = Tokens.Text3) }
    }
}

/** 4 dp white progress bar flush with the bottom edge of the art. */
@Composable
fun ProgressBar(fraction: Float, modifier: Modifier = Modifier, fill: Color = Color.White) {
    Box(modifier.fillMaxWidth().height(4.dp).background(Color.White.copy(alpha = .25f))) {
        Box(Modifier.fillMaxWidth(fraction.coerceIn(0f, 1f)).height(4.dp).background(fill))
    }
}

fun contextLine(item: Item): String = when (item.type) {
    "Episode" -> listOfNotNull(
        item.seriesName,
        if (item.parentIndexNumber != null && item.indexNumber != null) "S${item.parentIndexNumber}, E${item.indexNumber}" else null,
    ).joinToString(" · ")
    else -> item.productionYear?.toString().orEmpty()
}

@Composable
fun UpNextCard(item: Item, nav: Nav, onClick: () -> Unit) {
    val api = nav.graph.api
    Column(Modifier.width(Tokens.UpNextWidth)) {
        ArtCard(item, nav, onClick, Modifier.fillMaxWidth().aspectRatio(16f / 9f)) {
            Box(Modifier.fillMaxSize()) {
                ArtImage(api.landscape(item), Modifier.fillMaxSize(), fallback = item.name)
                if (item.progress > 0f) ProgressBar(item.progress, Modifier.align(Alignment.BottomStart))
            }
        }
        Spacer(Modifier.height(6.dp))
        Text(item.name, style = Tokens.Label, color = Tokens.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(contextLine(item), style = Tokens.Caption, color = Tokens.Text2, maxLines = 1)
    }
}

/** Horizontal rail; focus returns to the last focused card when the rail is re-entered. */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun Rail(title: String, items: List<Item>, card: @Composable (Item) -> Unit) {
    Column(Modifier.padding(top = Tokens.SectionGap)) {
        Text(title, style = Tokens.ShelfTitle, color = Tokens.Text, modifier = Modifier.padding(start = Tokens.SafeX, bottom = 10.dp))
        LazyRow(
            modifier = Modifier.focusRestorer(),
            contentPadding = PaddingValues(horizontal = Tokens.SafeX, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(Tokens.RailGap),
        ) {
            items(items, key = { it.id }, contentType = { "rail-card" }) { card(it) }
        }
    }
}

/**
 * White primary pill or translucent glass pill. Every text button carries an icon (web glyph set,
 * Material icons on Android); the parameter is required so the compiler enforces the rule.
 */
@Composable
fun Pill(
    text: String,
    icon: ImageVector,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    focusKey: String? = null,
) = PillButton(text, icon, onClick, modifier, primary, focusKey)

/** Selector chip (A–Z letters, seasons): text only, white when selected. */
@Composable
fun Chip(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, selected: Boolean = false, focusKey: String? = null) =
    PillButton(text, null, onClick, modifier, selected, focusKey)

@Composable
private fun PillButton(text: String, icon: ImageVector?, onClick: () -> Unit, modifier: Modifier, primary: Boolean, focusKey: String?) {
    if (touchLayout) {
        androidx.compose.material3.Button(
            onClick = onClick,
            modifier = modifier,
            colors = androidx.compose.material3.ButtonDefaults.buttonColors(
                containerColor = if (primary) Tokens.Text else Tokens.Glass,
                contentColor = if (primary) Tokens.Ink else Tokens.Text,
            ),
            contentPadding = PaddingValues(horizontal = 16.dp, vertical = 10.dp),
        ) {
            if (icon != null) {
                androidx.compose.material3.Icon(icon, null, Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
            }
            androidx.compose.material3.Text(text, maxLines = 1)
        }
        return
    }
    Button(
        onClick = onClick,
        modifier = modifier.rememberFocus(focusKey),
        shape = ButtonDefaults.shape(RoundedCornerShape(50)),
        scale = ButtonDefaults.scale(focusedScale = 1.06f),
        colors = if (primary) {
            ButtonDefaults.colors(
                containerColor = Color.White.copy(alpha = .92f), contentColor = Tokens.Ink,
                focusedContainerColor = Color.White, focusedContentColor = Tokens.Ink,
            )
        } else {
            ButtonDefaults.colors(
                containerColor = Tokens.Glass, contentColor = Tokens.Text,
                focusedContainerColor = Color.White, focusedContentColor = Tokens.Ink,
            )
        },
        contentPadding = PaddingValues(start = if (icon != null) 16.dp else 22.dp, end = 22.dp, top = 8.dp, bottom = 8.dp),
    ) {
        if (icon != null) {
            Icon(icon, contentDescription = null, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(8.dp))
        }
        Text(text, style = Tokens.Label)
    }
}

/** Inline error row with Retry, placed where the content would be. Never a spinner forever. */
@Composable
fun ErrorRow(message: String, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier
            .padding(horizontal = Tokens.SafeX, vertical = 12.dp)
            .background(Tokens.Glass, RoundedCornerShape(12.dp))
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Box(Modifier.background(Tokens.GlassStrong, CircleShape).padding(horizontal = 9.dp, vertical = 2.dp)) {
            Text("!", style = Tokens.Label, color = Tokens.Text)
        }
        Text(message, style = Tokens.Body, color = Tokens.Text)
        Pill("Retry", Icons.Filled.Refresh, onRetry)
    }
}

@Composable
fun EmptyLine(text: String) {
    Text(text, style = Tokens.Body, color = Tokens.Text2, modifier = Modifier.padding(horizontal = Tokens.SafeX, vertical = 16.dp))
}

/** Surface skeleton box in the final layout. */
@Composable
fun Skeleton(modifier: Modifier) {
    Box(modifier.background(Tokens.Surface, Tokens.CardShape))
}

/** Leave the player when the app goes to the background: closes the lease and sends `/Stopped`. */
@Composable
fun ExitOnStop(onStop: () -> Unit) {
    val owner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    androidx.compose.runtime.DisposableEffect(owner) {
        val obs = androidx.lifecycle.LifecycleEventObserver { _, e ->
            if (e == androidx.lifecycle.Lifecycle.Event.ON_STOP) onStop()
        }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }
}
