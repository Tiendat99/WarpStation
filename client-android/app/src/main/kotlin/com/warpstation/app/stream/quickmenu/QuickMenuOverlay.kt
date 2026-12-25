package com.warpstation.app.stream.quickmenu

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.R
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.ui.components.FaceLayoutChipRow
import com.warpstation.app.ui.components.FramingChipRow
import com.warpstation.app.ui.components.GyroModeChipRow
import com.warpstation.app.ui.components.TouchModeChipRow
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.input.touch.TouchInputMode
import com.warpstation.media.session.LiveStreamStats
import com.warpstation.proto.udp.GamepadState
import com.warpstation.proto.udp.InputEventKind
import com.warpstation.proto.udp.XInputButtons
import java.util.Locale
import kotlin.math.hypot
import kotlin.math.roundToInt

/** Quick-action keyboard shortcuts sent to Host via `SendInput` scan codes (`docs/PLAN.md §5.2`). */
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
    var rStickX by remember { mutableFloatStateOf(0f) }
    var rStickY by remember { mutableFloatStateOf(0f) }
    var leftTrig by remember { mutableIntStateOf(0) }
    var rightTrig by remember { mutableIntStateOf(0) }

    DisposableEffect(Unit) {
        onDispose {
            onVirtualGamepad(GamepadState(0, 0, 0, 0, 0, 0, 0, 0))
        }
    }

    fun emit() {
        onVirtualGamepad(
            GamepadState(
                controllerIndex = 0,
                buttons = pressedButtons,
                leftTrigger = leftTrig,
                rightTrigger = rightTrig,
                thumbLx = (stickX * 32767f).roundToInt().coerceIn(-32768, 32767).toShort(),
                thumbLy = (-stickY * 32767f).roundToInt().coerceIn(-32768, 32767).toShort(),
                thumbRx = (rStickX * 32767f).roundToInt().coerceIn(-32768, 32767).toShort(),
                thumbRy = (-rStickY * 32767f).roundToInt().coerceIn(-32768, 32767).toShort(),
            ),
        )
    }

    val density = LocalDensity.current

    BoxWithConstraints(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 20.dp, vertical = 14.dp)
            .alpha(opacity.coerceIn(0.25f, 1.0f)),
    ) {
        val compactFactor = if (maxHeight < 360.dp) 0.85f else 1.0f
        val effectiveScale = (scale * compactFactor).coerceIn(0.65f, 1.3f)
        val btnSize = (50f * effectiveScale).coerceIn(48f, 68f).dp
        val menuBtnSize = (48f * effectiveScale).coerceAtLeast(48f).dp
        val stickRadiusDp = (60f * effectiveScale).coerceIn(46f, 78f).dp
        val stickRadiusPx = with(density) { stickRadiusDp.toPx() }
        val stickOuterSize = stickRadiusDp * 2f

        // Left side: L2/L1, quick PC keys, D-Pad & virtual left analog thumbstick
        Column(
            modifier = Modifier.align(Alignment.BottomStart),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                PadChipButton("L2", btnSize) { down ->
                    leftTrig = if (down) 255 else 0
                    emit()
                }
                PadChipButton("L1", btnSize) { down ->
                    pressedButtons = toggleBit(pressedButtons, XInputButtons.LEFT_SHOULDER, down)
                    emit()
                }
                PadChipButton("L3", menuBtnSize) { down ->
                    pressedButtons = toggleBit(pressedButtons, XInputButtons.LEFT_THUMB, down)
                    emit()
                }
                OutlinedButton(onClick = { onShortcut(QuickShortcutAction.ESC) }) {
                    Text("Esc", fontSize = 11.sp)
                }
            }
            Row(
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                VirtualThumbStick(
                    outerSize = stickOuterSize,
                    knobSize = (44f * effectiveScale).coerceIn(34f, 58f).dp,
                    radiusPx = stickRadiusPx,
                    x = stickX,
                    y = stickY,
                    onMove = { nx, ny ->
                        stickX = nx
                        stickY = ny
                        emit()
                    },
                )
                // Compact D-Pad cluster
                val dpadBtn = (40f * effectiveScale).coerceIn(36f, 48f).dp
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    PadChipButton("▲", dpadBtn) { down ->
                        pressedButtons = toggleBit(pressedButtons, XInputButtons.DPAD_UP, down)
                        emit()
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        PadChipButton("◀", dpadBtn) { down ->
                            pressedButtons = toggleBit(pressedButtons, XInputButtons.DPAD_LEFT, down)
                            emit()
                        }
                        PadChipButton("▶", dpadBtn) { down ->
                            pressedButtons = toggleBit(pressedButtons, XInputButtons.DPAD_RIGHT, down)
                            emit()
                        }
                    }
                    PadChipButton("▼", dpadBtn) { down ->
                        pressedButtons = toggleBit(pressedButtons, XInputButtons.DPAD_DOWN, down)
                        emit()
                    }
                }
            }
        }

        // Right side: R1/R2, F5 shortcut, Right Stick & A/B/X/Y diamond
        Column(
            modifier = Modifier.align(Alignment.BottomEnd),
            horizontalAlignment = Alignment.End,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedButton(onClick = { onShortcut(QuickShortcutAction.F5) }) {
                    Text("F5", fontSize = 11.sp)
                }
                PadChipButton("R3", menuBtnSize) { down ->
                    pressedButtons = toggleBit(pressedButtons, XInputButtons.RIGHT_THUMB, down)
                    emit()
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
            Row(
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val rStickRadiusDp = (48f * effectiveScale).coerceIn(38f, 64f).dp
                val rStickRadiusPx = with(density) { rStickRadiusDp.toPx() }
                VirtualThumbStick(
                    outerSize = rStickRadiusDp * 2f,
                    knobSize = (36f * effectiveScale).coerceIn(28f, 48f).dp,
                    radiusPx = rStickRadiusPx,
                    x = rStickX,
                    y = rStickY,
                    onMove = { nx, ny ->
                        rStickX = nx
                        rStickY = ny
                        emit()
                    },
                )
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    PadChipButton("Y", btnSize) { down ->
                        pressedButtons = toggleBit(pressedButtons, XInputButtons.Y, down)
                        emit()
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy((24f * effectiveScale).dp)) {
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
        }

        // Bottom center: Back & Start (>= 48dp touch targets)
        Row(
            modifier = Modifier.align(Alignment.BottomCenter),
            horizontalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            PadChipButton("BACK", menuBtnSize) { down ->
                pressedButtons = toggleBit(pressedButtons, XInputButtons.BACK, down)
                emit()
            }
            PadChipButton("START", menuBtnSize) { down ->
                pressedButtons = toggleBit(pressedButtons, XInputButtons.START, down)
                emit()
            }
        }
    }
}

@Composable
private fun VirtualThumbStick(
    outerSize: androidx.compose.ui.unit.Dp,
    knobSize: androidx.compose.ui.unit.Dp,
    radiusPx: Float,
    x: Float,
    y: Float,
    onMove: (Float, Float) -> Unit,
) {
    val curX by rememberUpdatedState(x)
    val curY by rememberUpdatedState(y)
    Box(
        modifier = Modifier
            .size(outerSize)
            .background(Color(0x55141923), CircleShape)
            .border(2.dp, WarpColors.Primary.copy(alpha = 0.6f), CircleShape)
            .pointerInput(radiusPx) {
                detectDragGestures(
                    onDragEnd = { onMove(0f, 0f) },
                    onDragCancel = { onMove(0f, 0f) },
                    onDrag = { _, drag ->
                        val nx = curX * radiusPx + drag.x
                        val ny = curY * radiusPx + drag.y
                        val dist = hypot(nx, ny).coerceAtLeast(1f)
                        val clamped = if (dist > radiusPx) radiusPx / dist else 1f
                        onMove((nx * clamped) / radiusPx, (ny * clamped) / radiusPx)
                    },
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .offset {
                    IntOffset(
                        (x * radiusPx * 0.55f).roundToInt(),
                        (y * radiusPx * 0.55f).roundToInt(),
                    )
                }
                .size(knobSize)
                .background(WarpColors.Primary.copy(alpha = 0.7f), CircleShape),
        )
    }
}

@Composable
private fun PadChipButton(
    label: String,
    size: Dp,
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
                        try {
                            tryAwaitRelease()
                        } finally {
                            onPressChange(false)
                        }
                    },
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = WarpColors.OnDarkScrim, fontSize = 11.sp, fontWeight = FontWeight.Bold)
    }
}

