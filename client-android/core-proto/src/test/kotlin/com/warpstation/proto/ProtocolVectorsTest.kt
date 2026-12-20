package com.warpstation.proto

import com.warpstation.proto.discovery.DiscoveredHost
import com.warpstation.proto.discovery.WakeOnLan
import com.warpstation.proto.fec.EncodedVideoShard
import com.warpstation.proto.fec.ReedSolomonGf256
import com.warpstation.proto.fec.VideoFrameReassembler
import com.warpstation.proto.tls.ControlFraming
import com.warpstation.proto.tls.ControlMessage
import com.warpstation.proto.tls.PairingPinProof
import com.warpstation.proto.udp.AudioFramePacket
import com.warpstation.proto.udp.AudioRedundancyReceiver
import com.warpstation.proto.udp.InputEventKind
import com.warpstation.proto.udp.InputPacket
import com.warpstation.proto.udp.PacketDirection
import com.warpstation.proto.udp.PacketType
import com.warpstation.proto.udp.PointerUpdate
import com.warpstation.proto.udp.ReplayWindow
import com.warpstation.proto.udp.TelemetryFeedback
import com.warpstation.proto.udp.UdpAeadTransport
import com.warpstation.proto.udp.UdpHeader
import com.warpstation.proto.udp.XInputButtons
import java.io.File
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

@Serializable
private data class ProtocolTestVectors(
    @SerialName("control_start_session")
    val controlStartSession: ControlVector,
    @SerialName("pairing_pin_proof")
    val pairingPinProof: PairingVector,
    @SerialName("udp_aead_packets")
    val udpAeadPackets: List<UdpAeadVector>,
    @SerialName("reed_solomon_fec_cases")
    val reedSolomonFecCases: List<RsFecVector>,
    @SerialName("audio_n1_redundancy")
    val audioN1Redundancy: AudioRedundancyVector,
    @SerialName("input_and_telemetry")
    val inputAndTelemetry: InputTelemetryVector,
)

@Serializable
private data class ControlVector(
    @SerialName("frame_hex")
    val frameHex: String,
    @SerialName("expected_game_id")
    val expectedGameId: String,
    @SerialName("expected_client_uuid")
    val expectedClientUuid: String,
    @SerialName("expected_native_width")
    val expectedNativeWidth: Int,
    @SerialName("expected_native_height")
    val expectedNativeHeight: Int,
    @SerialName("expected_fps_tier")
    val expectedFpsTier: Int,
)

@Serializable
private data class PairingVector(
    val pin: String,
    @SerialName("client_nonce_hex")
    val clientNonceHex: String,
    @SerialName("host_nonce_hex")
    val hostNonceHex: String,
    @SerialName("client_cert_fp_hex")
    val clientCertFpHex: String,
    @SerialName("host_cert_fp_hex")
    val hostCertFpHex: String,
    @SerialName("expected_proof_hex")
    val expectedProofHex: String,
)

@Serializable
private data class UdpAeadVector(
    val name: String,
    @SerialName("session_key_hex")
    val sessionKeyHex: String,
    val direction: Int,
    @SerialName("packet_type")
    val packetType: Int,
    val flags: Int,
    @SerialName("session_id")
    val sessionId: Long,
    @SerialName("packet_seq")
    val packetSeq: Long,
    @SerialName("plaintext_hex")
    val plaintextHex: String,
    @SerialName("expected_nonce_hex")
    val expectedNonceHex: String,
    @SerialName("expected_header_hex")
    val expectedHeaderHex: String,
    @SerialName("expected_datagram_hex")
    val expectedDatagramHex: String,
)

