package com.warpstation.app.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.DisplayFramingMode
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.cardFocusBorder
import com.warpstation.input.gamepad.FaceButtonLayout
import com.warpstation.input.gyro.GyroActivationMode
import com.warpstation.input.touch.TouchInputMode
import com.warpstation.media.video.FramePacingMode
import com.warpstation.proto.tls.ClientDisplayProfile
import com.warpstation.proto.tls.ControllerMode
import com.warpstation.proto.tls.VideoCodec

@Composable
fun SettingsScreen(
    clientUuid: String,
    displayProfile: ClientDisplayProfile,
    settings: ClientSettings,
    onUpdateSettings: ((ClientSettings) -> ClientSettings) -> Unit,
) {
    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Card(
                colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                border = cardFocusBorder(false),
            ) {
                Column(modifier = Modifier.padding(14.dp)) {
                    Text("Android Display Capabilities", color = WarpColors.TextPrimary, fontWeight = FontWeight.Bold)
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = "Native Panel: ${displayProfile.nativeWidth}×${displayProfile.nativeHeight}",
                        color = WarpColors.TextMuted,
                        fontSize = 13.sp,
                    )
                    Text(
                        text = "Supported Refresh Rates: ${displayProfile.supportedRefreshRates.joinToString { "${it.toInt()}Hz" }}",
                        color = WarpColors.TextMuted,
                        fontSize = 13.sp,
                    )
                    Text(
                        text = "HDR10: ${if (displayProfile.hdrCapabilities.hdr10) "Yes (${displayProfile.hdrCapabilities.maxLuminanceNits} nits)" else "No (SDR 8-bit)"}",
                        color = WarpColors.TextMuted,
                        fontSize = 13.sp,
                    )
                    Text(
                        text = "Safe Insets (notch): L=${displayProfile.safeInsets.left} T=${displayProfile.safeInsets.top} R=${displayProfile.safeInsets.right} B=${displayProfile.safeInsets.bottom}",
                        color = WarpColors.TextMuted,
                        fontSize = 12.sp,
                    )
                }
            }
        }

        item {
            Card(
                colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                border = cardFocusBorder(false),
            ) {
                Column(modifier = Modifier.padding(14.dp)) {
                    Text("Video Codec & Bitrate", color = WarpColors.TextPrimary, fontWeight = FontWeight.Bold)
                    Spacer(Modifier.height(6.dp))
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
                    Spacer(Modifier.height(8.dp))
                    Text("Initial Bitrate: ${settings.bitrateKbps / 1000} Mbps (ABR dynamic)", color = WarpColors.TextPrimary, fontSize = 13.sp)
                    Slider(
                        value = settings.bitrateKbps.toFloat(),
                        onValueChange = { v -> onUpdateSettings { it.copy(bitrateKbps = v.toInt()) } },
                        valueRange = 6_000f..50_000f,
                    )
                }
            }
        }

        item {
            Card(
                colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                border = cardFocusBorder(false),
            ) {
                Column(modifier = Modifier.padding(14.dp)) {
                    Text("Frame Pacing & Display Framing", color = WarpColors.TextPrimary, fontWeight = FontWeight.Bold)
                    Spacer(Modifier.height(6.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(
                            selected = settings.pacingMode == FramePacingMode.IMMEDIATE,
                            onClick = { onUpdateSettings { it.copy(pacingMode = FramePacingMode.IMMEDIATE) } },
                            label = { Text("Immediate (Lowest Lag)") },
                        )
                        FilterChip(
                            selected = settings.pacingMode == FramePacingMode.BALANCED,
                            onClick = { onUpdateSettings { it.copy(pacingMode = FramePacingMode.BALANCED) } },
                            label = { Text("Balanced VSYNC") },
                        )
                    }
                    Spacer(Modifier.height(6.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf(
                            DisplayFramingMode.FIT to "Fit",
                            DisplayFramingMode.FILL to "Fill / Crop",
                            DisplayFramingMode.STRETCH to "Stretch",
                        ).forEach { (mode, label) ->
                            FilterChip(
                                selected = settings.framingMode == mode,
                                onClick = { onUpdateSettings { it.copy(framingMode = mode) } },
                                label = { Text(label) },
                            )
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("Disable PC physical monitors in FOCUS", color = WarpColors.TextPrimary, fontSize = 13.sp)
                        Switch(
                            checked = settings.disablePhysicalMonitors,
                            onCheckedChange = { c -> onUpdateSettings { it.copy(disablePhysicalMonitors = c) } },
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("Audio-First Isolation (Steam Speakers)", color = WarpColors.TextPrimary, fontSize = 13.sp)
                        Switch(
                            checked = settings.audioFirstIsolation,
                            onCheckedChange = { c -> onUpdateSettings { it.copy(audioFirstIsolation = c) } },
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("Avoid Camera Cutout / Notch (Client)", color = WarpColors.TextPrimary, fontSize = 13.sp)
                        Switch(
                            checked = settings.avoidCameraCutout,
                            onCheckedChange = { c -> onUpdateSettings { it.copy(avoidCameraCutout = c) } },
                        )
                    }
                }
            }
        }

        item {
            Card(
                colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                border = cardFocusBorder(false),
            ) {
                Column(modifier = Modifier.padding(14.dp)) {
                    Text("Gamepad, Gyroscope ADS, Touch & Haptics", color = WarpColors.TextPrimary, fontWeight = FontWeight.Bold)
                    Spacer(Modifier.height(6.dp))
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
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("Haptic Rumble Feedback", color = WarpColors.TextPrimary, fontSize = 13.sp)
                        Switch(
                            checked = settings.hapticsEnabled,
                            onCheckedChange = { c -> onUpdateSettings { it.copy(hapticsEnabled = c) } },
                        )
                    }
                    Spacer(Modifier.height(6.dp))
                    Text("Client UUID: $clientUuid", color = WarpColors.TextMuted, fontSize = 11.sp)
                }
            }
        }
    }
}
