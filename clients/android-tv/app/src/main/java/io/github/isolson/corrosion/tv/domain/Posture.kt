package io.github.isolson.corrosion.tv.domain

import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf

/**
 * Device posture used by the native players to adapt layout across Android TV, Surface Duo,
 * Galaxy Z Fold/Flip, Pixel Fold, OnePlus Open, tablets, and phones.
 */
@Immutable
sealed interface DevicePosture {
    /** Android TV or a device with no touchscreen: D-pad layout with TV overscan. */
    data object Normal : DevicePosture

    /**
     * Horizontal fold/hinge ("Laptop" / Tabletop / Flex mode):
     * unobstructed video on top, black hinge dead-zone, companion deck on bottom.
     */
    @Immutable
    data class Clamshell(val topHeightPx: Int, val hingeHeightPx: Int) : DevicePosture

    /**
     * Vertical fold/hinge (Book mode):
     * unobstructed video on left, black hinge dead-zone, companion deck on right.
     */
    @Immutable
    data class Book(val leftWidthPx: Int, val hingeWidthPx: Int) : DevicePosture

    /**
     * Any single-pane touchscreen: Surface Duo tent or single screen, flat or folded-shut foldables
     * and their cover screens, phones, and tablets. Full-bleed video with a tap-to-reveal touch HUD.
     */
    data object Tent : DevicePosture
}

/** Pure, framework-free snapshot of a Jetpack WindowManager `FoldingFeature`, in window coordinates. */
@Immutable
data class FoldBounds(
    val isHorizontal: Boolean,
    val isHalfOpened: Boolean,
    val isSeparating: Boolean,
    val left: Int,
    val top: Int,
    val right: Int,
    val bottom: Int,
)

/**
 * Classify the active [DevicePosture] from the device type, window size, and optional fold bounds.
 *
 * - Android TV or a device with no touchscreen resolves to [DevicePosture.Normal].
 * - An active fold (`isHalfOpened || isSeparating`) inside the window resolves to
 *   [DevicePosture.Clamshell] (horizontal) or [DevicePosture.Book] (vertical). Surface Duo reports
 *   `isSeparating` even when flat at 180°; Galaxy Z Fold, Pixel Fold, and OnePlus Open report `isHalfOpened`.
 * - Every other touchscreen resolves to [DevicePosture.Tent].
 */
fun classifyPosture(
    isTelevision: Boolean,
    hasTouchscreen: Boolean,
    windowWidthPx: Int,
    windowHeightPx: Int,
    fold: FoldBounds?,
): DevicePosture {
    if (isTelevision || !hasTouchscreen) return DevicePosture.Normal

    if (fold != null && (fold.isHalfOpened || fold.isSeparating)) {
        if (fold.isHorizontal && fold.top > 0 && fold.bottom < windowHeightPx) {
            return DevicePosture.Clamshell(
                topHeightPx = fold.top,
                hingeHeightPx = (fold.bottom - fold.top).coerceAtLeast(0),
            )
        }
        if (!fold.isHorizontal && fold.left > 0 && fold.right < windowWidthPx) {
            return DevicePosture.Book(
                leftWidthPx = fold.left,
                hingeWidthPx = (fold.right - fold.left).coerceAtLeast(0),
            )
        }
    }

    return DevicePosture.Tent
}

val LocalDevicePosture = compositionLocalOf<DevicePosture> { DevicePosture.Normal }
