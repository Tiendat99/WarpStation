package com.warpstation.input.gyro

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.view.Surface
import com.warpstation.proto.udp.InputEventKind
import java.io.Closeable
import kotlin.math.abs
import kotlin.math.roundToInt

enum class GyroActivationMode {
    OFF,
    ALWAYS_ON,
    ADS_L2_HOLD,
}

/**
 * Translates device `Sensor.TYPE_GYROSCOPE` angular velocity (`rad/s`) into `InputEventKind.GyroAim`
 * millidegrees (`ALWAYS_ON` or `ADS_L2_HOLD` when `L2/LT` is held, `docs/PLAN.md §5.2`).
 */
class GyroAimController(
    context: Context,
    @Volatile var mode: GyroActivationMode = GyroActivationMode.ADS_L2_HOLD,
    @Volatile var sensitivity: Float = 1.0f,
    @Volatile var deadzoneDegPerSec: Float = 1.5f,
    @Volatile var displayRotation: Int = Surface.ROTATION_90,
    private val isAdsHeld: () -> Boolean,
    private val onGyroAim: (InputEventKind.GyroAim) -> Unit,
) : SensorEventListener, Closeable {
    private val sensorManager = context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
    private val gyroSensor = sensorManager?.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
    private var lastTimestampNs: Long = 0L

    fun start() {
        val mgr = sensorManager ?: return
        val sensor = gyroSensor ?: return
        lastTimestampNs = 0L
        mgr.registerListener(this, sensor, SensorManager.SENSOR_DELAY_GAME)
    }

    fun stop() {
        sensorManager?.unregisterListener(this)
        lastTimestampNs = 0L
    }

    override fun onSensorChanged(event: SensorEvent) {
        val curMode = mode
        if (curMode == GyroActivationMode.OFF) {
            lastTimestampNs = event.timestamp
            return
        }
        val adsActive = isAdsHeld()
        if (curMode == GyroActivationMode.ADS_L2_HOLD && !adsActive) {
            lastTimestampNs = event.timestamp
            return
        }

        val prev = lastTimestampNs
        lastTimestampNs = event.timestamp
        if (prev == 0L) return

        val dtSec = ((event.timestamp - prev) / 1_000_000_000.0f).coerceIn(0f, 0.05f)
        // Landscape orientation: device Y/Z rotation -> yaw, X rotation -> pitch
        val (yawMdeg, pitchMdeg) = computeGyroDeltaMdeg(
            gyroXRadPerSec = event.values[0],
            gyroYRadPerSec = event.values[1],
            gyroZRadPerSec = event.values[2],
            dtSec = dtSec,
            sensitivity = sensitivity,
            deadzoneDegPerSec = deadzoneDegPerSec,
            displayRotation = displayRotation,
        )
        if (yawMdeg != 0 || pitchMdeg != 0) {
            onGyroAim(
                InputEventKind.GyroAim(
                    deltaYawMdeg = yawMdeg,
                    deltaPitchMdeg = pitchMdeg,
                    adsActive = adsActive,
                ),
            )
        }
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    override fun close() = stop()

    companion object {
        private const val RAD_TO_DEG = 57.29578f

        fun computeGyroDeltaMdeg(
            gyroXRadPerSec: Float,
            gyroYRadPerSec: Float,
            gyroZRadPerSec: Float,
            dtSec: Float,
            sensitivity: Float,
            deadzoneDegPerSec: Float,
            displayRotation: Int = Surface.ROTATION_90,
        ): Pair<Int, Int> {
            val sign = if (displayRotation == Surface.ROTATION_270) -1f else 1f
            // In landscape hold, rotating wrist left/right primarily rotates around screen-vertical/Z+Y axis
            val rawYawDegPerSec = -(gyroYRadPerSec * sign + gyroZRadPerSec * 0.35f) * RAD_TO_DEG
            val rawPitchDegPerSec = -(gyroXRadPerSec * sign) * RAD_TO_DEG

            val yawDegSec = applyDeadzone(rawYawDegPerSec, deadzoneDegPerSec)
            val pitchDegSec = applyDeadzone(rawPitchDegPerSec, deadzoneDegPerSec)

            val yawMdeg = (yawDegSec * dtSec * 1000f * sensitivity).roundToInt()
            val pitchMdeg = (pitchDegSec * dtSec * 1000f * sensitivity).roundToInt()
            return yawMdeg to pitchMdeg
        }

        private fun applyDeadzone(degPerSec: Float, deadzone: Float): Float =
            if (abs(degPerSec) < deadzone) 0f else degPerSec
    }
}
