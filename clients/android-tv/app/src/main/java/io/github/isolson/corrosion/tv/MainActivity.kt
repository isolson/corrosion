package io.github.isolson.corrosion.tv

import android.app.UiModeManager
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.os.Bundle
import android.view.InputDevice
import android.view.KeyEvent
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.CompositionLocalProvider
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.getValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker
import androidx.window.layout.WindowLayoutInfo
import androidx.window.layout.WindowMetricsCalculator
import coil.ImageLoader
import coil.ImageLoaderFactory
import io.github.isolson.corrosion.tv.domain.DevicePosture
import io.github.isolson.corrosion.tv.domain.FoldBounds
import io.github.isolson.corrosion.tv.domain.LocalDevicePosture
import io.github.isolson.corrosion.tv.domain.classifyPosture
import io.github.isolson.corrosion.tv.ui.CorrosionRoot
import io.github.isolson.corrosion.tv.domain.DeepLink
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch

/** Resolve a browser link to the same task as the platform launcher, without opening a second player. */
class LinkActivity : android.app.Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (intent.action == Intent.ACTION_VIEW && DeepLink.parse(intent.dataString) != null) {
            val tv = getSystemService(UiModeManager::class.java)?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION ||
                packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
            val target = if (tv) TvActivity::class.java else MainActivity::class.java
            startActivity(Intent(this, target).setAction(Intent.ACTION_VIEW).setData(intent.data))
        }
        finish()
    }
}

/** The Leanback launcher never advertises media PiP on TV. */
class TvActivity : MainActivity()

open class MainActivity : ComponentActivity() {
    private val destinations = Channel<DeepLink>(Channel.CONFLATED)
    private val links = destinations.receiveAsFlow()
    private val postureState = MutableStateFlow<DevicePosture>(DevicePosture.Normal)
    internal val isTv by lazy {
        this is TvActivity || getSystemService(UiModeManager::class.java)?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION ||
            (resources.configuration.uiMode and Configuration.UI_MODE_TYPE_MASK) == Configuration.UI_MODE_TYPE_TELEVISION
    }
    private val hasTouchscreen by lazy { packageManager.hasSystemFeature(PackageManager.FEATURE_TOUCHSCREEN) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) {
            acceptLink(intent)
        }
        // Touch postures go edge-to-edge; DevicePosture.Normal (TV, no touchscreen) keeps the default window.
        if (!isTv && hasTouchscreen) {
            // Compose root starts at window (0, 0), so FoldingFeature bounds line up on Android 11-15.
            val bars = SystemBarStyle.dark(Color.TRANSPARENT)
            enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
            // Deliver IME insets to Compose on API 26-29 too.
            @Suppress("DEPRECATION")
            window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        }
        val graph = (application as? CorrosionApplication)?.graph ?: AppGraph(applicationContext)
        updatePosture(null)

        // Posture follows WindowInfoTracker only. It re-emits after every rotation or resize,
        // so a stale FoldingFeature is never applied to new window metrics.
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                WindowInfoTracker.getOrCreate(this@MainActivity)
                    .windowLayoutInfo(this@MainActivity)
                    .collect(::updatePosture)
            }
        }

        setContent {
            val posture by postureState.collectAsStateWithLifecycle()
            CompositionLocalProvider(LocalDevicePosture provides posture) {
                CorrosionRoot(graph, links)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        acceptLink(intent)
    }

    internal var playerKey: ((Int) -> Boolean)? = null

    // Consume the complete press, including repeats and key-up, even if Escape closes the player.
    private val handledKeys = mutableSetOf<Int>()

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus) handledKeys.clear()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val key = event.keyCode
        if (event.action == KeyEvent.ACTION_UP && handledKeys.remove(key)) return true
        if (event.action == KeyEvent.ACTION_DOWN && !isTv && hasTouchscreen && !isInPictureInPictureMode) {
            if (event.repeatCount > 0 && key in handledKeys) return true
            if (event.repeatCount == 0) {
                handledKeys.remove(key)
                val handled = when {
                    event.hasModifiers(KeyEvent.META_CTRL_ON) -> followShortcut(key)
                    event.hasNoModifiers() && event.isFromSource(InputDevice.SOURCE_KEYBOARD) ->
                        playerKey?.invoke(key) == true
                    else -> false
                }
                if (handled) {
                    handledKeys.add(key)
                    return true
                }
            }
        }
        return super.dispatchKeyEvent(event)
    }

    private fun followShortcut(key: Int): Boolean {
        val link = keyboardDestination(key) ?: return false
        val session = (application as? CorrosionApplication)?.graph?.session ?: return false
        return link.allowed(session) && destinations.trySend(link).isSuccess
    }

    private fun acceptLink(intent: Intent) {
        if (intent.action == Intent.ACTION_VIEW) {
            DeepLink.parse(intent.dataString)?.let { destinations.trySend(it) }
        }
    }

    private fun updatePosture(layoutInfo: WindowLayoutInfo?) {
        val bounds = WindowMetricsCalculator.getOrCreate().computeCurrentWindowMetrics(this).bounds
        val fold = layoutInfo?.displayFeatures
            ?.filterIsInstance<FoldingFeature>()
            ?.firstOrNull()
            ?.toFoldBounds()

        postureState.value = classifyPosture(
            isTelevision = isTv,
            hasTouchscreen = hasTouchscreen,
            windowWidthPx = bounds.width(),
            windowHeightPx = bounds.height(),
            fold = fold,
        )
    }
}

internal fun keyboardDestination(keyCode: Int): DeepLink? = when (keyCode) {
    KeyEvent.KEYCODE_1 -> DeepLink.Section.Movies
    KeyEvent.KEYCODE_2 -> DeepLink.Section.Shows
    KeyEvent.KEYCODE_3 -> DeepLink.Section.Live
    KeyEvent.KEYCODE_F -> DeepLink.Search()
    KeyEvent.KEYCODE_COMMA -> DeepLink.Section.Settings
    else -> null
}

private fun FoldingFeature.toFoldBounds(): FoldBounds = FoldBounds(
    isHorizontal = orientation == FoldingFeature.Orientation.HORIZONTAL,
    isHalfOpened = state == FoldingFeature.State.HALF_OPENED,
    isSeparating = isSeparating,
    left = bounds.left,
    top = bounds.top,
    right = bounds.right,
    bottom = bounds.bottom,
)

class CorrosionApplication : android.app.Application(), ImageLoaderFactory {
    val graph by lazy { AppGraph(this) }

    /** Coil shares the pooled OkHttpClient, RAM/disk caches, and anonymous MediaBrowser header. */
    override fun newImageLoader(): ImageLoader = graph.imageLoader
}
