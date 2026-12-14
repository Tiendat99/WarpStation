package com.warpstation.app.ui.theme

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

object WarpColors {
    val Background = Color(0xFF07090F)
    val Surface = Color(0xFF0F1420)
    val SurfaceVariant = Color(0xFF171F30)
    val Hairline = Color(0xFF23304A)
    val Primary = Color(0xFF38BDF8)
    val Secondary = Color(0xFF818CF8)
    val Success = Color(0xFF34D399)
    val Warning = Color(0xFFFBBF24)
    val Error = Color(0xFFFB7185)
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
    outline = WarpColors.Hairline,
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
        BorderStroke(1.dp, WarpColors.Hairline)
    }

@Composable
fun Modifier.orbitalFocusScale(focused: Boolean): Modifier {
    val scale by animateFloatAsState(
        targetValue = if (focused) 1.05f else 1.0f,
        animationSpec = spring(stiffness = 500f),
        label = "orbital_scale",
    )
    return this.graphicsLayer {
        scaleX = scale
        scaleY = scale
    }
}

/**
 * Subtle deep-space telemetry dot matrix + orbital radial glow canvas backdrop.
 */
@Composable
fun SpaceGridBackdrop(
    accentColor: Color = WarpColors.Primary,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    Box(
        modifier = modifier
            .background(WarpColors.Background)
            .drawBehind {
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(accentColor.copy(alpha = 0.14f), Color.Transparent),
                        center = Offset(size.width * 0.72f, size.height * 0.14f),
                        radius = size.maxDimension * 0.65f,
                    ),
                )
                val step = 28.dp.toPx()
                val dotColor = WarpColors.Hairline.copy(alpha = 0.42f)
                var y = step * 0.5f
                while (y < size.height) {
                    var x = step * 0.5f
                    while (x < size.width) {
                        drawCircle(color = dotColor, radius = 1.dp.toPx(), center = Offset(x, y))
                        x += step
                    }
                    y += step
                }
            },
        content = content,
    )
}

/**
 * Tactile Game-Boy LCD pill chip for status and compatibility badges.
 */
@Composable
fun OrbitalPill(
    text: String,
    accent: Color,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .background(accent.copy(alpha = 0.14f), RoundedCornerShape(999.dp))
            .border(1.dp, accent.copy(alpha = 0.5f), RoundedCornerShape(999.dp))
            .padding(horizontal = 8.dp, vertical = 3.dp),
    ) {
        Text(
            text = text,
            color = accent,
            fontSize = 10.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.4.sp,
        )
    }
}
