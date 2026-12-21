package com.warpstation.app.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.R
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.QualityPreset
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.proto.tls.RenderScalePreset
import kotlin.math.roundToInt

/**
 * 1-Click Stream Preset sheet (Recommended, Smooth, Battery Saver, Max Sharpness)
 * with optional collapsed Advanced tweaks.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun StreamTuneSheet(
    focusVddAvailable: Boolean,
    maxDeviceHz: Int,
    settings: ClientSettings,
    onSelectPreset: (QualityPreset) -> Unit,
    onUpdateSettings: ((ClientSettings) -> ClientSettings) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var showAdvanced by remember { mutableStateOf(false) }
    var draftBitrate by remember(settings.bitrateKbps) { mutableFloatStateOf(settings.bitrateKbps.toFloat()) }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = WarpColors.Surface,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .displayCutoutPadding()
                .navigationBarsPadding()
                .padding(horizontal = 20.dp, vertical = 8.dp)
                .padding(bottom = 26.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = warpString(R.string.settings_stream_quality),
                color = WarpColors.TextPrimary,
                fontSize = 18.sp,
                fontWeight = FontWeight.Bold,
            )

            val presets = listOf(
                Triple(
                    QualityPreset.RECOMMENDED,
                    warpString(R.string.preset_recommended),
                    warpString(R.string.preset_recommended_desc),
                ),
                Triple(
                    QualityPreset.SMOOTH_120,
                    warpString(R.string.preset_smooth, maxDeviceHz.coerceAtLeast(90)),
                    warpString(R.string.preset_smooth_desc),
                ),
                Triple(
                    QualityPreset.BATTERY_SAVER,
                    warpString(R.string.preset_battery),
                    warpString(R.string.preset_battery_desc),
                ),
                Triple(
                    QualityPreset.MAX_QUALITY,
                    warpString(R.string.preset_max),
                    warpString(R.string.preset_max_desc),
                ),
            )

            for ((preset, title, desc) in presets) {
                val active = settings.preset == preset
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(12.dp))
                        .background(if (active) WarpColors.SurfaceSelected else WarpColors.SurfaceVariant)
                        .border(
                            width = if (active) 2.dp else 1.dp,
                            color = if (active) WarpColors.Primary else WarpColors.Hairline.copy(alpha = 0.5f),
                            shape = RoundedCornerShape(12.dp),
                        )
                        .clickable { onSelectPreset(preset) }
                        .padding(14.dp),
                ) {
                    Text(title, color = WarpColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                    Spacer(Modifier.height(2.dp))
                    Text(desc, color = WarpColors.TextMuted, fontSize = 12.sp)
                }
            }

            if (settings.preset == QualityPreset.CUSTOM) {
                Text(
                    text = warpString(R.string.preset_custom),
                    color = WarpColors.Secondary,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = warpString(R.string.settings_focus_mode_toggle),
                        color = WarpColors.TextPrimary,
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 13.sp,
                    )
                    Text(
                        text = if (focusVddAvailable) {
                            warpString(R.string.settings_focus_ready)
                        } else {
                            warpString(R.string.settings_focus_mirror)
                        },
                        color = WarpColors.TextMuted,
                        fontSize = 11.sp,
                    )
                }
                Switch(
                    checked = settings.focusEnabled,
                    onCheckedChange = { c -> onUpdateSettings { it.copy(focusEnabled = c) } },
                )
            }

            TextButton(onClick = { showAdvanced = !showAdvanced }) {
                Text(
                    text = if (showAdvanced) {
                        warpString(R.string.settings_hide_advanced)
                    } else {
                        warpString(R.string.settings_advanced)
                    },
                    color = WarpColors.Primary,
                )
            }

            if (showAdvanced) {
                Text(warpString(R.string.settings_frame_rate), color = WarpColors.TextMuted, fontSize = 12.sp)
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    for (hz in listOf(60, 90, 120, 144)) {
                        FilterChip(
                            selected = settings.fpsTier == hz,
                            onClick = { onUpdateSettings { it.copy(fpsTier = hz) } },
                            label = { Text("$hz FPS", maxLines = 1, softWrap = false) },
                        )
                    }
                }
                Text(warpString(R.string.settings_sharpness), color = WarpColors.TextMuted, fontSize = 12.sp)
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    listOf(
                        RenderScalePreset.Native to warpString(R.string.settings_scale_native),
                        RenderScalePreset.Balanced75 to warpString(R.string.settings_scale_balanced),
                        RenderScalePreset.Aspect1080p to "1080p",
                    ).forEach { (preset, label) ->
                        FilterChip(
                            selected = settings.renderScalePreset == preset,
                            onClick = { onUpdateSettings { it.copy(renderScalePreset = preset) } },
                            label = { Text(label, fontSize = 12.sp, maxLines = 1, softWrap = false) },
                        )
                    }
                }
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
                PacingChipRow(
                    selected = settings.pacingMode,
                    onSelect = { pacing -> onUpdateSettings { it.copy(pacingMode = pacing) } },
                )
            }
        }
    }
}
