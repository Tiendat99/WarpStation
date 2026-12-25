package com.warpstation.input.gamepad

import com.warpstation.proto.udp.XInputButtons
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class GamepadInputMapperTest {
    @Test
    fun deadzoneZeroesSmallDriftAndScalesFullThrow() {
        assertEquals(0.toShort(), GamepadInputMapper.normalizeStickAxis(0.05f, 0.08f))
        assertEquals(32767.toShort(), GamepadInputMapper.normalizeStickAxis(1.0f, 0.08f))
        assertEquals((-32768).toShort(), GamepadInputMapper.normalizeStickAxis(-1.0f, 0.08f))
        val mid = GamepadInputMapper.normalizeStickAxis(0.54f, 0.08f)
        assertTrue(mid in 15000..17500)
    }

    @Test
    fun mapsXInputButtonsIncludingGuide() {
        assertEquals(XInputButtons.A, GamepadInputMapper.keyCodeToXInputMask(android.view.KeyEvent.KEYCODE_BUTTON_A))
        assertEquals(XInputButtons.GUIDE, GamepadInputMapper.keyCodeToXInputMask(android.view.KeyEvent.KEYCODE_BUTTON_MODE))
    }

    @Test
    fun triggerDeadzoneZeroesRestingDriftAndScalesFullPull() {
        assertEquals(0, GamepadInputMapper.normalizeTriggerAxis(0.0f))
        assertEquals(0, GamepadInputMapper.normalizeTriggerAxis(0.03f))
        assertEquals(255, GamepadInputMapper.normalizeTriggerAxis(1.0f))
        val half = GamepadInputMapper.normalizeTriggerAxis(0.525f)
        assertTrue("expected ~127, got $half", half in 120..135)
    }
}
