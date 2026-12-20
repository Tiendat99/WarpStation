package com.warpstation.media.session

import android.os.Process
import com.warpstation.media.audio.LowLatencyAudioPlayer
import com.warpstation.media.video.LowLatencyVideoDecoder
import com.warpstation.proto.fec.EncodedVideoShard
import com.warpstation.proto.fec.VideoFrameReassembler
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
import java.io.Closeable
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

data class LiveStreamStats(
    val fps: Int = 0,
    val rxBitrateKbps: Long = 0L,
    val avgDecodeTimeUs: Long = 0L,
    val fecRecoveredShards: Long = 0L,
    val unrecoveredFrames: Long = 0L,
    val decoderName: String = "",
)

/**
 * Coordinates the encrypted UDP AEAD client loop (`HOST_TO_CLIENT` video/audio + `CLIENT_TO_HOST` input/telemetry).
 */
class MediaStreamClient(
    hostAddress: String,
    private val udpPort: Int,
    private val sessionId: Long,
    private val aeadKey: ByteArray,
    private val videoDecoder: LowLatencyVideoDecoder,
    private val audioPlayer: LowLatencyAudioPlayer,
) : Closeable {
    private val hostInet = InetAddress.getByName(hostAddress)
    private val socket = DatagramSocket().apply {
        soTimeout = 100
        receiveBufferSize = 2 * 1024 * 1024
    }
    private val running = AtomicBoolean(true)
    private val txSeq = AtomicLong(1L)
    private val inputSeq = AtomicLong(1L)
    private val rxBytesWindow = AtomicLong(0L)
    private val fecRecoveredWindow = AtomicLong(0L)
    private val txLock = Any()

    private val _stats = MutableStateFlow(LiveStreamStats())
    val stats: StateFlow<LiveStreamStats> = _stats.asStateFlow()

    private val _pointerState = MutableStateFlow<PointerUpdate?>(null)
    val pointerState: StateFlow<PointerUpdate?> = _pointerState.asStateFlow()

    private val rxThread = Thread({
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_DISPLAY)
        receiveLoop()
    }, "WarpUdpMediaRx").apply { start() }

    private val telemetryThread = Thread({
        telemetryLoop()
    }, "WarpUdpTelemetryTx").apply { start() }

    init {
        // Send an initial authenticated no-op input packet so the Windows Host learns client NAT endpoint.
        sendInputEvent(InputEventKind.MouseMove(0, 0, 0, 0, isAbsolute = false))
    }

    fun sendInputEvent(event: InputEventKind) {
        if (!running.get()) return
        val pkt = InputPacket(
            inputSeq = inputSeq.getAndIncrement(),
            timestampUs = System.nanoTime() / 1000L,
            event = event,
        )
        sendAead(PacketType.INPUT_EVENT, pkt.encode())
    }

    private fun sendAead(type: PacketType, payload: ByteArray) {
        val seq = txSeq.getAndIncrement()
        val header = UdpHeader(
            packetType = type,
            flags = 0,
            sessionId = sessionId,
            packetSeq = seq,
        )
        val datagram = UdpAeadTransport.sealPacket(aeadKey, PacketDirection.CLIENT_TO_HOST, header, payload)
        synchronized(txLock) {
            runCatching {
                socket.send(DatagramPacket(datagram, datagram.size, hostInet, udpPort))
            }
        }
    }

    private fun receiveLoop() {
        val buf = ByteArray(2048)
        val packet = DatagramPacket(buf, buf.size)
        val replay = ReplayWindow()
        val videoReassembler = VideoFrameReassembler(maxInFlightFrames = 12)
        val audioRedundancy = AudioRedundancyReceiver()

        while (running.get()) {
            try {
                packet.length = buf.size
                socket.receive(packet)
                val copy = buf.copyOfRange(0, packet.length)
                rxBytesWindow.addAndGet(copy.size.toLong())

                val (hdr, payload) = UdpAeadTransport.openPacket(aeadKey, PacketDirection.HOST_TO_CLIENT, copy)
                if (hdr.sessionId != sessionId || !replay.checkAndRecord(hdr.packetSeq)) continue

                when (hdr.packetType) {
                    PacketType.VIDEO_SHARD -> {
                        val shard = EncodedVideoShard.fromPlaintextPayload(payload)
                        val assembled = videoReassembler.pushShard(shard)
                        if (assembled != null) {
                            if (assembled.fecRecoveredShards > 0) {
                                fecRecoveredWindow.addAndGet(assembled.fecRecoveredShards.toLong())
                            }
                            videoDecoder.submitFrame(assembled)
                        }
                    }
                    PacketType.AUDIO_FRAME -> {
                        val audioPkt = AudioFramePacket.decode(payload)
                        for (emitted in audioRedundancy.pushPacket(audioPkt)) {
                            audioPlayer.submitOpusFrame(emitted)
                        }
                    }
                    PacketType.POINTER_UPDATE -> {
                        val ptr = PointerUpdate.decode(payload)
                        _pointerState.value = ptr
                    }
                    else -> Unit
                }
            } catch (_: Exception) {
                // Socket timeout or malformed packet ignored cleanly while keeping loop alive
            }
        }
    }

    private fun telemetryLoop() {
        var prevDecoded = 0L
        var ticks = 0
        while (running.get()) {
            Thread.sleep(200)
            if (!running.get()) break
            ticks += 1

            val fec = fecRecoveredWindow.getAndSet(0L)
            val bytes = rxBytesWindow.getAndSet(0L)
            val rxKbps = (bytes * 8L * 5L) / 1000L // 200ms window -> kbps
            val decodeUs = videoDecoder.lastDecodeTimeUs.get()
            val qDepth = videoDecoder.currentQueueDepth()

            sendAead(
                PacketType.TELEMETRY_FEEDBACK,
                TelemetryFeedback(
                    intervalMs = 200,
                    fecRecoveredShards = fec,
                    unrecoveredFrames = 0L,
                    decodeQueueDepth = qDepth,
                    avgDecodeTimeUs = decodeUs,
                    rttUs = 2_000L,
                    rxBitrateKbps = rxKbps,
                ).encode(),
            )

            if (ticks % 5 == 0) {
                val totalDecoded = videoDecoder.decodedFramesCount.get()
                val fps = (totalDecoded - prevDecoded).toInt().coerceAtLeast(0)
                prevDecoded = totalDecoded
                _stats.value = LiveStreamStats(
                    fps = fps,
                    rxBitrateKbps = rxKbps,
                    avgDecodeTimeUs = decodeUs,
                    fecRecoveredShards = fec,
                    unrecoveredFrames = 0L,
                    decoderName = videoDecoder.activeCodecName,
                )
            }
        }
    }

    override fun close() {
        if (!running.compareAndSet(true, false)) return
        runCatching { socket.close() }
        runCatching { rxThread.join(400) }
        runCatching { telemetryThread.join(400) }
    }
}
