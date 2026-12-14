package com.warpstation.proto.tls

import com.warpstation.proto.HexCodec
import com.warpstation.proto.ProtoConstants
import java.io.Closeable
import java.net.InetSocketAddress
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.TrustManager
import javax.net.ssl.X509TrustManager

/**
 * Synchronous length-prefixed JSON control & pairing session over TLS 1.3 (`PLAN.md §4.2`).
 * Supports pinned SHA-256 certificate validation for paired hosts and TOFU capture during initial pairing.
 */
class HostTlsClient private constructor(
    private val socket: SSLSocket,
    val peerCertFingerprintHex: String,
    val peerCertFingerprintBytes: ByteArray,
) : Closeable {
    private val input = socket.inputStream
    private val output = socket.outputStream
    private val ioLock = Any()

    fun setReadTimeout(timeoutMs: Int) {
        socket.soTimeout = timeoutMs
    }

    fun sendControl(msg: ControlMessage) {
        synchronized(ioLock) {
            ControlFraming.writeFrame(output, msg)
        }
    }

    fun readControl(): ControlMessage = ControlFraming.readFrame(input)

    fun sendPairing(msg: PairingMessage) {
        synchronized(ioLock) {
            PairingFraming.writeFrame(output, msg)
        }
    }

    fun readPairing(): PairingMessage = PairingFraming.readFrame(input)

    /**
     * Executes pairing flow with either a 6-digit PIN or a high-entropy QR pairing token:
     * `Request -> Challenge (verify host TLS fp matches Challenge fp) -> Verify (HMAC) -> Result`.
     */
    fun performPinPairing(
        clientUuid: String,
        deviceName: String,
        clientCertFingerprintHex: String,
        pin: String,
    ): PairingMessage.Result =
        performSecretPairing(
            clientUuid = clientUuid,
            deviceName = deviceName,
            clientCertFingerprintHex = clientCertFingerprintHex,
            secret = pin,
            requireSixDigitPin = true,
        )

    fun performQrTokenPairing(
        clientUuid: String,
        deviceName: String,
        clientCertFingerprintHex: String,
        qrToken: String,
    ): PairingMessage.Result =
        performSecretPairing(
            clientUuid = clientUuid,
            deviceName = deviceName,
            clientCertFingerprintHex = clientCertFingerprintHex,
            secret = qrToken,
            requireSixDigitPin = false,
        )

    private fun performSecretPairing(
        clientUuid: String,
        deviceName: String,
        clientCertFingerprintHex: String,
        secret: String,
        requireSixDigitPin: Boolean,
    ): PairingMessage.Result {
        val clientNonce = ByteArray(16).also { SecureRandom().nextBytes(it) }
        sendPairing(
            PairingMessage.Request(
                clientUuid = clientUuid,
                deviceName = deviceName,
                clientNonceHex = HexCodec.encodeLower(clientNonce),
                clientCertFingerprint = clientCertFingerprintHex,
            ),
        )

        val challenge = readPairing()
        require(challenge is PairingMessage.Challenge) { "Expected PairingMessage.Challenge, got $challenge" }
        require(challenge.hostCertFingerprint.equals(peerCertFingerprintHex, ignoreCase = true)) {
            "Host cert fingerprint mismatch between TLS peer and pairing Challenge"
        }

        val hostNonce = HexCodec.decode(challenge.hostNonceHex)
        val clientFpBytes = HexCodec.decode(clientCertFingerprintHex)
        val proof = if (requireSixDigitPin) {
            PairingPinProof.computeProof(
                pin = secret,
                clientNonce = clientNonce,
                hostNonce = hostNonce,
                clientCertFp = clientFpBytes,
                hostCertFp = peerCertFingerprintBytes,
            )
        } else {
            PairingPinProof.computeTokenProof(
                secret = secret,
                clientNonce = clientNonce,
                hostNonce = hostNonce,
                clientCertFp = clientFpBytes,
                hostCertFp = peerCertFingerprintBytes,
            )
        }

        sendPairing(
            PairingMessage.Verify(
                clientUuid = clientUuid,
                proofHex = HexCodec.encodeLower(proof),
            ),
        )

        val result = readPairing()
        require(result is PairingMessage.Result) { "Expected PairingMessage.Result, got $result" }
        return result
    }

    fun hello(clientUuid: String, clientName: String): ControlMessage.HelloAck {
        sendControl(
            ControlMessage.Hello(
                protocolVersion = ProtoConstants.PROTOCOL_VERSION,
                peerName = clientName,
                peerUuid = clientUuid,
            ),
        )
        return expectControl()
    }

    fun listGames(): List<GameEntry> {
        sendControl(ControlMessage.ListGames)
        val lib: ControlMessage.GameLibrary = expectControl()
        return lib.games
    }

    fun requestArtwork(gameId: String, kind: ArtworkKind): ControlMessage.ArtworkData {
        sendControl(ControlMessage.GetArtwork(gameId = gameId, kind = kind))
        return expectControl()
    }

    fun startSession(request: ControlMessage.StartSession): ControlMessage.StartSessionAck {
        sendControl(request)
        return expectControl()
    }

    fun stopSession(sessionId: Long, reason: String) {
        sendControl(ControlMessage.StopSession(sessionId = sessionId, reason = reason))
    }

    fun requestIdr(sessionId: Long, reason: String) {
        sendControl(ControlMessage.RequestIdr(sessionId = sessionId, reason = reason))
    }

    fun sessionResumeCheck(clientUuid: String, readTimeoutMs: Int = 1200): ControlMessage.SessionResumeAvailable? {
        val prevTimeout = socket.soTimeout
        return try {
            socket.soTimeout = readTimeoutMs
            sendControl(ControlMessage.SessionResumeCheck(clientUuid = clientUuid))
            readControl() as? ControlMessage.SessionResumeAvailable
        } catch (_: Exception) {
            null
        } finally {
            runCatching { socket.soTimeout = prevTimeout }
        }
    }

    private inline fun <reified T : ControlMessage> expectControl(): T {
        val msg = readControl()
        if (msg is ControlMessage.Error) {
            throw HostControlException(msg.code, msg.message)
        }
        return msg as? T
            ?: throw IllegalStateException("Expected ${T::class.simpleName}, received $msg")
    }

    override fun close() {
        runCatching { socket.close() }
    }

    companion object {
        fun connect(
            host: String,
            port: Int = ProtoConstants.DEFAULT_CONTROL_PORT,
            expectedFingerprintHex: String? = null,
            connectTimeoutMs: Int = 5000,
            readTimeoutMs: Int = 15000,
        ): HostTlsClient {
            var observedFpBytes: ByteArray? = null
            var observedFpHex: String? = null

            val tm = object : X509TrustManager {
                override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) = Unit

                override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {
                    val leaf = chain?.firstOrNull()
                        ?: throw CertificateException("Empty server certificate chain")
                    val fpBytes = PairingPinProof.certFingerprintSha256(leaf.encoded)
                    val fpHex = HexCodec.encodeLower(fpBytes)
                    if (!expectedFingerprintHex.isNullOrBlank() &&
                        !fpHex.equals(expectedFingerprintHex.trim(), ignoreCase = true)
                    ) {
                        throw CertificateException(
                            "Host TLS fingerprint mismatch: expected $expectedFingerprintHex, got $fpHex",
                        )
                    }
                    observedFpBytes = fpBytes
                    observedFpHex = fpHex
                }

                override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
            }

            val ctx = try {
                SSLContext.getInstance("TLSv1.3")
            } catch (_: Exception) {
                SSLContext.getInstance("TLS")
            }
            ctx.init(null, arrayOf<TrustManager>(tm), SecureRandom())

            val sock = ctx.socketFactory.createSocket() as SSLSocket
            if (sock.supportedProtocols.contains("TLSv1.3")) {
                sock.enabledProtocols = arrayOf("TLSv1.3")
            }
            sock.tcpNoDelay = true
            sock.soTimeout = readTimeoutMs
            sock.connect(InetSocketAddress(host, port), connectTimeoutMs)
            sock.startHandshake()

            val fpBytes = observedFpBytes
                ?: PairingPinProof.certFingerprintSha256(sock.session.peerCertificates.first().encoded)
            val fpHex = observedFpHex ?: HexCodec.encodeLower(fpBytes)
            return HostTlsClient(sock, fpHex, fpBytes)
        }
    }
}

class HostControlException(
    val code: String,
    override val message: String,
) : RuntimeException("$code: $message")
