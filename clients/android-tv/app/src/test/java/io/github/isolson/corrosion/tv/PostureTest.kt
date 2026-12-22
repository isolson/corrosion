package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Item
import io.github.isolson.corrosion.tv.domain.DevicePosture
import io.github.isolson.corrosion.tv.domain.FoldBounds
import io.github.isolson.corrosion.tv.domain.GuideRow
import io.github.isolson.corrosion.tv.domain.classifyPosture
import io.github.isolson.corrosion.tv.ui.filterGuideRows
import io.github.isolson.corrosion.tv.ui.formatDurationMs
import org.junit.Assert.assertEquals
import org.junit.Test

class PostureTest {

    private fun touch(width: Int, height: Int, fold: FoldBounds? = null) =
        classifyPosture(isTelevision = false, hasTouchscreen = true, windowWidthPx = width, windowHeightPx = height, fold = fold)

    private fun hFold(top: Int, bottom: Int, width: Int, halfOpened: Boolean, separating: Boolean) =
        FoldBounds(isHorizontal = true, isHalfOpened = halfOpened, isSeparating = separating, left = 0, top = top, right = width, bottom = bottom)

    private fun vFold(left: Int, right: Int, height: Int, halfOpened: Boolean, separating: Boolean) =
        FoldBounds(isHorizontal = false, isHalfOpened = halfOpened, isSeparating = separating, left = left, top = 0, right = right, bottom = height)

    @Test
    fun androidTvAndNonTouchDevicesAreNormal() {
        val fold = hFold(top = 540, bottom = 540, width = 1920, halfOpened = true, separating = true)
        assertEquals(
            DevicePosture.Normal,
            classifyPosture(isTelevision = true, hasTouchscreen = false, windowWidthPx = 1920, windowHeightPx = 1080, fold = null),
        )
        // TV wins over a reported fold and over a touchscreen.
        assertEquals(
            DevicePosture.Normal,
            classifyPosture(isTelevision = true, hasTouchscreen = true, windowWidthPx = 1920, windowHeightPx = 1080, fold = fold),
        )
        // Set-top box or Chromebook with no touchscreen that does not report TV mode.
        assertEquals(
            DevicePosture.Normal,
            classifyPosture(isTelevision = false, hasTouchscreen = false, windowWidthPx = 1920, windowHeightPx = 1080, fold = null),
        )
    }

    @Test
    fun everySinglePaneTouchscreenGetsTouchControls() {
        // Surface Duo tent mode: single landscape screen, 720×540 dp at 2.5x.
        assertEquals(DevicePosture.Tent, touch(1800, 1350))
        // Surface Duo single screen in portrait.
        assertEquals(DevicePosture.Tent, touch(1350, 1800))
        // Pixel Fold unfolded flat (~841×701 dp at 2.625x): FLAT, non-separating fold.
        assertEquals(DevicePosture.Tent, touch(2208, 1840, hFold(top = 920, bottom = 920, width = 2208, halfOpened = false, separating = false)))
        // Galaxy Z Fold unfolded flat (~725×604 dp at 3x): FLAT, non-separating vertical fold.
        assertEquals(DevicePosture.Tent, touch(2176, 1812, vFold(left = 1088, right = 1088, height = 1812, halfOpened = false, separating = false)))
        // Galaxy Z Fold cover screen (no fold on that display).
        assertEquals(DevicePosture.Tent, touch(904, 2316))
        // Phone portrait, phone landscape, and a flat tablet.
        assertEquals(DevicePosture.Tent, touch(1080, 2400))
        assertEquals(DevicePosture.Tent, touch(2400, 1080))
        assertEquals(DevicePosture.Tent, touch(2560, 1600))
    }

    @Test
    fun horizontalFoldIsClamshell() {
        // Surface Duo spanned double-landscape: 84 px hinge at y=1350..1434, flat (separating) and half-opened.
        val duo = hFold(top = 1350, bottom = 1434, width = 1800, halfOpened = false, separating = true)
        assertEquals(DevicePosture.Clamshell(topHeightPx = 1350, hingeHeightPx = 84), touch(1800, 2784, duo))
        assertEquals(DevicePosture.Clamshell(topHeightPx = 1350, hingeHeightPx = 84), touch(1800, 2784, duo.copy(isHalfOpened = true)))
        // Galaxy Z Fold / Pixel Fold tabletop: HALF_OPENED with a 0 px crease.
        assertEquals(
            DevicePosture.Clamshell(topHeightPx = 906, hingeHeightPx = 0),
            touch(2176, 1812, hFold(top = 906, bottom = 906, width = 2176, halfOpened = true, separating = false)),
        )
    }

    @Test
    fun verticalFoldIsBook() {
        // Surface Duo spanned dual-portrait: 84 px vertical hinge.
        assertEquals(
            DevicePosture.Book(leftWidthPx = 1350, hingeWidthPx = 84),
            touch(2784, 1800, vFold(left = 1350, right = 1434, height = 1800, halfOpened = false, separating = true)),
        )
        // Galaxy Z Fold half-opened book with a 0 px crease.
        assertEquals(
            DevicePosture.Book(leftWidthPx = 1088, hingeWidthPx = 0),
            touch(2176, 1812, vFold(left = 1088, right = 1088, height = 1812, halfOpened = true, separating = true)),
        )
    }

    @Test
    fun foldOutsideWindowFallsBackToTouch() {
        // Fold on the window edge (e.g. app on one pane in split-screen): touch HUD, never the D-pad layout.
        assertEquals(DevicePosture.Tent, touch(1800, 2400, hFold(top = 0, bottom = 2400, width = 1800, halfOpened = true, separating = true)))
        assertEquals(DevicePosture.Tent, touch(1350, 1800, vFold(left = 1350, right = 1434, height = 1800, halfOpened = false, separating = true)))
    }

    @Test
    fun companionFilterAndDurationFormatting() {
        val rows = listOf(
            GuideRow(Item("c1", name = "ESPN HD", number = "206"), Item("p1", name = "SportsCenter"), null),
            GuideRow(Item("c2", name = "PBS Kids", number = "12"), Item("p2", name = "Wild Kratts"), null),
            GuideRow(Item("c3", name = "Local News", number = "4"), null, null),
        )
        assertEquals(3, filterGuideRows(rows, "").size)
        assertEquals(listOf("c1"), filterGuideRows(rows, "206").map { it.channel.id })
        assertEquals(listOf("c2"), filterGuideRows(rows, "pbs").map { it.channel.id })
        assertEquals(listOf("c1"), filterGuideRows(rows, "sportscenter").map { it.channel.id })
        assertEquals(emptyList<String>(), filterGuideRows(rows, "nonexistent").map { it.channel.id })

        assertEquals("0:00", formatDurationMs(0L))
        assertEquals("0:00", formatDurationMs(-5_000L))
        assertEquals("1:05", formatDurationMs(65_000L))
        assertEquals("1:02:03", formatDurationMs(3_723_000L))
    }
}
