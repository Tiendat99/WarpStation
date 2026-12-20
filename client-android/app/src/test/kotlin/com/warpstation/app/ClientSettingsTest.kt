package com.warpstation.app

import com.warpstation.app.data.AppLanguage
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.DisplayFramingMode
import com.warpstation.app.data.QualityPreset
import com.warpstation.input.gamepad.FaceButtonLayout
import com.warpstation.input.gyro.GyroActivationMode
import com.warpstation.input.touch.TouchInputMode
import com.warpstation.media.video.FramePacingMode
import com.warpstation.proto.tls.ControllerMode
import com.warpstation.proto.tls.RenderScalePreset
import com.warpstation.proto.tls.VideoCodec
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ClientSettingsTest {
    @Test
    fun defaultClientSettingsEnableFocusImmediatePacingAndEmbeddedShim() {
        val defaults = ClientSettings()
        assertTrue(defaults.focusEnabled)
        assertTrue(defaults.audioFirstIsolation)
        assertEquals(FramePacingMode.IMMEDIATE, defaults.pacingMode)
        assertEquals(DisplayFramingMode.FIT, defaults.framingMode)
        assertEquals(ControllerMode.EmbeddedXInputShim, defaults.controllerMode)
        assertEquals(RenderScalePreset.Native, defaults.renderScalePreset)
        assertEquals(TouchInputMode.TRACKPAD, defaults.touchMode)
        assertEquals(GyroActivationMode.ADS_L2_HOLD, defaults.gyroMode)
        assertEquals(FaceButtonLayout.XBOX, defaults.faceButtonLayout)

        val encoded = Json.encodeToString(
            defaults.copy(
                codec = VideoCodec.Av1,
                fpsTier = 144,
                touchMode = TouchInputMode.VIRTUAL_PAD,
                faceButtonLayout = FaceButtonLayout.NINTENDO,
            ),
        )
        val decoded = Json.decodeFromString<ClientSettings>(encoded)
        assertEquals(VideoCodec.Av1, decoded.codec)
        assertEquals(144, decoded.fpsTier)
        assertEquals(TouchInputMode.VIRTUAL_PAD, decoded.touchMode)
        assertEquals(FaceButtonLayout.NINTENDO, decoded.faceButtonLayout)
    }

    @Test
    fun qualityPresetsConfigureRecommendedSettingsInOneClick() {
        val base = ClientSettings()
        val rec = base.withPreset(QualityPreset.RECOMMENDED, maxDeviceHz = 120, supportsHevc = true)
        assertEquals(AppLanguage.VI, rec.language)
        assertEquals(QualityPreset.RECOMMENDED, rec.preset)
        assertEquals(90, rec.fpsTier)
        assertEquals(VideoCodec.Hevc, rec.codec)

        val battery = base.withPreset(QualityPreset.BATTERY_SAVER, maxDeviceHz = 120, supportsHevc = false)
        assertEquals(60, battery.fpsTier)
        assertEquals(VideoCodec.H264, battery.codec)
        assertEquals(FramePacingMode.BALANCED, battery.pacingMode)
    }
}
