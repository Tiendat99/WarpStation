package com.warpstation.proto.tls

import com.warpstation.proto.HexCodec
import com.warpstation.proto.ProtoConstants
import java.io.DataInputStream
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.encodeToString
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.Json

/**
 * Serializes Rust `u64` fields (e.g. Steam 64-bit `long_app_id` where bit 31/63 may be set
 * for non-Steam shortcuts) into signed Kotlin `Long` bit-patterns without overflow errors.
 */
object UnsignedLongAsLongSerializer : KSerializer<Long> {
    private val delegate = ULong.serializer()
    override val descriptor: SerialDescriptor = delegate.descriptor

    override fun serialize(encoder: Encoder, value: Long) {
        delegate.serialize(encoder, value.toULong())
    }

    override fun deserialize(decoder: Decoder): Long = delegate.deserialize(decoder).toLong()
}

@Serializable
enum class VideoCodec {
    @SerialName("h264")
    H264,

    @SerialName("hevc")
    Hevc,

    @SerialName("av1")
    Av1,
}

@Serializable
enum class HdrMode {
    @SerialName("sdr8_bit")
    Sdr8Bit,

    @SerialName("sdr10_bit")
    Sdr10Bit,

    @SerialName("hdr10")
    Hdr10,
}

@Serializable
enum class PerfPreset {
    @SerialName("low_latency")
    LowLatency,

    @SerialName("balanced")
    Balanced,

    @SerialName("quality")
    Quality,
}

@Serializable
enum class ControllerMode {
    @SerialName("embedded_x_input_shim")
    EmbeddedXInputShim,

    @SerialName("send_input_kb_mouse")
    SendInputKbMouse,

    @SerialName("optional_vi_g_em")
    OptionalViGEm,
}

@Serializable
enum class RenderScalePreset {
    @SerialName("native")
    Native,

    @SerialName("balanced75")
    Balanced75,

    @SerialName("aspect1080p")
    Aspect1080p,
}

@Serializable
enum class DisplayOrientation {
    @SerialName("landscape")
    Landscape,

    @SerialName("portrait")
    Portrait,
}

@Serializable
data class HdrCapabilities(
    val hdr10: Boolean,
    @SerialName("max_luminance_nits")
    val maxLuminanceNits: Int,
    @SerialName("sdr_10bit")
    val sdr10Bit: Boolean,
)

@Serializable
data class SafeInsets(
    val left: Int = 0,
    val top: Int = 0,
    val right: Int = 0,
    val bottom: Int = 0,
)

@Serializable
data class ClientDisplayProfile(
    @SerialName("client_uuid")
    val clientUuid: String,
    @SerialName("native_width")
    val nativeWidth: Int,
    @SerialName("native_height")
    val nativeHeight: Int,
    @SerialName("render_scale_preset")
    val renderScalePreset: RenderScalePreset,
    @SerialName("supported_refresh_rates")
    val supportedRefreshRates: List<Float>,
    @SerialName("preferred_fps")
    val preferredFps: Int,
    @SerialName("hdr_capabilities")
    val hdrCapabilities: HdrCapabilities,
    val orientation: DisplayOrientation,
    @SerialName("safe_insets")
    val safeInsets: SafeInsets = SafeInsets(),
)

@Serializable
data class FocusModeConfig(
    val enabled: Boolean,
    @SerialName("disable_physical_monitors")
    val disablePhysicalMonitors: Boolean,
    @SerialName("audio_first_isolation")
    val audioFirstIsolation: Boolean,
    @SerialName("fps_tier")
    val fpsTier: Int,
)

@Serializable
enum class GameCompatibilityBadge {
    @SerialName("zero_driver_x_input_ready")
    ZeroDriverXInputReady,

    @SerialName("kb_mouse_or_direct_input")
    KbMouseOrDirectInput,

    @SerialName("anti_cheat_or_uwp_warning")
    AntiCheatOrUwpWarning,
}

