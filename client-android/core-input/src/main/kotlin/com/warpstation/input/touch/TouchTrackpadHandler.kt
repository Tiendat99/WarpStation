package com.warpstation.input.touch

import android.view.MotionEvent
import com.warpstation.proto.udp.InputEventKind
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.roundToInt

enum class TouchInputMode {
    OFF,
    TRACKPAD,
    DIRECT_TOUCH,
    VIRTUAL_PAD,
}

enum class ThreeFingerGesture {
    SWIPE_LEFT,
    SWIPE_RIGHT,
    SWIPE_UP,
    SWIPE_DOWN,
}

/**
 * Laptop-grade precision Touch Trackpad gesture translator:
 * - 1-finger slide -> smooth accelerated relative MouseMove
 * - 1-finger quick tap -> Left Click
 * - 1-finger double-tap & drag -> Left Mouse hold-and-drag
 * - 2-finger tap -> Right Click
 * - 2-finger slide -> smooth vertical & horizontal scroll with inertia/momentum
 * - 2-finger pinch -> Ctrl + MouseWheel zoom
 * - 3-finger tap -> Middle Click
 * - 3-finger swipe -> Windows Task View (`Win+Tab`), Show Desktop (`Win+D`), Switch Window (`Alt+Tab`)
 */
class TouchTrackpadHandler(
    @Volatile var sensitivity: Float = 1.15f,
    private val onInput: (InputEventKind) -> Unit,
) {
    private var lastX = 0f
    private var lastY = 0f
    private var downX = 0f
    private var downY = 0f
    private var downTimeMs = 0L
    private var lastEventTimeMs = 0L
    private var maxPointers = 0
    private var movedBeyondTap = false

    private var remX = 0f
    private var remY = 0f
    private var scrollRemX = 0f
    private var scrollRemY = 0f

    // Double-tap-and-drag state
    private var lastTapUpTimeMs = -10_000L
    private var lastTapUpX = 0f
    private var lastTapUpY = 0f
    private var draggingLeftButton = false

    // Momentum scroll state (px/sec)
    @Volatile var scrollVelX = 0f
        private set
    @Volatile var scrollVelY = 0f
        private set

    // Pinch-to-zoom state
    private var lastSpan = 0f
    private var spanOrigin = 0f
    private var pinchActive = false
    private var pinchZoomRem = 0f

    // 3-finger swipe guard so each gesture triggers once
    private var threeFingerTriggered = false

    fun hasActiveMomentum(): Boolean =
        abs(scrollVelX) >= MOMENTUM_STOP_PX_PER_SEC || abs(scrollVelY) >= MOMENTUM_STOP_PX_PER_SEC

    fun cancelMomentum() {
        scrollVelX = 0f
        scrollVelY = 0f
    }

    /** Advances smooth scroll inertia by `dtMs`. Returns `true` while momentum continues. */
    fun stepMomentum(dtMs: Float): Boolean {
        if (!hasActiveMomentum()) {
            cancelMomentum()
            return false
        }
        val clampedDt = dtMs.coerceIn(1f, 50f)
        val dtSec = clampedDt / 1000f
        val (wx, wy) = quantizeScrollDelta(
            dxPx = scrollVelX * dtSec,
            dyPx = scrollVelY * dtSec,
            remX = scrollRemX,
            remY = scrollRemY,
        )
        scrollRemX = wx.second
        scrollRemY = wy.second
        if (wx.first != 0 || wy.first != 0) {
            onInput(InputEventKind.MouseWheel(wx.first.toShort(), wy.first.toShort()))
        }
        scrollVelX = decayVelocity(scrollVelX, clampedDt)
        scrollVelY = decayVelocity(scrollVelY, clampedDt)
        return hasActiveMomentum()
    }

    fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                cancelMomentum()
                downX = event.x
                downY = event.y
                lastX = event.x
                lastY = event.y
                downTimeMs = event.eventTime
                lastEventTimeMs = event.eventTime
                maxPointers = 1
                movedBeyondTap = false
                pinchActive = false
                pinchZoomRem = 0f
                threeFingerTriggered = false

                // Double-tap-and-drag: hold Left Mouse button immediately
                if (event.eventTime - lastTapUpTimeMs <= DOUBLE_TAP_WINDOW_MS &&
                    hypot(event.x - lastTapUpX, event.y - lastTapUpY) <= DOUBLE_TAP_SLOP_PX
                ) {
                    draggingLeftButton = true
                    onInput(InputEventKind.MouseButton(button = 1, pressed = true))
                    lastTapUpTimeMs = -10_000L
                }
                return true
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (draggingLeftButton) {
                    onInput(InputEventKind.MouseButton(button = 1, pressed = false))
                    draggingLeftButton = false
                }
                maxPointers = maxPointers.coerceAtLeast(event.pointerCount)
                val cx = centroidX(event)
                val cy = centroidY(event)
                // Re-anchor tap slop origin to multi-finger centroid so normal 2/3-finger taps succeed.
                downX = cx
                downY = cy
                lastX = cx
                lastY = cy
                lastEventTimeMs = event.eventTime
                threeFingerTriggered = false
                if (event.pointerCount == 2) {
                    val s = pointerSpan(event)
                    lastSpan = s
                    spanOrigin = s
                    pinchActive = false
                    pinchZoomRem = 0f
                }
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                val curX = centroidX(event)
                val curY = centroidY(event)
                val dxRaw = curX - lastX
                val dyRaw = curY - lastY
                val dtMs = (event.eventTime - lastEventTimeMs).coerceAtLeast(1L).toFloat()
                lastX = curX
                lastY = curY
                lastEventTimeMs = event.eventTime

                if (abs(curX - downX) > TAP_SLOP_PX || abs(curY - downY) > TAP_SLOP_PX) {
                    movedBeyondTap = true
                }

                when {
                    event.pointerCount >= 3 -> {
                        if (!threeFingerTriggered) {
                            val g = classifyThreeFingerSwipe(curX - downX, curY - downY, THREE_FINGER_SWIPE_PX)
                            if (g != null) {
                                threeFingerTriggered = true
                                emitThreeFingerGesture(g, onInput)
                            }
                        }
                    }
                    event.pointerCount == 2 -> {
                        val span = pointerSpan(event)
                        val spanDelta = span - lastSpan
                        lastSpan = span
                        if (!pinchActive && abs(span - spanOrigin) > PINCH_ACTIVATE_PX &&
                            abs(span - spanOrigin) > hypot(curX - downX, curY - downY) * 0.65f
                        ) {
                            pinchActive = true
                            cancelMomentum()
                        }
                        if (pinchActive) {
                            pinchZoomRem += spanDelta * 0.9f
                            val steps = pinchZoomRem.toInt()
                            if (steps != 0) {
                                pinchZoomRem -= steps
                                emitCtrlWheelZoom(steps, onInput)
                            }
                        } else {
                            // Smooth EMA velocity tracking for inertia scrolling on finger lift
                            val instVx = (dxRaw / dtMs) * 1000f
                            val instVy = (dyRaw / dtMs) * 1000f
                            scrollVelX = scrollVelX * 0.45f + instVx * 0.55f
                            scrollVelY = scrollVelY * 0.45f + instVy * 0.55f
                            val (wx, wy) = quantizeScrollDelta(dxRaw, dyRaw, scrollRemX, scrollRemY)
                            scrollRemX = wx.second
                            scrollRemY = wy.second
                            if (wx.first != 0 || wy.first != 0) {
                                onInput(InputEventKind.MouseWheel(wx.first.toShort(), wy.first.toShort()))
                            }
                        }
                    }
                    else -> {
                        val (ax, ay) = applyCursorAcceleration(dxRaw, dyRaw, sensitivity)
                        val mx = remX + ax
                        val my = remY + ay
                        val dx = mx.toInt()
                        val dy = my.toInt()
                        remX = mx - dx
                        remY = my - dy
                        if (dx != 0 || dy != 0) {
                            onInput(
                                InputEventKind.MouseMove(
                                    dx = dx.coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt()).toShort(),
                                    dy = dy.coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt()).toShort(),
                                    absX = 0,
                                    absY = 0,
                                    isAbsolute = false,
                                ),
                            )
                        }
                    }
                }
                return true
            }
            MotionEvent.ACTION_POINTER_UP -> {
                val upIndex = event.actionIndex
                lastX = centroidXExcluding(event, upIndex)
                lastY = centroidYExcluding(event, upIndex)
                lastEventTimeMs = event.eventTime
                if (event.pointerCount <= 2) {
                    pinchActive = false
                }
                return true
            }
            MotionEvent.ACTION_UP -> {
                if (draggingLeftButton) {
                    onInput(InputEventKind.MouseButton(button = 1, pressed = false))
                    draggingLeftButton = false
                    resetGesture(keepMomentum = false)
                    return true
                }
                val elapsed = event.eventTime - downTimeMs
                if (!movedBeyondTap && !threeFingerTriggered && elapsed <= TAP_MAX_DURATION_MS) {
                    val button = when {
                        maxPointers >= 3 -> 3 // Middle Click
                        maxPointers == 2 -> 2 // Right Click
                        else -> 1 // Left Click
                    }
                    onInput(InputEventKind.MouseButton(button = button, pressed = true))
                    onInput(InputEventKind.MouseButton(button = button, pressed = false))
                    if (button == 1) {
                        lastTapUpTimeMs = event.eventTime
                        lastTapUpX = event.x
                        lastTapUpY = event.y
                    }
                    resetGesture(keepMomentum = false)
                } else {
                    // Keep inertia scrolling only after a 2-finger slide (not pinch or 1-finger move)
                    val keepInertia = maxPointers == 2 && !pinchActive && !threeFingerTriggered
                    if (keepInertia) {
                        scrollVelX = scrollVelX.coerceIn(-MAX_MOMENTUM_PX_PER_SEC, MAX_MOMENTUM_PX_PER_SEC)
                        scrollVelY = scrollVelY.coerceIn(-MAX_MOMENTUM_PX_PER_SEC, MAX_MOMENTUM_PX_PER_SEC)
                    }
                    resetGesture(keepMomentum = keepInertia)
                }
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                if (draggingLeftButton) {
                    onInput(InputEventKind.MouseButton(button = 1, pressed = false))
                    draggingLeftButton = false
                }
                resetGesture(keepMomentum = false)
                return true
            }
        }
        return false
    }

    private fun resetGesture(keepMomentum: Boolean) {
        maxPointers = 0
        movedBeyondTap = false
        pinchActive = false
        pinchZoomRem = 0f
        threeFingerTriggered = false
        remX = 0f
        remY = 0f
        if (!keepMomentum) {
            scrollRemX = 0f
            scrollRemY = 0f
            cancelMomentum()
        }
    }

    companion object {
        private const val TAP_SLOP_PX = 14f
        private const val TAP_MAX_DURATION_MS = 230L
        private const val DOUBLE_TAP_WINDOW_MS = 280L
        private const val DOUBLE_TAP_SLOP_PX = 48f
        private const val PINCH_ACTIVATE_PX = 24f
        private const val THREE_FINGER_SWIPE_PX = 75f
        private const val MOMENTUM_STOP_PX_PER_SEC = 45f
        private const val MAX_MOMENTUM_PX_PER_SEC = 4200f
        private const val MOMENTUM_TAU_MS = 175f

        /**
         * Gentle laptop-trackpad cursor acceleration curve:
         * slow movements stay exact for fine targeting; fast flicks sweep cleanly across desktop.
         */
        fun applyCursorAcceleration(
            dxPx: Float,
            dyPx: Float,
            sensitivity: Float,
        ): Pair<Float, Float> {
            val speed = hypot(dxPx, dyPx)
            if (speed <= 0.001f) return 0f to 0f
            val gain = when {
                speed < 3.5f -> 0.85f
                speed < 18f -> 0.85f + ((speed - 3.5f) / 14.5f) * 0.75f
                else -> (1.6f + ((speed - 18f) / 40f) * 0.85f).coerceAtMost(2.45f)
            } * sensitivity
            return (dxPx * gain) to (dyPx * gain)
        }

        fun decayVelocity(velocityPxPerSec: Float, dtMs: Float): Float {
            val next = velocityPxPerSec * exp(-dtMs / MOMENTUM_TAU_MS)
            return if (abs(next) < MOMENTUM_STOP_PX_PER_SEC) 0f else next
        }

        fun classifyThreeFingerSwipe(
            dx: Float,
            dy: Float,
            minDistancePx: Float = THREE_FINGER_SWIPE_PX,
        ): ThreeFingerGesture? {
            if (hypot(dx, dy) < minDistancePx) return null
            return if (abs(dx) >= abs(dy)) {
                if (dx > 0f) ThreeFingerGesture.SWIPE_RIGHT else ThreeFingerGesture.SWIPE_LEFT
            } else {
                if (dy > 0f) ThreeFingerGesture.SWIPE_DOWN else ThreeFingerGesture.SWIPE_UP
            }
        }

        fun normalizeAbsoluteCoords(x: Float, y: Float, viewW: Int, viewH: Int): Pair<Int, Int> {
            val safeW = viewW.coerceAtLeast(1)
            val safeH = viewH.coerceAtLeast(1)
            val nx = ((x / safeW) * 65535f).roundToInt().coerceIn(0, 65535)
            val ny = ((y / safeH) * 65535f).roundToInt().coerceIn(0, 65535)
            return nx to ny
        }

        fun quantizeScrollDelta(
            dxPx: Float,
            dyPx: Float,
            remX: Float,
            remY: Float,
        ): Pair<Pair<Int, Float>, Pair<Int, Float>> {
            val scaledX = remX + dxPx * 2.0f
            val scaledY = remY + dyPx * 2.0f
            val wheelX = scaledX.roundToInt()
            val wheelY = scaledY.roundToInt()
            return (wheelX to (scaledX - wheelX)) to (wheelY to (scaledY - wheelY))
        }

        internal fun emitCtrlWheelZoom(steps: Int, onInput: (InputEventKind) -> Unit) {
            // Left Ctrl scan code = 0x1D
            onInput(InputEventKind.KeyboardKey(scanCode = 0x1D, extended = false, pressed = true))
            onInput(InputEventKind.MouseWheel(deltaX = 0, deltaY = (steps * 12).coerceIn(-1200, 1200).toShort()))
            onInput(InputEventKind.KeyboardKey(scanCode = 0x1D, extended = false, pressed = false))
        }

        internal fun emitThreeFingerGesture(
            gesture: ThreeFingerGesture,
            onInput: (InputEventKind) -> Unit,
        ) {
            when (gesture) {
                ThreeFingerGesture.SWIPE_UP -> sendChord(onInput, listOf(0x5B to true, 0x0F to false)) // Win+Tab
                ThreeFingerGesture.SWIPE_DOWN -> sendChord(onInput, listOf(0x5B to true, 0x20 to false)) // Win+D
                ThreeFingerGesture.SWIPE_RIGHT -> sendChord(onInput, listOf(0x38 to false, 0x0F to false)) // Alt+Tab
                ThreeFingerGesture.SWIPE_LEFT -> sendChord(onInput, listOf(0x38 to false, 0x2A to false, 0x0F to false)) // Alt+Shift+Tab
            }
        }

        private fun sendChord(
            onInput: (InputEventKind) -> Unit,
            keys: List<Pair<Int, Boolean>>,
        ) {
            keys.forEach { (sc, ext) ->
                onInput(InputEventKind.KeyboardKey(sc, extended = ext, pressed = true))
            }
            keys.asReversed().forEach { (sc, ext) ->
                onInput(InputEventKind.KeyboardKey(sc, extended = ext, pressed = false))
            }
        }
    }
}

