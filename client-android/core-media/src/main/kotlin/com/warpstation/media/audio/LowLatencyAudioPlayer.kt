package com.warpstation.media.audio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Process
import android.util.Log
import com.warpstation.proto.udp.EmittedAudioFrame
import java.io.Closeable
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Low-latency `AudioTrack` (`PERFORMANCE_MODE_LOW_LATENCY`, `USAGE_GAME`, 48 kHz stereo)
 * fed by Android's `"audio/opus"` `MediaCodec` decoder with RFC 7845 `OpusHead` CSD (`docs/PLAN.md §5.2`).
 */
class LowLatencyAudioPlayer(context: Context? = null) : Closeable {
    private val running = AtomicBoolean(true)
    private val queue = ArrayBlockingQueue<EmittedAudioFrame>(12)

    private val audioManager: AudioManager? =
        context?.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
    private var focusRequest: AudioFocusRequest? = null
    private val audioTrack: AudioTrack
    private var opusCodec: MediaCodec? = null
    private val worker: Thread

    init {
        val attrs = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_GAME)
            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
            .build()
        val minBuf = AudioTrack.getMinBufferSize(
            SAMPLE_RATE,
            AudioFormat.CHANNEL_OUT_STEREO,
            AudioFormat.ENCODING_PCM_16BIT,
        ).coerceAtLeast(FRAME_BYTES_10MS * 4)

        audioTrack = AudioTrack.Builder()
            .setAudioAttributes(attrs)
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

        requestAudioFocus(attrs)
        opusCodec = runCatching { createOpusMediaCodec() }
            .onFailure { Log.w("WarpAudioOut", "Opus MediaCodec unavailable: ${it.javaClass.simpleName}") }
            .getOrNull()
        if (audioTrack.state == AudioTrack.STATE_INITIALIZED) {
            runCatching { audioTrack.play() }
        }

        worker = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
            runLoop()
        }, "WarpAudioOut").apply { start() }
    }

    fun submitOpusFrame(frame: EmittedAudioFrame) {
        if (!running.get() || opusCodec == null) return
        if (!queue.offer(frame)) {
            queue.poll() // Keep audio latency bounded (~120ms worst-case)
            queue.offer(frame)
        }
    }

    private fun runLoop() {
        val codec = opusCodec ?: return
        val outInfo = MediaCodec.BufferInfo()
        while (running.get()) {
            val frame = try {
                queue.poll(10L, java.util.concurrent.TimeUnit.MILLISECONDS)
            } catch (_: InterruptedException) {
                break
            } ?: continue

            val inIdx = runCatching { codec.dequeueInputBuffer(5_000L) }.getOrDefault(-1)
            if (inIdx >= 0) {
                val buf = runCatching { codec.getInputBuffer(inIdx) }.getOrNull()
                if (buf != null && frame.opusBytes.size <= buf.capacity()) {
                    buf.clear()
                    buf.put(frame.opusBytes)
                    runCatching {
                        codec.queueInputBuffer(inIdx, 0, frame.opusBytes.size, frame.frameSeq * 10_000L, 0)
                    }
                } else if (buf != null) {
                    runCatching {
                        codec.queueInputBuffer(inIdx, 0, 0, frame.frameSeq * 10_000L, 0)
                    }
                }
            }

            while (running.get()) {
                val outIdx = runCatching { codec.dequeueOutputBuffer(outInfo, 0L) }
                    .onFailure { Log.w("WarpAudioOut", "Audio dequeue error: ${it.javaClass.simpleName}") }
                    .getOrDefault(-1)
                if (outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) continue
                if (outIdx < 0) break
                val outBuf = runCatching { codec.getOutputBuffer(outIdx) }.getOrNull()
                if (outBuf != null && outInfo.size > 0 && audioTrack.state == AudioTrack.STATE_INITIALIZED) {
                    val pcm = ByteArray(outInfo.size)
                    outBuf.position(outInfo.offset)
                    outBuf.get(pcm)
                    runCatching {
                        audioTrack.write(pcm, 0, pcm.size, AudioTrack.WRITE_NON_BLOCKING)
                    }
                }
                runCatching { codec.releaseOutputBuffer(outIdx, false) }
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun requestAudioFocus(attrs: AudioAttributes) {
        val mgr = audioManager ?: return
        runCatching {
            val req = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(attrs)
                .setOnAudioFocusChangeListener { }
                .build()
            focusRequest = req
            mgr.requestAudioFocus(req)
        }
    }

    override fun close() {
        if (!running.compareAndSet(true, false)) return
        runCatching { worker.interrupt() }
        runCatching { worker.join(500) }
        runCatching { opusCodec?.stop() }
        runCatching { opusCodec?.release() }
        if (audioTrack.state == AudioTrack.STATE_INITIALIZED) {
            runCatching { audioTrack.stop() }
        }
        runCatching { audioTrack.release() }
        focusRequest?.let { req ->
            runCatching { audioManager?.abandonAudioFocusRequest(req) }
        }
        focusRequest = null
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
