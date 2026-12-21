package com.warpstation.proto.udp

import com.warpstation.proto.ProtoConstants
import java.nio.ByteBuffer
import java.nio.ByteOrder

enum class PacketDirection(val code: Int) {
    HOST_TO_CLIENT(1),
    CLIENT_TO_HOST(2),
}

enum class PacketType(val code: Int) {
    VIDEO_SHARD(1),
    AUDIO_FRAME(2),
    POINTER_UPDATE(3),
    INPUT_EVENT(4),
    TELEMETRY_FEEDBACK(5);

    companion object {
        fun fromCode(code: Int): PacketType =
            entries.firstOrNull { it.code == code }
                ?: throw IllegalArgumentException("Unknown UDP packet type: $code")
    }
}

object PacketFlags {
    const val KEYFRAME: Int = 0x01
    const val PARITY: Int = 0x02
    const val HAS_PREV_AUDIO: Int = 0x04
    const val ACK_REQUESTED: Int = 0x08
}

data class UdpHeader(
    val magic: Int = UDP_MAGIC,
    val version: Int = ProtoConstants.PROTOCOL_VERSION,
    val packetType: PacketType,
    val flags: Int,
    val sessionId: Long,
    val packetSeq: Long,
) {
    fun toBytes(): ByteArray {
        val buf = ByteBuffer.allocate(UDP_HEADER_LEN).order(ByteOrder.BIG_ENDIAN)
        buf.put(magic.toByte())
        buf.put(version.toByte())
        buf.put(packetType.code.toByte())
        buf.put(flags.toByte())
        buf.putInt(sessionId.toInt())
        buf.putLong(packetSeq)
        return buf.array()
    }

    companion object {
        const val UDP_MAGIC: Int = 0x57
        const val UDP_HEADER_LEN: Int = 16

        fun fromBytes(bytes: ByteArray): UdpHeader {
            require(bytes.size >= UDP_HEADER_LEN) { "Short UDP header: ${bytes.size}" }
            val buf = ByteBuffer.wrap(bytes, 0, UDP_HEADER_LEN).order(ByteOrder.BIG_ENDIAN)
            val magic = buf.get().toInt() and 0xFF
            val version = buf.get().toInt() and 0xFF
            require(magic == UDP_MAGIC) { "Bad UDP magic: $magic" }
            require(version == ProtoConstants.PROTOCOL_VERSION) { "Unsupported version: $version" }
            val packetType = PacketType.fromCode(buf.get().toInt() and 0xFF)
            val flags = buf.get().toInt() and 0xFF
            val sessionId = buf.getInt().toLong() and 0xFFFF_FFFFL
            val packetSeq = buf.getLong()
            return UdpHeader(magic, version, packetType, flags, sessionId, packetSeq)
        }
    }
}

object UdpAeadTransport {
    fun buildNonce(direction: PacketDirection, packetSeq: Long): ByteArray {
        val buf = ByteBuffer.allocate(ChaCha20Poly1305.NONCE_LEN).order(ByteOrder.BIG_ENDIAN)
        buf.putInt(direction.code)
        buf.putLong(packetSeq)
        return buf.array()
    }

    fun sealPacket(
        key: ByteArray,
        direction: PacketDirection,
        header: UdpHeader,
        plaintext: ByteArray,
    ): ByteArray {
        val hdrBytes = header.toBytes()
        val nonce = buildNonce(direction, header.packetSeq)
        val sealed = ChaCha20Poly1305.seal(key, nonce, plaintext, hdrBytes)
        val out = ByteArray(hdrBytes.size + sealed.size)
        System.arraycopy(hdrBytes, 0, out, 0, hdrBytes.size)
        System.arraycopy(sealed, 0, out, hdrBytes.size, sealed.size)
        return out
    }

