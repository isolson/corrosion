package io.github.isolson.corrosion.tv.ui

import android.app.PendingIntent
import android.app.PictureInPictureParams
import android.content.Intent
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.PackageManager
import android.graphics.Rect
import android.os.Build
import android.view.View
import android.util.Rational
import androidx.activity.ComponentActivity
import androidx.annotation.OptIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.app.PictureInPictureModeChangedInfo
import androidx.core.util.Consumer
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommands
import io.github.isolson.corrosion.tv.domain.DevicePosture
import io.github.isolson.corrosion.tv.domain.LocalDevicePosture
import kotlin.math.roundToInt
import java.util.UUID

/** No queue edits, content injection, track URLs or app-specific commands from external controllers. */
@OptIn(UnstableApi::class)
private class TransportControls(private val live: Boolean) : MediaSession.Callback {
    override fun onConnect(session: MediaSession, controller: MediaSession.ControllerInfo): MediaSession.ConnectionResult {
        if (!controller.isTrusted) return MediaSession.ConnectionResult.reject()
        val commands = Player.Commands.Builder()
            .add(Player.COMMAND_PLAY_PAUSE)
            .add(Player.COMMAND_GET_CURRENT_MEDIA_ITEM)
            .add(Player.COMMAND_GET_METADATA)
            .apply {
                if (!live) {
                    add(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM)
                    add(Player.COMMAND_SEEK_BACK)
                    add(Player.COMMAND_SEEK_FORWARD)
                }
            }
        return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
            .setAvailableSessionCommands(SessionCommands.EMPTY)
            .setAvailablePlayerCommands(commands.build())
            .build()
    }
}

internal fun pipAspect(width: Int, height: Int, pixelRatio: Float): Int {
    val ratio = if (width > 0 && height > 0 && pixelRatio.isFinite() && pixelRatio > 0f) {
        width.toFloat() * pixelRatio / height
    } else 16f / 9f
    // Stay inside Android's 1:2.39 to 2.39:1 bounds including rounding.
    return (ratio.coerceIn(.42f, 2.38f) * 1000).roundToInt()
}

private data class PipWindow(val auto: Boolean, val aspect: Int, val source: Rect?) {
    fun params(): PictureInPictureParams = PictureInPictureParams.Builder().apply {
        setAspectRatio(Rational(aspect, 1000))
        source?.let { setSourceRectHint(it) }
        if (Build.VERSION.SDK_INT >= 31) setAutoEnterEnabled(auto)
    }.build()
}

private fun Player.pipWindow(auto: Boolean, surface: View?): PipWindow {
    val size = videoSize
    val source = Rect().takeIf { surface?.getGlobalVisibleRect(it) == true && !it.isEmpty }
    return PipWindow(auto, pipAspect(size.width, size.height, size.pixelWidthHeightRatio), source)
}

internal tailrec fun Context.hostActivity(): ComponentActivity = when (this) {
    is ComponentActivity -> this
    is ContextWrapper -> baseContext.hostActivity()
    else -> error("Playback requires a host activity")
}

// PiP can be disabled by the user or become unavailable during a window transition.
private inline fun ComponentActivity.tryPip(block: () -> Unit) {
    if (isFinishing || isDestroyed) return
    try {
        block()
    } catch (_: IllegalStateException) {
        // Home will stop playback through the ordinary lifecycle.
    } catch (_: IllegalArgumentException) {
        // The window no longer accepts these PiP parameters.
    } catch (_: SecurityException) {
        // Device policy or AppOps denied entry.
    }
}

private class SessionOwner {
    var session: MediaSession? = null
}

/** Only a full player owns a session. The guide preview never takes system media controls. */
@OptIn(UnstableApi::class)
@Composable
internal fun playbackIntegration(
    player: Player,
    listener: Player.Listener,
    live: Boolean,
    surface: View?,
    onTransfer: () -> Unit = {},
    onFinish: () -> Unit = {},
): Boolean {
    val activity = LocalContext.current.hostActivity()
    val touch = LocalDevicePosture.current !is DevicePosture.Normal
    val canPip = remember(activity, touch) {
        touch && activity.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)
    }
    var inPip by remember(activity) { mutableStateOf(activity.isInPictureInPictureMode) }
    val finish by rememberUpdatedState(onFinish)
    val owner = remember(activity, live) { SessionOwner() }
    DisposableEffect(owner) {
        onDispose {
            owner.session?.let { session ->
                val last = session.player
                session.release()
                finish()
                last.release()
            }
        }
    }
    DisposableEffect(owner, player) {
        player.addListener(listener)
        val session = owner.session
        if (session == null) {
            val open = PendingIntent.getActivity(
                activity, 0, Intent(activity, activity.javaClass).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            owner.session = MediaSession.Builder(activity, player)
                .setId(UUID.randomUUID().toString())
                .setSessionActivity(open)
                .setCallback(TransportControls(live))
                .build()
        } else {
            val previous = session.player
            session.setPlayer(player)
            previous.clearVideoSurface()
            previous.release()
            onTransfer()
        }
        onDispose { player.removeListener(listener) }
    }
    if (canPip) {
        DisposableEffect(activity, player, surface) {
            var applied: PipWindow? = null
            fun update() {
                if (Build.VERSION.SDK_INT >= 31 && !activity.isFinishing) {
                    val next = player.pipWindow(player.isPlaying, surface)
                    if (applied == next) return
                    activity.tryPip {
                        activity.setPictureInPictureParams(next.params())
                        applied = next
                    }
                }
            }
            val listener = object : Player.Listener {
                override fun onIsPlayingChanged(isPlaying: Boolean) = update()
                override fun onVideoSizeChanged(videoSize: VideoSize) = update()
            }
            val mode = Consumer<PictureInPictureModeChangedInfo> { inPip = it.isInPictureInPictureMode }
            val leave = Runnable {
                if (Build.VERSION.SDK_INT < 31 && player.isPlaying && !activity.isFinishing) {
                    activity.tryPip { activity.enterPictureInPictureMode(player.pipWindow(false, surface).params()) }
                }
            }
            val layout = View.OnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
                if (!activity.isInPictureInPictureMode) update()
            }
            surface?.addOnLayoutChangeListener(layout)
            activity.addOnPictureInPictureModeChangedListener(mode)
            activity.addOnUserLeaveHintListener(leave)
            player.addListener(listener)
            update()
            onDispose {
                surface?.removeOnLayoutChangeListener(layout)
                activity.removeOnPictureInPictureModeChangedListener(mode)
                activity.removeOnUserLeaveHintListener(leave)
                player.removeListener(listener)
                if (Build.VERSION.SDK_INT >= 31 && !activity.isFinishing) {
                    activity.tryPip {
                        activity.setPictureInPictureParams(PictureInPictureParams.Builder().setAutoEnterEnabled(false).build())
                    }
                }
            }
        }
    }
    return canPip && inPip
}
