package com.warpstation.proto

import com.warpstation.proto.tls.ControlFraming
import com.warpstation.proto.tls.ControlMessage
import com.warpstation.proto.tls.PairingFraming
import com.warpstation.proto.tls.PairingMessage
import com.warpstation.proto.tls.PairingPinProof
import org.junit.Assert.assertEquals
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
}