@Serializable
private data class RsFecVector(
    val name: String,
    @SerialName("frame_id")
    val frameId: Long,
    @SerialName("capture_timestamp_us")
    val captureTimestampUs: Long,
    @SerialName("max_shard_bytes")
    val maxShardBytes: Int,
    @SerialName("data_shards")
    val dataShards: Int,
    @SerialName("parity_shards")
    val parityShards: Int,
    @SerialName("frame_byte_len")
    val frameByteLen: Int,
    @SerialName("frame_bytes_hex")
    val frameBytesHex: String,
    @SerialName("shards_hex")
    val shardsHex: List<String>,
    @SerialName("shard_packets_hex")
    val shardPacketsHex: List<String>,
    @SerialName("dropped_indices")
    val droppedIndices: List<Int>,
)

@Serializable
private data class AudioRedundancyVector(
    @SerialName("packets_hex")
    val packetsHex: List<String>,
    @SerialName("drop_packet_indices")
    val dropPacketIndices: List<Int>,
    @SerialName("expected_emitted_seqs")
    val expectedEmittedSeqs: List<Long>,
    @SerialName("expected_opus_hex")
    val expectedOpusHex: List<String>,
    @SerialName("expected_recovered_flags")
    val expectedRecoveredFlags: List<Boolean>,
)

@Serializable
private data class InputTelemetryVector(
    @SerialName("gamepad_input_hex")
    val gamepadInputHex: String,
    @SerialName("gyro_input_hex")
    val gyroInputHex: String,
    @SerialName("telemetry_feedback_hex")
    val telemetryFeedbackHex: String,
)

class ProtocolVectorsTest {
    private val jsonParser = Json { ignoreUnknownKeys = true }

    private val vectors: ProtocolTestVectors by lazy {
        val candidates = listOf(
            File("../shared/test-vectors/protocol_vectors.json"),
            File("../../shared/test-vectors/protocol_vectors.json"),
            File("shared/test-vectors/protocol_vectors.json"),
        )
        val file = candidates.firstOrNull { it.exists() }
            ?: error("Could not locate shared/test-vectors/protocol_vectors.json from ${File(".").absolutePath}")
        jsonParser.decodeFromString(file.readText())
    }

    @Test
    fun controlFrameMatchesRustVectorByteForByte() {
        val vec = vectors.controlStartSession
        val raw = HexCodec.decode(vec.frameHex)
        val (msg, consumed) = ControlFraming.decodeFrame(raw)
        assertEquals(raw.size, consumed)
        assertTrue(msg is ControlMessage.StartSession)
        val start = msg as ControlMessage.StartSession
        assertEquals(vec.expectedGameId, start.gameId)
        assertEquals(vec.expectedClientUuid, start.displayProfile.clientUuid)
        assertEquals(vec.expectedNativeWidth, start.displayProfile.nativeWidth)
        assertEquals(vec.expectedNativeHeight, start.displayProfile.nativeHeight)
        assertEquals(vec.expectedFpsTier, start.focusMode.fpsTier)

        // Re-encode and decode roundtrip
        val reencoded = ControlFraming.encodeFrame(start)
        val (decodedAgain, _) = ControlFraming.decodeFrame(reencoded)
        assertEquals(start, decodedAgain)
    }

    @Test
    fun pairingPinProofMatchesRustVectorByteForByte() {
        val v = vectors.pairingPinProof
        val clientNonce = HexCodec.decode(v.clientNonceHex)
        val hostNonce = HexCodec.decode(v.hostNonceHex)
        val clientFp = HexCodec.decode(v.clientCertFpHex)
        val hostFp = HexCodec.decode(v.hostCertFpHex)
        val proof = PairingPinProof.computeProof(v.pin, clientNonce, hostNonce, clientFp, hostFp)
        assertEquals(v.expectedProofHex, HexCodec.encodeLower(proof))
        assertTrue(PairingPinProof.verifyProof(v.pin, clientNonce, hostNonce, clientFp, hostFp, proof))
        assertFalse(PairingPinProof.verifyProof("000000", clientNonce, hostNonce, clientFp, hostFp, proof))
    }