/**
 * Windows touchscreen-style Direct Touch handler:
 * - 1-finger quick tap -> moves cursor directly to touch point & Left Click
 * - 1-finger stationary long-press (450ms) -> moves cursor & Right Click (+ optional haptic tick)
 * - 1-finger swipe -> smooth vertical & horizontal scroll with inertia/momentum (never accidental drag!)
 * - 1-finger double-tap & drag -> holds Left Mouse button for dragging windows / selecting text
 * - 2-finger tap -> Right Click
 * - 2-finger slide -> smooth vertical & horizontal scroll with inertia/momentum
 * - 2-finger pinch -> Ctrl + MouseWheel zoom
 */
class DirectTouchHandler(
    private val onHapticTick: (() -> Unit)? = null,
    private val onInput: (InputEventKind) -> Unit,
) {
    private var downX = 0f
    private var downY = 0f
    private var lastX = 0f
    private var lastY = 0f
    private var downTimeMs = 0L
    private var lastEventTimeMs = 0L
    private var maxPointers = 0
    private var activeSingleFinger = false
    private var dragging = false
    private var scrollingOneFinger = false
    private var longPressFired = false
    private var movedBeyondTap = false

    private var lastTapUpTimeMs = -10_000L
    private var lastTapUpX = 0f
    private var lastTapUpY = 0f

    private var scrollRemX = 0f
    private var scrollRemY = 0f
    @Volatile var scrollVelX = 0f
        private set
    @Volatile var scrollVelY = 0f
        private set

    private var lastSpan = 0f
    private var spanOrigin = 0f
    private var pinchActive = false
    private var pinchZoomRem = 0f

    fun hasActiveMomentum(): Boolean =
        abs(scrollVelX) >= 45f || abs(scrollVelY) >= 45f

    fun needsLongPressCheck(): Boolean =
        activeSingleFinger && !dragging && !scrollingOneFinger && !longPressFired && maxPointers == 1

    fun cancelMomentum() {
        scrollVelX = 0f
        scrollVelY = 0f
    }

    /** Polled from UI animation tick while stationary single-finger touch is held. */
    fun checkLongPress(nowMs: Long): Boolean {
        if (!needsLongPressCheck()) return false
        if (nowMs - downTimeMs >= LONG_PRESS_MS) {
            longPressFired = true
            onHapticTick?.invoke()
            onInput(InputEventKind.MouseButton(button = 2, pressed = true))
            onInput(InputEventKind.MouseButton(button = 2, pressed = false))
            return true
        }
        return false
    }

    fun stepMomentum(dtMs: Float): Boolean {
        if (!hasActiveMomentum()) {
            cancelMomentum()
            return false
        }
        val clampedDt = dtMs.coerceIn(1f, 50f)
        val dtSec = clampedDt / 1000f
        val (wx, wy) = TouchTrackpadHandler.quantizeScrollDelta(
            dxPx = scrollVelX * dtSec,
            dyPx = scrollVelY * dtSec,
            remX = scrollRemX,
            remY = scrollRemY,
        )
        scrollRemX = wx.second
        scrollRemY = wy.second
        if (wx.first != 0 || wy.first != 0) {
            onInput(InputEventKind.MouseWheel(wx.first.toShort(), wy.first.toShort()))
        }
        scrollVelX = TouchTrackpadHandler.decayVelocity(scrollVelX, clampedDt)
        scrollVelY = TouchTrackpadHandler.decayVelocity(scrollVelY, clampedDt)
        return hasActiveMomentum()
    }

    fun onTouchEvent(event: MotionEvent, viewW: Int, viewH: Int): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                cancelMomentum()
                downX = event.x
                downY = event.y
                lastX = event.x
                lastY = event.y
                downTimeMs = event.eventTime
                lastEventTimeMs = event.eventTime
                maxPointers = 1
                activeSingleFinger = true
                dragging = false
                scrollingOneFinger = false
                longPressFired = false
                movedBeyondTap = false
                pinchActive = false
                pinchZoomRem = 0f
                emitAbsoluteMove(event.x, event.y, viewW, viewH)

                // Double-tap-and-drag: hold Left Mouse button immediately for real dragging/selecting
                if (isDoubleTapCandidate(
                        nowMs = event.eventTime,
                        lastTapMs = lastTapUpTimeMs,
                        x = event.x,
                        y = event.y,
                        lastX = lastTapUpX,
                        lastY = lastTapUpY,
                    )
                ) {
                    dragging = true
                    onInput(InputEventKind.MouseButton(button = 1, pressed = true))
                    lastTapUpTimeMs = -10_000L
                }
                return true
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (dragging) {
                    onInput(InputEventKind.MouseButton(button = 1, pressed = false))
                    dragging = false
                }
                scrollingOneFinger = false
                activeSingleFinger = false
                maxPointers = maxPointers.coerceAtLeast(event.pointerCount)
                val cx = centroidX(event)
                val cy = centroidY(event)
                downX = cx
                downY = cy
                lastX = cx
                lastY = cy
                lastEventTimeMs = event.eventTime
                if (event.pointerCount == 2) {
                    val s = pointerSpan(event)
                    lastSpan = s
                    spanOrigin = s
                    pinchActive = false
                    pinchZoomRem = 0f
                }
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                val curX = centroidX(event)
                val curY = centroidY(event)
                val dxRaw = curX - lastX
                val dyRaw = curY - lastY
                val dtMs = (event.eventTime - lastEventTimeMs).coerceAtLeast(1L).toFloat()
                lastX = curX
                lastY = curY
                lastEventTimeMs = event.eventTime

                if (abs(curX - downX) > TOUCH_SLOP_PX || abs(curY - downY) > TOUCH_SLOP_PX) {
                    movedBeyondTap = true
                }

                if (event.pointerCount >= 2) {
                    val span = pointerSpan(event)
                    val spanDelta = span - lastSpan
                    lastSpan = span
                    if (!pinchActive && abs(span - spanOrigin) > 24f &&
                        abs(span - spanOrigin) > hypot(curX - downX, curY - downY) * 0.65f
                    ) {
                        pinchActive = true
                        cancelMomentum()
                    }
                    if (pinchActive) {
                        pinchZoomRem += spanDelta * 0.9f
                        val steps = pinchZoomRem.toInt()
                        if (steps != 0) {
                            pinchZoomRem -= steps
                            TouchTrackpadHandler.emitCtrlWheelZoom(steps, onInput)
                        }
                    } else {
                        emitScrollSample(dxRaw, dyRaw, dtMs)
                    }
                } else if (activeSingleFinger && !longPressFired) {
                    if (dragging) {
                        emitAbsoluteMove(event.x, event.y, viewW, viewH)
                    } else if (movedBeyondTap) {
                        // Windows touchscreen feel: 1-finger swipe scrolls smoothly instead of dragging!
                        scrollingOneFinger = true
                        emitScrollSample(dxRaw, dyRaw, dtMs)
                    }
                }
                return true
            }
            MotionEvent.ACTION_POINTER_UP -> {
                val upIndex = event.actionIndex
                lastX = centroidXExcluding(event, upIndex)
                lastY = centroidYExcluding(event, upIndex)
                lastEventTimeMs = event.eventTime
                if (event.pointerCount <= 2) {
                    pinchActive = false
                }
                return true
            }
            MotionEvent.ACTION_UP -> {
                if (dragging) {
                    emitAbsoluteMove(event.x, event.y, viewW, viewH)
                    onInput(InputEventKind.MouseButton(button = 1, pressed = false))
                } else if (!longPressFired && !movedBeyondTap && !scrollingOneFinger) {
                    val button = if (maxPointers >= 2) 2 else 1
                    onInput(InputEventKind.MouseButton(button = button, pressed = true))
                    onInput(InputEventKind.MouseButton(button = button, pressed = false))
                    if (button == 1) {
                        lastTapUpTimeMs = event.eventTime
                        lastTapUpX = event.x
                        lastTapUpY = event.y
                    }
                }
                val keepInertia = (scrollingOneFinger || maxPointers == 2) && !pinchActive && !dragging
                if (keepInertia) {
                    scrollVelX = scrollVelX.coerceIn(-4200f, 4200f)
                    scrollVelY = scrollVelY.coerceIn(-4200f, 4200f)
                } else {
                    cancelMomentum()
                }
                activeSingleFinger = false
                dragging = false
                scrollingOneFinger = false
                longPressFired = false
                movedBeyondTap = false
                maxPointers = 0
                pinchActive = false
                pinchZoomRem = 0f
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                if (dragging) {
                    onInput(InputEventKind.MouseButton(button = 1, pressed = false))
                }
                activeSingleFinger = false
                dragging = false
                scrollingOneFinger = false
                longPressFired = false
                movedBeyondTap = false
                maxPointers = 0
                pinchActive = false
                pinchZoomRem = 0f
                cancelMomentum()
                return true
            }
        }
        return false
    }

    private fun emitScrollSample(dxRaw: Float, dyRaw: Float, dtMs: Float) {
        val instVx = (dxRaw / dtMs) * 1000f
        val instVy = (dyRaw / dtMs) * 1000f
        scrollVelX = scrollVelX * 0.45f + instVx * 0.55f
        scrollVelY = scrollVelY * 0.45f + instVy * 0.55f
        val (wx, wy) = TouchTrackpadHandler.quantizeScrollDelta(dxRaw, dyRaw, scrollRemX, scrollRemY)
        scrollRemX = wx.second
        scrollRemY = wy.second
        if (wx.first != 0 || wy.first != 0) {
            onInput(InputEventKind.MouseWheel(wx.first.toShort(), wy.first.toShort()))
        }
    }

    private fun emitAbsoluteMove(x: Float, y: Float, viewW: Int, viewH: Int) {
        val (nx, ny) = TouchTrackpadHandler.normalizeAbsoluteCoords(x, y, viewW, viewH)
        onInput(
            InputEventKind.MouseMove(
                dx = 0,
                dy = 0,
                absX = nx,
                absY = ny,
                isAbsolute = true,
            ),
        )
    }

    companion object {
        private const val TOUCH_SLOP_PX = 18f
        private const val LONG_PRESS_MS = 450L
        private const val DOUBLE_TAP_WINDOW_MS = 300L
        private const val DOUBLE_TAP_SLOP_PX = 56f

        fun isDoubleTapCandidate(
            nowMs: Long,
            lastTapMs: Long,
            x: Float,
            y: Float,
            lastX: Float,
            lastY: Float,
        ): Boolean = (nowMs - lastTapMs) in 0L..DOUBLE_TAP_WINDOW_MS &&
            hypot(x - lastX, y - lastY) <= DOUBLE_TAP_SLOP_PX
    }
}

