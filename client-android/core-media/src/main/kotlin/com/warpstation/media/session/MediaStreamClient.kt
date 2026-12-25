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
import com.warpstation.proto.udp.PacketFlags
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
    val rttUs: Long = 0L,
    val fecRecoveredShards: Long = 0L,
    val unrecoveredFrames: Long = 0L,
    val droppedStaleFrames: Long = 0L,
    val decoderName: String = "",
)

/**
 * Coordinates the encrypted UDP AEAD client loop (`HOST_TO_CLIENT` video/audio + `CLIENT_TO_HOST` input/telemetry).
 */
class MediaStreamClient(
    hostAddress: String,
    private val udpPort: Int,
    private val sessionId: Long,
    aeadKey: ByteArray,
    private val videoDecoder: LowLatencyVideoDecoder,
    private val audioPlayer: LowLatencyAudioPlayer,
    private val rttUsProvider: () -> Long = { 0L },
) : Closeable {
    private val aeadKey: ByteArray = aeadKey.copyOf()
    private val hostInet = InetAddress.getByName(hostAddress)
    private val socket = DatagramSocket().apply {
        soTimeout = 100
        receiveBufferSize = 2 * 1024 * 1024
    }
    private val running = AtomicBoolean(true)
    private var txSeq = 1L
    private val inputSeq = AtomicLong(1L)
    private val rxBytesWindow = AtomicLong(0L)
    private val fecRecoveredWindow = AtomicLong(0L)
    private val unrecoveredWindow = AtomicLong(0L)
    private val txLock = Any()

    private val _stats = MutableStateFlow(LiveStreamStats())
    val stats: StateFlow<LiveStreamStats> = _stats.asStateFlow()

    private val _pointerState = MutableStateFlow<PointerUpdate?>(null)
    val pointerState: StateFlow<PointerUpdate?> = _pointerState.asStateFlow()

    @Volatile
    private var lastShapeId: Long = 0L

    /** Injects a reliable cursor bitmap received over the TLS control channel. */
    fun updatePointerShape(
        shapeId: Long,
        width: Int,
        height: Int,
        hotspotX: Int,
        hotspotY: Int,
        bgraPixels: ByteArray,
    ) {
        if (width !in 1..128 || height !in 1..128 || bgraPixels.size != width * height * 4) return
        lastShapeId = shapeId
        val cur = _pointerState.value
        _pointerState.value = PointerUpdate(
            visible = cur?.visible ?: true,
            x = cur?.x ?: 0,
            y = cur?.y ?: 0,
            hotspotX = hotspotX,
            hotspotY = hotspotY,
            shapeId = shapeId,
            width = width,
            height = height,
            bgraPixels = bgraPixels,
        )
    }

    private val rxThread = Thread({
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_DISPLAY)
        // Send initial authenticated no-op packet on worker thread so Host learns client NAT endpoint.
        sendInputEvent(InputEventKind.MouseMove(0, 0, 0, 0, isAbsolute = false))
        receiveLoop()
    }, "WarpUdpMediaRx").apply { start() }

    private val telemetryThread = Thread({
        telemetryLoop()
    }, "WarpUdpTelemetryTx").apply { start() }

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
        synchronized(txLock) {
            if (!running.get()) return
            val seq = txSeq++
            val header = UdpHeader(
                packetType = type,
                flags = 0,
                sessionId = sessionId,
                packetSeq = seq,
            )
            val datagram = UdpAeadTransport.sealPacket(aeadKey, PacketDirection.CLIENT_TO_HOST, header, payload)
            runCatching {
                socket.send(DatagramPacket(datagram, datagram.size, hostInet, udpPort))
            }
        }
    }

    private fun receiveLoop() {
        val buf = ByteArray(65535)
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
                        val evicted = videoReassembler.drainUnrecoveredFrames()
                        if (evicted > 0L) {
                            unrecoveredWindow.addAndGet(evicted)
                        }
                        if (assembled != null) {
                            if (assembled.fecRecoveredShards > 0) {
                                fecRecoveredWindow.addAndGet(assembled.fecRecoveredShards.toLong())
                            }
                            val isKeyframe = (hdr.flags and PacketFlags.KEYFRAME) != 0
                            videoDecoder.submitFrame(assembled, isKeyframe = isKeyframe)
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
                        val prev = _pointerState.value
                        val merged = if (ptr.bgraPixels.isEmpty() && prev != null && prev.bgraPixels.isNotEmpty() && (ptr.shapeId == 0L || ptr.shapeId == lastShapeId)) {
                            ptr.copy(
                                shapeId = prev.shapeId,
                                width = prev.width,
                                height = prev.height,
                                hotspotX = prev.hotspotX,
                                hotspotY = prev.hotspotY,
                                bgraPixels = prev.bgraPixels,
                            )
                        } else {
                            ptr
                        }
                        _pointerState.value = merged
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
        var secBytes = 0L
        var secFec = 0L
        var secUnrecovered = 0L
        var emaDecodeUs = 0L
        while (running.get()) {
            try {
                Thread.sleep(200)
            } catch (_: InterruptedException) {
                break
            }
            if (!running.get()) break
            ticks += 1

            val fec = fecRecoveredWindow.getAndSet(0L)
            val unrec = unrecoveredWindow.getAndSet(0L)
            val bytes = rxBytesWindow.getAndSet(0L)
            val rxKbps = (bytes * 8L * 5L) / 1000L // 200ms window -> kbps
            val rawDecodeUs = videoDecoder.lastDecodeTimeUs.get()
            if (rawDecodeUs > 0L) {
                emaDecodeUs = if (emaDecodeUs == 0L) rawDecodeUs else ((emaDecodeUs * 3L) + rawDecodeUs) / 4L
            }
            val decodeUs = emaDecodeUs
            val qDepth = videoDecoder.currentQueueDepth()
            val rttUs = rttUsProvider().coerceAtLeast(0L)

            secBytes += bytes
            secFec += fec
            secUnrecovered += unrec

            sendAead(
                PacketType.TELEMETRY_FEEDBACK,
                TelemetryFeedback(
                    intervalMs = 200,
                    fecRecoveredShards = fec,
                    unrecoveredFrames = unrec,
                    decodeQueueDepth = qDepth,
                    avgDecodeTimeUs = decodeUs,
                    rttUs = rttUs,
                    rxBitrateKbps = rxKbps,
                ).encode(),
            )

            if (ticks % 5 == 0) {
                val totalDecoded = videoDecoder.decodedFramesCount.get()
                val fps = (totalDecoded - prevDecoded).toInt().coerceAtLeast(0)
                prevDecoded = totalDecoded
                val avgSecKbps = (secBytes * 8L) / 1000L
                _stats.value = LiveStreamStats(
                    fps = fps,
                    rxBitrateKbps = avgSecKbps,
                    avgDecodeTimeUs = decodeUs,
                    rttUs = rttUs,
                    fecRecoveredShards = secFec,
                    unrecoveredFrames = secUnrecovered,
                    droppedStaleFrames = videoDecoder.droppedStaleFramesCount.get(),
                    decoderName = videoDecoder.activeCodecName,
                )
                secBytes = 0L
                secFec = 0L
                secUnrecovered = 0L
            }
        }
    }

    override fun close() {
        if (!running.compareAndSet(true, false)) return
        runCatching { socket.close() }
        runCatching { telemetryThread.interrupt() }
        runCatching { rxThread.join(400) }
        runCatching { telemetryThread.join(400) }
        synchronized(txLock) {
            aeadKey.fill(0)
        }
    }
}
