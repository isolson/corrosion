package io.github.isolson.corrosion.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.tv.material3.Text
import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.PlaybackPlan
import io.github.isolson.corrosion.tv.domain.PlaybackReporter.Companion.TICKS_PER_MS
import io.github.isolson.corrosion.tv.domain.StreamVariant
import kotlinx.coroutines.CancellationException
import java.util.Locale

private data class TrackChoice(val group: Tracks.Group, val index: Int, val label: String)

private fun Tracks.choices(type: Int): List<TrackChoice> = buildList {
    for (group in groups) {
        if (group.type != type) continue
        for (index in 0 until group.length) {
            if (!group.isTrackSupported(index)) continue
            val format = group.getTrackFormat(index)
            val language = format.language?.let { Locale.forLanguageTag(it).displayLanguage }
            val label = format.label?.takeIf { it.isNotBlank() } ?: language?.takeIf { it.isNotBlank() }
            add(TrackChoice(group, index, label ?: "Track ${size + 1}"))
        }
    }
}

private fun Player.selectTrack(type: Int, choice: TrackChoice?) {
    trackSelectionParameters = trackSelectionParameters.buildUpon()
        .clearOverridesOfType(type)
        .setTrackTypeDisabled(type, choice == null)
        .apply {
            if (choice != null) {
                val language = choice.group.getTrackFormat(choice.index).language
                if (type == C.TRACK_TYPE_TEXT) setPreferredTextLanguage(language)
                if (type == C.TRACK_TYPE_AUDIO) setPreferredAudioLanguage(language)
                setOverrideForType(TrackSelectionOverride(choice.group.mediaTrackGroup, choice.index))
            }
        }
        .build()
}

@Composable
private fun Choice(label: String, modifier: Modifier = Modifier, active: Boolean = false, choose: () -> Unit) {
    MediaRow(choose, modifier.fillMaxWidth().semantics { selected = active }) {
        Text(
            if (active) "✓  $label" else label,
            modifier = Modifier.heightIn(min = 48.dp).padding(horizontal = 16.dp, vertical = 12.dp),
            color = if (active) Tokens.Accent else Tokens.Text,
            style = Tokens.ShelfTitle,
        )
    }
}

/** Listen for changing Media3 tracks and load the episode list only while the picker is open. */
@Composable
internal fun PlaybackOptions(
    player: Player,
    item: Item,
    plan: PlaybackPlan.Vod,
    activeId: String?,
    failedIds: Set<String>,
    nav: Nav,
    episodes: List<Item>?,
    onLoaded: (List<Item>) -> Unit,
    onVariant: (StreamVariant) -> Unit,
    onDismiss: () -> Unit,
) {
    var tracks by remember(player) { mutableStateOf(player.currentTracks) }
    DisposableEffect(player) {
        val listener = object : Player.Listener {
            override fun onTracksChanged(value: Tracks) { tracks = value }
        }
        player.addListener(listener)
        onDispose { player.removeListener(listener) }
    }
    val audio = remember(tracks) { tracks.choices(C.TRACK_TYPE_AUDIO) }
    val captions = remember(tracks) { tracks.choices(C.TRACK_TYPE_TEXT) }
    val variants = remember(plan, failedIds) { plan.variants.filterNot { it.id in failedIds } }
    val chapter = remember(player, plan) { plan.chapters.indexOfLast { it.startTicks / TICKS_PER_MS <= player.currentPosition } }
    var episodeError by remember(item.id) { mutableStateOf(false) }
    val series = item.seriesId.takeIf { item.type == "Episode" }
    LaunchedEffect(series) {
        if (series != null && episodes == null) {
            try {
                onLoaded(
                    nav.graph.api.episodes(series).items.filter { it.type == "Episode" }
                        .sortedWith(compareBy({ it.parentIndexNumber ?: 0 }, { it.indexNumber ?: 0 })),
                )
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                episodeError = true
            }
        }
    }
    Dialog(onDismissRequest = onDismiss) {
        val first = initialFocus(!touchLayout)
        Column(
            Modifier.background(Tokens.Surface, RoundedCornerShape(20.dp)).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text("Playback options", style = Tokens.ShelfTitle, color = Tokens.Text)
            LazyColumn(Modifier.weight(1f, fill = false), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                item { Choice("Close", modifier = Modifier.focusRequester(first), choose = onDismiss) }
                if (variants.size > 1) {
                    item { Heading("Quality") }
                    itemsIndexed(variants, key = { i, _ -> "quality-$i" }, contentType = { _, _ -> "choice" }) { _, variant ->
                        Choice(variant.label, active = variant.id == activeId) {
                            if (variant.id != activeId) onVariant(variant)
                            onDismiss()
                        }
                    }
                }
                if (captions.isNotEmpty()) {
                    item { Heading("Subtitles") }
                    item {
                        Choice("Off", active = captions.none { it.group.isTrackSelected(it.index) }) {
                            player.selectTrack(C.TRACK_TYPE_TEXT, null)
                            onDismiss()
                        }
                    }
                    itemsIndexed(captions, key = { i, _ -> "captions-$i" }, contentType = { _, _ -> "choice" }) { _, choice ->
                        Choice(choice.label, active = choice.group.isTrackSelected(choice.index)) {
                            player.selectTrack(C.TRACK_TYPE_TEXT, choice)
                            onDismiss()
                        }
                    }
                }
                if (audio.size > 1) {
                    item { Heading("Audio") }
                    itemsIndexed(audio, key = { i, _ -> "audio-$i" }, contentType = { _, _ -> "choice" }) { _, choice ->
                        Choice(choice.label, active = choice.group.isTrackSelected(choice.index)) {
                            player.selectTrack(C.TRACK_TYPE_AUDIO, choice)
                            onDismiss()
                        }
                    }
                }
                item { Heading("Playback speed") }
                items(
                    listOf(0.5f, 0.75f, 1f, 1.25f, 1.5f, 2f),
                    key = { "speed-$it" }, contentType = { "choice" },
                ) { speed ->
                    Choice(if (speed == 1f) "Normal" else "$speed×", active = player.playbackParameters.speed == speed) {
                        player.setPlaybackSpeed(speed)
                        onDismiss()
                    }
                }
                if (plan.chapters.isNotEmpty()) {
                    item { Heading("Chapters") }
                    itemsIndexed(plan.chapters, key = { i, _ -> "chapter-$i" }, contentType = { _, _ -> "chapter" }) { index, entry ->
                        val ms = entry.startTicks / TICKS_PER_MS
                        Choice("${formatDurationMs(ms)}  ${entry.title(index)}", active = index == chapter) {
                            player.seekTo(ms)
                            onDismiss()
                        }
                    }
                }
                if (series != null) {
                    item { Heading("Episodes") }
                    if (episodes == null) item { Heading(if (episodeError) "Couldn't load episodes." else "Loading…") }
                    items(episodes.orEmpty(), key = { "episode-${it.id}" }, contentType = { "episode" }) { episode ->
                        Choice("${contextLine(episode)}  ${episode.name}", active = episode.id == item.id) {
                            onDismiss()
                            if (episode.id != item.id) nav.replace(Route.Player(episode))
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Heading(label: String) {
    Text(label, Modifier.padding(top = 12.dp, bottom = 4.dp), style = Tokens.ShelfTitle, color = Tokens.Text2)
}
