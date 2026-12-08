package com.warpstation.media.audio

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Process
import com.warpstation.proto.udp.EmittedAudioFrame
import java.io.Closeable
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Low-latency `AudioTrack` (`PERFORMANCE_MODE_LOW_LATENCY`, `USAGE_GAME`, 48 kHz stereo)
 * fed by Android's `"audio/opus"` `MediaCodec` decoder with RFC 7845 `OpusHead` CSD (`PLAN.md §5.2`).
 */
class LowLatencyAudioPlayer : Closeable {
    private val running = AtomicBoolean(true)
    private val queue = ConcurrentLinkedQueue<EmittedAudioFrame>()

    private val audioTrack: AudioTrack
    private var opusCodec: MediaCodec? = null
    private val worker: Thread

    init {
        val minBuf = AudioTrack.getMinBufferSize(
            SAMPLE_RATE,
            AudioFormat.CHANNEL_OUT_STEREO,
            AudioFormat.ENCODING_PCM_16BIT,
        ).coerceAtLeast(FRAME_BYTES_10MS * 4)

        audioTrack = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_GAME)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build(),
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(SAMPLE_RATE)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                    .build(),
            )
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
            .setBufferSizeInBytes(minBuf)
            .build()

        opusCodec = runCatching { createOpusMediaCodec() }.getOrNull()
        audioTrack.play()

        worker = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
            runLoop()
        }, "WarpAudioOut").apply { start() }
    }

    fun submitOpusFrame(frame: EmittedAudioFrame) {
        if (!running.get()) return
        if (queue.size >= 12) {
            queue.poll() // Keep audio latency bounded (~120ms worst-case)
        }
        queue.offer(frame)
    }

    private fun runLoop() {
        val outInfo = MediaCodec.BufferInfo()
        while (running.get()) {
            val frame = queue.poll()
            if (frame == null) {
                Thread.sleep(2)
                continue
            }
            val codec = opusCodec ?: continue
            val inIdx = runCatching { codec.dequeueInputBuffer(5_000L) }.getOrDefault(-1)
            if (inIdx >= 0) {
                val buf = codec.getInputBuffer(inIdx)
                if (buf != null) {
                    buf.clear()
                    buf.put(frame.opusBytes)
                    codec.queueInputBuffer(inIdx, 0, frame.opusBytes.size, frame.frameSeq * 10_000L, 0)
                }
            }

            while (running.get()) {
                val outIdx = runCatching { codec.dequeueOutputBuffer(outInfo, 0L) }.getOrDefault(-1)
                if (outIdx < 0) break
                val outBuf = codec.getOutputBuffer(outIdx)
                if (outBuf != null && outInfo.size > 0) {
                    val pcm = ByteArray(outInfo.size)
                    outBuf.position(outInfo.offset)
                    outBuf.get(pcm)
                    audioTrack.write(pcm, 0, pcm.size, AudioTrack.WRITE_NON_BLOCKING)
                }
                codec.releaseOutputBuffer(outIdx, false)
            }
        }
    }

    override fun close() {
        if (!running.compareAndSet(true, false)) return
        runCatching { worker.join(500) }
        runCatching { opusCodec?.stop() }
        runCatching { opusCodec?.release() }
        runCatching { audioTrack.stop() }
        runCatching { audioTrack.release() }
    }

    companion object {
        const val SAMPLE_RATE: Int = 48_000
        const val CHANNELS: Int = 2
        const val FRAME_BYTES_10MS: Int = 480 * CHANNELS * 2

        private fun createOpusMediaCodec(): MediaCodec {
            val codec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS)
            val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, SAMPLE_RATE, CHANNELS)
            // RFC 7845 OpusHead CSD-0 (19 bytes)
            val head = ByteBuffer.allocate(19).order(ByteOrder.LITTLE_ENDIAN)
            head.put("OpusHead".toByteArray(Charsets.US_ASCII))
            head.put(1.toByte()) // version
            head.put(CHANNELS.toByte())
            head.putShort(312.toShort()) // standard pre-skip
            head.putInt(SAMPLE_RATE)
            head.putShort(0) // output gain
            head.put(0.toByte()) // channel mapping 0
            format.setByteBuffer("csd-0", ByteBuffer.wrap(head.array()))

            val ns = ByteBuffer.allocate(8).order(ByteOrder.nativeOrder()).putLong(6_500_000L).apply { flip() }
            val nsZero = ByteBuffer.allocate(8).order(ByteOrder.nativeOrder()).putLong(0L).apply { flip() }
            format.setByteBuffer("csd-1", ns)
            format.setByteBuffer("csd-2", nsZero)

            codec.configure(format, null, null, 0)
            codec.start()
            return codec
        }
    }
}
