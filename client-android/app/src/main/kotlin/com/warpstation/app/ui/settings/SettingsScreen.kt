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
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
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
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.BuildConfig
import com.warpstation.app.R
import com.warpstation.app.debug.CrashGuard
import com.warpstation.app.data.AppLanguage
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.data.QualityPreset
import com.warpstation.app.ui.components.CodecChipRow
import com.warpstation.app.ui.components.FaceLayoutChipRow
import com.warpstation.app.ui.components.FramingChipRow
import com.warpstation.app.ui.components.GyroModeChipRow
import com.warpstation.app.ui.components.PacingChipRow
import com.warpstation.app.ui.components.TouchModeChipRow
import com.warpstation.app.ui.components.WarpIcons
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.warpTactileClick
import com.warpstation.app.update.AndroidReleaseInfo
import com.warpstation.proto.tls.ClientDisplayProfile
import com.warpstation.proto.tls.ControlMessage
import com.warpstation.proto.tls.ControllerMode
import com.warpstation.proto.tls.UpdatePhase
import kotlin.math.roundToInt

/**
 * Minimalist System Screen:
 * 1. 1-Click Quality Presets (Recommended default)
 * 2. 1-Click Check -> 1-Click Update (disabled while busy)
 * 3. Language switch
 * 4. Collapsed Advanced drawer
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(
    listState: LazyListState = rememberLazyListState(),
    activeHost: PairedHostRecord?,
    activeHostVersion: String,
    displayProfile: ClientDisplayProfile,
    settings: ClientSettings,
    androidReleaseInfo: AndroidReleaseInfo?,
    androidUpdateStatus: String,
    androidUpdateProgress: Int,
    isCheckingAndroidUpdate: Boolean = false,
    isDownloadingAndroidUpdate: Boolean = false,
    hostUpdateStatus: ControlMessage.HostUpdateStatus?,
    isCheckingHostUpdate: Boolean = false,
    isUpdatingHost: Boolean = false,
    onSelectPreset: (QualityPreset) -> Unit,
    onUpdateSettings: ((ClientSettings) -> ClientSettings) -> Unit,
    onCheckAndroidUpdate: () -> Unit,
    onInstallAndroidUpdate: () -> Unit,
    onCheckHostUpdate: () -> Unit,
    onTriggerHostUpdate: () -> Unit,
) {
    var showAdvanced by remember { mutableStateOf(false) }
    var draftBitrate by remember(settings.bitrateKbps) { mutableFloatStateOf(settings.bitrateKbps.toFloat()) }
    val maxHz = displayProfile.supportedRefreshRates.maxOrNull()?.toInt() ?: 60

    LazyColumn(
        state = listState,
        modifier = Modifier
            .fillMaxSize()
            .padding(18.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // 1. 1-Click Quality Presets (true 2-column Row(weight(1f)))
        item {
            SettingsCard(
                icon = WarpIcons.Tune,
                title = warpString(R.string.settings_stream_quality),
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        PresetChip(
                            label = warpString(R.string.preset_recommended),
                            selected = settings.preset == QualityPreset.RECOMMENDED,
                            onClick = { onSelectPreset(QualityPreset.RECOMMENDED) },
                            modifier = Modifier.weight(1f),
                        )
                        PresetChip(
                            label = warpString(R.string.preset_smooth, maxHz.coerceAtLeast(90)),
                            selected = settings.preset == QualityPreset.SMOOTH_120,
                            onClick = { onSelectPreset(QualityPreset.SMOOTH_120) },
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        PresetChip(
                            label = warpString(R.string.preset_battery),
                            selected = settings.preset == QualityPreset.BATTERY_SAVER,
                            onClick = { onSelectPreset(QualityPreset.BATTERY_SAVER) },
                            modifier = Modifier.weight(1f),
                        )
                        PresetChip(
                            label = warpString(R.string.preset_max),
                            selected = settings.preset == QualityPreset.MAX_QUALITY,
                            onClick = { onSelectPreset(QualityPreset.MAX_QUALITY) },
                            modifier = Modifier.weight(1f),
                        )
                    }
                    if (settings.preset == QualityPreset.CUSTOM) {
                        Text(
                            text = warpString(R.string.preset_custom),
                            color = WarpColors.Secondary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }
        }

        // 1b. Focus Mode & Display Color Safety (always visible, never buried!)
        item {
            val ctx = androidx.compose.ui.platform.LocalContext.current
            SettingsCard(
                icon = WarpIcons.Tune,
                title = warpString(R.string.settings_focus_mode_toggle),
            ) {
                ToggleRow(
                    label = warpString(R.string.settings_focus_mode_toggle),
                    checked = settings.focusEnabled,
                ) { c -> onUpdateSettings { it.copy(focusEnabled = c) } }
                ToggleRow(
                    label = warpString(R.string.settings_hdr_toggle),
                    checked = settings.enableHdr,
                ) { c -> onUpdateSettings { it.copy(enableHdr = c) } }
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    FilterChip(
                        selected = settings.themeMode == com.warpstation.app.data.ThemeMode.DARK,
                        onClick = { onUpdateSettings { it.copy(themeMode = com.warpstation.app.data.ThemeMode.DARK) } },
                        label = { Text("Tối (Violet)", maxLines = 1, softWrap = false) },
                    )
                    FilterChip(
                        selected = settings.themeMode == com.warpstation.app.data.ThemeMode.LIGHT,
                        onClick = { onUpdateSettings { it.copy(themeMode = com.warpstation.app.data.ThemeMode.LIGHT) } },
                        label = { Text("Sáng (Lavender)", maxLines = 1, softWrap = false) },
                    )
                }
                val lastCrash = remember { CrashGuard.readLastCrashSummary(ctx) }
                if (!lastCrash.isNullOrBlank()) {
                    var crashDismissed by remember { mutableStateOf(false) }
                    if (!crashDismissed) {
                        Spacer(Modifier.height(6.dp))
                        Text(
                            text = warpString(R.string.settings_diagnostics),
                            color = WarpColors.Error,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(
                            text = lastCrash.take(280),
                            color = WarpColors.TextMuted,
                            fontSize = 11.sp,
                        )
                        OutlinedButton(
                            onClick = {
                                CrashGuard.clearLastCrash(ctx)
                                crashDismissed = true
                            },
                            shape = RoundedCornerShape(8.dp),
                        ) {
                            Text(warpString(R.string.settings_clear_log), fontSize = 11.sp)
                        }
                    }
                }
            }
        }

        // 2. Updates (buttons disabled while busy)
        item {
            SettingsCard(
                icon = WarpIcons.Update,
                title = warpString(R.string.settings_updates_title),
            ) {
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        Text(
                            text = warpString(R.string.settings_android_app),
                            color = WarpColors.TextPrimary,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 14.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text("v${BuildConfig.VERSION_NAME}", color = WarpColors.TextMuted, fontSize = 12.sp)
                    }
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        OutlinedButton(
                            enabled = !isCheckingAndroidUpdate && !isDownloadingAndroidUpdate,
                            onClick = onCheckAndroidUpdate,
                            shape = RoundedCornerShape(8.dp),
                        ) {
                            Text(warpString(R.string.settings_btn_check), fontSize = 12.sp, maxLines = 1, softWrap = false)
                        }
                        if (androidReleaseInfo?.updateAvailable == true) {
                            Button(
                                enabled = !isDownloadingAndroidUpdate && !isCheckingAndroidUpdate,
                                onClick = onInstallAndroidUpdate,
                                colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Success),
                                shape = RoundedCornerShape(8.dp),
                            ) {
                                Text(
                                    text = warpString(R.string.settings_btn_update, androidReleaseInfo.latestVersion),
                                    color = WarpColors.OnAccent,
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
                                ?: warpString(R.string.settings_pc_not_linked),
                            color = WarpColors.TextPrimary,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 14.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        val hostVer = activeHostVersion.ifBlank { hostUpdateStatus?.currentVersion.orEmpty() }
                        Text(
                            text = if (hostVer.isNotBlank()) {
                                "v$hostVer"
                            } else {
                                warpString(R.string.settings_pc_link_to_update)
                            },
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                    }
                    if (activeHost != null) {
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            OutlinedButton(
                                enabled = !isCheckingHostUpdate && !isUpdatingHost,
                                onClick = onCheckHostUpdate,
                                shape = RoundedCornerShape(8.dp),
                            ) {
                                Text(warpString(R.string.settings_btn_check_pc), fontSize = 12.sp, maxLines = 1, softWrap = false)
                            }
                            if (hostUpdateStatus?.updateAvailable == true) {
                                Button(
                                    enabled = !isUpdatingHost && !isCheckingHostUpdate,
                                    onClick = onTriggerHostUpdate,
                                    colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                                    shape = RoundedCornerShape(8.dp),
                                ) {
                                    Text(
                                        text = warpString(R.string.settings_btn_update_pc),
                                        color = WarpColors.OnAccent,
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
                    val statusText = if (hostUpdateStatus.error != null) {
                        warpString(R.string.update_pc_failed)
                    } else {
                        hostUpdateStatus.latestVersion?.let { latest ->
                            if (hostUpdateStatus.updateAvailable) {
                                when (hostUpdateStatus.phase) {
                                    UpdatePhase.Downloading -> warpString(R.string.update_pc_downloading, hostUpdateStatus.progressPct)
                                    UpdatePhase.Verifying -> warpString(R.string.update_pc_preparing)
                                    UpdatePhase.Applying -> warpString(R.string.update_pc_installing)
                                    UpdatePhase.Restarting -> warpString(R.string.update_pc_restarting)
                                    else -> warpString(R.string.update_pc_available, latest)
                                }
                            } else {
                                warpString(R.string.update_pc_up_to_date)
                            }
                        }.orEmpty()
                    }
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
                title = warpString(R.string.settings_language),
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
                            .height(48.dp)
                            .clickable { showAdvanced = !showAdvanced },
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = warpString(R.string.settings_advanced),
                            color = WarpColors.TextSecondary,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 14.sp,
                        )
                        Text(
                            text = if (showAdvanced) {
                                warpString(R.string.action_hide)
                            } else {
                                warpString(R.string.action_show)
                            },
                            color = WarpColors.Primary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                    if (showAdvanced) {
                        Spacer(Modifier.height(8.dp))
                        ToggleRow(
                            label = warpString(R.string.settings_turn_off_pc_monitor),
                            checked = settings.disablePhysicalMonitors,
                        ) { c -> onUpdateSettings { it.copy(disablePhysicalMonitors = c) } }
                        ToggleRow(
                            label = warpString(R.string.settings_audio_phone),
                            checked = settings.audioFirstIsolation,
                        ) { c -> onUpdateSettings { it.copy(audioFirstIsolation = c) } }
                        ToggleRow(
                            label = warpString(R.string.settings_avoid_cutout),
                            checked = settings.avoidCameraCutout,
                        ) { c -> onUpdateSettings { it.copy(avoidCameraCutout = c) } }
                        ToggleRow(
                            label = warpString(R.string.settings_rumble),
                            checked = settings.hapticsEnabled,
                        ) { c -> onUpdateSettings { it.copy(hapticsEnabled = c) } }

                        Spacer(Modifier.height(8.dp))
                        Text(
                            text = warpString(R.string.settings_screen_fit),
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                        Text(
                            text = warpString(R.string.settings_screen_fit_note),
                            color = WarpColors.TextMuted,
                            fontSize = 11.sp,
                        )
                        FramingChipRow(
                            selected = settings.framingMode,
                            onSelect = { mode -> onUpdateSettings { it.copy(framingMode = mode) } },
                        )

                        Spacer(Modifier.height(6.dp))
                        Text(
                            text = warpString(R.string.settings_speed_mbps, (draftBitrate / 1000f).roundToInt()),
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                        Slider(
                            value = draftBitrate,
                            onValueChange = { draftBitrate = it },
                            onValueChangeFinished = {
                                onUpdateSettings { it.copy(bitrateKbps = draftBitrate.roundToInt()) }
                            },
                            valueRange = 6_000f..50_000f,
                        )
                        Text(warpString(R.string.settings_video_format), color = WarpColors.TextMuted, fontSize = 12.sp)
                        CodecChipRow(
                            selected = settings.codec,
                            onSelect = { codec -> onUpdateSettings { it.copy(codec = codec) } },
                        )

                        Spacer(Modifier.height(6.dp))
                        Text(warpString(R.string.settings_controls), color = WarpColors.TextMuted, fontSize = 12.sp)
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            listOf(
                                ControllerMode.EmbeddedXInputShim to warpString(R.string.ctrl_gamepad),
                                ControllerMode.SendInputKbMouse to warpString(R.string.ctrl_kb_mouse),
                            ).forEach { (mode, label) ->
                                FilterChip(
                                    selected = settings.controllerMode == mode,
                                    onClick = { onUpdateSettings { it.copy(controllerMode = mode) } },
                                    label = { Text(label, fontSize = 12.sp, maxLines = 1, softWrap = false) },
                                )
                            }
                        }
                        FaceLayoutChipRow(
                            selected = settings.faceButtonLayout,
                            onSelect = { layout -> onUpdateSettings { it.copy(faceButtonLayout = layout) } },
                        )
                        TouchModeChipRow(
                            selected = settings.touchMode,
                            onSelect = { mode -> onUpdateSettings { it.copy(touchMode = mode) } },
                        )
                        GyroModeChipRow(
                            selected = settings.gyroMode,
                            onSelect = { mode -> onUpdateSettings { it.copy(gyroMode = mode) } },
                        )
                        PacingChipRow(
                            selected = settings.pacingMode,
                            onSelect = { pacing -> onUpdateSettings { it.copy(pacingMode = pacing) } },
                        )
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
            .height(48.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(if (selected) WarpColors.SurfaceSelected else WarpColors.SurfaceVariant)
            .border(
                width = if (selected) 2.dp else 1.dp,
                color = if (selected) WarpColors.Primary else WarpColors.Hairline.copy(alpha = 0.5f),
                shape = RoundedCornerShape(10.dp),
            )
            .warpTactileClick(onClick = onClick)
            .padding(horizontal = 12.dp),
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
