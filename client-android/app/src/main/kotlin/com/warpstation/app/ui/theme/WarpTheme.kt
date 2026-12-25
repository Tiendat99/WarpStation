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
import androidx.compose.foundation.interaction.collectIsFocusedAsState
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Unified Violet x Emerald Palette (Dark & Light, 1:1 synced with PC GPUI `gui/theme.rs`).
 * Backed by Compose `mutableStateOf` so toggling Dark <-> Light recomposes the entire app instantly.
 */
object WarpColors {
    var isLight by mutableStateOf(false)

    val Background: Color get() = if (isLight) Color(0xFFF6F4FB) else Color(0xFF0A0812)
    val Surface: Color get() = if (isLight) Color(0xFFFFFFFF) else Color(0xFF131020)
    val SurfaceVariant: Color get() = if (isLight) Color(0xFFEDE9FE) else Color(0xFF1A152C)
    val SurfaceSelected: Color get() = if (isLight) Color(0xFFE2DCF8) else Color(0xFF241D3B)
    val Hairline: Color get() = if (isLight) Color(0xFFD8D0EC) else Color(0xFF2D2448)
    val Primary: Color get() = if (isLight) Color(0xFF7C3AED) else Color(0xFFA78BFA)
    val Secondary: Color get() = if (isLight) Color(0xFF047857) else Color(0xFF34D399)
    val FocusRing: Color get() = Primary
    val Success: Color get() = if (isLight) Color(0xFF047857) else Color(0xFF34D399)
    val Warning: Color get() = if (isLight) Color(0xFFB45309) else Color(0xFFFBBF24)
    val Error: Color get() = if (isLight) Color(0xFFBE123C) else Color(0xFFFB7185)
    val TextPrimary: Color get() = if (isLight) Color(0xFF18122B) else Color(0xFFF5F3FF)
    val TextSecondary: Color get() = if (isLight) Color(0xFF4C4366) else Color(0xFFC4B5FD)
    val TextMuted: Color get() = if (isLight) Color(0xFF5B5273) else Color(0xFFADA6C9)
    val OnAccent: Color = Color(0xFFFFFFFF)
    val OnDarkScrim: Color = Color(0xFFF5F3FF)
}

@Composable
fun WarpStationTheme(
    isLight: Boolean = false,
    content: @Composable () -> Unit,
) {
    WarpColors.isLight = isLight
    val scheme = if (isLight) {
        androidx.compose.material3.lightColorScheme(
            primary = WarpColors.Primary,
            onPrimary = WarpColors.OnAccent,
            secondary = WarpColors.Secondary,
            background = WarpColors.Background,
            surface = WarpColors.Surface,
            surfaceVariant = WarpColors.SurfaceVariant,
            outline = WarpColors.Hairline,
            onBackground = WarpColors.TextPrimary,
            onSurface = WarpColors.TextPrimary,
            error = WarpColors.Error,
        )
    } else {
        darkColorScheme(
            primary = WarpColors.Primary,
            onPrimary = WarpColors.OnAccent,
            secondary = WarpColors.Secondary,
            background = WarpColors.Background,
            surface = WarpColors.Surface,
            surfaceVariant = WarpColors.SurfaceVariant,
            outline = WarpColors.Hairline,
            onBackground = WarpColors.TextPrimary,
            onSurface = WarpColors.TextPrimary,
            error = WarpColors.Error,
        )
    }
    MaterialTheme(
        colorScheme = scheme,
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
        targetValue = if (focused) 1.05f else 1.0f,
        animationSpec = spring(stiffness = Spring.StiffnessMediumLow),
        label = "steam_focus_scale",
    )
    return this.graphicsLayer {
        scaleX = scale
        scaleY = scale
    }
}

/**
 * Tactile console-like spring press bounce + focus ring + accessibility Role.Button + light haptic click.
 */
@Composable
fun Modifier.warpTactileClick(
    enabled: Boolean = true,
    strongHaptic: Boolean = false,
    onClick: () -> Unit,
): Modifier {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val focused by interactionSource.collectIsFocusedAsState()
    val haptics = LocalHapticFeedback.current
    val scale by animateFloatAsState(
        targetValue = if (pressed && enabled) 0.95f else 1.0f,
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
        .then(
            if (focused && enabled) {
                Modifier.border(2.dp, WarpColors.FocusRing, RoundedCornerShape(10.dp))
            } else {
                Modifier
            },
        )
        .clickable(
            interactionSource = interactionSource,
            indication = null,
            enabled = enabled,
            role = Role.Button,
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
        initialValue = if (pulse) 0.55f else 1f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 1400, easing = FastOutSlowInEasing),
            repeatMode = RepeatMode.Reverse,
        ),
        label = "warp_pulse_alpha",
    )
    Box(modifier = Modifier.size(size * 1.5f), contentAlignment = androidx.compose.ui.Alignment.Center) {
        if (pulse) {
            Box(
                modifier = Modifier
                    .size(size * 1.4f)
                    .clip(CircleShape)
                    .background(color.copy(alpha = 0.22f * alpha)),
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
 * Static Space + GameBoy Phosphor dual-nebula backdrop (zero continuous animation overhead at 120Hz).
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
                        colors = listOf(accentColor.copy(alpha = 0.10f), Color.Transparent),
                        center = Offset(size.width * 0.22f, 0f),
                        radius = size.maxDimension * 0.85f,
                    ),
                )
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(WarpColors.Secondary.copy(alpha = 0.08f), Color.Transparent),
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
 * Size-bounded in-memory LRU image cache (measured in KB) that downsamples artwork off the main
 * thread so 60/120Hz scrolling stays smooth without OOM risk.
 */
object ArtworkBitmapCache {
    private const val MAX_DECODED_DIM_PX = 1024
    private val maxCacheKb: Int = (Runtime.getRuntime().maxMemory() / 1024L / 8L)
        .toInt()
        .coerceIn(8 * 1024, 32 * 1024)

    private val cache = object : LruCache<String, ImageBitmap>(maxCacheKb) {
        override fun sizeOf(key: String, value: ImageBitmap): Int =
            ((value.width.toLong() * value.height.toLong() * 4L) / 1024L).toInt().coerceAtLeast(1)
    }

    fun get(key: String): ImageBitmap? = cache.get(key)

    suspend fun decodeAndStore(key: String, bytes: ByteArray, maxDimPx: Int = MAX_DECODED_DIM_PX): ImageBitmap? {
        cache.get(key)?.let { return it }
        val bmp = withContext(Dispatchers.Default) {
            runCatching {
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
                var sample = 1
                val largest = maxOf(bounds.outWidth, bounds.outHeight)
                if (largest > maxDimPx) {
                    while ((largest / (sample * 2)) >= maxDimPx) {
                        sample *= 2
                    }
                }
                val opts = BitmapFactory.Options().apply { inSampleSize = sample }
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)?.asImageBitmap()
            }.getOrNull()
        } ?: return null
        cache.put(key, bmp)
        return bmp
    }
}

@Composable
fun rememberAsyncArtwork(
    cacheKey: String,
    bytes: ByteArray?,
    maxDimPx: Int = 1024,
): ImageBitmap? {
    var bitmap by remember(cacheKey, bytes) {
        mutableStateOf(if (bytes != null) ArtworkBitmapCache.get(cacheKey) else null)
    }
    LaunchedEffect(cacheKey, bytes, maxDimPx) {
        if (bytes != null && bitmap == null) {
            bitmap = ArtworkBitmapCache.decodeAndStore(cacheKey, bytes, maxDimPx)
        } else if (bytes == null) {
            bitmap = null
        }
    }
    return bitmap
}
