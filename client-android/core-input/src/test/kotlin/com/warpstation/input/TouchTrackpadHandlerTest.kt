package com.warpstation.input.touch

import com.warpstation.proto.udp.InputEventKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TouchTrackpadHandlerTest {
    @Test
    fun cursorAccelerationIsPreciseSlowlyAndBriskOnFastSwipes() {
        val (slowDx, _) = TouchTrackpadHandler.applyCursorAcceleration(2f, 0f, sensitivity = 1.0f)
        val (fastDx, _) = TouchTrackpadHandler.applyCursorAcceleration(30f, 0f, sensitivity = 1.0f)
        assertTrue("Slow drag should stay subdued for fine control", slowDx < 2.0f)
        assertTrue("Fast swipe should accelerate cleanly", fastDx > 48.0f)
    }

    @Test
    fun momentumVelocityDecaysSmoothlyAndStopsAtThreshold() {
        val v1 = TouchTrackpadHandler.decayVelocity(1000f, 16f)
        assertTrue(v1 in 850f..980f)
        val stopped = TouchTrackpadHandler.decayVelocity(40f, 16f)
        assertEquals(0f, stopped, 0.001f)
    }

    @Test
    fun classifiesThreeFingerSwipesAccurately() {
        assertNull(TouchTrackpadHandler.classifyThreeFingerSwipe(20f, 10f))
        assertEquals(ThreeFingerGesture.SWIPE_RIGHT, TouchTrackpadHandler.classifyThreeFingerSwipe(120f, 15f))
        assertEquals(ThreeFingerGesture.SWIPE_LEFT, TouchTrackpadHandler.classifyThreeFingerSwipe(-120f, 15f))
        assertEquals(ThreeFingerGesture.SWIPE_UP, TouchTrackpadHandler.classifyThreeFingerSwipe(10f, -120f))
        assertEquals(ThreeFingerGesture.SWIPE_DOWN, TouchTrackpadHandler.classifyThreeFingerSwipe(10f, 120f))
    }

    @Test
    fun normalizesAndClampsDirectTouchCoordinates() {
        assertEquals(0 to 0, TouchTrackpadHandler.normalizeAbsoluteCoords(-20f, -5f, 1000, 500))
        assertEquals(65535 to 65535, TouchTrackpadHandler.normalizeAbsoluteCoords(1200f, 600f, 1000, 500))
        assertEquals(32768 to 32768, TouchTrackpadHandler.normalizeAbsoluteCoords(500f, 250f, 1000, 500))
    }

    @Test
    fun emitsCtrlWheelZoomAndThreeFingerShortcuts() {
        val events = mutableListOf<InputEventKind>()
        TouchTrackpadHandler.emitCtrlWheelZoom(2) { events.add(it) }
        assertEquals(3, events.size)
        assertTrue(events[0] is InputEventKind.KeyboardKey)
        assertTrue(events[1] is InputEventKind.MouseWheel)
        assertTrue(events[2] is InputEventKind.KeyboardKey)

        events.clear()
        TouchTrackpadHandler.emitThreeFingerGesture(ThreeFingerGesture.SWIPE_UP) { events.add(it) }
        // Win down, Tab down, Tab up, Win up
        assertEquals(4, events.size)
        assertTrue((events[0] as InputEventKind.KeyboardKey).pressed)
        assertTrue(!(events[3] as InputEventKind.KeyboardKey).pressed)
    }

    @Test
    fun detectsDirectTouchDoubleTapForDragWindow() {
        assertTrue(DirectTouchHandler.isDoubleTapCandidate(1200L, 1000L, 100f, 100f, 110f, 105f))
        assertTrue(!DirectTouchHandler.isDoubleTapCandidate(1500L, 1000L, 100f, 100f, 100f, 100f))
        assertTrue(!DirectTouchHandler.isDoubleTapCandidate(1100L, 1000L, 250f, 100f, 100f, 100f))
    }
}
