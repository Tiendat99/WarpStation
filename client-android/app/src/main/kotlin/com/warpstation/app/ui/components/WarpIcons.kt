package com.warpstation.app.ui.components

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/**
 * Custom Orbital / Game-Boy geometric icon set (zero external icon-pack APK bloat).
 */
object WarpIcons {
    private val White = SolidColor(Color.White)

    private inline fun icon24(name: String, block: ImageVector.Builder.() -> Unit): ImageVector =
        ImageVector.Builder(
            name = name,
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply(block).build()

    val Station: ImageVector by lazy {
        icon24("Station") {
            path(stroke = White, strokeLineWidth = 1.9f, strokeLineCap = StrokeCap.Round) {
                // Orbital planet circle + ring
                moveTo(12f, 6.5f)
                arcTo(5.5f, 5.5f, 0f, true, true, 11.99f, 6.5f)
                moveTo(3f, 14.5f)
                curveTo(6.5f, 18.2f, 17.5f, 18.2f, 21f, 10.5f)
            }
        }
    }

    val Vault: ImageVector by lazy {
        icon24("Vault") {
            path(stroke = White, strokeLineWidth = 1.9f, strokeLineJoin = StrokeJoin.Round) {
                // 2x2 Cartridge Grid
                moveTo(4f, 4f); lineTo(10.5f, 4f); lineTo(10.5f, 10.5f); lineTo(4f, 10.5f); close()
                moveTo(13.5f, 4f); lineTo(20f, 4f); lineTo(20f, 10.5f); lineTo(13.5f, 10.5f); close()
                moveTo(4f, 13.5f); lineTo(10.5f, 13.5f); lineTo(10.5f, 20f); lineTo(4f, 20f); close()
                moveTo(13.5f, 13.5f); lineTo(20f, 13.5f); lineTo(20f, 20f); lineTo(13.5f, 20f); close()
            }
        }
    }

    val DockLink: ImageVector by lazy {
        icon24("DockLink") {
            path(stroke = White, strokeLineWidth = 1.9f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) {
                moveTo(4f, 5f); lineTo(20f, 5f); lineTo(20f, 15f); lineTo(4f, 15f); close()
                moveTo(8f, 19f); lineTo(16f, 19f)
                moveTo(12f, 15f); lineTo(12f, 19f)
            }
        }
    }

    val QrScan: ImageVector by lazy {
        icon24("QrScan") {
            path(stroke = White, strokeLineWidth = 2f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) {
                // Viewfinder corners
                moveTo(4f, 8f); lineTo(4f, 4f); lineTo(8f, 4f)
                moveTo(16f, 4f); lineTo(20f, 4f); lineTo(20f, 8f)
                moveTo(20f, 16f); lineTo(20f, 20f); lineTo(16f, 20f)
                moveTo(8f, 20f); lineTo(4f, 20f); lineTo(4f, 16f)
                // Inner scan line & mini finder
                moveTo(7f, 12f); lineTo(17f, 12f)
            }
        }
    }

    val Settings: ImageVector by lazy {
        icon24("Settings") {
            path(stroke = White, strokeLineWidth = 1.9f, strokeLineCap = StrokeCap.Round) {
                moveTo(4f, 7f); lineTo(20f, 7f)
                moveTo(4f, 12f); lineTo(20f, 12f)
                moveTo(4f, 17f); lineTo(20f, 17f)
            }
            path(fill = White) {
                moveTo(9f, 5f); lineTo(11f, 5f); lineTo(11f, 9f); lineTo(9f, 9f); close()
                moveTo(14f, 10f); lineTo(16f, 10f); lineTo(16f, 14f); lineTo(14f, 14f); close()
                moveTo(8f, 15f); lineTo(10f, 15f); lineTo(10f, 19f); lineTo(8f, 19f); close()
            }
        }
    }

    val Play: ImageVector by lazy {
        icon24("Play") {
            path(fill = White, pathFillType = PathFillType.NonZero) {
                moveTo(7f, 5f); lineTo(19f, 12f); lineTo(7f, 19f); close()
            }
        }
    }

    val Tune: ImageVector by lazy {
        icon24("Tune") {
            path(stroke = White, strokeLineWidth = 1.9f, strokeLineCap = StrokeCap.Round) {
                moveTo(5f, 12f); lineTo(5f, 4f)
                moveTo(5f, 20f); lineTo(5f, 16f)
                moveTo(12f, 8f); lineTo(12f, 4f)
                moveTo(12f, 20f); lineTo(12f, 12f)
                moveTo(19f, 14f); lineTo(19f, 4f)
                moveTo(19f, 20f); lineTo(19f, 18f)
                moveTo(3f, 14f); lineTo(7f, 14f)
                moveTo(10f, 10f); lineTo(14f, 10f)
                moveTo(17f, 16f); lineTo(21f, 16f)
            }
        }
    }

    val Gamepad: ImageVector by lazy {
        icon24("Gamepad") {
            path(stroke = White, strokeLineWidth = 1.8f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) {
                moveTo(6f, 7f); lineTo(18f, 7f)
                curveTo(20.5f, 7f, 22f, 9.2f, 21.5f, 12.5f)
                lineTo(20.8f, 16.5f)
                curveTo(20.4f, 18.2f, 18.8f, 19f, 17.5f, 18f)
                lineTo(15f, 15.5f); lineTo(9f, 15.5f)
                lineTo(6.5f, 18f)
                curveTo(5.2f, 19f, 3.6f, 18.2f, 3.2f, 16.5f)
                lineTo(2.5f, 12.5f)
                curveTo(2f, 9.2f, 3.5f, 7f, 6f, 7f)
                moveTo(6.5f, 11.2f); lineTo(9.5f, 11.2f)
                moveTo(8f, 9.7f); lineTo(8f, 12.7f)
            }
            path(fill = White) {
                moveTo(15.2f, 12.2f); lineTo(16.6f, 12.2f); lineTo(16.6f, 13.6f); lineTo(15.2f, 13.6f); close()
                moveTo(17.4f, 9.8f); lineTo(18.8f, 9.8f); lineTo(18.8f, 11.2f); lineTo(17.4f, 11.2f); close()
            }
        }
    }

    val WakePower: ImageVector by lazy {
        icon24("WakePower") {
            path(stroke = White, strokeLineWidth = 2f, strokeLineCap = StrokeCap.Round) {
                moveTo(12f, 3f); lineTo(12f, 11f)
                moveTo(7.2f, 6.2f)
                arcTo(7.5f, 7.5f, 0f, true, false, 16.8f, 6.2f)
            }
        }
    }

    val Update: ImageVector by lazy {
        icon24("Update") {
            path(stroke = White, strokeLineWidth = 2f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) {
                moveTo(12f, 4f); lineTo(12f, 15f)
                moveTo(7.5f, 10.5f); lineTo(12f, 15f); lineTo(16.5f, 10.5f)
                moveTo(5f, 19f); lineTo(19f, 19f)
            }
        }
    }

    val Refresh: ImageVector by lazy {
        icon24("Refresh") {
            path(stroke = White, strokeLineWidth = 1.9f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) {
                moveTo(20f, 12f)
                arcTo(8f, 8f, 0f, true, true, 17.5f, 6.2f)
                moveTo(20f, 4f); lineTo(20f, 8.5f); lineTo(15.5f, 8.5f)
            }
        }
    }

    val Search: ImageVector by lazy {
        icon24("Search") {
            path(stroke = White, strokeLineWidth = 1.9f, strokeLineCap = StrokeCap.Round) {
                moveTo(10.5f, 4.5f)
                arcTo(6f, 6f, 0f, true, true, 10.49f, 4.5f)
                moveTo(15f, 15f); lineTo(20f, 20f)
            }
        }
    }

    val Info: ImageVector by lazy {
        icon24("Info") {
            path(stroke = White, strokeLineWidth = 1.9f, strokeLineCap = StrokeCap.Round) {
                moveTo(12f, 3.5f)
                arcTo(8.5f, 8.5f, 0f, true, true, 11.99f, 3.5f)
                moveTo(12f, 11f); lineTo(12f, 16.5f)
                moveTo(12f, 7.8f); lineTo(12f, 8.2f)
            }
        }
    }

    val Close: ImageVector by lazy {
        icon24("Close") {
            path(stroke = White, strokeLineWidth = 2f, strokeLineCap = StrokeCap.Round) {
                moveTo(6f, 6f); lineTo(18f, 18f)
                moveTo(18f, 6f); lineTo(6f, 18f)
            }
        }
    }

    val Flash: ImageVector by lazy {
        icon24("Flash") {
            path(stroke = White, strokeLineWidth = 1.9f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) {
                moveTo(13f, 3f); lineTo(6f, 13f); lineTo(11.5f, 13f)
                lineTo(10.5f, 21f); lineTo(18f, 11f); lineTo(12.5f, 11f); close()
            }
        }
    }
}
