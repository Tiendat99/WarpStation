package com.warpstation.input.gamepad

import android.os.Build
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import com.warpstation.proto.udp.GamepadState
import com.warpstation.proto.udp.XInputButtons
import java.util.concurrent.atomic.AtomicReferenceArray
import kotlin.math.abs
import kotlin.math.roundToInt

/** Face-button layout option supporting Xbox vs Nintendo/Switch controllers (`docs/PLAN.md §7 Phase 5`). */
enum class FaceButtonLayout {
    XBOX,
    NINTENDO,
}

/**
 * Maps Android controller `KeyEvent` / `MotionEvent` stream into XInput `GamepadState` without
 * polling `InputDevice.getBattery()` (avoids Bluetooth periodic stutter, `docs/PLAN.md §5.2`).
 */
class GamepadInputMapper(
    private val stickDeadzone: Float = 0.08f,
    @Volatile var faceLayout: FaceButtonLayout = FaceButtonLayout.XBOX,
    private val onQuickMenuChord: () -> Unit = {},
    private val onStateChanged: (GamepadState) -> Unit,
) {
    private val slotByDeviceId = LinkedHashMap<Int, Int>()
    private val states = AtomicReferenceArray<GamepadState>(4).apply {
        for (i in 0 until 4) set(i, GamepadState(i, 0, 0, 0, 0, 0, 0, 0))
    }
    private val chordLatched = BooleanArray(4)

    fun attachUnbufferedDispatch(view: View) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            view.requestUnbufferedDispatch(
                InputDevice.SOURCE_CLASS_BUTTON or InputDevice.SOURCE_CLASS_JOYSTICK,
            )
        }
    }

    /** Returns active Android `InputDevice` IDs associated with connected controller slots. */
    fun activeDeviceIds(): List<Int> = synchronized(slotByDeviceId) {
        pruneDisconnectedLocked()
        slotByDeviceId.keys.toList()
    }

    /** Returns `true` when any connected controller's Left Trigger (`L2/LT`) is depressed (used for Gyro ADS gating). */
    fun isLeftTriggerHeld(): Boolean =
        (0 until 4).any { states.get(it).leftTrigger >= 80 }

    fun onKeyEvent(event: KeyEvent): Boolean {
        if (!isControllerSource(event.source)) return false
        if (event.action != KeyEvent.ACTION_DOWN && event.action != KeyEvent.ACTION_UP) return false
        val pressed = event.action == KeyEvent.ACTION_DOWN
        if (event.keyCode == KeyEvent.KEYCODE_BUTTON_L2 || event.keyCode == KeyEvent.KEYCODE_BUTTON_R2) {
            val slot = synchronized(slotByDeviceId) { slotForDevice(event.deviceId) } ?: return false
            val cur = states.get(slot)
            val trigVal = if (pressed) 255 else 0
            val updated = if (event.keyCode == KeyEvent.KEYCODE_BUTTON_L2) {
                cur.copy(leftTrigger = trigVal)
            } else {
                cur.copy(rightTrigger = trigVal)
            }
            if (updated != cur) {
                states.set(slot, updated)
                onStateChanged(updated)
            }
            return true
        }
        val mask = keyCodeToXInputMask(event.keyCode, faceLayout) ?: return false
        val slot = synchronized(slotByDeviceId) { slotForDevice(event.deviceId) } ?: return false
        val cur = states.get(slot)
        val nextButtons = if (pressed) {
            cur.buttons or mask
        } else {
            cur.buttons and mask.inv()
        }
        if (nextButtons != cur.buttons) {
            val updated = cur.copy(buttons = nextButtons)
            states.set(slot, updated)
            checkQuickMenuChord(slot, nextButtons)
            onStateChanged(updated)
        }
        return true
    }

    fun onGenericMotionEvent(view: View, event: MotionEvent): Boolean {
        if ((event.source and InputDevice.SOURCE_JOYSTICK) != InputDevice.SOURCE_JOYSTICK &&
            (event.source and InputDevice.SOURCE_GAMEPAD) != InputDevice.SOURCE_GAMEPAD
        ) {
            return false
        }
        view.requestUnbufferedDispatch(event)
        val slot = synchronized(slotByDeviceId) { slotForDevice(event.deviceId) } ?: return false
        val cur = states.get(slot)

        val lx = normalizeStickAxis(event.getAxisValue(MotionEvent.AXIS_X), stickDeadzone)
        val ly = normalizeStickAxis(-event.getAxisValue(MotionEvent.AXIS_Y), stickDeadzone)
        val rxAxis = if (hasAxis(event.device, MotionEvent.AXIS_RX)) MotionEvent.AXIS_RX else MotionEvent.AXIS_Z
        val ryAxis = if (hasAxis(event.device, MotionEvent.AXIS_RY)) MotionEvent.AXIS_RY else MotionEvent.AXIS_RZ
        val rx = normalizeStickAxis(event.getAxisValue(rxAxis), stickDeadzone)
        val ry = normalizeStickAxis(-event.getAxisValue(ryAxis), stickDeadzone)

        val lTrigger = normalizeTriggerAxis(
            event.getAxisValue(MotionEvent.AXIS_LTRIGGER)
                .coerceAtLeast(event.getAxisValue(MotionEvent.AXIS_BRAKE)),
        )
        val rTrigger = normalizeTriggerAxis(
            event.getAxisValue(MotionEvent.AXIS_RTRIGGER)
                .coerceAtLeast(event.getAxisValue(MotionEvent.AXIS_GAS)),
        )

        val hatX = event.getAxisValue(MotionEvent.AXIS_HAT_X)
        val hatY = event.getAxisValue(MotionEvent.AXIS_HAT_Y)
        val dpadBits =
            (if (hatY < -0.5f) XInputButtons.DPAD_UP else 0) or
                (if (hatY > 0.5f) XInputButtons.DPAD_DOWN else 0) or
                (if (hatX < -0.5f) XInputButtons.DPAD_LEFT else 0) or
                (if (hatX > 0.5f) XInputButtons.DPAD_RIGHT else 0)
        val allDpadMask =
            XInputButtons.DPAD_UP or XInputButtons.DPAD_DOWN or XInputButtons.DPAD_LEFT or XInputButtons.DPAD_RIGHT

        val updated = cur.copy(
            buttons = (cur.buttons and allDpadMask.inv()) or dpadBits,
            leftTrigger = lTrigger,
            rightTrigger = rTrigger,
            thumbLx = lx,
            thumbLy = ly,
            thumbRx = rx,
            thumbRy = ry,
        )
        if (updated != cur) {
            states.set(slot, updated)
            onStateChanged(updated)
        }
        return true
    }

    private fun checkQuickMenuChord(slot: Int, buttons: Int) {
        val held = (buttons and QUICK_MENU_CHORD_MASK) == QUICK_MENU_CHORD_MASK
        if (held && !chordLatched[slot]) {
            chordLatched[slot] = true
            onQuickMenuChord()
        } else if (!held) {
            chordLatched[slot] = false
        }
    }

    private fun pruneDisconnectedLocked() {
        val it = slotByDeviceId.entries.iterator()
        while (it.hasNext()) {
            val (devId, slot) = it.next()
            if (InputDevice.getDevice(devId) == null) {
                states.set(slot, GamepadState(slot, 0, 0, 0, 0, 0, 0, 0))
                chordLatched[slot] = false
                it.remove()
            }
        }
    }

    private fun slotForDevice(deviceId: Int): Int? {
        slotByDeviceId[deviceId]?.let { return it }
        pruneDisconnectedLocked()
        val used = slotByDeviceId.values.toSet()
        val freeSlot = (0..3).firstOrNull { it !in used } ?: return null
        slotByDeviceId[deviceId] = freeSlot
        return freeSlot
    }

    companion object {
        const val QUICK_MENU_CHORD_MASK: Int =
            XInputButtons.LEFT_SHOULDER or
                XInputButtons.RIGHT_SHOULDER or
                XInputButtons.START or
                XInputButtons.BACK

        fun isControllerSource(source: Int): Boolean =
            (source and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD ||
                (source and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK ||
                (source and InputDevice.SOURCE_DPAD) == InputDevice.SOURCE_DPAD

        fun hasAxis(device: InputDevice?, axis: Int): Boolean =
            device?.getMotionRange(axis) != null

        fun normalizeTriggerAxis(raw: Float, deadzone: Float = 0.05f): Int {
            val clamped = raw.coerceIn(0f, 1f)
            if (clamped < deadzone) return 0
            val scaled = ((clamped - deadzone) / (1f - deadzone)).coerceIn(0f, 1f)
            return (scaled * 255f).roundToInt().coerceIn(0, 255)
        }

        fun normalizeStickAxis(raw: Float, deadzone: Float): Short {
            val clamped = raw.coerceIn(-1f, 1f)
            if (abs(clamped) < deadzone) return 0
            val sign = if (clamped >= 0f) 1f else -1f
            val scaled = ((abs(clamped) - deadzone) / (1f - deadzone)).coerceIn(0f, 1f) * sign
            return if (scaled >= 0f) {
                (scaled * 32767f).roundToInt().coerceIn(0, 32767).toShort()
            } else {
                (scaled * 32768f).roundToInt().coerceIn(-32768, 0).toShort()
            }
        }

        fun keyCodeToXInputMask(
            keyCode: Int,
            faceLayout: FaceButtonLayout = FaceButtonLayout.XBOX,
        ): Int? =
            when (keyCode) {
                KeyEvent.KEYCODE_BUTTON_A ->
                    if (faceLayout == FaceButtonLayout.NINTENDO) XInputButtons.B else XInputButtons.A
                KeyEvent.KEYCODE_BUTTON_B ->
                    if (faceLayout == FaceButtonLayout.NINTENDO) XInputButtons.A else XInputButtons.B
                KeyEvent.KEYCODE_BUTTON_X ->
                    if (faceLayout == FaceButtonLayout.NINTENDO) XInputButtons.Y else XInputButtons.X
                KeyEvent.KEYCODE_BUTTON_Y ->
                    if (faceLayout == FaceButtonLayout.NINTENDO) XInputButtons.X else XInputButtons.Y
                KeyEvent.KEYCODE_BUTTON_L1 -> XInputButtons.LEFT_SHOULDER
                KeyEvent.KEYCODE_BUTTON_R1 -> XInputButtons.RIGHT_SHOULDER
                KeyEvent.KEYCODE_BUTTON_THUMBL -> XInputButtons.LEFT_THUMB
                KeyEvent.KEYCODE_BUTTON_THUMBR -> XInputButtons.RIGHT_THUMB
                KeyEvent.KEYCODE_BUTTON_START -> XInputButtons.START
                KeyEvent.KEYCODE_BUTTON_SELECT -> XInputButtons.BACK
                KeyEvent.KEYCODE_BUTTON_MODE -> XInputButtons.GUIDE
                KeyEvent.KEYCODE_DPAD_UP -> XInputButtons.DPAD_UP
                KeyEvent.KEYCODE_DPAD_DOWN -> XInputButtons.DPAD_DOWN
                KeyEvent.KEYCODE_DPAD_LEFT -> XInputButtons.DPAD_LEFT
                KeyEvent.KEYCODE_DPAD_RIGHT -> XInputButtons.DPAD_RIGHT
                else -> null
            }
    }
}
