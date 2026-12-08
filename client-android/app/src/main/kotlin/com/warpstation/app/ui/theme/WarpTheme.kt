package com.warpstation.app.ui.theme

import androidx.compose.foundation.BorderStroke
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

object WarpColors {
    val Background = Color(0xFF0B0E14)
    val Surface = Color(0xFF141923)
    val SurfaceVariant = Color(0xFF1D2433)
    val Primary = Color(0xFF38BDF8)
    val Secondary = Color(0xFF818CF8)
    val Success = Color(0xFF10B981)
    val Warning = Color(0xFFF59E0B)
    val Error = Color(0xFFEF4444)
    val TextPrimary = Color(0xFFF8FAFC)
    val TextMuted = Color(0xFF94A3B8)
}

private val WarpDarkScheme = darkColorScheme(
    primary = WarpColors.Primary,
    onPrimary = Color(0xFF031522),
    secondary = WarpColors.Secondary,
    background = WarpColors.Background,
    surface = WarpColors.Surface,
    surfaceVariant = WarpColors.SurfaceVariant,
    onBackground = WarpColors.TextPrimary,
    onSurface = WarpColors.TextPrimary,
    error = WarpColors.Error,
)

@Composable
fun WarpStationTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = WarpDarkScheme,
        content = content,
    )
}

fun cardFocusBorder(focused: Boolean): BorderStroke =
    if (focused) {
        BorderStroke(2.dp, WarpColors.Primary)
    } else {
        BorderStroke(1.dp, Color(0xFF283246))
    }
