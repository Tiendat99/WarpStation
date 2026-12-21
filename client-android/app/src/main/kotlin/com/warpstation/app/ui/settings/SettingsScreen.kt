package com.warpstation.app.ui.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.BuildConfig
import com.warpstation.app.data.AppLanguage
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.DisplayFramingMode
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.data.QualityPreset
import com.warpstation.app.ui.components.WarpIcons
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.warpTactileClick
import com.warpstation.app.update.AndroidReleaseInfo
import com.warpstation.input.gamepad.FaceButtonLayout
import com.warpstation.input.gyro.GyroActivationMode
import com.warpstation.input.touch.TouchInputMode
import com.warpstation.media.video.FramePacingMode
import com.warpstation.proto.tls.ClientDisplayProfile
import com.warpstation.proto.tls.ControllerMode
import com.warpstation.proto.tls.UpdatePhase
import com.warpstation.proto.tls.VideoCodec

/**
 * Minimalist SteamOS System Screen:
 * 1. 1-Click Quality Presets (Recommended default)
 * 2. 1-Click Check -> 1-Click Update (no repo input!)
 * 3. Language switch
 * 4. Collapsed Advanced drawer
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(
    activeHost: PairedHostRecord?,
    activeHostVersion: String,
    displayProfile: ClientDisplayProfile,
    settings: ClientSettings,
    androidReleaseInfo: AndroidReleaseInfo?,
    androidUpdateStatus: String,
    androidUpdateProgress: Int,
    hostUpdateStatus: com.warpstation.proto.tls.ControlMessage.HostUpdateStatus?,
    onSelectPreset: (QualityPreset) -> Unit,
    onUpdateSettings: ((ClientSettings) -> ClientSettings) -> Unit,
    onCheckAndroidUpdate: () -> Unit,
    onInstallAndroidUpdate: () -> Unit,
    onCheckHostUpdate: () -> Unit,
    onTriggerHostUpdate: () -> Unit,
) {
    val isVi = settings.language == AppLanguage.VI
    var showAdvanced by remember { mutableStateOf(false) }
    val maxHz = displayProfile.supportedRefreshRates.maxOrNull()?.toInt() ?: 60

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(18.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // 1. 1-Click Quality Presets
        item {
            SettingsCard(
                icon = WarpIcons.Tune,
                title = if (isVi) "Chất lượng hình ảnh" else "Stream Quality",
            ) {
                val options = listOf(
                    QualityPreset.RECOMMENDED to (if (isVi) "Đề xuất" else "Recommended"),
                    QualityPreset.SMOOTH_120 to (if (isVi) "Mượt ${maxHz.coerceAtLeast(90)} FPS" else "Smooth ${maxHz.coerceAtLeast(90)} FPS"),
                    QualityPreset.BATTERY_SAVER to (if (isVi) "Tiết kiệm pin" else "Battery Saver"),
                    QualityPreset.MAX_QUALITY to (if (isVi) "Siêu nét" else "Max Sharpness"),
                )
                FlowRow(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    for ((preset, label) in options) {
                        PresetChip(
                            label = label,
                            selected = settings.preset == preset,
                            onClick = { onSelectPreset(preset) },
                            modifier = Modifier.fillMaxWidth(0.47f),
                        )
                    }
                }
            }
        }

        // 2. 1-Click Check -> 1-Click Update (no repo input!)
        item {
            SettingsCard(
                icon = WarpIcons.Update,
                title = if (isVi) "Cập nhật ứng dụng" else "System Updates",
            ) {
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = if (isVi) "Ứng dụng Android" else "Android App",
                                color = WarpColors.TextPrimary,
                                fontWeight = FontWeight.SemiBold,
                                fontSize = 14.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text("v${BuildConfig.VERSION_NAME}", color = WarpColors.TextMuted, fontSize = 12.sp)
                        }
                    }
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        OutlinedButton(onClick = onCheckAndroidUpdate, shape = RoundedCornerShape(8.dp)) {
                            Text(if (isVi) "Kiểm tra" else "Check", fontSize = 12.sp, maxLines = 1, softWrap = false)
                        }
                        if (androidReleaseInfo?.updateAvailable == true) {
                            Button(
                                onClick = onInstallAndroidUpdate,
                                colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Success),
                                shape = RoundedCornerShape(8.dp),
                            ) {
                                Text(
                                    text = if (isVi) "Cập nhật ${androidReleaseInfo.latestVersion}" else "Update ${androidReleaseInfo.latestVersion}",
                                    color = WarpColors.Background,
                                    fontWeight = FontWeight.Bold,
                                    fontSize = 12.sp,
                                    maxLines = 1,
                                    softWrap = false,
                                )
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
                    Text(androidUpdateStatus, color = WarpColors.Primary, fontSize = 12.sp)
                }

                Spacer(Modifier.height(12.dp))
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        Text(
                            text = activeHost?.let { "PC: ${it.hostName}" }
                                ?: if (isVi) "PC (Chưa kết nối)" else "PC (Not Linked)",
                            color = WarpColors.TextPrimary,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 14.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        val hostVer = activeHostVersion.ifBlank { hostUpdateStatus?.currentVersion.orEmpty() }
                        Text(
                            text = if (hostVer.isNotBlank()) "v$hostVer" else if (isVi) "Kết nối PC để cập nhật" else "Link PC to update",
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                    }
                    if (activeHost != null) {
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            OutlinedButton(onClick = onCheckHostUpdate, shape = RoundedCornerShape(8.dp)) {
                                Text(if (isVi) "Kiểm tra PC" else "Check PC", fontSize = 12.sp, maxLines = 1, softWrap = false)
                            }
                            if (hostUpdateStatus?.updateAvailable == true) {
                                Button(
                                    onClick = onTriggerHostUpdate,
                                    colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                                    shape = RoundedCornerShape(8.dp),
                                ) {
                                    Text(
                                        text = if (isVi) "Cập nhật PC" else "Update PC",
                                        color = WarpColors.Background,
                                        fontWeight = FontWeight.Bold,
                                        fontSize = 12.sp,
                                        maxLines = 1,
                                        softWrap = false,
                                    )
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
                    val statusText = hostUpdateStatus.error?.let {
                        if (isVi) "Không cập nhật được PC lúc này" else "Could not update PC right now"
                    } ?: hostUpdateStatus.latestVersion?.let { latest ->
                        if (hostUpdateStatus.updateAvailable) {
                            when (hostUpdateStatus.phase) {
                                UpdatePhase.Downloading -> if (isVi) "Đang tải $latest (${hostUpdateStatus.progressPct}%)..." else "Downloading $latest (${hostUpdateStatus.progressPct}%)..."
                                UpdatePhase.Verifying -> if (isVi) "Đang chuẩn bị cài đặt..." else "Preparing update..."
                                UpdatePhase.Applying -> if (isVi) "Đang cài đặt..." else "Installing..."
                                UpdatePhase.Restarting -> if (isVi) "PC đang khởi động lại..." else "PC is restarting..."
                                else -> if (isVi) "Có bản mới $latest" else "Update $latest available"
                            }
                        } else {
                            if (isVi) "PC đã ở bản mới nhất" else "PC is up to date"
                        }
                    }.orEmpty()
                    if (statusText.isNotBlank()) {
                        Text(
                            text = statusText,
                            color = if (hostUpdateStatus.error != null) WarpColors.Error else WarpColors.Success,
                            fontSize = 12.sp,
                        )
                    }
                }
            }
        }

        // 3. Language
        item {
            SettingsCard(
                icon = WarpIcons.Settings,
                title = if (isVi) "Ngôn ngữ / Language" else "Language",
            ) {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    FilterChip(
                        selected = settings.language == AppLanguage.VI,
                        onClick = { onUpdateSettings { it.copy(language = AppLanguage.VI) } },
                        label = { Text("Tiếng Việt", maxLines = 1, softWrap = false) },
                    )
                    FilterChip(
                        selected = settings.language == AppLanguage.EN,
                        onClick = { onUpdateSettings { it.copy(language = AppLanguage.EN) } },
                        label = { Text("English", maxLines = 1, softWrap = false) },
                    )
                }
            }
        }

        // 4. Collapsed Advanced Options
        item {
            Card(
                shape = RoundedCornerShape(14.dp),
                colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
            ) {
                Column(modifier = Modifier.padding(16.dp)) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { showAdvanced = !showAdvanced },
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = if (isVi) "Tuỳ chỉnh nâng cao" else "Advanced Settings",
                            color = WarpColors.TextSecondary,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 14.sp,
                        )
                        Text(
                            text = if (showAdvanced) {
                                if (isVi) "Thu gọn" else "Hide"
                            } else {
                                if (isVi) "Mở rộng" else "Show"
                            },
                            color = WarpColors.Primary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                    if (showAdvanced) {
                        Spacer(Modifier.height(12.dp))
                        ToggleRow(
                            label = if (isVi) "Tắt màn hình PC khi chơi" else "Turn off PC monitor while playing",
                            checked = settings.disablePhysicalMonitors,
                        ) { c -> onUpdateSettings { it.copy(disablePhysicalMonitors = c) } }
                        ToggleRow(
                            label = if (isVi) "Phát âm thanh qua điện thoại" else "Play audio on phone",
                            checked = settings.audioFirstIsolation,
                        ) { c -> onUpdateSettings { it.copy(audioFirstIsolation = c) } }
                        ToggleRow(
                            label = if (isVi) "Tránh tai thỏ / camera" else "Avoid camera notch",
                            checked = settings.avoidCameraCutout,
                        ) { c -> onUpdateSettings { it.copy(avoidCameraCutout = c) } }
                        ToggleRow(
                            label = if (isVi) "Rung phản hồi" else "Rumble",
                            checked = settings.hapticsEnabled,
                        ) { c -> onUpdateSettings { it.copy(hapticsEnabled = c) } }

                        Spacer(Modifier.height(8.dp))
                        Text(
                            text = if (isVi) "Khung hình (Phủ kín chỉ hoạt động trong chế độ FOCUS với màn hình ảo)" else "Screen Fit (Fill requires FOCUS Mode with virtual display)",
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            listOf(
                                DisplayFramingMode.FIT to (if (isVi) "Đúng tỉ lệ" else "Fit"),
                                DisplayFramingMode.FILL to (if (isVi) "Phủ kín (FOCUS)" else "Fill (FOCUS)"),
                            ).forEach { (mode, label) ->
                                FilterChip(
                                    selected = settings.framingMode == mode,
                                    onClick = { onUpdateSettings { it.copy(framingMode = mode) } },
                                    label = { Text(label, fontSize = 12.sp, maxLines = 1, softWrap = false) },
                                )
                            }
                        }

                        Text(
                            text = if (isVi) "Băng thông (${settings.bitrateKbps / 1000} Mbps)" else "Streaming Speed (${settings.bitrateKbps / 1000} Mbps)",
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                        Slider(
                            value = settings.bitrateKbps.toFloat(),
                            onValueChange = { v -> onUpdateSettings { it.copy(bitrateKbps = v.toInt()) } },
                            valueRange = 6_000f..50_000f,
                        )
                        Text(if (isVi) "Định dạng video" else "Video Format", color = WarpColors.TextMuted, fontSize = 12.sp)
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            listOf(VideoCodec.H264 to "H.264", VideoCodec.Hevc to "HEVC", VideoCodec.Av1 to "AV1")
                                .forEach { (codec, label) ->
                                    FilterChip(
                                        selected = settings.codec == codec,
                                        onClick = { onUpdateSettings { it.copy(codec = codec) } },
                                        label = { Text(label, maxLines = 1, softWrap = false) },
                                    )
                                }
                        }

                        Text(if (isVi) "Điều khiển" else "Controls", color = WarpColors.TextMuted, fontSize = 12.sp)
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            listOf(
                                ControllerMode.EmbeddedXInputShim to (if (isVi) "Tay cầm" else "Controller"),
                                ControllerMode.SendInputKbMouse to (if (isVi) "Chuột & Phím" else "KB & Mouse"),
                            ).forEach { (mode, label) ->
                                FilterChip(
                                    selected = settings.controllerMode == mode,
                                    onClick = { onUpdateSettings { it.copy(controllerMode = mode) } },
                                    label = { Text(label, fontSize = 12.sp, maxLines = 1, softWrap = false) },
                                )
                            }
                            listOf(
                                FaceButtonLayout.XBOX to "Xbox",
                                FaceButtonLayout.NINTENDO to "Switch",
                            ).forEach { (layout, label) ->
                                FilterChip(
                                    selected = settings.faceButtonLayout == layout,
                                    onClick = { onUpdateSettings { it.copy(faceButtonLayout = layout) } },
                                    label = { Text(label, fontSize = 12.sp, maxLines = 1, softWrap = false) },
                                )
                            }
                        }
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            listOf(
                                TouchInputMode.TRACKPAD to (if (isVi) "Chạm chuột" else "Trackpad"),
                                TouchInputMode.VIRTUAL_PAD to (if (isVi) "Tay cầm ảo" else "On-Screen Pad"),
                                TouchInputMode.OFF to (if (isVi) "Tắt" else "Off"),
                            ).forEach { (mode, label) ->
                                FilterChip(
                                    selected = settings.touchMode == mode,
                                    onClick = { onUpdateSettings { it.copy(touchMode = mode) } },
                                    label = { Text(label, fontSize = 12.sp, maxLines = 1, softWrap = false) },
                                )
                            }
                        }
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            listOf(
                                GyroActivationMode.OFF to (if (isVi) "Tắt nghiêng" else "Tilt Off"),
                                GyroActivationMode.ADS_L2_HOLD to (if (isVi) "Ngắm (L2)" else "Aim (L2)"),
                                GyroActivationMode.ALWAYS_ON to (if (isVi) "Luôn bật" else "Always On"),
                            ).forEach { (mode, label) ->
                                FilterChip(
                                    selected = settings.gyroMode == mode,
                                    onClick = { onUpdateSettings { it.copy(gyroMode = mode) } },
                                    label = { Text(label, fontSize = 12.sp, maxLines = 1, softWrap = false) },
                                )
                            }
                        }
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            FilterChip(
                                selected = settings.pacingMode == FramePacingMode.IMMEDIATE,
                                onClick = { onUpdateSettings { it.copy(pacingMode = FramePacingMode.IMMEDIATE) } },
                                label = { Text(if (isVi) "Phản hồi nhanh" else "Fast Response", fontSize = 12.sp, maxLines = 1, softWrap = false) },
                            )
                            FilterChip(
                                selected = settings.pacingMode == FramePacingMode.BALANCED,
                                onClick = { onUpdateSettings { it.copy(pacingMode = FramePacingMode.BALANCED) } },
                                label = { Text(if (isVi) "Mượt đều" else "Smooth", fontSize = 12.sp, maxLines = 1, softWrap = false) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PresetChip(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier = modifier
            .clip(RoundedCornerShape(10.dp))
            .background(if (selected) WarpColors.SurfaceSelected else WarpColors.SurfaceVariant)
            .border(
                width = if (selected) 2.dp else 1.dp,
                color = if (selected) WarpColors.Primary else WarpColors.Hairline.copy(alpha = 0.5f),
                shape = RoundedCornerShape(10.dp),
            )
            .warpTactileClick(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = label,
            color = if (selected) WarpColors.TextPrimary else WarpColors.TextSecondary,
            fontSize = 13.sp,
            fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun SettingsCard(
    icon: ImageVector,
    title: String,
    content: @Composable () -> Unit,
) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(14.dp),
        colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
    ) {
        Column(modifier = Modifier.padding(16.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(icon, contentDescription = null, tint = WarpColors.Primary, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text(title, color = WarpColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 14.sp)
            }
            Spacer(Modifier.height(12.dp))
            content()
        }
    }
}

@Composable
private fun ToggleRow(
    label: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 3.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = WarpColors.TextPrimary, fontSize = 13.sp, modifier = Modifier.weight(1f))
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}