    fun openPacket(
        key: ByteArray,
        direction: PacketDirection,
        datagram: ByteArray,
    ): Pair<UdpHeader, ByteArray> {
        require(datagram.size >= UdpHeader.UDP_HEADER_LEN + ChaCha20Poly1305.TAG_LEN) {
            "Short UDP datagram: ${datagram.size}"
        }
        val header = UdpHeader.fromBytes(datagram)
        val aad = datagram.copyOfRange(0, UdpHeader.UDP_HEADER_LEN)
        val ctAndTag = datagram.copyOfRange(UdpHeader.UDP_HEADER_LEN, datagram.size)
        val nonce = buildNonce(direction, header.packetSeq)
        val plaintext = ChaCha20Poly1305.open(key, nonce, ctAndTag, aad)
        return header to plaintext
    }
}

class ReplayWindow {
    private var highestSeq: Long? = null
    private var bitmap: Long = 0L

    fun checkAndRecord(seq: Long): Boolean {
        val high = highestSeq
        if (high == null) {
            highestSeq = seq
            bitmap = 1L
            return true
        }
        if (seq > high) {
            val shift = seq - high
            bitmap = if (shift >= 64L) 1L else (bitmap shl shift.toInt()) or 1L
            highestSeq = seq
            return true
        }
        val age = high - seq
        if (age >= 64L) return false
        val bit = 1L shl age.toInt()
        if ((bitmap and bit) != 0L) return false
        bitmap = bitmap or bit
        return true
    }
}

data class AudioFramePacket(
    val frameSeq: Long,
    val timestampMs: Long,
    val inbandFecEnabled: Boolean,
    val channels: Int,
    val sampleRateHz: Int,
    val currentOpus: ByteArray,
    val prevOpus: ByteArray?,
) {
    fun encode(): ByteArray {
        val prevLen = prevOpus?.size ?: 0
        val out = ByteArray(16 + currentOpus.size + prevLen)
        val buf = ByteBuffer.wrap(out).order(ByteOrder.BIG_ENDIAN)
        buf.putInt(frameSeq.toInt())
        buf.putInt(timestampMs.toInt())
        buf.putShort(currentOpus.size.toShort())
        buf.putShort(prevLen.toShort())
        buf.put(if (inbandFecEnabled) 1.toByte() else 0.toByte())
        buf.put(channels.toByte())
        buf.putShort((sampleRateHz / 100).toShort())
        buf.put(currentOpus)
        if (prevOpus != null) {
            buf.put(prevOpus)
        }
        return out
    }

    companion object {
        fun decode(bytes: ByteArray): AudioFramePacket {
            require(bytes.size >= 16) { "Short audio packet: ${bytes.size}" }
            val buf = ByteBuffer.wrap(bytes).order(ByteOrder.BIG_ENDIAN)
            val frameSeq = buf.getInt().toLong() and 0xFFFF_FFFFL
            val timestampMs = buf.getInt().toLong() and 0xFFFF_FFFFL
            val curLen = buf.getShort().toInt() and 0xFFFF
            val prevLen = buf.getShort().toInt() and 0xFFFF
            val inbandFec = buf.get().toInt() != 0
            val channels = buf.get().toInt() and 0xFF
            val sampleRateHz = (buf.getShort().toInt() and 0xFFFF) * 100
            require(bytes.size == 16 + curLen + prevLen) { "Audio packet length mismatch" }
            val currentOpus = ByteArray(curLen)
            buf.get(currentOpus)
            val prevOpus = if (prevLen > 0) ByteArray(prevLen).also { buf.get(it) } else null
            return AudioFramePacket(frameSeq, timestampMs, inbandFec, channels, sampleRateHz, currentOpus, prevOpus)
        }
    }
}

data class EmittedAudioFrame(
    val frameSeq: Long,
    val opusBytes: ByteArray,
    val recoveredViaPiggyback: Boolean,
    val missingPriorForInbandFec: Boolean,
)

class AudioRedundancyReceiver {
    private var lastEmittedSeq: Long? = null

