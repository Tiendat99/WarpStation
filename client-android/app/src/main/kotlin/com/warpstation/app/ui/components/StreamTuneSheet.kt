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
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.data.AppLanguage
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.QualityPreset
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.media.video.FramePacingMode
import com.warpstation.proto.tls.RenderScalePreset
import com.warpstation.proto.tls.VideoCodec

/**
 * 1-Click Stream Preset sheet (Recommended, Smooth 120Hz, Battery Saver, Max Quality)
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
    val isVi = settings.language == AppLanguage.VI
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var showAdvanced by remember { mutableStateOf(false) }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = WarpColors.Surface,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 8.dp)
                .padding(bottom = 26.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = if (isVi) "Chất lượng hình ảnh" else "Stream Quality",
                color = WarpColors.TextPrimary,
                fontSize = 18.sp,
                fontWeight = FontWeight.Bold,
            )

            val presets = listOf(
                Triple(
                    QualityPreset.RECOMMENDED,
                    if (isVi) "Đề xuất (Tự động)" else "Recommended",
                    if (isVi) "Mượt và nét nhất cho máy của bạn" else "Best balance of sharpness and smooth play",
                ),
                Triple(
                    QualityPreset.SMOOTH_120,
                    if (isVi) "Siêu mượt (${maxDeviceHz.coerceAtLeast(90)} FPS)" else "Ultra Smooth (${maxDeviceHz.coerceAtLeast(90)} FPS)",
                    if (isVi) "Ưu tiên tốc độ khung hình cho game hành động" else "Prioritizes high frame rate for fast action",
                ),
                Triple(
                    QualityPreset.BATTERY_SAVER,
                    if (isVi) "Tiết kiệm pin (60 FPS)" else "Battery Saver (60 FPS)",
                    if (isVi) "Mát máy, nhẹ Wi-Fi, chơi lâu hơn" else "Runs cooler and lasts longer on battery",
                ),
                Triple(
                    QualityPreset.MAX_QUALITY,
                    if (isVi) "Siêu nét" else "Max Sharpness",
                    if (isVi) "Hình ảnh sắc nét tối đa cho Wi-Fi mạnh" else "Highest clarity for strong Wi-Fi",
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

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = if (isVi) "Tắt màn hình PC khi chơi" else "Turn off PC monitor while playing",
                        color = WarpColors.TextPrimary,
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 13.sp,
                    )
                    Text(
                        text = if (focusVddAvailable) {
                            if (isVi) "Sẵn sàng" else "Ready"
                        } else {
                            if (isVi) "Chế độ mặc định" else "Standard mode"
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
                        if (isVi) "Ẩn tuỳ chỉnh nâng cao" else "Hide Advanced"
                    } else {
                        if (isVi) "Tuỳ chỉnh nâng cao..." else "Advanced..."
                    },
                    color = WarpColors.Primary,
                )
            }

            if (showAdvanced) {
                Text(if (isVi) "Tốc độ khung hình" else "Frame Rate", color = WarpColors.TextMuted, fontSize = 12.sp)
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
                Text(if (isVi) "Độ sắc nét" else "Sharpness", color = WarpColors.TextMuted, fontSize = 12.sp)
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    listOf(
                        RenderScalePreset.Native to (if (isVi) "Gốc" else "Native"),
                        RenderScalePreset.Balanced75 to (if (isVi) "Cân bằng" else "Balanced"),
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
                    text = if (isVi) "Mức băng thông (${settings.bitrateKbps / 1000} Mbps)" else "Streaming Speed (${settings.bitrateKbps / 1000} Mbps)",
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
