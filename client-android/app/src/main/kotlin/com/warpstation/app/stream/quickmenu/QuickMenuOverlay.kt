package com.warpstation.app.stream.quickmenu

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.DisplayFramingMode
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.input.gamepad.FaceButtonLayout
import com.warpstation.input.gyro.GyroActivationMode
import com.warpstation.input.touch.TouchInputMode
import com.warpstation.media.session.LiveStreamStats
import com.warpstation.media.video.FramePacingMode
import com.warpstation.proto.udp.GamepadState
import com.warpstation.proto.udp.InputEventKind
import com.warpstation.proto.udp.XInputButtons
import kotlin.math.hypot
import kotlin.math.roundToInt

/** Quick-action keyboard shortcuts sent to Host via `SendInput` scan codes (`PLAN.md §5.2`). */
enum class QuickShortcutAction {
    ESC,
    F5,
    ALT_TAB,
    WIN_D,
    SYNC_CLIPBOARD,
    REQUEST_IDR,
}

@Composable
fun VirtualGamepadOverlay(
    opacity: Float,
    scale: Float,
    onVirtualGamepad: (GamepadState) -> Unit,
    onShortcut: (QuickShortcutAction) -> Unit,
) {
    var pressedButtons by remember { mutableIntStateOf(0) }
    var stickX by remember { mutableFloatStateOf(0f) }
    var stickY by remember { mutableFloatStateOf(0f) }
    var leftTrig by remember { mutableIntStateOf(0) }
    var rightTrig by remember { mutableIntStateOf(0) }

    fun emit() {
        onVirtualGamepad(
            GamepadState(
                controllerIndex = 0,
                buttons = pressedButtons,
                leftTrigger = leftTrig,
                rightTrigger = rightTrig,
                thumbLx = (stickX * 32767f).roundToInt().coerceIn(-32768, 32767).toShort(),
                thumbLy = (-stickY * 32767f).roundToInt().coerceIn(-32768, 32767).toShort(),
                thumbRx = 0,
                thumbRy = 0,
            ),
        )
    }

    val btnSize = (50f * scale).coerceIn(36f, 72f).dp
    val stickRadiusPx = 60f * scale

    Box(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 24.dp, vertical = 20.dp)
            .alpha(opacity.coerceIn(0.2f, 1.0f)),
    ) {
        // Left side: L2/L1, quick PC keys & virtual left analog thumbstick
        Column(
            modifier = Modifier.align(Alignment.BottomStart),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                PadChipButton("L2", btnSize) { down ->
                    leftTrig = if (down) 255 else 0
                    emit()
                }
                PadChipButton("L1", btnSize) { down ->
                    pressedButtons = toggleBit(pressedButtons, XInputButtons.LEFT_SHOULDER, down)
                    emit()
                }
                OutlinedButton(onClick = { onShortcut(QuickShortcutAction.ESC) }) {
                    Text("Esc", fontSize = 11.sp)
                }
            }
            // Virtual thumbstick
            Box(
                modifier = Modifier
                    .size((118f * scale).dp)
                    .background(Color(0x55141923), CircleShape)
                    .border(2.dp, WarpColors.Primary.copy(alpha = 0.6f), CircleShape)
                    .pointerInput(scale) {
                        detectDragGestures(
                            onDragEnd = {
                                stickX = 0f
                                stickY = 0f
                                emit()
                            },
                            onDragCancel = {
                                stickX = 0f
                                stickY = 0f
                                emit()
                            },
                            onDrag = { _, drag ->
                                val nx = stickX * stickRadiusPx + drag.x
                                val ny = stickY * stickRadiusPx + drag.y
                                val dist = hypot(nx, ny).coerceAtLeast(1f)
                                val clamped = if (dist > stickRadiusPx) stickRadiusPx / dist else 1f
                                stickX = (nx * clamped) / stickRadiusPx
                                stickY = (ny * clamped) / stickRadiusPx
                                emit()
                            },
                        )
                    },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    modifier = Modifier
                        .offset {
                            IntOffset(
                                (stickX * stickRadiusPx * 0.55f).roundToInt(),
                                (stickY * stickRadiusPx * 0.55f).roundToInt(),
                            )
                        }
                        .size((44f * scale).dp)
                        .background(WarpColors.Primary.copy(alpha = 0.7f), CircleShape),
                )
            }
        }

        // Right side: R1/R2, F5 shortcut & A/B/X/Y diamond
        Column(
            modifier = Modifier.align(Alignment.BottomEnd),
            horizontalAlignment = Alignment.End,
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { onShortcut(QuickShortcutAction.F5) }) {
                    Text("F5", fontSize = 11.sp)
                }
                PadChipButton("R1", btnSize) { down ->
                    pressedButtons = toggleBit(pressedButtons, XInputButtons.RIGHT_SHOULDER, down)
                    emit()
                }
                PadChipButton("R2", btnSize) { down ->
                    rightTrig = if (down) 255 else 0
                    emit()
                }
            }
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                PadChipButton("Y", btnSize) { down ->
                    pressedButtons = toggleBit(pressedButtons, XInputButtons.Y, down)
                    emit()
                }
                Row(horizontalArrangement = Arrangement.spacedBy(32.dp)) {
                    PadChipButton("X", btnSize) { down ->
                        pressedButtons = toggleBit(pressedButtons, XInputButtons.X, down)
                        emit()
                    }
                    PadChipButton("B", btnSize) { down ->
                        pressedButtons = toggleBit(pressedButtons, XInputButtons.B, down)
                        emit()
                    }
                }
                PadChipButton("A", btnSize) { down ->
                    pressedButtons = toggleBit(pressedButtons, XInputButtons.A, down)
                    emit()
                }
            }
        }

        // Bottom center: Back & Start
        Row(
            modifier = Modifier.align(Alignment.BottomCenter),
            horizontalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            PadChipButton("BACK", (46f * scale).dp) { down ->
                pressedButtons = toggleBit(pressedButtons, XInputButtons.BACK, down)
                emit()
            }
            PadChipButton("START", (46f * scale).dp) { down ->
                pressedButtons = toggleBit(pressedButtons, XInputButtons.START, down)
                emit()
            }
        }
    }
}