private fun pointerSpan(ev: MotionEvent): Float {
    if (ev.pointerCount < 2) return 0f
    return hypot(ev.getX(0) - ev.getX(1), ev.getY(0) - ev.getY(1))
}

private fun centroidX(ev: MotionEvent): Float {
    var sum = 0f
    for (i in 0 until ev.pointerCount) sum += ev.getX(i)
    return sum / ev.pointerCount.coerceAtLeast(1)
}

private fun centroidY(ev: MotionEvent): Float {
    var sum = 0f
    for (i in 0 until ev.pointerCount) sum += ev.getY(i)
    return sum / ev.pointerCount.coerceAtLeast(1)
}

private fun centroidXExcluding(ev: MotionEvent, excludeIdx: Int): Float {
    var sum = 0f
    var count = 0
    for (i in 0 until ev.pointerCount) {
        if (i == excludeIdx) continue
        sum += ev.getX(i)
        count++
    }
    return if (count > 0) sum / count else 0f
}

private fun centroidYExcluding(ev: MotionEvent, excludeIdx: Int): Float {
    var sum = 0f
    var count = 0
    for (i in 0 until ev.pointerCount) {
        if (i == excludeIdx) continue
        sum += ev.getY(i)
        count++
    }
    return if (count > 0) sum / count else 0f
}
