package com.warpstation.input.touch

import android.view.MotionEvent
import com.warpstation.proto.udp.InputEventKind
import kotlin.math.abs
import kotlin.math.roundToInt

enum class TouchInputMode {
    OFF,
    TRACKPAD,
    VIRTUAL_PAD,
}

/**
 * Relative Touch Trackpad gesture translator (`docs/PLAN.md §5.2`):
 * - 1-finger slide -> relative MouseMove
 * - 1-finger quick tap -> Left Click
 * - 2-finger tap -> Right Click
 * - 2-finger slide -> vertical & horizontal MouseWheel scroll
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
    private var maxPointers = 0
    private var movedBeyondTap = false

    private var remX = 0f
    private var remY = 0f
    private var scrollRemX = 0f
    private var scrollRemY = 0f

    fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = event.x
                downY = event.y
                lastX = event.x
                lastY = event.y
                downTimeMs = event.eventTime
                maxPointers = 1
                movedBeyondTap = false
                return true
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                maxPointers = maxPointers.coerceAtLeast(event.pointerCount)
                lastX = centroidX(event)
                lastY = centroidY(event)
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                val curX = centroidX(event)
                val curY = centroidY(event)
                val dxRaw = curX - lastX
                val dyRaw = curY - lastY
                lastX = curX
                lastY = curY

                if (abs(curX - downX) > TAP_SLOP_PX || abs(curY - downY) > TAP_SLOP_PX) {
                    movedBeyondTap = true
                }

                if (event.pointerCount >= 2) {
                    val (wx, wy) = quantizeScrollDelta(dxRaw, dyRaw, scrollRemX, scrollRemY)
                    scrollRemX = wx.second
                    scrollRemY = wy.second
                    if (wx.first != 0 || wy.first != 0) {
                        onInput(InputEventKind.MouseWheel(wx.first.toShort(), wy.first.toShort()))
                    }
                } else {
                    val mx = remX + dxRaw * sensitivity
                    val my = remY + dyRaw * sensitivity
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
                return true
            }
            MotionEvent.ACTION_POINTER_UP -> {
                val upIndex = event.actionIndex
                lastX = centroidXExcluding(event, upIndex)
                lastY = centroidYExcluding(event, upIndex)
                return true
            }
            MotionEvent.ACTION_UP -> {
                val elapsed = event.eventTime - downTimeMs
                if (!movedBeyondTap && elapsed <= TAP_MAX_DURATION_MS) {
                    val button = if (maxPointers >= 2) 2 else 1
                    onInput(InputEventKind.MouseButton(button = button, pressed = true))
                    onInput(InputEventKind.MouseButton(button = button, pressed = false))
                }
                resetGesture()
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                resetGesture()
                return true
            }
        }
        return false
    }

    private fun resetGesture() {
        maxPointers = 0
        movedBeyondTap = false
        remX = 0f
        remY = 0f
        scrollRemX = 0f
        scrollRemY = 0f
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

    companion object {
        private const val TAP_SLOP_PX = 14f
        private const val TAP_MAX_DURATION_MS = 220L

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
    }
}