@Composable
private fun PadChipButton(
    label: String,
    size: androidx.compose.ui.unit.Dp,
    onPressChange: (Boolean) -> Unit,
) {
    Box(
        modifier = Modifier
            .size(size)
            .background(Color(0x771D2433), CircleShape)
            .border(1.5.dp, WarpColors.Primary.copy(alpha = 0.7f), CircleShape)
            .pointerInput(label) {
                detectTapGestures(
                    onPress = {
                        onPressChange(true)
                        tryAwaitRelease()
                        onPressChange(false)
                    },
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = WarpColors.TextPrimary, fontSize = 11.sp, fontWeight = FontWeight.Bold)
    }
}

private fun toggleBit(cur: Int, mask: Int, on: Boolean): Int =
    if (on) cur or mask else cur and mask.inv()

@Composable
fun InStreamQuickMenuOverlay(
    gameName: String,
    focusActive: Boolean,
    stats: LiveStreamStats,
    settings: ClientSettings,
    onUpdateSettings: ((ClientSettings) -> ClientSettings) -> Unit,
    onShortcut: (QuickShortcutAction) -> Unit,
    onDisconnect: (quitGame: Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(0x99000000))
            .padding(20.dp),
        contentAlignment = Alignment.Center,
    ) {
        Card(
            modifier = Modifier
                .widthIn(max = 560.dp)
                .fillMaxWidth(),
            colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
            shape = RoundedCornerShape(14.dp),
        ) {
            Column(
                modifier = Modifier
                    .padding(16.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column {
                        Text(gameName, color = WarpColors.Primary, fontSize = 17.sp, fontWeight = FontWeight.Bold)
                        Text(
                            text = "${stats.fps} FPS • ${stats.rxBitrateKbps / 1000f} Mbps • Dec ${stats.avgDecodeTimeUs / 1000f}ms • FEC ${stats.fecRecoveredShards} • ${if (focusActive) "FOCUS ON" else "Standard"}",
                            color = WarpColors.TextMuted,
                            fontSize = 11.sp,
                        )
                    }
                    OutlinedButton(onClick = onDismiss) { Text("Resume") }
                }

                // Quick shortcuts
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { onShortcut(QuickShortcutAction.ALT_TAB) }) { Text("Alt+Tab", fontSize = 11.sp) }
                    OutlinedButton(onClick = { onShortcut(QuickShortcutAction.ESC) }) { Text("Esc", fontSize = 11.sp) }
                    OutlinedButton(onClick = { onShortcut(QuickShortcutAction.WIN_D) }) { Text("Win+D", fontSize = 11.sp) }
                    OutlinedButton(onClick = { onShortcut(QuickShortcutAction.SYNC_CLIPBOARD) }) { Text("Clip", fontSize = 11.sp) }
                    OutlinedButton(onClick = { onShortcut(QuickShortcutAction.REQUEST_IDR) }) { Text("Req IDR", fontSize = 11.sp) }
                }

                // Framing & Pacing
                Text("Display Framing & Frame Pacing", color = WarpColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf(
                        DisplayFramingMode.FIT to "Fit",
                        DisplayFramingMode.FILL to "Fill",
                        DisplayFramingMode.STRETCH to "Stretch",
                    ).forEach { (m, lbl) ->
                        FilterChip(selected = settings.framingMode == m, onClick = { onUpdateSettings { it.copy(framingMode = m) } }, label = { Text(lbl, fontSize = 11.sp) })
                    }
                    FilterChip(
                        selected = settings.pacingMode == FramePacingMode.IMMEDIATE,
                        onClick = { onUpdateSettings { it.copy(pacingMode = FramePacingMode.IMMEDIATE) } },
                        label = { Text("Immediate", fontSize = 11.sp) },
                    )
                    FilterChip(
                        selected = settings.pacingMode == FramePacingMode.BALANCED,
                        onClick = { onUpdateSettings { it.copy(pacingMode = FramePacingMode.BALANCED) } },
                        label = { Text("VSYNC", fontSize = 11.sp) },
                    )
                }

                // Touch Mode & Virtual Gamepad editor
                Text("Touch Mode & On-Screen Pad", color = WarpColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf(
                        TouchInputMode.OFF to "Off",
                        TouchInputMode.TRACKPAD to "Trackpad",
                        TouchInputMode.VIRTUAL_PAD to "Virtual Pad",
                    ).forEach { (m, lbl) ->
                        FilterChip(selected = settings.touchMode == m, onClick = { onUpdateSettings { it.copy(touchMode = m) } }, label = { Text(lbl, fontSize = 11.sp) })
                    }
                }
                if (settings.touchMode == TouchInputMode.VIRTUAL_PAD) {
                    Text("Pad Opacity: ${(settings.virtualPadOpacity * 100).roundToInt()}% | Scale: ${(settings.virtualPadScale * 100).roundToInt()}%", color = WarpColors.TextMuted, fontSize = 11.sp)
                    Slider(value = settings.virtualPadOpacity, onValueChange = { v -> onUpdateSettings { it.copy(virtualPadOpacity = v) } }, valueRange = 0.25f..1.0f)
                    Slider(value = settings.virtualPadScale, onValueChange = { v -> onUpdateSettings { it.copy(virtualPadScale = v) } }, valueRange = 0.7f..1.4f)
                }

                // Gyroscope ADS & Controller Layout
                Text("Gyroscope ADS & Controller Layout", color = WarpColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf(
                        GyroActivationMode.OFF to "Gyro Off",
                        GyroActivationMode.ADS_L2_HOLD to "Gyro L2/ADS",
                        GyroActivationMode.ALWAYS_ON to "Gyro Always",
                    ).forEach { (m, lbl) ->
                        FilterChip(selected = settings.gyroMode == m, onClick = { onUpdateSettings { it.copy(gyroMode = m) } }, label = { Text(lbl, fontSize = 11.sp) })
                    }
                }
                if (settings.gyroMode != GyroActivationMode.OFF) {
                    Text("Gyro Sensitivity: ${"%.1f".format(settings.gyroSensitivity)}x", color = WarpColors.TextMuted, fontSize = 11.sp)
                    Slider(value = settings.gyroSensitivity, onValueChange = { v -> onUpdateSettings { it.copy(gyroSensitivity = v) } }, valueRange = 0.2f..3.0f)
                }

                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    FilterChip(
                        selected = settings.faceButtonLayout == FaceButtonLayout.XBOX,
                        onClick = { onUpdateSettings { it.copy(faceButtonLayout = FaceButtonLayout.XBOX) } },
                        label = { Text("Xbox ABXY", fontSize = 11.sp) },
                    )
                    FilterChip(
                        selected = settings.faceButtonLayout == FaceButtonLayout.NINTENDO,
                        onClick = { onUpdateSettings { it.copy(faceButtonLayout = FaceButtonLayout.NINTENDO) } },
                        label = { Text("Switch BAYX", fontSize = 11.sp) },
                    )
                }

                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                    Text("Live Telemetry Pill", color = WarpColors.TextPrimary, fontSize = 13.sp)
                    Switch(checked = settings.showTelemetryPill, onCheckedChange = { c -> onUpdateSettings { it.copy(showTelemetryPill = c) } })
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                    Text("Haptic Rumble Feedback", color = WarpColors.TextPrimary, fontSize = 13.sp)
                    Switch(checked = settings.hapticsEnabled, onCheckedChange = { c -> onUpdateSettings { it.copy(hapticsEnabled = c) } })
                }

                Spacer(Modifier.height(4.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                    OutlinedButton(
                        modifier = Modifier.weight(1f),
                        onClick = { onDisconnect(false) },
                    ) { Text("Disconnect (Keep Game)") }
                    Button(
                        modifier = Modifier.weight(1f),
                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Error),
                        onClick = { onDisconnect(true) },
                    ) { Text("Quit & Restore PC") }
                }
            }
        }
    }
}