    fun pushPacket(pkt: AudioFramePacket): List<EmittedAudioFrame> {
        val out = ArrayList<EmittedAudioFrame>(2)
        val last = lastEmittedSeq
        if (last != null) {
            if (pkt.frameSeq <= last) return out
            val gap = pkt.frameSeq - last
            if (gap == 2L && pkt.prevOpus != null) {
                out.add(
                    EmittedAudioFrame(
                        frameSeq = pkt.frameSeq - 1L,
                        opusBytes = pkt.prevOpus,
                        recoveredViaPiggyback = true,
                        missingPriorForInbandFec = false,
                    ),
                )
            } else if (gap > 1L) {
                if (pkt.prevOpus != null) {
                    out.add(
                        EmittedAudioFrame(
                            frameSeq = pkt.frameSeq - 1L,
                            opusBytes = pkt.prevOpus,
                            recoveredViaPiggyback = true,
                            missingPriorForInbandFec = pkt.inbandFecEnabled,
                        ),
                    )
                } else {
                    out.add(
                        EmittedAudioFrame(
                            frameSeq = pkt.frameSeq,
                            opusBytes = pkt.currentOpus,
                            recoveredViaPiggyback = false,
                            missingPriorForInbandFec = pkt.inbandFecEnabled,
                        ),
                    )
                    lastEmittedSeq = pkt.frameSeq
                    return out
                }
            }
        }
        out.add(
            EmittedAudioFrame(
                frameSeq = pkt.frameSeq,
                opusBytes = pkt.currentOpus,
                recoveredViaPiggyback = false,
                missingPriorForInbandFec = false,
            ),
        )
        lastEmittedSeq = pkt.frameSeq
        return out
    }
}

object XInputButtons {
    const val DPAD_UP: Int = 0x0001
    const val DPAD_DOWN: Int = 0x0002
    const val DPAD_LEFT: Int = 0x0004
    const val DPAD_RIGHT: Int = 0x0008
    const val START: Int = 0x0010
    const val BACK: Int = 0x0020
    const val LEFT_THUMB: Int = 0x0040
    const val RIGHT_THUMB: Int = 0x0080
    const val LEFT_SHOULDER: Int = 0x0100
    const val RIGHT_SHOULDER: Int = 0x0200
    const val GUIDE: Int = 0x0400
    const val A: Int = 0x1000
    const val B: Int = 0x2000
    const val X: Int = 0x4000
    const val Y: Int = 0x8000
}

data class GamepadState(
    val controllerIndex: Int,
    val buttons: Int,
    val leftTrigger: Int,
    val rightTrigger: Int,
    val thumbLx: Short,
    val thumbLy: Short,
    val thumbRx: Short,
    val thumbRy: Short,
)

sealed class InputEventKind {
    data class Gamepad(val state: GamepadState) : InputEventKind()

    data class MouseMove(
        val dx: Short,
        val dy: Short,
        val absX: Int,
        val absY: Int,
        val isAbsolute: Boolean,
    ) : InputEventKind()

    data class MouseButton(val button: Int, val pressed: Boolean) : InputEventKind()

    data class MouseWheel(val deltaX: Short, val deltaY: Short) : InputEventKind()

    data class KeyboardKey(val scanCode: Int, val extended: Boolean, val pressed: Boolean) : InputEventKind()

    data class GyroAim(val deltaYawMdeg: Int, val deltaPitchMdeg: Int, val adsActive: Boolean) : InputEventKind()
}

