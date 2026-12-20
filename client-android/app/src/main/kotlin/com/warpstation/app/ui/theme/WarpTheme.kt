package com.warpstation.app.ui.theme

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.animation.core.Spring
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontWeight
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
 * Lightweight Space + GameBoy Phosphor dual-nebula backdrop (zero per-frame allocations for 120fps scrolling).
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
                        center = Offset(size.width * 0.25f, 0f),
                        radius = size.maxDimension * 0.85f,
                    ),
                )
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(WarpColors.Secondary.copy(alpha = 0.08f), Color.Transparent),
                        center = Offset(size.width * 0.85f, size.height * 0.15f),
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
