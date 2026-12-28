package io.github.isolson.corrosion.tv.ui

import androidx.compose.foundation.BorderStroke
import io.github.isolson.corrosion.tv.domain.DevicePosture
import io.github.isolson.corrosion.tv.domain.LocalDevicePosture
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Border
import androidx.tv.material3.Glow
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.darkColorScheme

/** Tokens from docs/apple-tv-ui-spec.md § 3, in dp for a 960×540 dp TV canvas. */
object Tokens {
    val Canvas = Color(0xFF050506)
    val Surface = Color(0xFF0F1013)
    val Text = Color(0xFFF5F5F7)
    val Text2 = Color(0xADF5F5F7)
    val Text3 = Color(0x73F5F5F7)
    val Glass = Color(0x1AFFFFFF)
    val GlassStrong = Color(0x29FFFFFF)
    val Accent = Color(0xFFE8803A)
    val Verdigris = Color(0xFF2FBF9A)
    val Ink = Color(0xFF0A0A0C)

    val SafeX @Composable get() = if (touchLayout) 16.dp else 48.dp
    val SafeY = 27.dp
    val RailGap = 14.dp
    val SectionGap = 28.dp
    val PosterWidth = 128.dp
    val UpNextWidth = 228.dp
    val Radius = 8.dp
    val CardShape = RoundedCornerShape(Radius)
    const val FocusScale = 1.08f

    val FocusBorder = Border(BorderStroke(2.dp, Color.White.copy(alpha = .55f)), shape = CardShape)
    val FocusGlow = Glow(elevationColor = Color.White.copy(alpha = .18f), elevation = 10.dp)

    val HeroTitle = TextStyle(fontSize = 38.sp, fontWeight = FontWeight.ExtraBold, letterSpacing = (-1).sp, lineHeight = 40.sp)
    val DetailTitle = TextStyle(fontSize = 32.sp, fontWeight = FontWeight.ExtraBold, letterSpacing = (-.6).sp)
    val ShelfTitle = TextStyle(fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    val Meta = TextStyle(fontSize = 10.sp, fontWeight = FontWeight.SemiBold, letterSpacing = .6.sp)
    val Body = TextStyle(fontSize = 11.sp, lineHeight = 15.sp)
    val Caption = TextStyle(fontSize = 9.sp, fontWeight = FontWeight.SemiBold)
    val Label = TextStyle(fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
    val MonoCaption = Caption.copy(fontFamily = FontFamily.Monospace)
    val MonoLabel = Label.copy(fontFamily = FontFamily.Monospace)
    val Code = TextStyle(fontSize = 44.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, letterSpacing = 8.sp)
}

internal val touchLayout: Boolean
    @Composable get() = LocalDevicePosture.current !is DevicePosture.Normal

@Composable
fun CorrosionTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = darkColorScheme(
            primary = Color.White,
            onPrimary = Tokens.Ink,
            background = Tokens.Canvas,
            onBackground = Tokens.Text,
            surface = Tokens.Surface,
            onSurface = Tokens.Text,
            surfaceVariant = Tokens.Glass,
            onSurfaceVariant = Tokens.Text2,
            border = Color.White.copy(alpha = .55f),
        ),
    ) {
        if (touchLayout) {
            androidx.compose.material3.MaterialTheme(
                colorScheme = androidx.compose.material3.darkColorScheme(
                    primary = Tokens.Accent, onPrimary = Tokens.Ink,
                    secondaryContainer = Tokens.Accent, onSecondaryContainer = Tokens.Ink,
                    background = Tokens.Canvas, surface = Tokens.Surface, onSurface = Tokens.Text,
                ),
                content = content,
            )
        } else content()
    }
}
