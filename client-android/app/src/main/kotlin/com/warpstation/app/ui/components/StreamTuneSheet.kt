package com.warpstation.app.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.ui.theme.OrbitalPill
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.media.video.FramePacingMode
import com.warpstation.proto.tls.ControllerMode
import com.warpstation.proto.tls.RenderScalePreset
import com.warpstation.proto.tls.VideoCodec

/**
 * Clean Stream Tuning sheet (keeps FOCUS Mode, Hz Tier, Scale, Bitrate, and Codec out of the main Console Library).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun StreamTuneSheet(
    focusVddAvailable: Boolean,
    settings: ClientSettings,
    onUpdateSettings: ((ClientSettings) -> ClientSettings) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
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
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "STREAM TUNE // ORBITAL",
                    color = WarpColors.Primary,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.Bold,
                )
                OrbitalPill(
                    text = if (focusVddAvailable) "VDD READY" else "STANDARD",
                    accent = if (focusVddAvailable) WarpColors.Success else WarpColors.TextMuted,
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text("FOCUS Mode (Match Display & Blank PC Monitor)", color = WarpColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                    Text("Automatically restores PC monitors when you exit", color = WarpColors.TextMuted, fontSize = 11.sp)
                }
                Switch(
                    checked = settings.focusEnabled,
                    onCheckedChange = { c -> onUpdateSettings { it.copy(focusEnabled = c) } },
                )
            }

            Text("Refresh Tier", color = WarpColors.TextMuted, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (hz in listOf(60, 90, 120, 144)) {
                    FilterChip(
                        selected = settings.fpsTier == hz,
                        onClick = { onUpdateSettings { it.copy(fpsTier = hz) } },
                        label = { Text("${hz}Hz") },
                    )
                }
            }

            Text("Resolution Preset", color = WarpColors.TextMuted, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf(
                    RenderScalePreset.Native to "Native 1:1",
                    RenderScalePreset.Balanced75 to "75% Perf",
                    RenderScalePreset.Aspect1080p to "1080p Match",
                ).forEach { (preset, label) ->
                    FilterChip(
                        selected = settings.renderScalePreset == preset,
                        onClick = { onUpdateSettings { it.copy(renderScalePreset = preset) } },
                        label = { Text(label, fontSize = 12.sp) },
                    )
                }
            }

            Text("Video Codec & Bitrate (${settings.bitrateKbps / 1000} Mbps)", color = WarpColors.TextMuted, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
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
            Slider(
                value = settings.bitrateKbps.toFloat(),
                onValueChange = { v -> onUpdateSettings { it.copy(bitrateKbps = v.toInt()) } },
                valueRange = 6_000f..50_000f,
            )

            Text("Frame Pacing & Controller", color = WarpColors.TextMuted, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = settings.pacingMode == FramePacingMode.IMMEDIATE,
                    onClick = { onUpdateSettings { it.copy(pacingMode = FramePacingMode.IMMEDIATE) } },
                    label = { Text("Immediate", fontSize = 12.sp) },
                )
                FilterChip(
                    selected = settings.pacingMode == FramePacingMode.BALANCED,
                    onClick = { onUpdateSettings { it.copy(pacingMode = FramePacingMode.BALANCED) } },
                    label = { Text("VSYNC", fontSize = 12.sp) },
                )
                FilterChip(
                    selected = settings.controllerMode == ControllerMode.EmbeddedXInputShim,
                    onClick = { onUpdateSettings { it.copy(controllerMode = ControllerMode.EmbeddedXInputShim) } },
                    label = { Text("XInput Shim", fontSize = 12.sp) },
                )
            }
            Spacer(Modifier.height(6.dp))
        }
    }
}
