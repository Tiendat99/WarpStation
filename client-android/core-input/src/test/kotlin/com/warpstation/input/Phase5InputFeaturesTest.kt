package com.warpstation.input

import com.warpstation.input.gamepad.FaceButtonLayout
import com.warpstation.input.gamepad.GamepadInputMapper
import com.warpstation.input.gyro.GyroAimController
import com.warpstation.input.haptics.HapticsController
import com.warpstation.input.touch.TouchTrackpadHandler
import com.warpstation.proto.udp.XInputButtons
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class Phase5InputFeaturesTest {
    @Test
    fun nintendoFaceLayoutSwapsABAndXY() {
        assertEquals(
            XInputButtons.B,
            GamepadInputMapper.keyCodeToXInputMask(android.view.KeyEvent.KEYCODE_BUTTON_A, FaceButtonLayout.NINTENDO),
        )
        assertEquals(
            XInputButtons.A,
            GamepadInputMapper.keyCodeToXInputMask(android.view.KeyEvent.KEYCODE_BUTTON_B, FaceButtonLayout.NINTENDO),
        )
        assertEquals(
            XInputButtons.Y,
            GamepadInputMapper.keyCodeToXInputMask(android.view.KeyEvent.KEYCODE_BUTTON_X, FaceButtonLayout.NINTENDO),
        )
        assertEquals(
            XInputButtons.X,
            GamepadInputMapper.keyCodeToXInputMask(android.view.KeyEvent.KEYCODE_BUTTON_Y, FaceButtonLayout.NINTENDO),
        )
    }

    @Test
    fun hapticsAmplitudeScalesFullAndZeroMotors() {
        assertEquals(0, HapticsController.combineRumbleAmplitude(0, 0))
        val mid = HapticsController.combineRumbleAmplitude(32_768, 0)
        assertTrue(mid in 80..150)
        assertEquals(255, HapticsController.combineRumbleAmplitude(65_535, 65_535))
    }

    @Test
    fun gyroRespectsDeadzoneAndProducesMillidegrees() {
        val (deadYaw, deadPitch) = GyroAimController.computeGyroDeltaMdeg(
            gyroXRadPerSec = 0.01f,
            gyroYRadPerSec = 0.01f,
            gyroZRadPerSec = 0f,
            dtSec = 0.016f,
            sensitivity = 1.0f,
            deadzoneDegPerSec = 2.0f,
        )
        assertEquals(0, deadYaw)
        assertEquals(0, deadPitch)

        val (yaw, pitch) = GyroAimController.computeGyroDeltaMdeg(
            gyroXRadPerSec = 0.5f,
            gyroYRadPerSec = -1.0f,
            gyroZRadPerSec = 0f,
            dtSec = 0.016f,
            sensitivity = 1.0f,
            deadzoneDegPerSec = 1.0f,
        )
        assertTrue(yaw > 800)
        assertTrue(pitch < -400)
    }

    @Test
    fun trackpadQuantizesTwoFingerScrollSmoothly() {
        val (wx, wy) = TouchTrackpadHandler.quantizeScrollDelta(10.0f, -15.0f, 0f, 0f)
        assertEquals(20, wx.first)
        assertEquals(-30, wy.first)
    }
}