@Serializable
data class GameEntry(
    @SerialName("game_id")
    val gameId: String,
    val name: String,
    @Serializable(with = UnsignedLongAsLongSerializer::class)
    @SerialName("long_app_id")
    val longAppId: Long,
    val compatibility: GameCompatibilityBadge,
    @SerialName("art_sha256")
    val artSha256: String? = null,
)

@Serializable
enum class ArtworkKind {
    @SerialName("poster")
    Poster,

    @SerialName("grid")
    Grid,

    @SerialName("hero")
    Hero,

    @SerialName("logo")
    Logo,

    @SerialName("icon")
    Icon,
}

@Serializable
enum class UpdatePhase {
    @SerialName("idle")
    Idle,

    @SerialName("checking")
    Checking,

    @SerialName("downloading")
    Downloading,

    @SerialName("verifying")
    Verifying,

    @SerialName("applying")
    Applying,

    @SerialName("restarting")
    Restarting,

    @SerialName("up_to_date")
    UpToDate,

    @SerialName("failed")
    Failed,
}

@Serializable
sealed class ControlMessage {
    @Serializable
    @SerialName("hello")
    data class Hello(
        @SerialName("protocol_version")
        val protocolVersion: Int,
        @SerialName("peer_name")
        val peerName: String,
        @SerialName("peer_uuid")
        val peerUuid: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("hello_ack")
    data class HelloAck(
        @SerialName("protocol_version")
        val protocolVersion: Int,
        @SerialName("host_name")
        val hostName: String,
        @SerialName("host_uuid")
        val hostUuid: String,
        @SerialName("focus_vdd_available")
        val focusVddAvailable: Boolean,
        @SerialName("host_version")
        val hostVersion: String = "",
    ) : ControlMessage()

    @Serializable
    @SerialName("list_games")
    data object ListGames : ControlMessage()

    @Serializable
    @SerialName("game_library")
    data class GameLibrary(
        val games: List<GameEntry>,
    ) : ControlMessage()

    @Serializable
    @SerialName("get_artwork")
    data class GetArtwork(
        @SerialName("game_id")
        val gameId: String,
        val kind: ArtworkKind,
    ) : ControlMessage()

    @Serializable
    @SerialName("artwork_data")
    data class ArtworkData(
        @SerialName("game_id")
        val gameId: String,
        val kind: ArtworkKind,
        @SerialName("mime_type")
        val mimeType: String,
        @SerialName("data_base64")
        val dataBase64: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("start_session")
    data class StartSession(
        @SerialName("game_id")
        val gameId: String,
        @SerialName("display_profile")
        val displayProfile: ClientDisplayProfile,
        @SerialName("focus_mode")
        val focusMode: FocusModeConfig,
        @SerialName("bitrate_kbps")
        val bitrateKbps: Int,
        val codec: VideoCodec,
        @SerialName("hdr_mode")
        val hdrMode: HdrMode,
        @SerialName("perf_preset")
        val perfPreset: PerfPreset,
        @SerialName("controller_mode")
        val controllerMode: ControllerMode,
    ) : ControlMessage()

    @Serializable
    @SerialName("start_session_ack")
    data class StartSessionAck(
        @SerialName("session_id")
        val sessionId: Long,
        @SerialName("udp_port")
        val udpPort: Int,
        @SerialName("aead_session_key_hex")
        val aeadSessionKeyHex: String,
        @SerialName("negotiated_width")
        val negotiatedWidth: Int,
        @SerialName("negotiated_height")
        val negotiatedHeight: Int,
        @SerialName("negotiated_fps")
        val negotiatedFps: Int,
        val codec: VideoCodec,
        @SerialName("hdr_mode")
        val hdrMode: HdrMode,
        @SerialName("focus_active")
        val focusActive: Boolean,
    ) : ControlMessage()

    @Serializable
    @SerialName("stop_session")
    data class StopSession(
        @SerialName("session_id")
        val sessionId: Long,
        val reason: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("request_idr")
    data class RequestIdr(
        @SerialName("session_id")
        val sessionId: Long,
        val reason: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("heartbeat")
    data class Heartbeat(
        @SerialName("timestamp_us")
        val timestampUs: Long,
    ) : ControlMessage()

    @Serializable
    @SerialName("heartbeat_ack")
    data class HeartbeatAck(
        @SerialName("timestamp_us")
        val timestampUs: Long,
    ) : ControlMessage()

    @Serializable
    @SerialName("clipboard_sync")
    data class ClipboardSync(
        val text: String,
        val sequence: Long,
    ) : ControlMessage()

    @Serializable
    @SerialName("host_telemetry")
    data class HostTelemetry(
        @SerialName("session_id")
        val sessionId: Long,
        @SerialName("encode_time_us")
        val encodeTimeUs: Long,
        @SerialName("capture_fps_x100")
        val captureFpsX100: Long,
        @SerialName("bitrate_kbps")
        val bitrateKbps: Long,
        @SerialName("uac_secure_desktop")
        val uacSecureDesktop: Boolean,
        @SerialName("focus_active")
        val focusActive: Boolean,
    ) : ControlMessage()

    @Serializable
    @SerialName("rumble_event")
    data class RumbleEvent(
        @SerialName("controller_index")
        val controllerIndex: Int,
        @SerialName("low_freq_motor")
        val lowFreqMotor: Int,
        @SerialName("high_freq_motor")
        val highFreqMotor: Int,
    ) : ControlMessage()

    /** Reliable hardware cursor bitmap pushed over TLS control stream (never truncated by UDP MTU). */
    @Serializable
    @SerialName("pointer_shape")
    data class PointerShape(
        @SerialName("shape_id")
        val shapeId: Long,
        val width: Int,
        val height: Int,
        @SerialName("hotspot_x")
        val hotspotX: Int,
        @SerialName("hotspot_y")
        val hotspotY: Int,
        @SerialName("bgra_hex")
        val bgraHex: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("session_resume_check")
    data class SessionResumeCheck(
        @SerialName("client_uuid")
        val clientUuid: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("session_resume_available")
    data class SessionResumeAvailable(
        @SerialName("session_id")
        val sessionId: Long,
        @SerialName("game_id")
        val gameId: String,
        @SerialName("udp_port")
        val udpPort: Int,
    ) : ControlMessage()

    @Serializable
    @SerialName("check_host_update")
    data object CheckHostUpdate : ControlMessage()

    @Serializable
    @SerialName("trigger_host_update")
    data class TriggerHostUpdate(
        @SerialName("target_version")
        val targetVersion: String? = null,
    ) : ControlMessage()

    @Serializable
    @SerialName("host_update_status")
    data class HostUpdateStatus(
        @SerialName("current_version")
        val currentVersion: String,
        @SerialName("latest_version")
        val latestVersion: String? = null,
        @SerialName("update_available")
        val updateAvailable: Boolean,
        val phase: UpdatePhase,
        @SerialName("progress_pct")
        val progressPct: Int,
        val changelog: String? = null,
        val error: String? = null,
    ) : ControlMessage()

    @Serializable
    @SerialName("error")
    data class Error(
        val code: String,
        val message: String,
    ) : ControlMessage()
}

object ControlFraming {
    val jsonFormat: Json = Json {
        classDiscriminator = "type"
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    fun encodeFrame(msg: ControlMessage): ByteArray {
        val jsonBytes = jsonFormat.encodeToString(msg).toByteArray(Charsets.UTF_8)
        require(jsonBytes.size <= ProtoConstants.MAX_CONTROL_FRAME_BYTES) {
            "Control frame too large: ${jsonBytes.size}"
        }
        val out = ByteArray(4 + jsonBytes.size)
        ByteBuffer.wrap(out).order(ByteOrder.BIG_ENDIAN).putInt(jsonBytes.size)
        System.arraycopy(jsonBytes, 0, out, 4, jsonBytes.size)
        return out
    }

    fun decodeFrame(bytes: ByteArray): Pair<ControlMessage, Int> {
        require(bytes.size >= 4) { "Incomplete control frame header: ${bytes.size}" }
        val len = ByteBuffer.wrap(bytes, 0, 4).order(ByteOrder.BIG_ENDIAN).getInt()
        require(len in 0..ProtoConstants.MAX_CONTROL_FRAME_BYTES) {
            "Invalid control frame length: $len"
        }
        val total = 4 + len
        require(bytes.size >= total) {
            "Incomplete control frame body: need $total, have ${bytes.size}"
        }
        val jsonStr = String(bytes, 4, len, Charsets.UTF_8)
        val msg = jsonFormat.decodeFromString<ControlMessage>(jsonStr)
        return msg to total
    }

    fun writeFrame(out: OutputStream, msg: ControlMessage) {
        out.write(encodeFrame(msg))
        out.flush()
    }

    fun readFrame(input: InputStream): ControlMessage {
        val dis = DataInputStream(input)
        val len = dis.readInt()
        require(len in 0..ProtoConstants.MAX_CONTROL_FRAME_BYTES) {
            "Invalid control frame length: $len"
        }
        val payload = ByteArray(len)
        dis.readFully(payload)
        return jsonFormat.decodeFromString(String(payload, Charsets.UTF_8))
    }
}

object PairingPinProof {
    const val PIN_DIGITS: Int = 6
    const val PIN_TTL_SECS: Long = 60

    fun certFingerprintSha256(derBytes: ByteArray): ByteArray =
        MessageDigest.getInstance("SHA-256").digest(derBytes)

    fun formatColonHex(bytes: ByteArray): String =
        bytes.joinToString(":") { "%02X".format(it.toInt() and 0xFF) }

    fun computeProof(
        pin: String,
        clientNonce: ByteArray,
        hostNonce: ByteArray,
        clientCertFp: ByteArray,
        hostCertFp: ByteArray,
    ): ByteArray {
        require(pin.length == PIN_DIGITS && pin.all { it in '0'..'9' }) {
            "PIN must be 6 ASCII digits"
        }
        return computeSecretProof(pin, clientNonce, hostNonce, clientCertFp, hostCertFp)
    }

    fun computeTokenProof(
        secret: String,
        clientNonce: ByteArray,
        hostNonce: ByteArray,
        clientCertFp: ByteArray,
        hostCertFp: ByteArray,
    ): ByteArray {
        require(
            secret.length >= PIN_DIGITS &&
                secret.all { it in '0'..'9' || it in 'A'..'Z' || it in 'a'..'z' },
        ) {
            "Pairing secret must be >= 6 ASCII alphanumeric chars"
        }
        return computeSecretProof(secret, clientNonce, hostNonce, clientCertFp, hostCertFp)
    }

    private fun computeSecretProof(
        secret: String,
        clientNonce: ByteArray,
        hostNonce: ByteArray,
        clientCertFp: ByteArray,
        hostCertFp: ByteArray,
    ): ByteArray {
        require(clientNonce.size == 16 && hostNonce.size == 16) { "Nonces must be 16 bytes" }
        require(clientCertFp.size == 32 && hostCertFp.size == 32) {
            "Cert fingerprints must be 32 bytes"
        }
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(secret.toByteArray(Charsets.US_ASCII), "HmacSHA256"))
        mac.update("warpstation-pair-v1".toByteArray(Charsets.US_ASCII))
        mac.update(clientNonce)
        mac.update(hostNonce)
        mac.update(clientCertFp)
        mac.update(hostCertFp)
        return mac.doFinal()
    }

    fun verifyProof(
        pin: String,
        clientNonce: ByteArray,
        hostNonce: ByteArray,
        clientCertFp: ByteArray,
        hostCertFp: ByteArray,
        presentedProof: ByteArray,
    ): Boolean {
        if (presentedProof.size != 32) return false
        val expected = computeProof(pin, clientNonce, hostNonce, clientCertFp, hostCertFp)
        return constantTimeEquals32(expected, presentedProof)
    }

    fun verifyTokenProof(
        secret: String,
        clientNonce: ByteArray,
        hostNonce: ByteArray,
        clientCertFp: ByteArray,
        hostCertFp: ByteArray,
        presentedProof: ByteArray,
    ): Boolean {
        if (presentedProof.size != 32) return false
        val expected = computeTokenProof(secret, clientNonce, hostNonce, clientCertFp, hostCertFp)
        return constantTimeEquals32(expected, presentedProof)
    }

    private fun constantTimeEquals32(expected: ByteArray, presented: ByteArray): Boolean {
        var diff = 0
        for (i in 0 until 32) {
            diff = diff or ((expected[i].toInt() xor presented[i].toInt()) and 0xFF)
        }
        return diff == 0
    }
}

@Serializable
sealed class PairingMessage {
    @Serializable
    @SerialName("request")
    data class Request(
        @SerialName("client_uuid")
        val clientUuid: String,
        @SerialName("device_name")
        val deviceName: String,
        @SerialName("client_nonce_hex")
        val clientNonceHex: String,
        @SerialName("client_cert_fingerprint")
        val clientCertFingerprint: String,
    ) : PairingMessage()

    @Serializable
    @SerialName("challenge")
    data class Challenge(
        @SerialName("host_uuid")
        val hostUuid: String,
        @SerialName("host_name")
        val hostName: String,
        @SerialName("host_nonce_hex")
        val hostNonceHex: String,
        @SerialName("host_cert_fingerprint")
        val hostCertFingerprint: String,
        @SerialName("pin_ttl_secs")
        val pinTtlSecs: Long,
    ) : PairingMessage()

    @Serializable
    @SerialName("verify")
    data class Verify(
        @SerialName("client_uuid")
        val clientUuid: String,
        @SerialName("proof_hex")
        val proofHex: String,
    ) : PairingMessage()

    @Serializable
    @SerialName("result")
    data class Result(
        val paired: Boolean,
        val reason: String? = null,
    ) : PairingMessage()
}

object PairingFraming {
    val jsonFormat: Json = Json {
        classDiscriminator = "step"
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    fun encodeFrame(msg: PairingMessage): ByteArray {
        val jsonBytes = jsonFormat.encodeToString(msg).toByteArray(Charsets.UTF_8)
        require(jsonBytes.size <= ProtoConstants.MAX_CONTROL_FRAME_BYTES) {
            "Pairing frame too large: ${jsonBytes.size}"
        }
        val out = ByteArray(4 + jsonBytes.size)
        ByteBuffer.wrap(out).order(ByteOrder.BIG_ENDIAN).putInt(jsonBytes.size)
        System.arraycopy(jsonBytes, 0, out, 4, jsonBytes.size)
        return out
    }

    fun decodeFrame(bytes: ByteArray): Pair<PairingMessage, Int> {
        require(bytes.size >= 4) { "Incomplete pairing frame header: ${bytes.size}" }
        val len = ByteBuffer.wrap(bytes, 0, 4).order(ByteOrder.BIG_ENDIAN).getInt()
        require(len in 0..ProtoConstants.MAX_CONTROL_FRAME_BYTES) {
            "Invalid pairing frame length: $len"
        }
        val total = 4 + len
        require(bytes.size >= total) { "Incomplete pairing frame body: need $total" }
        val jsonStr = String(bytes, 4, len, Charsets.UTF_8)
        val msg = jsonFormat.decodeFromString<PairingMessage>(jsonStr)
        return msg to total
    }

    fun writeFrame(out: OutputStream, msg: PairingMessage) {
        out.write(encodeFrame(msg))
        out.flush()
    }

    fun readFrame(input: InputStream): PairingMessage {
        val dis = DataInputStream(input)
        val len = dis.readInt()
        require(len in 0..ProtoConstants.MAX_CONTROL_FRAME_BYTES) {
            "Invalid pairing frame length: $len"
        }
        val payload = ByteArray(len)
        dis.readFully(payload)
        return jsonFormat.decodeFromString(String(payload, Charsets.UTF_8))
    }
}
