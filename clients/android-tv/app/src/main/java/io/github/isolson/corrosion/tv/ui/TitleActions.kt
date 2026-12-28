package io.github.isolson.corrosion.tv.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import io.github.isolson.corrosion.tv.data.Item
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun Modifier.titleGestures(nav: Nav, item: Item, click: () -> Unit): Modifier {
    val haptics = LocalHapticFeedback.current
    val hold: (() -> Unit)? = if (item.type == "Movie" || item.type == "Episode" || item.type == "Series") {
        {
            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            nav.showActions(item)
        }
    } else null
    return combinedClickable(role = Role.Button, onClick = click, onLongClick = hold, onLongClickLabel = hold?.let { "Title actions" })
}

/** Search hints can omit progress and user flags. Fetch only the title held by the user. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TitleActions(nav: Nav, entry: Entry, selected: Item) {
    val scope = rememberCoroutineScope()
    val profile = nav.graph.session ?: return
    val api = nav.graph.api
    var fresh by remember(selected.id) { mutableStateOf<Item?>(null) }
    var saving by remember(selected.id) { mutableStateOf(false) }
    fun dismiss() { entry.actions = null }
    LaunchedEffect(profile, selected.id) {
        try {
            val item = api.item(selected.id)
            if (nav.graph.session !== profile) dismiss() else fresh = item
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            nav.toast(LIBRARY_ERROR)
            dismiss()
        }
    }
    ModalBottomSheet(
        onDismissRequest = { if (!saving) dismiss() },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true, confirmValueChange = { !saving }),
        containerColor = Tokens.Surface,
    ) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp)) {
            Text(selected.name, style = Tokens.ShelfTitle, modifier = Modifier.padding(12.dp))
            val item = fresh
            if (item == null) {
                Text("Loading…", modifier = Modifier.padding(12.dp))
                return@Column
            }
            @Composable fun action(label: String, onClick: () -> Unit) {
                TextButton(enabled = !saving, modifier = Modifier.fillMaxWidth(), onClick = onClick) {
                    Text(label, Modifier.fillMaxWidth())
                }
            }
            action(if (item.progress > 0f) "Resume" else "Play") { dismiss(); nav.play(item) }
            if (item.progress > 0f && item.type != "Series") {
                action("Start over") { dismiss(); nav.push(Route.Player(item, startOver = true)) }
            }
            action("More info") { dismiss(); nav.push(Route.Detail(item.id)) }
            item.seriesId?.takeIf { item.type == "Episode" && it.isNotBlank() }?.let { series ->
                action("Go to series") { dismiss(); nav.push(Route.Detail(series)) }
            }
            fun save(change: suspend () -> Unit) {
                if (saving || nav.graph.session !== profile) return
                saving = true
                scope.launch {
                    try {
                        change()
                        entry.libraryVersion++
                        dismiss()
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Exception) {
                        saving = false
                        nav.toast("Couldn’t update this title.")
                    }
                }
            }
            val flags = item.userData
            action(if (flags.played) "Mark unwatched" else "Mark watched") {
                save { api.setPlayed(profile.userId, item.id, !flags.played) }
            }
            action(if (flags.isFavorite) "Remove from favorites" else "Add to favorites") {
                save { api.setFavorite(profile.userId, item.id, !flags.isFavorite) }
            }
        }
    }
}
