package com.warpstation.app.data

import android.content.Context
import com.warpstation.input.gamepad.FaceButtonLayout
import com.warpstation.input.gyro.GyroActivationMode
import com.warpstation.input.touch.TouchInputMode
import com.warpstation.media.video.FramePacingMode
import com.warpstation.proto.HexCodec
import com.warpstation.proto.ProtoConstants
import com.warpstation.proto.tls.ControllerMode
import com.warpstation.proto.tls.PerfPreset
import com.warpstation.proto.tls.RenderScalePreset
import com.warpstation.proto.tls.VideoCodec
import java.security.SecureRandom
import java.util.UUID
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json

@Serializable
enum class DisplayFramingMode {
    FIT,
    FILL,
    STRETCH,
}

@Serializable
data class PairedHostRecord(
    val hostUuid: String,
    val hostName: String,
    val address: String,
    val controlPort: Int = ProtoConstants.DEFAULT_CONTROL_PORT,
    val mediaPort: Int = ProtoConstants.DEFAULT_MEDIA_PORT,
    val macAddress: String = "",
    val certFingerprintHex: String,
)

@Serializable
data class ClientSettings(
    val focusEnabled: Boolean = true,
    val disablePhysicalMonitors: Boolean = true,
    val audioFirstIsolation: Boolean = true,
    val fpsTier: Int = 120,
    val renderScalePreset: RenderScalePreset = RenderScalePreset.Native,
    val codec: VideoCodec = VideoCodec.Hevc,
    val perfPreset: PerfPreset = PerfPreset.LowLatency,
    val bitrateKbps: Int = 25_000,
    val pacingMode: FramePacingMode = FramePacingMode.IMMEDIATE,
    val framingMode: DisplayFramingMode = DisplayFramingMode.FIT,
    val controllerMode: ControllerMode = ControllerMode.EmbeddedXInputShim,
    val avoidCameraCutout: Boolean = true,
    val faceButtonLayout: FaceButtonLayout = FaceButtonLayout.XBOX,
    val touchMode: TouchInputMode = TouchInputMode.TRACKPAD,
    val gyroMode: GyroActivationMode = GyroActivationMode.ADS_L2_HOLD,
    val gyroSensitivity: Float = 1.0f,
    val hapticsEnabled: Boolean = true,
    val showTelemetryPill: Boolean = true,
    val virtualPadOpacity: Float = 0.65f,
    val virtualPadScale: Float = 1.0f,
)

class ClientPrefsStore(context: Context) {
    private val prefs = context.getSharedPreferences("warpstation_client", Context.MODE_PRIVATE)
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    fun getOrCreateClientUuid(): String {
        val existing = prefs.getString(KEY_CLIENT_UUID, null)
        if (!existing.isNullOrBlank()) return existing
        val created = "android-" + UUID.randomUUID().toString()
        prefs.edit().putString(KEY_CLIENT_UUID, created).apply()
        return created
    }

    fun getOrCreateClientFingerprintHex(): String {
        val existing = prefs.getString(KEY_CLIENT_FP, null)
        if (!existing.isNullOrBlank() && existing.length == 64) return existing
        val randomFp = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val hex = HexCodec.encodeLower(randomFp)
        prefs.edit().putString(KEY_CLIENT_FP, hex).apply()
        return hex
    }

    fun loadSettings(): ClientSettings {
        val raw = prefs.getString(KEY_SETTINGS, null) ?: return ClientSettings()
        return runCatching { json.decodeFromString<ClientSettings>(raw) }
            .getOrDefault(ClientSettings())
    }

    fun saveSettings(settings: ClientSettings) {
        prefs.edit().putString(KEY_SETTINGS, json.encodeToString(settings)).apply()
    }

    fun loadPairedHosts(): List<PairedHostRecord> {
        val raw = prefs.getString(KEY_PAIRED_HOSTS, null) ?: return emptyList()
        return runCatching { json.decodeFromString<List<PairedHostRecord>>(raw) }
            .getOrDefault(emptyList())
    }

    fun upsertPairedHost(record: PairedHostRecord): List<PairedHostRecord> {
        val next = loadPairedHosts().filterNot { it.hostUuid == record.hostUuid } + record
        prefs.edit().putString(KEY_PAIRED_HOSTS, json.encodeToString(next)).apply()
        return next
    }

    fun removePairedHost(hostUuid: String): List<PairedHostRecord> {
        val next = loadPairedHosts().filterNot { it.hostUuid == hostUuid }
        prefs.edit().putString(KEY_PAIRED_HOSTS, json.encodeToString(next)).apply()
        return next
    }

    companion object {
        private const val KEY_CLIENT_UUID = "client_uuid"
        private const val KEY_CLIENT_FP = "client_fp_hex"
        private const val KEY_SETTINGS = "client_settings"
        private const val KEY_PAIRED_HOSTS = "paired_hosts"
    }
}