/** Sends standard Win32 hardware scan-code keyboard combos over UDP AEAD. */
fun dispatchShortcutToHost(
    action: QuickShortcutAction,
    sendInput: (InputEventKind) -> Unit,
    onRequestIdr: () -> Unit,
    onSyncClipboard: () -> Unit = {},
) {
    when (action) {
        QuickShortcutAction.REQUEST_IDR -> onRequestIdr()
        QuickShortcutAction.SYNC_CLIPBOARD -> onSyncClipboard()
        QuickShortcutAction.ESC -> {
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x01, extended = false, pressed = true))
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x01, extended = false, pressed = false))
        }
        QuickShortcutAction.F5 -> {
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x3F, extended = false, pressed = true))
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x3F, extended = false, pressed = false))
        }
        QuickShortcutAction.ALT_TAB -> {
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x38, extended = false, pressed = true))
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x0F, extended = false, pressed = true))
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x0F, extended = false, pressed = false))
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x38, extended = false, pressed = false))
        }
        QuickShortcutAction.WIN_D -> {
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x5B, extended = true, pressed = true))
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x20, extended = false, pressed = true))
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x20, extended = false, pressed = false))
            sendInput(InputEventKind.KeyboardKey(scanCode = 0x5B, extended = true, pressed = false))
        }
    }
}
