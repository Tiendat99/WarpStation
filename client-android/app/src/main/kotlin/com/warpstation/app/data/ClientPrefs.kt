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
import java.util.Locale
import java.util.UUID
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json

@Serializable
enum class DisplayFramingMode {
    FIT,
    FILL,
}

@Serializable
enum class QualityPreset {
    RECOMMENDED,
    SMOOTH_120,
    BATTERY_SAVER,
    MAX_QUALITY,
    CUSTOM,
}

@Serializable
enum class ThemeMode {
    DARK,
    LIGHT,
}

@Serializable
enum class AppLanguage {
    VI,
    EN,
    ;

    companion object {
        fun fromLocale(locale: Locale = Locale.getDefault()): AppLanguage =
            if (locale.language.equals("vi", ignoreCase = true)) VI else EN
    }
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
    val addresses: List<String> = emptyList(),
) {
    /** Returns the primary IP followed by any saved LAN/VPN fallback addresses without duplicates. */
    fun allAddresses(): List<String> =
        (listOf(address) + addresses)
            .map { it.trim() }
            .filter { it.isNotEmpty() }
            .distinct()
}

@Serializable
data class ClientSettings(
    val language: AppLanguage = AppLanguage.fromLocale(),
    val themeMode: ThemeMode = ThemeMode.DARK,
    val preset: QualityPreset = QualityPreset.RECOMMENDED,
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
    val enableHdr: Boolean = false,
    val virtualPadOpacity: Float = 0.65f,
    val virtualPadScale: Float = 1.0f,
) {
    fun withPreset(
        targetPreset: QualityPreset,
        maxDeviceHz: Int = 120,
        supportsHevc: Boolean = true,
    ): ClientSettings {
        val preferredCodec = if (supportsHevc) VideoCodec.Hevc else VideoCodec.H264
        return when (targetPreset) {
            QualityPreset.RECOMMENDED -> copy(
                preset = QualityPreset.RECOMMENDED,
                focusEnabled = true,
                disablePhysicalMonitors = true,
                audioFirstIsolation = true,
                fpsTier = if (maxDeviceHz >= 90) 90 else 60,
                renderScalePreset = RenderScalePreset.Native,
                codec = preferredCodec,
                perfPreset = PerfPreset.LowLatency,
                bitrateKbps = 25_000,
                pacingMode = FramePacingMode.IMMEDIATE,
            )
            QualityPreset.SMOOTH_120 -> copy(
                preset = QualityPreset.SMOOTH_120,
                focusEnabled = true,
                fpsTier = if (maxDeviceHz >= 120) 120 else maxDeviceHz.coerceAtLeast(60),
                renderScalePreset = RenderScalePreset.Balanced75,
                codec = preferredCodec,
                perfPreset = PerfPreset.LowLatency,
                bitrateKbps = 22_000,
                pacingMode = FramePacingMode.IMMEDIATE,
            )
            QualityPreset.BATTERY_SAVER -> copy(
                preset = QualityPreset.BATTERY_SAVER,
                focusEnabled = true,
                fpsTier = 60,
                renderScalePreset = RenderScalePreset.Balanced75,
                codec = preferredCodec,
                perfPreset = PerfPreset.Balanced,
                bitrateKbps = 12_000,
                pacingMode = FramePacingMode.BALANCED,
            )
            QualityPreset.MAX_QUALITY -> copy(
                preset = QualityPreset.MAX_QUALITY,
                focusEnabled = true,
                fpsTier = maxDeviceHz.coerceIn(60, 120),
                renderScalePreset = RenderScalePreset.Native,
                codec = preferredCodec,
                perfPreset = PerfPreset.Quality,
                bitrateKbps = 45_000,
                pacingMode = FramePacingMode.IMMEDIATE,
            )
            QualityPreset.CUSTOM -> copy(preset = QualityPreset.CUSTOM)
        }
    }
}

class ClientPrefsStore(context: Context) {
    private val prefs = context.getSharedPreferences("warpstation_client", Context.MODE_PRIVATE)
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        coerceInputValues = true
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
        val backupTouch = prefs.getString(KEY_TOUCH_MODE_BACKUP, null)
            ?.let { name -> TouchInputMode.entries.firstOrNull { it.name == name } }
        val backupFocus = if (prefs.contains(KEY_FOCUS_ENABLED_BACKUP)) {
            prefs.getBoolean(KEY_FOCUS_ENABLED_BACKUP, true)
        } else {
            null
        }
        val raw = prefs.getString(KEY_SETTINGS, null) ?: return ClientSettings(
            touchMode = backupTouch ?: TouchInputMode.TRACKPAD,
            focusEnabled = backupFocus ?: true,
        )
        return runCatching { json.decodeFromString<ClientSettings>(raw) }
            .getOrElse {
                ClientSettings(
                    touchMode = backupTouch ?: TouchInputMode.TRACKPAD,
                    focusEnabled = backupFocus ?: true,
                )
            }
    }

    fun saveSettings(settings: ClientSettings) {
        prefs.edit()
            .putString(KEY_SETTINGS, json.encodeToString(settings))
            .putString(KEY_TOUCH_MODE_BACKUP, settings.touchMode.name)
            .putBoolean(KEY_FOCUS_ENABLED_BACKUP, settings.focusEnabled)
            .apply()
    }

    fun loadPairedHosts(): List<PairedHostRecord> {
        val raw = prefs.getString(KEY_PAIRED_HOSTS, null) ?: return emptyList()
        return runCatching { json.decodeFromString<List<PairedHostRecord>>(raw) }
            .getOrDefault(emptyList())
    }

    fun upsertPairedHost(record: PairedHostRecord): List<PairedHostRecord> {
        val current = loadPairedHosts()
        val existingIdx = current.indexOfFirst { it.hostUuid == record.hostUuid }
        val next = if (existingIdx >= 0) {
            current.toMutableList().apply { this[existingIdx] = record }
        } else {
            current + record
        }
        prefs.edit().putString(KEY_PAIRED_HOSTS, json.encodeToString(next)).apply()
        return next
    }

    fun getLastActiveHostUuid(): String? =
        prefs.getString(KEY_LAST_ACTIVE_HOST_UUID, null)?.takeIf { it.isNotBlank() }

    fun setLastActiveHostUuid(hostUuid: String?) {
        val editor = prefs.edit()
        if (hostUuid.isNullOrBlank()) {
            editor.remove(KEY_LAST_ACTIVE_HOST_UUID)
        } else {
            editor.putString(KEY_LAST_ACTIVE_HOST_UUID, hostUuid)
        }
        editor.apply()
    }

    fun removePairedHost(hostUuid: String): List<PairedHostRecord> {
        val next = loadPairedHosts().filterNot { it.hostUuid == hostUuid }
        val editor = prefs.edit().putString(KEY_PAIRED_HOSTS, json.encodeToString(next))
        if (getLastActiveHostUuid() == hostUuid) {
            editor.remove(KEY_LAST_ACTIVE_HOST_UUID)
        }
        editor.apply()
        return next
    }

    companion object {
        private const val KEY_CLIENT_UUID = "client_uuid"
        private const val KEY_CLIENT_FP = "client_fp_hex"
        private const val KEY_SETTINGS = "client_settings"
        private const val KEY_TOUCH_MODE_BACKUP = "touch_mode_backup"
        private const val KEY_FOCUS_ENABLED_BACKUP = "focus_enabled_backup"
        private const val KEY_PAIRED_HOSTS = "paired_hosts"
        private const val KEY_LAST_ACTIVE_HOST_UUID = "last_active_host_uuid"
    }
}
