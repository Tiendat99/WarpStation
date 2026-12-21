package com.warpstation.app.display

import android.app.Activity
import android.app.GameManager
import android.app.GameState
import android.content.Context
import android.net.wifi.WifiManager
import android.os.Build
import android.os.PowerManager
import android.view.Display
import android.view.Surface
import android.view.WindowManager
import com.warpstation.proto.tls.ClientDisplayProfile
import com.warpstation.proto.tls.DisplayOrientation
import com.warpstation.proto.tls.HdrCapabilities
import com.warpstation.proto.tls.RenderScalePreset
import com.warpstation.proto.tls.SafeInsets
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * Probes real `Display.getSupportedModes()`, `HdrCapabilities`, and `DisplayCutout` safe insets
 * to construct `ClientDisplayProfile`, and locks SoC/Wi-Fi/refresh rate (`docs/PLAN.md §5.2 & §8.6`).
 */
object DisplayProfileProbe {
    @Suppress("DEPRECATION")
    fun currentDisplay(context: Context): Display? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            runCatching { context.display }.getOrNull()
        } else {
            (context.getSystemService(Context.WINDOW_SERVICE) as? WindowManager)?.defaultDisplay
        }

    fun inspectProfile(
        activity: Activity,
        clientUuid: String,
        renderScalePreset: RenderScalePreset,
        preferredFps: Int,
    ): ClientDisplayProfile {
        val display = currentDisplay(activity)
        val modes = display?.supportedModes?.toList().orEmpty()
        val bestAreaMode = modes.maxByOrNull { it.physicalWidth * it.physicalHeight }

        val nativeWidth = bestAreaMode?.physicalWidth?.takeIf { it > 0 } ?: 1920
        val nativeHeight = bestAreaMode?.physicalHeight?.takeIf { it > 0 } ?: 1080
        val refreshRates = modes
            .map { it.refreshRate }
            .distinctBy { (it * 10f).roundToInt() }
            .sorted()
            .ifEmpty { listOf(60f) }

        val hdrCaps = readHdrCapabilities(display)
        val safeInsets = readCutoutInsets(activity)

        val orientation = if (nativeWidth < nativeHeight) {
            DisplayOrientation.Portrait
        } else {
            DisplayOrientation.Landscape
        }

        return ClientDisplayProfile(
            clientUuid = clientUuid,
            nativeWidth = nativeWidth,
            nativeHeight = nativeHeight,
            renderScalePreset = renderScalePreset,
            supportedRefreshRates = refreshRates,
            preferredFps = preferredFps,
            hdrCapabilities = hdrCaps,
            orientation = orientation,
            safeInsets = safeInsets,
        )
    }

    @Suppress("DEPRECATION")
    private fun readHdrCapabilities(display: Display?): HdrCapabilities {
        val hdr = display?.hdrCapabilities ?: return HdrCapabilities(hdr10 = false, maxLuminanceNits = 400, sdr10Bit = false)
        val types = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            display.mode?.supportedHdrTypes ?: hdr.supportedHdrTypes
        } else {
            hdr.supportedHdrTypes
        }
        val hdr10 = types.contains(Display.HdrCapabilities.HDR_TYPE_HDR10) ||
            types.contains(Display.HdrCapabilities.HDR_TYPE_HDR10_PLUS)
        val nits = hdr.desiredMaxLuminance.takeIf { it > 100f }?.roundToInt() ?: if (hdr10) 1000 else 400
        return HdrCapabilities(hdr10 = hdr10, maxLuminanceNits = nits, sdr10Bit = hdr10)
    }

    private fun readCutoutInsets(activity: Activity): SafeInsets {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val cutout = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                activity.windowManager.currentWindowMetrics.windowInsets.displayCutout
            } else {
                activity.window?.decorView?.rootWindowInsets?.displayCutout
            }
            if (cutout != null) {
                return SafeInsets(
                    left = cutout.safeInsetLeft,
                    top = cutout.safeInsetTop,
                    right = cutout.safeInsetRight,
                    bottom = cutout.safeInsetBottom,
                )
            }
        }
        return SafeInsets()
    }

    /**
     * Locks refresh rate on both `WindowManager.LayoutParams.preferredDisplayModeId` (for
     * ColorOS/MediaTek displays) and `Surface.setFrameRate(..., CHANGE_FRAME_RATE_ALWAYS)` (Android 15+ 60Hz bypass).
     */
    fun lockRefreshRate(activity: Activity, surface: Surface?, targetFps: Int) {
        val display = currentDisplay(activity)
        val modes = display?.supportedModes?.toList().orEmpty()
        val maxArea = modes.maxOfOrNull { it.physicalWidth.toLong() * it.physicalHeight.toLong() } ?: 0L
        val bestMode = modes.minByOrNull { mode ->
            val area = mode.physicalWidth.toLong() * mode.physicalHeight.toLong()
            val areaPenalty = if (area >= maxArea) 0f else 1000f
            abs(mode.refreshRate - targetFps.toFloat()) + areaPenalty
        }
        if (bestMode != null) {
            activity.runOnUiThread {
                if (activity.isDestroyed || activity.isFinishing) return@runOnUiThread
                val attrs = activity.window.attributes
                attrs.preferredDisplayModeId = bestMode.modeId
                activity.window.attributes = attrs
            }
        }

        if (surface != null && surface.isValid) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                runCatching {
                    surface.setFrameRate(
                        targetFps.toFloat(),
                        Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE,
                        Surface.CHANGE_FRAME_RATE_ALWAYS,
                    )
                }
            } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                runCatching {
                    surface.setFrameRate(
                        targetFps.toFloat(),
                        Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE,
                    )
                }
            }
        }
    }
}

/**
 * Acquires Android `WIFI_MODE_FULL_LOW_LATENCY`, `GameManager` gameplay mode, and sustained performance mode.
 */
class StreamPowerAndWifiGuard(private val activity: Activity) {
    private var wifiLock: WifiManager.WifiLock? = null

    fun acquire() {
        val wifiMgr = activity.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        if (wifiMgr != null) {
            val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                WifiManager.WIFI_MODE_FULL_LOW_LATENCY
            } else {
                @Suppress("DEPRECATION")
                WifiManager.WIFI_MODE_FULL_HIGH_PERF
            }
            runCatching {
                wifiLock = wifiMgr.createWifiLock(mode, "WarpStation:LowLatency").apply {
                    setReferenceCounted(false)
                    acquire()
                }
            }
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val gm = activity.getSystemService(GameManager::class.java)
            runCatching {
                gm?.setGameState(GameState(false, GameState.MODE_GAMEPLAY_UNINTERRUPTIBLE))
            }
        }

        val pm = activity.getSystemService(Context.POWER_SERVICE) as? PowerManager
        if (pm?.isSustainedPerformanceModeSupported == true) {
            runCatching { activity.window.setSustainedPerformanceMode(true) }
        }
    }

    fun release() {
        runCatching {
            if (wifiLock?.isHeld == true) wifiLock?.release()
        }
        wifiLock = null
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val gm = activity.getSystemService(GameManager::class.java)
            runCatching {
                gm?.setGameState(GameState(false, GameState.MODE_NONE))
            }
        }
        val pm = activity.getSystemService(Context.POWER_SERVICE) as? PowerManager
        if (pm?.isSustainedPerformanceModeSupported == true && !activity.isDestroyed) {
            runCatching { activity.window.setSustainedPerformanceMode(false) }
        }
    }
}
