package com.warpstation.input.haptics

import android.content.Context
import android.os.Build
import android.os.CombinedVibration
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.view.InputDevice
import kotlin.math.roundToInt

/**
 * Dispatches XInput rumble commands (`0..65535`) received from Windows Host to the
 * attached physical game controller vibrators (API 31+) or phone `VibratorManager` fallback (`docs/PLAN.md §5.2`).
 */
class HapticsController(context: Context) {
    private val appContext = context.applicationContext

    @Suppress("DEPRECATION")
    private val systemVibrator: Vibrator? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            (appContext.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
        } else {
            appContext.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
        }

    @Volatile
    var enabled: Boolean = true

    @Volatile
    private var lastActiveDeviceIds: List<Int> = emptyList()

    fun applyRumble(
        lowFreqMotor: Int,
        highFreqMotor: Int,
        activeDeviceIds: List<Int> = emptyList(),
    ) {
        if (!enabled) return
        lastActiveDeviceIds = activeDeviceIds
        val amp = combineRumbleAmplitude(lowFreqMotor, highFreqMotor)

        var dispatchedToController = false
        for (devId in activeDeviceIds) {
            val dev = InputDevice.getDevice(devId) ?: continue
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val vm = dev.vibratorManager
                if (vm.vibratorIds.isNotEmpty()) {
                    dispatchedToController = true
                    if (amp == 0) {
                        runCatching { vm.cancel() }
                    } else {
                        val eff = VibrationEffect.createOneShot(PULSE_DURATION_MS, amp)
                        runCatching { vm.vibrate(CombinedVibration.createParallel(eff)) }
                    }
                    continue
                }
            }
            @Suppress("DEPRECATION")
            val devVib = dev.vibrator
            if (devVib.hasVibrator()) {
                dispatchedToController = true
                triggerVibrator(devVib, amp)
            }
        }

        if (!dispatchedToController) {
            val vib = systemVibrator
            if (vib != null && vib.hasVibrator()) {
                triggerVibrator(vib, amp)
            }
        }
    }

    private fun triggerVibrator(vib: Vibrator, amp: Int) {
        if (amp == 0) {
            runCatching { vib.cancel() }
        } else {
            runCatching {
                vib.vibrate(VibrationEffect.createOneShot(PULSE_DURATION_MS, amp))
            }
        }
    }

    fun stopAll(activeDeviceIds: List<Int> = lastActiveDeviceIds) {
        for (devId in activeDeviceIds) {
            val dev = InputDevice.getDevice(devId) ?: continue
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                runCatching { dev.vibratorManager.cancel() }
            }
            @Suppress("DEPRECATION")
            runCatching { dev.vibrator.cancel() }
        }
        runCatching { systemVibrator?.cancel() }
    }

    companion object {
        private const val PULSE_DURATION_MS: Long = 80L

        /** Converts XInput dual 16-bit motor magnitudes (`0..65535`) to Android `1..255` (or `0` = stop). */
        fun combineRumbleAmplitude(lowFreqMotor: Int, highFreqMotor: Int): Int {
            val lo = lowFreqMotor.coerceIn(0, 65_535)
            val hi = highFreqMotor.coerceIn(0, 65_535)
            if (lo == 0 && hi == 0) return 0
            val weighted = (lo * 0.65f + hi * 0.35f).coerceAtLeast(lo.coerceAtLeast(hi) * 0.75f)
            return ((weighted / 65_535f) * 255f).roundToInt().coerceIn(1, 255)
        }
    }
}
