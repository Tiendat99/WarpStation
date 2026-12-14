package com.warpstation.app.ui.settings

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.BuildConfig
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.DisplayFramingMode
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.ui.components.WarpIcons
import com.warpstation.app.ui.theme.OrbitalPill
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.cardFocusBorder
import com.warpstation.app.update.AndroidReleaseInfo
import com.warpstation.input.gamepad.FaceButtonLayout
import com.warpstation.input.gyro.GyroActivationMode
import com.warpstation.input.touch.TouchInputMode
import com.warpstation.media.video.FramePacingMode
import com.warpstation.proto.tls.ClientDisplayProfile
import com.warpstation.proto.tls.ControllerMode
import com.warpstation.proto.tls.UpdatePhase
import com.warpstation.proto.tls.VideoCodec

@Composable
fun SettingsScreen(
    clientUuid: String,
    activeHost: PairedHostRecord?,
    activeHostVersion: String,
    displayProfile: ClientDisplayProfile,
    settings: ClientSettings,
    androidReleaseInfo: AndroidReleaseInfo?,
    androidUpdateStatus: String,
    androidUpdateProgress: Int,
    hostUpdateStatus: com.warpstation.proto.tls.ControlMessage.HostUpdateStatus?,
    onUpdateSettings: ((ClientSettings) -> ClientSettings) -> Unit,
    onCheckAndroidUpdate: () -> Unit,
    onInstallAndroidUpdate: () -> Unit,
    onCheckHostUpdate: () -> Unit,
    onTriggerHostUpdate: () -> Unit,
) {
    var showTelemetry by remember { mutableStateOf(false) }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // 1. Station Updates (Mobile App + Remote Trigger PC Update)
        item {
            SettingsCard(icon = WarpIcons.Update, title = "STATION UPDATES (GITHUB RELEASES)") {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column {
                        Text("Android Client", color = WarpColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                        Text("Installed v${BuildConfig.VERSION_NAME}", color = WarpColors.TextMuted, fontSize = 12.sp)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = onCheckAndroidUpdate) {
                            Text("Check", fontSize = 12.sp)
                        }
                        if (androidReleaseInfo?.updateAvailable == true) {
                            Button(
                                onClick = onInstallAndroidUpdate,
                                colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Success),
                            ) {
                                Text("Update ${androidReleaseInfo.latestVersion}", color = Color(0xFF031522), fontWeight = FontWeight.Bold, fontSize = 12.sp)
                            }
                        }
                    }
                }
                if (androidUpdateProgress in 1..99) {
                    Spacer(Modifier.height(6.dp))
                    LinearProgressIndicator(
                        progress = { androidUpdateProgress / 100f },
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                if (androidUpdateStatus.isNotBlank()) {
                    Spacer(Modifier.height(4.dp))
                    Text(androidUpdateStatus, color = WarpColors.Primary, fontSize = 11.sp)
                }

                Spacer(Modifier.height(12.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = activeHost?.let { "Remote PC: ${it.hostName}" } ?: "Remote PC (Not Linked)",
                            color = WarpColors.TextPrimary,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 14.sp,
                        )
                        val hostVerLabel = activeHostVersion.ifBlank { hostUpdateStatus?.currentVersion.orEmpty() }
                        Text(
                            text = if (hostVerLabel.isNotBlank()) "Host v$hostVerLabel" else "Connect PC to manage remote updates",
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                    }
                    if (activeHost != null) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedButton(onClick = onCheckHostUpdate) {
                                Text("Check PC", fontSize = 12.sp)
                            }
                            if (hostUpdateStatus?.updateAvailable == true) {
                                Button(
                                    onClick = onTriggerHostUpdate,
                                    colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                                ) {
                                    Text("Update PC", color = Color(0xFF031522), fontWeight = FontWeight.Bold, fontSize = 12.sp)
                                }
                            }
                        }
                    }
                }
                if (hostUpdateStatus != null) {
                    Spacer(Modifier.height(6.dp))
                    if (hostUpdateStatus.phase in setOf(UpdatePhase.Downloading, UpdatePhase.Verifying, UpdatePhase.Applying, UpdatePhase.Restarting)) {
                        LinearProgressIndicator(
                            progress = { (hostUpdateStatus.progressPct / 100f).coerceIn(0f, 1f) },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Spacer(Modifier.height(4.dp))
                    }
                    val statusText = hostUpdateStatus.error
                        ?: hostUpdateStatus.latestVersion?.let { latest ->
                            if (hostUpdateStatus.updateAvailable) {
                                "PC ${hostUpdateStatus.phase.name}: $latest (${hostUpdateStatus.progressPct}%)"
                            } else {
                                "PC up to date ($latest)"
                            }
                        }.orEmpty()
                    if (statusText.isNotBlank()) {
                        Text(
                            text = statusText,
                            color = if (hostUpdateStatus.error != null) WarpColors.Error else WarpColors.Success,
                            fontSize = 11.sp,
                        )
                    }
                }
            }
        }

        // 2. Display & FOCUS
        item {
            SettingsCard(icon = WarpIcons.FocusVisor, title = "DISPLAY & FOCUS MODE") {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OrbitalPill("${displayProfile.nativeWidth}×${displayProfile.nativeHeight}", WarpColors.Primary)
                    val maxHz = displayProfile.supportedRefreshRates.maxOrNull()?.toInt() ?: 60
                    OrbitalPill("UP TO ${maxHz}Hz", WarpColors.Success)
                    if (displayProfile.hdrCapabilities.hdr10) {
                        OrbitalPill("HDR10", WarpColors.Warning)
                    }
                }
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(
                        DisplayFramingMode.FIT to "Fit",
                        DisplayFramingMode.FILL to "Fill / Crop",
                        DisplayFramingMode.STRETCH to "Stretch",
                    ).forEach { (mode, label) ->
                        FilterChip(
                            selected = settings.framingMode == mode,
                            onClick = { onUpdateSettings { it.copy(framingMode = mode) } },
                            label = { Text(label, fontSize = 12.sp) },
                        )
                    }
                }
                ToggleRow("Blank PC Physical Monitors in FOCUS", settings.disablePhysicalMonitors) { c ->
                    onUpdateSettings { it.copy(disablePhysicalMonitors = c) }
                }
                ToggleRow("Audio-First Isolation (Steam Speakers)", settings.audioFirstIsolation) { c ->
                    onUpdateSettings { it.copy(audioFirstIsolation = c) }
                }
                ToggleRow("Avoid Camera Cutout / Notch", settings.avoidCameraCutout) { c ->
                    onUpdateSettings { it.copy(avoidCameraCutout = c) }
                }
            }
        }

        // 3. Video & Frame Pacing
        item {
            SettingsCard(icon = WarpIcons.Tune, title = "VIDEO & LOW-LATENCY PIPELINE") {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(VideoCodec.H264 to "H.264", VideoCodec.Hevc to "HEVC", VideoCodec.Av1 to "AV1")
                        .forEach { (codec, label) ->
                            FilterChip(
                                selected = settings.codec == codec,
                                onClick = { onUpdateSettings { it.copy(codec = codec) } },
                                label = { Text(label) },
                            )
                        }
                }
                Spacer(Modifier.height(6.dp))
                Text("Initial Bitrate: ${settings.bitrateKbps / 1000} Mbps (ABR dynamic)", color = WarpColors.TextPrimary, fontSize = 13.sp)
                Slider(
                    value = settings.bitrateKbps.toFloat(),
                    onValueChange = { v -> onUpdateSettings { it.copy(bitrateKbps = v.toInt()) } },
                    valueRange = 6_000f..50_000f,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(
                        selected = settings.pacingMode == FramePacingMode.IMMEDIATE,
                        onClick = { onUpdateSettings { it.copy(pacingMode = FramePacingMode.IMMEDIATE) } },
                        label = { Text("Immediate (Lowest Lag)", fontSize = 12.sp) },
                    )
                    FilterChip(
                        selected = settings.pacingMode == FramePacingMode.BALANCED,
                        onClick = { onUpdateSettings { it.copy(pacingMode = FramePacingMode.BALANCED) } },
                        label = { Text("Balanced VSYNC", fontSize = 12.sp) },
                    )
                }
            }
        }

        // 4. Handheld Controls, Gyro & Haptics
        item {
            SettingsCard(icon = WarpIcons.Gamepad, title = "HANDHELD CONTROLS & GYRO") {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(
                        ControllerMode.EmbeddedXInputShim to "Embedded XInput",
                        ControllerMode.SendInputKbMouse to "KB/M",
                    ).forEach { (mode, label) ->
                        FilterChip(
                            selected = settings.controllerMode == mode,
                            onClick = { onUpdateSettings { it.copy(controllerMode = mode) } },
                            label = { Text(label, fontSize = 12.sp) },
                        )
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(
                        FaceButtonLayout.XBOX to "Xbox ABXY",
                        FaceButtonLayout.NINTENDO to "Nintendo BAYX",
                    ).forEach { (layout, label) ->
                        FilterChip(
                            selected = settings.faceButtonLayout == layout,
                            onClick = { onUpdateSettings { it.copy(faceButtonLayout = layout) } },
                            label = { Text(label, fontSize = 12.sp) },
                        )
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(
                        TouchInputMode.TRACKPAD to "Trackpad",
                        TouchInputMode.VIRTUAL_PAD to "Virtual Pad",
                        TouchInputMode.OFF to "Touch Off",
                    ).forEach { (mode, label) ->
                        FilterChip(
                            selected = settings.touchMode == mode,
                            onClick = { onUpdateSettings { it.copy(touchMode = mode) } },
                            label = { Text(label, fontSize = 12.sp) },
                        )
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(
                        GyroActivationMode.OFF to "Gyro Off",
                        GyroActivationMode.ADS_L2_HOLD to "Gyro L2/ADS",
                        GyroActivationMode.ALWAYS_ON to "Gyro Always",
                    ).forEach { (mode, label) ->
                        FilterChip(
                            selected = settings.gyroMode == mode,
                            onClick = { onUpdateSettings { it.copy(gyroMode = mode) } },
                            label = { Text(label, fontSize = 12.sp) },
                        )
                    }
                }
                Text("Gyro Sensitivity: ${"%.1f".format(settings.gyroSensitivity)}x", color = WarpColors.TextPrimary, fontSize = 12.sp)
                Slider(
                    value = settings.gyroSensitivity,
                    onValueChange = { v -> onUpdateSettings { it.copy(gyroSensitivity = v) } },
                    valueRange = 0.2f..3.0f,
                )
                ToggleRow("Haptic Rumble Feedback", settings.hapticsEnabled) { c ->
                    onUpdateSettings { it.copy(hapticsEnabled = c) }
                }
            }
        }

        // 5. Collapsible Device Telemetry Footer
        item {
            Card(
                shape = RoundedCornerShape(14.dp),
                colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                border = cardFocusBorder(false),
            ) {
                Column(modifier = Modifier.padding(14.dp)) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { showTelemetry = !showTelemetry },
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("Device Telemetry", color = WarpColors.TextMuted, fontWeight = FontWeight.SemiBold, fontSize = 12.sp)
                        Text(if (showTelemetry) "Hide" else "Show", color = WarpColors.Primary, fontSize = 12.sp)
                    }
                    if (showTelemetry) {
                        Spacer(Modifier.height(6.dp))
                        Text("Client UUID: $clientUuid", color = WarpColors.TextMuted, fontSize = 11.sp)
                        Text("Supported Hz: ${displayProfile.supportedRefreshRates.joinToString { "${it.toInt()}Hz" }}", color = WarpColors.TextMuted, fontSize = 11.sp)
                        Text("Safe Insets: L=${displayProfile.safeInsets.left} T=${displayProfile.safeInsets.top} R=${displayProfile.safeInsets.right} B=${displayProfile.safeInsets.bottom}", color = WarpColors.TextMuted, fontSize = 11.sp)
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingsCard(
    icon: ImageVector,
    title: String,
    content: @Composable () -> Unit,
) {
    Card(
        shape = RoundedCornerShape(14.dp),
        colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
        border = cardFocusBorder(false),
    ) {
        Column(modifier = Modifier.padding(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(icon, contentDescription = null, tint = WarpColors.Primary, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(8.dp))
                Text(title, color = WarpColors.Primary, fontWeight = FontWeight.Bold, fontSize = 12.sp, letterSpacing = 0.7.sp)
            }
            Spacer(Modifier.height(10.dp))
            content()
        }
    }
}

@Composable
private fun ToggleRow(label: String, checked: Boolean, onCheckedChange: (Boolean) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = WarpColors.TextPrimary, fontSize = 13.sp, modifier = Modifier.weight(1f))
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}