data class InputPacket(
    val inputSeq: Long,
    val timestampUs: Long,
    val event: InputEventKind,
) {
    fun encode(): ByteArray {
        val buf = ByteBuffer.allocate(28).order(ByteOrder.BIG_ENDIAN)
        buf.putInt(inputSeq.toInt())
        buf.putLong(timestampUs)
        when (event) {
            is InputEventKind.Gamepad -> {
                buf.put(1)
                buf.put(event.state.controllerIndex.toByte())
                buf.putShort(event.state.buttons.toShort())
                buf.put(event.state.leftTrigger.toByte())
                buf.put(event.state.rightTrigger.toByte())
                buf.putShort(event.state.thumbLx)
                buf.putShort(event.state.thumbLy)
                buf.putShort(event.state.thumbRx)
                buf.putShort(event.state.thumbRy)
            }
            is InputEventKind.MouseMove -> {
                buf.put(2)
                buf.putShort(event.dx)
                buf.putShort(event.dy)
                buf.putShort(event.absX.toShort())
                buf.putShort(event.absY.toShort())
                buf.put(if (event.isAbsolute) 1 else 0)
            }
            is InputEventKind.MouseButton -> {
                buf.put(3)
                buf.put(event.button.toByte())
                buf.put(if (event.pressed) 1 else 0)
            }
            is InputEventKind.MouseWheel -> {
                buf.put(4)
                buf.putShort(event.deltaX)
                buf.putShort(event.deltaY)
            }
            is InputEventKind.KeyboardKey -> {
                buf.put(5)
                buf.putShort(event.scanCode.toShort())
                buf.put(if (event.extended) 1 else 0)
                buf.put(if (event.pressed) 1 else 0)
            }
            is InputEventKind.GyroAim -> {
                buf.put(6)
                buf.putInt(event.deltaYawMdeg)
                buf.putInt(event.deltaPitchMdeg)
                buf.put(if (event.adsActive) 1 else 0)
            }
        }
        return buf.array().copyOfRange(0, buf.position())
    }

    companion object {
        fun decode(bytes: ByteArray): InputPacket {
            require(bytes.size >= 13) { "Short input packet: ${bytes.size}" }
            val buf = ByteBuffer.wrap(bytes).order(ByteOrder.BIG_ENDIAN)
            val seq = buf.getInt().toLong() and 0xFFFF_FFFFL
            val ts = buf.getLong()
            val kind = buf.get().toInt() and 0xFF
            val event =
                when (kind) {
                    1 -> {
                        require(bytes.size == 26) { "Invalid gamepad payload size" }
                        InputEventKind.Gamepad(
                            GamepadState(
                                controllerIndex = buf.get().toInt() and 0xFF,
                                buttons = buf.getShort().toInt() and 0xFFFF,
                                leftTrigger = buf.get().toInt() and 0xFF,
                                rightTrigger = buf.get().toInt() and 0xFF,
                                thumbLx = buf.getShort(),
                                thumbLy = buf.getShort(),
                                thumbRx = buf.getShort(),
                                thumbRy = buf.getShort(),
                            ),
                        )
                    }
                    2 -> {
                        require(bytes.size == 22) { "Invalid mouse move payload size" }
                        InputEventKind.MouseMove(
                            dx = buf.getShort(),
                            dy = buf.getShort(),
                            absX = buf.getShort().toInt() and 0xFFFF,
                            absY = buf.getShort().toInt() and 0xFFFF,
                            isAbsolute = buf.get().toInt() != 0,
                        )
                    }
                    3 -> {
                        require(bytes.size == 15) { "Invalid mouse button payload size" }
                        InputEventKind.MouseButton(buf.get().toInt() and 0xFF, buf.get().toInt() != 0)
                    }
                    4 -> {
                        require(bytes.size == 17) { "Invalid mouse wheel payload size" }
                        InputEventKind.MouseWheel(buf.getShort(), buf.getShort())
                    }
                    5 -> {
                        require(bytes.size == 17) { "Invalid keyboard payload size" }
                        InputEventKind.KeyboardKey(
                            scanCode = buf.getShort().toInt() and 0xFFFF,
                            extended = buf.get().toInt() != 0,
                            pressed = buf.get().toInt() != 0,
                        )
                    }
                    6 -> {
                        require(bytes.size == 22) { "Invalid gyro payload size" }
                        InputEventKind.GyroAim(
                            deltaYawMdeg = buf.getInt(),
                            deltaPitchMdeg = buf.getInt(),
                            adsActive = buf.get().toInt() != 0,
                        )
                    }
                    else -> throw IllegalArgumentException("Unknown input event kind: $kind")
                }
            return InputPacket(seq, ts, event)
        }
    }
}