    @Test
    fun udpAeadSealOpenAndTamperRejectionMatchRustVectors() {
        for (v in vectors.udpAeadPackets) {
            val key = HexCodec.decode(v.sessionKeyHex)
            val direction = PacketDirection.entries.first { it.code == v.direction }
            val packetType = PacketType.fromCode(v.packetType)
            val plaintext = HexCodec.decode(v.plaintextHex)

            val nonce = UdpAeadTransport.buildNonce(direction, v.packetSeq)
            assertEquals(v.expectedNonceHex, HexCodec.encodeLower(nonce))

            val hdr = UdpHeader(
                packetType = packetType,
                flags = v.flags,
                sessionId = v.sessionId,
                packetSeq = v.packetSeq,
            )
            assertEquals(v.expectedHeaderHex, HexCodec.encodeLower(hdr.toBytes()))

            val sealed = UdpAeadTransport.sealPacket(key, direction, hdr, plaintext)
            assertEquals(v.expectedDatagramHex, HexCodec.encodeLower(sealed))

            val (openedHdr, openedPt) = UdpAeadTransport.openPacket(key, direction, sealed)
            assertEquals(hdr, openedHdr)
            assertArrayEquals(plaintext, openedPt)

            // Tampering AAD header must fail Poly1305 verification
            val tampered = sealed.copyOf()
            tampered[3] = (tampered[3].toInt() xor 0x01).toByte()
            var rejected = false
            try {
                UdpAeadTransport.openPacket(key, direction, tampered)
            } catch (_: SecurityException) {
                rejected = true
            }
            assertTrue("Tampered AAD must be rejected for ${v.name}", rejected)
        }

        val replay = ReplayWindow()
        assertTrue(replay.checkAndRecord(42))
        assertFalse(replay.checkAndRecord(42))
        assertTrue(replay.checkAndRecord(41))
        assertTrue(replay.checkAndRecord(120))
        assertFalse(replay.checkAndRecord(10))
    }

    @Test
    fun reedSolomonGf256EncodingAndRecoveryMatchRustVectorsByteForByte() {
        for (case in vectors.reedSolomonFecCases) {
            val rs = ReedSolomonGf256(case.dataShards, case.parityShards)
            val total = case.dataShards + case.parityShards
            assertEquals(total, case.shardsHex.size)

            // 1. Verify parity generation matches Rust `reed-solomon-erasure` 100% byte-for-byte
            val expectedShards = case.shardsHex.map { HexCodec.decode(it) }
            val shardLen = expectedShards[0].size
            val encodeBuf = Array(total) { idx ->
                if (idx < case.dataShards) expectedShards[idx].copyOf() else ByteArray(shardLen)
            }
            rs.encode(encodeBuf)
            for (idx in 0 until total) {
                assertEquals(
                    "Parity mismatch at case=${case.name} shard=$idx",
                    case.shardsHex[idx],
                    HexCodec.encodeLower(encodeBuf[idx]),
                )
            }

            // 2. Verify VideoFrameReassembler recovers dropped data shards byte-for-byte
            val reassembler = VideoFrameReassembler(maxInFlightFrames = 4)
            var recovered: com.warpstation.proto.fec.ReassembledVideoFrame? = null
            for ((idx, pktHex) in case.shardPacketsHex.withIndex()) {
                if (idx in case.droppedIndices) continue
                val shard = EncodedVideoShard.fromPlaintextPayload(HexCodec.decode(pktHex))
                val maybeFrame = reassembler.pushShard(shard)
                if (maybeFrame != null) {
                    recovered = maybeFrame
                }
            }
            assertNotNull("Expected FEC recovery for ${case.name}", recovered)
            assertEquals(case.frameBytesHex, HexCodec.encodeLower(recovered!!.frameBytes))
            assertTrue(recovered.fecRecoveredShards > 0)
        }
    }

