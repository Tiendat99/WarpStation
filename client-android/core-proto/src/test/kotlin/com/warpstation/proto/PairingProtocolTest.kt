package com.warpstation.proto

import com.warpstation.proto.tls.ControlFraming
import com.warpstation.proto.tls.ControlMessage
import com.warpstation.proto.tls.PairingFraming
import com.warpstation.proto.tls.PairingMessage
import com.warpstation.proto.tls.PairingPinProof
import com.warpstation.proto.tls.QrPairingPayload
import com.warpstation.proto.tls.UpdatePhase
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingProtocolTest {
    @Test
    fun pairingMessageFramesRoundtripWithStepDiscriminator() {
        val req = PairingMessage.Request(
            clientUuid = "pixel-9",
            deviceName = "Pixel 9 Pro",
            clientNonceHex = "00".repeat(16),
            clientCertFingerprint = "11".repeat(32),
        )
        val encoded = PairingFraming.encodeFrame(req)
        val json = String(encoded, 4, encoded.size - 4, Charsets.UTF_8)
        assertTrue(json.contains("\"step\":\"request\""))

        val (decoded, consumed) = PairingFraming.decodeFrame(encoded)
        assertEquals(encoded.size, consumed)
        assertEquals(req, decoded)
    }

    @Test
    fun pairingPinProofConstantTimeVerificationWorks() {
        val cNonce = ByteArray(16) { 0x11 }
        val hNonce = ByteArray(16) { 0x22 }
        val cFp = ByteArray(32) { 0x33 }
        val hFp = ByteArray(32) { 0x44 }

        val proof = PairingPinProof.computeProof("482913", cNonce, hNonce, cFp, hFp)
        assertTrue(PairingPinProof.verifyProof("482913", cNonce, hNonce, cFp, hFp, proof))

        val ack = ControlMessage.SessionResumeAvailable(
            sessionId = 7L,
            gameId = "elden-ring",
            udpPort = 48101,
        )
        val frame = ControlFraming.encodeFrame(ack)
        val (decodedCtrl, _) = ControlFraming.decodeFrame(frame)
        assertEquals(ack, decodedCtrl)
    }

    @Test
    fun qrPairingPayloadRoundtripsUriAndMatchesTokenProof() {
        val payload = QrPairingPayload(
            hostUuid = "host-alpha-99",
            hostName = "Gaming Rig #1",
            addresses = listOf("192.168.1.42", "100.64.0.12"),
            controlPort = 48100,
            hostFingerprintHex = "ab".repeat(32),
            macAddress = "AA:BB:CC:DD:EE:FF",
            pairingToken = "WARPTOKEN9942XYZ",
            ttlSecs = 120L,
        )
        val uri = payload.toUri()
        assertTrue(uri.startsWith(QrPairingPayload.SCHEME_PREFIX))

        val parsed = QrPairingPayload.fromUri(uri).getOrThrow()
        assertEquals(payload, parsed)

        val invalid = QrPairingPayload.fromUri("https://example.com/not-warp")
        assertTrue(invalid.isFailure)

        val spoofedPrefix = QrPairingPayload.fromUri(
            "warpstation://pair/v1evil?id=h&addrs=192.168.1.2&port=48100&fp=${"ab".repeat(32)}&tok=TOKEN1234&ttl=120",
        )
        assertTrue(spoofedPrefix.isFailure)

        val badPort = QrPairingPayload.fromUri(
            "warpstation://pair/v1?id=h&addrs=192.168.1.2&port=99999&fp=${"ab".repeat(32)}&tok=TOKEN1234&ttl=120",
        )
        assertTrue(badPort.isFailure)

        val badTtl = QrPairingPayload.fromUri(
            "warpstation://pair/v1?id=h&addrs=192.168.1.2&port=48100&fp=${"ab".repeat(32)}&tok=TOKEN1234&ttl=99999",
        )
        assertTrue(badTtl.isFailure)

        val nonAsciiTok = QrPairingPayload.fromUri(
            "warpstation://pair/v1?id=h&addrs=192.168.1.2&port=48100&fp=${"ab".repeat(32)}&tok=TOKÉT123&ttl=120",
        )
        assertTrue(nonAsciiTok.isFailure)

        val cNonce = ByteArray(16) { 0x41 }
        val hNonce = ByteArray(16) { 0x42 }
        val cFp = ByteArray(32) { 0x43 }
        val hFp = ByteArray(32) { 0x44 }
        val tokProof = PairingPinProof.computeTokenProof(payload.pairingToken, cNonce, hNonce, cFp, hFp)
        assertTrue(PairingPinProof.verifyTokenProof(payload.pairingToken, cNonce, hNonce, cFp, hFp, tokProof))
        assertFalse(PairingPinProof.verifyTokenProof("WRONGTOKEN99", cNonce, hNonce, cFp, hFp, tokProof))

        val pinTokenProof = PairingPinProof.computeTokenProof("482913", cNonce, hNonce, cFp, hFp)
        val pinProof = PairingPinProof.computeProof("482913", cNonce, hNonce, cFp, hFp)
        assertArrayEquals(pinTokenProof, pinProof)
    }

    @Test
    fun hostUpdateControlMessagesRoundtripCleanly() {
        val check = ControlFraming.encodeFrame(ControlMessage.CheckHostUpdate)
        assertEquals(ControlMessage.CheckHostUpdate, ControlFraming.decodeFrame(check).first)

        val trigger = ControlFraming.encodeFrame(ControlMessage.TriggerHostUpdate(targetVersion = "0.3.0"))
        assertEquals(
            ControlMessage.TriggerHostUpdate(targetVersion = "0.3.0"),
            ControlFraming.decodeFrame(trigger).first,
        )

        val status = ControlMessage.HostUpdateStatus(
            currentVersion = "0.2.0",
            latestVersion = "0.3.0",
            updateAvailable = true,
            phase = UpdatePhase.Downloading,
            progressPct = 65,
            changelog = "QR pairing + self-update",
            error = null,
        )
        val statusFrame = ControlFraming.encodeFrame(status)
        assertEquals(status, ControlFraming.decodeFrame(statusFrame).first)
    }
}