private fun toggleBit(cur: Int, mask: Int, on: Boolean): Int =
    if (on) cur or mask else cur and mask.inv()

@OptIn(ExperimentalLayoutApi::class)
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
    var showAdvanced by remember { mutableStateOf(false) }
    var showQuitConfirm by remember { mutableStateOf(false) }
    var draftOpacity by remember(settings.virtualPadOpacity) { mutableFloatStateOf(settings.virtualPadOpacity) }
    var draftScale by remember(settings.virtualPadScale) { mutableFloatStateOf(settings.virtualPadScale) }
    var draftGyroSens by remember(settings.gyroSensitivity) { mutableFloatStateOf(settings.gyroSensitivity) }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(0xC20E141B))
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onDismiss,
            )
            .displayCutoutPadding()
            .padding(20.dp),
        contentAlignment = Alignment.Center,
    ) {
        Card(
            modifier = Modifier
                .widthIn(max = 520.dp)
                .fillMaxWidth()
                .border(1.dp, WarpColors.Hairline, RoundedCornerShape(14.dp))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {}, // Consume taps inside card so scrim doesn't dismiss
                ),
            colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
            shape = RoundedCornerShape(14.dp),
        ) {
            Column(
                modifier = Modifier
                    .padding(18.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(gameName, color = WarpColors.TextPrimary, fontSize = 17.sp, fontWeight = FontWeight.Bold)
                        val mbps = String.format(Locale.US, "%.1f", stats.rxBitrateKbps / 1000f)
                        val focusTag = if (focusActive) "Focus ON" else "Mirror"
                        Text(
                            text = "${stats.fps} FPS • $mbps Mbps • $focusTag",
                            color = if (focusActive) WarpColors.Success else WarpColors.TextMuted,
                            fontSize = 11.sp,
                        )
                    }
                    Button(
                        onClick = onDismiss,
                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                        shape = RoundedCornerShape(8.dp),
                    ) {
                        Text(
                            text = warpString(R.string.action_resume),
                            color = WarpColors.OnAccent,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                }

                // Quick Shortcuts
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    OutlinedButton(onClick = { onShortcut(QuickShortcutAction.ALT_TAB) }, shape = RoundedCornerShape(8.dp)) {
                        Text("Alt+Tab", fontSize = 11.sp, maxLines = 1, softWrap = false)
                    }
                    OutlinedButton(onClick = { onShortcut(QuickShortcutAction.ESC) }, shape = RoundedCornerShape(8.dp)) {
                        Text("Esc", fontSize = 11.sp, maxLines = 1, softWrap = false)
                    }
                    OutlinedButton(onClick = { onShortcut(QuickShortcutAction.WIN_D) }, shape = RoundedCornerShape(8.dp)) {
                        Text("Win+D", fontSize = 11.sp, maxLines = 1, softWrap = false)
                    }
                    OutlinedButton(onClick = { onShortcut(QuickShortcutAction.SYNC_CLIPBOARD) }, shape = RoundedCornerShape(8.dp)) {
                        Text(warpString(R.string.stream_send_clipboard), fontSize = 11.sp, maxLines = 1, softWrap = false)
                    }
                }

                Text(
                    text = warpString(R.string.stream_touch_control),
                    color = WarpColors.TextSecondary,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 13.sp,
                )
                TouchModeChipRow(
                    selected = settings.touchMode,
                    onSelect = { mode -> onUpdateSettings { it.copy(touchMode = mode) } },
                )

                TextButton(onClick = { showAdvanced = !showAdvanced }) {
                    Text(
                        text = if (showAdvanced) {
                            warpString(R.string.settings_hide_advanced)
                        } else {
                            warpString(R.string.settings_more_options)
                        },
                        color = WarpColors.Primary,
                        fontSize = 12.sp,
                    )
                }

                if (showAdvanced) {
                    if (!focusActive) {
                        Text(
                            text = warpString(R.string.stream_mirror_warning),
                            color = WarpColors.Warning,
                            fontSize = 11.sp,
                        )
                    }
                    FramingChipRow(
                        selected = settings.framingMode,
                        fillEnabled = focusActive,
                        onSelect = { mode -> onUpdateSettings { it.copy(framingMode = mode) } },
                    )
                    OutlinedButton(onClick = { onShortcut(QuickShortcutAction.REQUEST_IDR) }) {
                        Text(warpString(R.string.stream_refresh_picture), fontSize = 11.sp, maxLines = 1, softWrap = false)
                    }
                    if (settings.touchMode == TouchInputMode.VIRTUAL_PAD) {
                        Text(
                            text = warpString(R.string.stream_pad_opacity, (draftOpacity * 100).roundToInt()),
                            color = WarpColors.TextMuted,
                            fontSize = 11.sp,
                        )
                        Slider(
                            value = draftOpacity,
                            onValueChange = { draftOpacity = it },
                            onValueChangeFinished = {
                                onUpdateSettings { it.copy(virtualPadOpacity = draftOpacity) }
                            },
                            valueRange = 0.25f..1.0f,
                        )
                        Text(
                            text = warpString(R.string.stream_pad_size, (draftScale * 100).roundToInt()),
                            color = WarpColors.TextMuted,
                            fontSize = 11.sp,
                        )
                        Slider(
                            value = draftScale,
                            onValueChange = { draftScale = it },
                            onValueChangeFinished = {
                                onUpdateSettings { it.copy(virtualPadScale = draftScale) }
                            },
                            valueRange = 0.7f..1.3f,
                        )
                    }
                    GyroModeChipRow(
                        selected = settings.gyroMode,
                        onSelect = { mode -> onUpdateSettings { it.copy(gyroMode = mode) } },
                    )
                    Text(
                        text = warpString(R.string.gyro_sensitivity, (draftGyroSens * 100).roundToInt()),
                        color = WarpColors.TextMuted,
                        fontSize = 11.sp,
                    )
                    Slider(
                        value = draftGyroSens,
                        onValueChange = { draftGyroSens = it },
                        onValueChangeFinished = {
                            onUpdateSettings { it.copy(gyroSensitivity = draftGyroSens) }
                        },
                        valueRange = 0.4f..2.5f,
                    )
                    FaceLayoutChipRow(
                        selected = settings.faceButtonLayout,
                        onSelect = { layout -> onUpdateSettings { it.copy(faceButtonLayout = layout) } },
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(warpString(R.string.stream_show_overlay), color = WarpColors.TextPrimary, fontSize = 13.sp)
                        Switch(
                            checked = settings.showTelemetryPill,
                            onCheckedChange = { c -> onUpdateSettings { it.copy(showTelemetryPill = c) } },
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(warpString(R.string.settings_rumble), color = WarpColors.TextPrimary, fontSize = 13.sp)
                        Switch(
                            checked = settings.hapticsEnabled,
                            onCheckedChange = { c -> onUpdateSettings { it.copy(hapticsEnabled = c) } },
                        )
                    }
                }

                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                    OutlinedButton(
                        modifier = Modifier.weight(1f),
                        shape = RoundedCornerShape(8.dp),
                        onClick = { onDisconnect(false) },
                    ) { Text(warpString(R.string.action_leave), fontSize = 12.sp) }
                    Button(
                        modifier = Modifier.weight(1f),
                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Error),
                        shape = RoundedCornerShape(8.dp),
                        onClick = { showQuitConfirm = true },
                    ) {
                        Text(
                            text = warpString(R.string.stream_quit_game),
                            color = WarpColors.OnAccent,
                            fontWeight = FontWeight.Bold,
                            fontSize = 12.sp,
                        )
                    }
                }
            }
        }
    }

    if (showQuitConfirm) {
        AlertDialog(
            onDismissRequest = { showQuitConfirm = false },
            containerColor = WarpColors.Surface,
            title = {
                Text(warpString(R.string.stream_quit_confirm_title), color = WarpColors.TextPrimary, fontWeight = FontWeight.Bold)
            },
            text = {
                Text(warpString(R.string.stream_quit_confirm_body, gameName), color = WarpColors.TextSecondary)
            },
            dismissButton = {
                TextButton(onClick = { showQuitConfirm = false }) {
                    Text(warpString(R.string.action_cancel), color = WarpColors.TextSecondary)
                }
            },
            confirmButton = {
                Button(
                    colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Error),
                    onClick = {
                        showQuitConfirm = false
                        onDisconnect(true)
                    },
                ) {
                    Text(warpString(R.string.stream_quit_game), color = WarpColors.OnAccent, fontWeight = FontWeight.Bold)
                }
            },
        )
    }
}

