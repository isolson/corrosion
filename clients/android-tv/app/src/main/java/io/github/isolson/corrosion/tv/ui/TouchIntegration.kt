package io.github.isolson.corrosion.tv.ui

import android.content.Context
import android.media.MediaRouter2
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.KeyEvent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Speaker
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.isolson.corrosion.tv.MainActivity
import kotlinx.coroutines.delay

@Composable
internal fun OutputButton() {
    if (Build.VERSION.SDK_INT < 34) return
    val context = LocalContext.current
    DeckActionButton(Icons.Filled.Speaker, "Audio output", {
        runCatching { MediaRouter2.getInstance(context).showSystemOutputSwitcher() }
    })
}

// Only unhandled keyboard events reach this listener. Focused controls and TV remotes come first.
@Composable
internal fun PlayerKeys(
    enabled: Boolean,
    playPause: () -> Unit,
    mute: () -> Unit,
    close: () -> Unit,
    skip: ((Long) -> Unit)? = null,
    captions: (() -> Unit)? = null,
) {
    if (!enabled || !touchLayout) return
    val host = LocalContext.current.hostActivity() as? MainActivity ?: return
    val handle by rememberUpdatedState<(Int) -> Boolean> { key ->
        when (key) {
            KeyEvent.KEYCODE_SPACE -> playPause()
            KeyEvent.KEYCODE_M -> mute()
            KeyEvent.KEYCODE_ESCAPE -> close()
            KeyEvent.KEYCODE_C -> captions?.invoke() ?: return@rememberUpdatedState false
            KeyEvent.KEYCODE_DPAD_LEFT -> skip?.invoke(-10_000L) ?: return@rememberUpdatedState false
            KeyEvent.KEYCODE_DPAD_RIGHT -> skip?.invoke(10_000L) ?: return@rememberUpdatedState false
            else -> return@rememberUpdatedState false
        }
        true
    }
    DisposableEffect(host) {
        val listener: (Int) -> Boolean = { handle(it) }
        host.playerKey = listener
        onDispose { if (host.playerKey === listener) host.playerKey = null }
    }
}

internal enum class Connection {
    Offline, LocalOrUnmetered, Cellular, Metered;

    fun notice(playing: Boolean): String? = when {
        this == Offline -> "No network connection"
        playing && this == Cellular -> "Streaming over cellular"
        playing && this == Metered -> "Streaming on a metered network"
        else -> null
    }
}

/** The server can be on an unvalidated LAN. No public internet probe is necessary. */
internal fun connection(cellular: Boolean, metered: Boolean): Connection = when {
    !metered -> Connection.LocalOrUnmetered
    cellular -> Connection.Cellular
    else -> Connection.Metered
}

@Composable
internal fun NetworkNotice(playing: Boolean, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    var status by remember { mutableStateOf<Connection?>(null) }
    // Keep the overlay out of PiP, and unregister as soon as the activity loses the foreground.
    LifecycleResumeEffect(context) {
        val manager = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        val callback = object : ConnectivityManager.NetworkCallback() {
            var current: Network? = null
            var active = true

            override fun onAvailable(network: Network) {
                if (!active) return
                current = network
                status = Connection.LocalOrUnmetered
            }

            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                if (!active || network != current) return
                status = connection(
                    cellular = caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR),
                    metered = !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED),
                )
            }

            override fun onLost(network: Network) {
                if (!active || network != current) return
                current = null
                status = Connection.Offline
            }
        }
        val registered = runCatching {
            manager.registerDefaultNetworkCallback(callback, Handler(Looper.getMainLooper()))
        }.isSuccess
        if (registered && runCatching { manager.activeNetwork == null }.getOrDefault(false)) {
            status = Connection.Offline
        }
        onPauseOrDispose {
            callback.active = false
            if (registered) runCatching { manager.unregisterNetworkCallback(callback) }
            status = null
        }
    }
    val message = status?.notice(playing) ?: return
    var visible by remember(message) { mutableStateOf(true) }
    LaunchedEffect(message) {
        if (status != Connection.Offline) {
            delay(3_000)
            visible = false
        }
    }
    if (visible) {
        Text(
            message, color = Color.White, style = Tokens.Label,
            modifier = modifier.padding(12.dp).background(Color.Black.copy(alpha = .85f), RoundedCornerShape(16.dp))
                .padding(horizontal = 16.dp, vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
}
