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
import java.util.Locale
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ClientSettingsTest {
    @Test
    fun defaultLanguageFollowsOsLocale() {
        assertEquals(AppLanguage.VI, AppLanguage.fromLocale(Locale.forLanguageTag("vi-VN")))
        assertEquals(AppLanguage.EN, AppLanguage.fromLocale(Locale.US))
        assertEquals(AppLanguage.EN, AppLanguage.fromLocale(Locale.JAPAN))
    }

    @Test
    fun defaultClientSettingsEnableFocusImmediatePacingAndEmbeddedShim() {
        val defaults = ClientSettings()
        assertTrue(defaults.focusEnabled)
        assertTrue(!defaults.enableHdr)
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
                preset = QualityPreset.CUSTOM,
            ),
        )
        val decoded = Json.decodeFromString<ClientSettings>(encoded)
        assertEquals(VideoCodec.Av1, decoded.codec)
        assertEquals(144, decoded.fpsTier)
        assertEquals(TouchInputMode.VIRTUAL_PAD, decoded.touchMode)
        assertEquals(FaceButtonLayout.NINTENDO, decoded.faceButtonLayout)
        assertEquals(QualityPreset.CUSTOM, decoded.preset)
    }

    @Test
    fun qualityPresetsConfigureRecommendedSettingsInOneClick() {
        val base = ClientSettings(language = AppLanguage.EN)
        val rec = base.withPreset(QualityPreset.RECOMMENDED, maxDeviceHz = 120, supportsHevc = true)
        assertEquals(AppLanguage.EN, rec.language)
        assertEquals(QualityPreset.RECOMMENDED, rec.preset)
        assertEquals(90, rec.fpsTier)
        assertEquals(VideoCodec.Hevc, rec.codec)

        val battery = base.withPreset(QualityPreset.BATTERY_SAVER, maxDeviceHz = 120, supportsHevc = false)
        assertEquals(60, battery.fpsTier)
        assertEquals(VideoCodec.H264, battery.codec)
        assertEquals(FramePacingMode.BALANCED, battery.pacingMode)
    }

    @Test
    fun pairedHostRecordMergesAndDeduplicatesFallbackAddresses() {
        val record = com.warpstation.app.data.PairedHostRecord(
            hostUuid = "host-123",
            hostName = "GamingPC",
            address = "192.168.1.10",
            certFingerprintHex = "ab".repeat(32),
            addresses = listOf("192.168.1.10", "100.64.0.5", " ", "10.0.0.2"),
        )
        assertEquals(listOf("192.168.1.10", "100.64.0.5", "10.0.0.2"), record.allAddresses())

        // Backward compatibility: older JSON without `addresses` still parses cleanly
        val legacyJson = """{"hostUuid":"h1","hostName":"PC","address":"192.168.1.5","certFingerprintHex":"cd"}"""
        val lenientJson = Json { ignoreUnknownKeys = true }
        val decoded = lenientJson.decodeFromString<com.warpstation.app.data.PairedHostRecord>(legacyJson)
        assertEquals(listOf("192.168.1.5"), decoded.allAddresses())
    }

    @Test
    fun displayModeSelectionPrefersTargetHighRefreshOverHigherRes60Hz() {
        val modes = listOf(
            com.warpstation.app.display.DisplayModeCandidate(1, 3200, 1440, 60f),
            com.warpstation.app.display.DisplayModeCandidate(2, 2400, 1080, 120f),
            com.warpstation.app.display.DisplayModeCandidate(3, 3200, 1440, 120f),
        )
        assertEquals(3, com.warpstation.app.display.DisplayProfileProbe.selectBestRefreshMode(modes, 120)?.modeId)
        val noWqhd120 = modes.take(2)
        assertEquals(2, com.warpstation.app.display.DisplayProfileProbe.selectBestRefreshMode(noWqhd120, 120)?.modeId)
        assertEquals(1, com.warpstation.app.display.DisplayProfileProbe.selectBestRefreshMode(noWqhd120, 60)?.modeId)
    }
}