/** Sends standard Win32 hardware scan-code keyboard combos over UDP AEAD. */
fun dispatchShortcutToHost(
    action: QuickShortcutAction,
    sendInput: (InputEventKind) -> Unit,
    onRequestIdr: () -> Unit,
    onSyncClipboard: () -> Unit = {},
) {
    fun keyEvent(scanCode: Int, extended: Boolean, pressed: Boolean) {
        sendInput(InputEventKind.KeyboardKey(scanCode = scanCode, extended = extended, pressed = pressed))
    }

    fun tapKey(scanCode: Int, extended: Boolean = false) {
        keyEvent(scanCode, extended, pressed = true)
        keyEvent(scanCode, extended, pressed = false)
    }

    fun tapChord(modScan: Int, modExtended: Boolean, keyScan: Int) {
        keyEvent(modScan, modExtended, pressed = true)
        keyEvent(keyScan, extended = false, pressed = true)
        keyEvent(keyScan, extended = false, pressed = false)
        keyEvent(modScan, modExtended, pressed = false)
    }

    when (action) {
        QuickShortcutAction.REQUEST_IDR -> onRequestIdr()
        QuickShortcutAction.SYNC_CLIPBOARD -> onSyncClipboard()
        QuickShortcutAction.ESC -> tapKey(0x01)
        QuickShortcutAction.F5 -> tapKey(0x3F)
        QuickShortcutAction.ALT_TAB -> tapChord(0x38, modExtended = false, keyScan = 0x0F)
        QuickShortcutAction.WIN_D -> tapChord(0x5B, modExtended = true, keyScan = 0x20)
    }
}