data class TelemetryFeedback(
    val intervalMs: Int,
    val fecRecoveredShards: Long,
    val unrecoveredFrames: Long,
    val decodeQueueDepth: Int,
    val avgDecodeTimeUs: Long,
    val rttUs: Long,
    val rxBitrateKbps: Long,
) {
    fun encode(): ByteArray {
        val buf = ByteBuffer.allocate(WIRE_LEN).order(ByteOrder.BIG_ENDIAN)
        buf.putShort(intervalMs.toShort())
        buf.putInt(fecRecoveredShards.toInt())
        buf.putInt(unrecoveredFrames.toInt())
        buf.putShort(decodeQueueDepth.toShort())
        buf.putInt(avgDecodeTimeUs.toInt())
        buf.putInt(rttUs.toInt())
        buf.putInt(rxBitrateKbps.toInt())
        return buf.array()
    }

    companion object {
        const val WIRE_LEN: Int = 24

        fun decode(bytes: ByteArray): TelemetryFeedback {
            require(bytes.size == WIRE_LEN) { "Invalid telemetry length: ${bytes.size}" }
            val buf = ByteBuffer.wrap(bytes).order(ByteOrder.BIG_ENDIAN)
            return TelemetryFeedback(
                intervalMs = buf.getShort().toInt() and 0xFFFF,
                fecRecoveredShards = buf.getInt().toLong() and 0xFFFF_FFFFL,
                unrecoveredFrames = buf.getInt().toLong() and 0xFFFF_FFFFL,
                decodeQueueDepth = buf.getShort().toInt() and 0xFFFF,
                avgDecodeTimeUs = buf.getInt().toLong() and 0xFFFF_FFFFL,
                rttUs = buf.getInt().toLong() and 0xFFFF_FFFFL,
                rxBitrateKbps = buf.getInt().toLong() and 0xFFFF_FFFFL,
            )
        }
    }
}

/**
 * Decoupled zero-lag hardware cursor update (`Host -> Client`, `PacketType.POINTER_UPDATE`).
 * Wire layout matches `warp_proto::media::PointerUpdate`.
 */
data class PointerUpdate(
    val visible: Boolean,
    val x: Int,
    val y: Int,
    val hotspotX: Int,
    val hotspotY: Int,
    val shapeId: Long,
    val width: Int,
    val height: Int,
    val bgraPixels: ByteArray,
) {
    fun encode(): ByteArray {
        require(width in 0..MAX_CURSOR_DIM && height in 0..MAX_CURSOR_DIM) {
            "Cursor dimensions out of bounds: ${width}x$height"
        }
        val expected = width.toLong() * height.toLong() * 4L
        require(bgraPixels.isEmpty() || bgraPixels.size.toLong() == expected) {
            "Pointer pixel buffer mismatch: expected $expected, got ${bgraPixels.size}"
        }
        val buf = ByteBuffer.allocate(21 + bgraPixels.size).order(ByteOrder.BIG_ENDIAN)
        buf.put(if (visible) 1.toByte() else 0.toByte())
        buf.putInt(x)
        buf.putInt(y)
        buf.putShort(hotspotX.toShort())
        buf.putShort(hotspotY.toShort())
        buf.putInt(shapeId.toInt())
        buf.putShort(width.toShort())
        buf.putShort(height.toShort())
        buf.put(bgraPixels)
        return buf.array()
    }

    companion object {
        const val MAX_CURSOR_DIM: Int = 512

        fun decode(bytes: ByteArray): PointerUpdate {
            require(bytes.size >= 21) { "Short pointer packet: ${bytes.size}" }
            val buf = ByteBuffer.wrap(bytes).order(ByteOrder.BIG_ENDIAN)
            val visible = buf.get().toInt() != 0
            val x = buf.getInt()
            val y = buf.getInt()
            val hotspotX = buf.getShort().toInt() and 0xFFFF
            val hotspotY = buf.getShort().toInt() and 0xFFFF
            val shapeId = buf.getInt().toLong() and 0xFFFF_FFFFL
            val width = buf.getShort().toInt() and 0xFFFF
            val height = buf.getShort().toInt() and 0xFFFF
            require(width in 0..MAX_CURSOR_DIM && height in 0..MAX_CURSOR_DIM) {
                "Cursor dimensions out of bounds: ${width}x$height"
            }
            val expected = width.toLong() * height.toLong() * 4L
            val bgraPixels = ByteArray(bytes.size - 21)
            buf.get(bgraPixels)
            require(bgraPixels.isEmpty() || bgraPixels.size.toLong() == expected) {
                "Pointer pixel payload length mismatch"
            }
            return PointerUpdate(visible, x, y, hotspotX, hotspotY, shapeId, width, height, bgraPixels)
        }
    }
}
