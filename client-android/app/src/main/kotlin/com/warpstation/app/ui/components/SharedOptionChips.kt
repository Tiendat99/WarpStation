package com.warpstation.app.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.R
import com.warpstation.app.data.DisplayFramingMode
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.input.gamepad.FaceButtonLayout
import com.warpstation.input.gyro.GyroActivationMode
import com.warpstation.input.touch.TouchInputMode
import com.warpstation.media.video.FramePacingMode
import com.warpstation.proto.tls.VideoCodec

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun CodecChipRow(
    selected: VideoCodec,
    onSelect: (VideoCodec) -> Unit,
) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        listOf(
            VideoCodec.H264 to warpString(R.string.codec_h264),
            VideoCodec.Hevc to warpString(R.string.codec_hevc),
            VideoCodec.Av1 to warpString(R.string.codec_av1),
        ).forEach { (codec, label) ->
            FilterChip(
                selected = selected == codec,
                onClick = { onSelect(codec) },
                label = { Text(label, fontSize = 12.sp, maxLines = 1, softWrap = false) },
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PacingChipRow(
    selected: FramePacingMode,
    onSelect: (FramePacingMode) -> Unit,
) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        FilterChip(
            selected = selected == FramePacingMode.IMMEDIATE,
            onClick = { onSelect(FramePacingMode.IMMEDIATE) },
            label = { Text(warpString(R.string.pacing_fast), fontSize = 12.sp, maxLines = 1, softWrap = false) },
        )
        FilterChip(
            selected = selected == FramePacingMode.BALANCED,
            onClick = { onSelect(FramePacingMode.BALANCED) },
            label = { Text(warpString(R.string.pacing_smooth), fontSize = 12.sp, maxLines = 1, softWrap = false) },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TouchModeChipRow(
    selected: TouchInputMode,
    onSelect: (TouchInputMode) -> Unit,
) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        listOf(
            TouchInputMode.TRACKPAD to warpString(R.string.touch_trackpad),
            TouchInputMode.DIRECT_TOUCH to warpString(R.string.touch_direct),
            TouchInputMode.VIRTUAL_PAD to warpString(R.string.touch_virtual_pad),
            TouchInputMode.OFF to warpString(R.string.touch_off),
        ).forEach { (mode, label) ->
            FilterChip(
                selected = selected == mode,
                onClick = { onSelect(mode) },
                label = { Text(label, fontSize = 12.sp, maxLines = 1, softWrap = false) },
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun GyroModeChipRow(
    selected: GyroActivationMode,
    onSelect: (GyroActivationMode) -> Unit,
) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        listOf(
            GyroActivationMode.OFF to warpString(R.string.gyro_off),
            GyroActivationMode.ADS_L2_HOLD to warpString(R.string.gyro_aim),
            GyroActivationMode.ALWAYS_ON to warpString(R.string.gyro_always),
        ).forEach { (mode, label) ->
            FilterChip(
                selected = selected == mode,
                onClick = { onSelect(mode) },
                label = { Text(label, fontSize = 12.sp, maxLines = 1, softWrap = false) },
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun FaceLayoutChipRow(
    selected: FaceButtonLayout,
    onSelect: (FaceButtonLayout) -> Unit,
) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        FilterChip(
            selected = selected == FaceButtonLayout.XBOX,
            onClick = { onSelect(FaceButtonLayout.XBOX) },
            label = { Text("Xbox", fontSize = 12.sp, maxLines = 1, softWrap = false) },
        )
        FilterChip(
            selected = selected == FaceButtonLayout.NINTENDO,
            onClick = { onSelect(FaceButtonLayout.NINTENDO) },
            label = { Text("Switch", fontSize = 12.sp, maxLines = 1, softWrap = false) },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun FramingChipRow(
    selected: DisplayFramingMode,
    fillEnabled: Boolean = true,
    onSelect: (DisplayFramingMode) -> Unit,
) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        FilterChip(
            selected = !fillEnabled || selected == DisplayFramingMode.FIT,
            onClick = { onSelect(DisplayFramingMode.FIT) },
            label = { Text(warpString(R.string.settings_fit), fontSize = 12.sp, maxLines = 1, softWrap = false) },
        )
        FilterChip(
            selected = fillEnabled && selected == DisplayFramingMode.FILL,
            enabled = fillEnabled,
            onClick = { onSelect(DisplayFramingMode.FILL) },
            label = { Text(warpString(R.string.settings_fill), fontSize = 12.sp, maxLines = 1, softWrap = false) },
        )
    }
}
