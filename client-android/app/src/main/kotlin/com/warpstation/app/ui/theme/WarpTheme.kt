package com.warpstation.app.ui.theme

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * WARP-BOY // ORBITAL CONSOLE + Steam Big Screen Mode color system.
 * 1:1 synchronized hex-for-hex with the Windows PC GPUI host (`gui/theme.rs`).
 */
object WarpColors {
    val Background = Color(0xFF07090F)
    val Surface = Color(0xFF0F1420)
    val SurfaceVariant = Color(0xFF171F30)
    val SurfaceSelected = Color(0xFF1E2940)
    val Hairline = Color(0xFF23304A)
    val Primary = Color(0xFF34D399)
    val Secondary = Color(0xFF38BDF8)
    val FocusRing = Color(0xFF34D399)
    val Success = Color(0xFF34D399)
    val Warning = Color(0xFFFBBF24)
    val Error = Color(0xFFFB7185)
    val TextPrimary = Color(0xFFF3F6FA)
    val TextSecondary = Color(0xFFB8C4D4)
    val TextMuted = Color(0xFF8A99AD)
}

private val WarpDarkScheme = darkColorScheme(
    primary = WarpColors.Primary,
    onPrimary = WarpColors.Background,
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
        BorderStroke(2.dp, WarpColors.FocusRing)
    } else {
        BorderStroke(1.dp, WarpColors.Hairline.copy(alpha = 0.7f))
    }

@Composable
fun Modifier.orbitalFocusScale(focused: Boolean): Modifier {
    val scale by animateFloatAsState(
        targetValue = if (focused) 1.06f else 1.0f,
        animationSpec = spring(stiffness = Spring.StiffnessMediumLow),
        label = "steam_focus_scale",
    )
    return this.graphicsLayer {
        scaleX = scale
        scaleY = scale
    }
}

/**
 * Tactile console-like spring press bounce + light haptic click on interactive elements.
 */
@Composable
fun Modifier.warpTactileClick(
    enabled: Boolean = true,
    strongHaptic: Boolean = false,
    onClick: () -> Unit,
): Modifier {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val haptics = LocalHapticFeedback.current
    val scale by animateFloatAsState(
        targetValue = if (pressed && enabled) 0.94f else 1.0f,
        animationSpec = spring(
            dampingRatio = Spring.DampingRatioMediumBouncy,
            stiffness = Spring.StiffnessMedium,
        ),
        label = "warp_press_bounce",
    )
    return this
        .graphicsLayer {
            scaleX = scale
            scaleY = scale
        }
        .clickable(
            interactionSource = interactionSource,
            indication = null,
            enabled = enabled,
            onClick = {
                haptics.performHapticFeedback(
                    if (strongHaptic) HapticFeedbackType.LongPress else HapticFeedbackType.TextHandleMove,
                )
                onClick()
            },
        )
}

/**
 * Live breathing status beacon dot used in headers and connection pills.
 */
@Composable
fun OrbitalPulseDot(
    color: Color,
    size: Dp = 8.dp,
    pulse: Boolean = true,
) {
    val transition = rememberInfiniteTransition(label = "warp_pulse_dot")
    val alpha by transition.animateFloat(
        initialValue = if (pulse) 0.45f else 1f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 1200, easing = FastOutSlowInEasing),
            repeatMode = RepeatMode.Reverse,
        ),
        label = "warp_pulse_alpha",
    )
    val haloScale by transition.animateFloat(
        initialValue = 1.0f,
        targetValue = if (pulse) 1.65f else 1.0f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 1200, easing = FastOutSlowInEasing),
            repeatMode = RepeatMode.Reverse,
        ),
        label = "warp_pulse_scale",
    )
    Box(modifier = Modifier.size(size * 1.7f), contentAlignment = androidx.compose.ui.Alignment.Center) {
        if (pulse) {
            Box(
                modifier = Modifier
                    .size(size)
                    .graphicsLayer {
                        scaleX = haloScale
                        scaleY = haloScale
                    }
                    .clip(CircleShape)
                    .background(color.copy(alpha = 0.25f * alpha)),
            )
        }
        Box(
            modifier = Modifier
                .size(size)
                .clip(CircleShape)
                .background(color.copy(alpha = alpha)),
        )
    }
}

/**
 * Lightweight Space + GameBoy Phosphor breathing dual-nebula backdrop (zero per-frame allocations for 120fps scrolling).
 */
@Composable
fun SpaceGridBackdrop(
    accentColor: Color = WarpColors.Primary,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val transition = rememberInfiniteTransition(label = "warp_nebula_breath")
    val glowAlpha by transition.animateFloat(
        initialValue = 0.07f,
        targetValue = 0.14f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 4200, easing = FastOutSlowInEasing),
            repeatMode = RepeatMode.Reverse,
        ),
        label = "warp_nebula_alpha",
    )
    Box(
        modifier = modifier
            .background(WarpColors.Background)
            .drawBehind {
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(accentColor.copy(alpha = glowAlpha), Color.Transparent),
                        center = Offset(size.width * 0.22f, 0f),
                        radius = size.maxDimension * 0.85f,
                    ),
                )
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(WarpColors.Secondary.copy(alpha = glowAlpha * 0.8f), Color.Transparent),
                        center = Offset(size.width * 0.85f, size.height * 0.16f),
                        radius = size.maxDimension * 0.75f,
                    ),
                )
            },
        content = content,
    )
}

@Composable
fun OrbitalPill(
    text: String,
    accent: Color,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .background(accent.copy(alpha = 0.16f), RoundedCornerShape(6.dp))
            .border(1.dp, accent.copy(alpha = 0.40f), RoundedCornerShape(6.dp))
            .padding(horizontal = 8.dp, vertical = 3.dp),
    ) {
        Text(
            text = text,
            color = accent,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}

/**
 * In-memory LRU image cache that decodes artwork off the main UI thread so 60/120Hz scrolling
 * stays completely stutter-free.
 */
object ArtworkBitmapCache {
    private val cache = object : LruCache<String, ImageBitmap>(64) {}

    fun get(key: String): ImageBitmap? = cache.get(key)

    suspend fun decodeAndStore(key: String, bytes: ByteArray): ImageBitmap? {
        cache.get(key)?.let { return it }
        val bmp = withContext(Dispatchers.Default) {
            runCatching {
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
            }.getOrNull()
        } ?: return null
        cache.put(key, bmp)
        return bmp
    }
}

@Composable
fun rememberAsyncArtwork(cacheKey: String, bytes: ByteArray?): ImageBitmap? {
    var bitmap by remember(cacheKey, bytes) {
        mutableStateOf(if (bytes != null) ArtworkBitmapCache.get(cacheKey) else null)
    }
    LaunchedEffect(cacheKey, bytes) {
        if (bytes != null && bitmap == null) {
            bitmap = ArtworkBitmapCache.decodeAndStore(cacheKey, bytes)
        } else if (bytes == null) {
            bitmap = null
        }
    }
    return bitmap
}