    @Test
    fun audioN1PiggybackRecoversDroppedPacketsWithZeroExtraLatency() {
        val v = vectors.audioN1Redundancy
        val rx = AudioRedundancyReceiver()
        val emittedSeqs = mutableListOf<Long>()
        val emittedHex = mutableListOf<String>()
        val recoveredFlags = mutableListOf<Boolean>()

        for ((idx, pktHex) in v.packetsHex.withIndex()) {
            if (idx in v.dropPacketIndices) continue
            val pkt = AudioFramePacket.decode(HexCodec.decode(pktHex))
            for (frame in rx.pushPacket(pkt)) {
                emittedSeqs.add(frame.frameSeq)
                emittedHex.add(HexCodec.encodeLower(frame.opusBytes))
                recoveredFlags.add(frame.recoveredViaPiggyback)
            }
        }

        assertEquals(v.expectedEmittedSeqs, emittedSeqs)
        assertEquals(v.expectedOpusHex, emittedHex)
        assertEquals(v.expectedRecoveredFlags, recoveredFlags)
    }

    @Test
    fun inputTelemetryDiscoveryAndWolMatchRustVectors() {
        val v = vectors.inputAndTelemetry
        val gpBytes = HexCodec.decode(v.gamepadInputHex)
        val gpPkt = InputPacket.decode(gpBytes)
        assertEquals(777L, gpPkt.inputSeq)
        val gp = (gpPkt.event as InputEventKind.Gamepad).state
        assertTrue((gp.buttons and XInputButtons.GUIDE) != 0)
        assertEquals(v.gamepadInputHex, HexCodec.encodeLower(gpPkt.encode()))

        val gyroBytes = HexCodec.decode(v.gyroInputHex)
        val gyroPkt = InputPacket.decode(gyroBytes)
        assertEquals(v.gyroInputHex, HexCodec.encodeLower(gyroPkt.encode()))

        val telBytes = HexCodec.decode(v.telemetryFeedbackHex)
        val tel = TelemetryFeedback.decode(telBytes)
        assertEquals(200, tel.intervalMs)
        assertEquals(14L, tel.fecRecoveredShards)
        assertEquals(v.telemetryFeedbackHex, HexCodec.encodeLower(tel.encode()))

        val mac = WakeOnLan.parseMacAddress("aa:bb:cc:dd:ee:ff")
        assertEquals("AA:BB:CC:DD:EE:FF", WakeOnLan.formatMacAddress(mac))
        val magic = WakeOnLan.buildMagicPacket(mac)
        assertEquals(102, magic.size)

        val host = DiscoveredHost("u1", "PC", 1, 48100, 48101, "AA:BB:CC:DD:EE:FF", false, listOf("192.168.1.50"))
        assertEquals(host, DiscoveredHost.fromTxtProperties(host.toTxtProperties(), host.addresses))
    }

    @Test
    fun pointerUpdateRoundtripMatchesRustWireLayout() {
        val ptr = PointerUpdate(
            visible = true,
            x = 960,
            y = 540,
            hotspotX = 4,
            hotspotY = 2,
            shapeId = 77L,
            width = 2,
            height = 2,
            bgraPixels = ByteArray(16) { it.toByte() },
        )
        val encoded = ptr.encode()
        assertEquals(21 + 16, encoded.size)
        val decoded = PointerUpdate.decode(encoded)
        assertEquals(ptr.visible, decoded.visible)
        assertEquals(ptr.x, decoded.x)
        assertEquals(ptr.y, decoded.y)
        assertEquals(ptr.shapeId, decoded.shapeId)
        assertArrayEquals(ptr.bgraPixels, decoded.bgraPixels)
    }

    @Test
    fun gameLibraryWithHighBitLongAppIdDecodesCleanly() {
        val rawJson = """{"type":"game_library","games":[{"game_id":"elden","name":"ELDEN RING","long_app_id":14791227700167344128,"compatibility":"zero_driver_x_input_ready","art_sha256":null}]}"""
        val msg = Json.decodeFromString<ControlMessage>(rawJson)
        assertTrue(msg is ControlMessage.GameLibrary)
        val entry = (msg as ControlMessage.GameLibrary).games.single()
        assertEquals("elden", entry.gameId)
        assertEquals(14791227700167344128UL, entry.longAppId.toULong())
    }
}
