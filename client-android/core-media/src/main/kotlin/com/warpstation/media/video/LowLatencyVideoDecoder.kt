package com.warpstation.media.video

import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.view.Choreographer
import android.view.Surface
import com.warpstation.proto.fec.ReassembledVideoFrame
import com.warpstation.proto.tls.VideoCodec
import java.io.Closeable
import java.util.concurrent.ConcurrentLinkedDeque
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong

/**
 * Asynchronous `MediaCodec` hardware video decoder rendering directly to `SurfaceView`'s `Surface`.
 * Implements 2-mode frame pacing (`IMMEDIATE` / `BALANCED`) and `500ms` stall fallback (`PLAN.md §8.3`).
 */
class LowLatencyVideoDecoder(
    private val surface: Surface,
    private val width: Int,
    private val height: Int,
    private val targetFps: Int,
    initialCodec: VideoCodec,
    hdr10: Boolean,
    @Volatile var pacingMode: FramePacingMode = FramePacingMode.IMMEDIATE,
    private val onRequestIdr: () -> Unit = {},
) : Closeable {
    private val ladder = HardwareDecoderSelector.buildFallbackLadder(initialCodec, hdr10)
    private var ladderIdx = 0

    private val codecThread = HandlerThread("WarpVideoCodec", Process.THREAD_PRIORITY_URGENT_DISPLAY).apply {
        start()
    }
    private val handler = Handler(codecThread.looper)

    private var mediaCodec: MediaCodec? = null
    private val pendingFrames = ConcurrentLinkedQueue<ReassembledVideoFrame>()
    private val availableInputIndices = ConcurrentLinkedQueue<Int>()
    private val pendingOutputBuffers = ConcurrentLinkedDeque<PendingOutput>()

    private val running = AtomicBoolean(true)
    private val firstInputAtNs = AtomicLong(0L)
    private val firstOutputRendered = AtomicBoolean(false)

    val lastDecodeTimeUs = AtomicLong(0L)
    val decodedFramesCount = AtomicLong(0L)
    val droppedStaleFramesCount = AtomicLong(0L)

    @Volatile
    var activeCodecName: String = "initializing"
        private set

    private data class PendingOutput(
        val index: Int,
        val presentationTimeUs: Long,
        val submittedAtNs: Long,
    )

    private val vsyncCallback = object : Choreographer.FrameCallback {
        override fun doFrame(frameTimeNanos: Long) {
            if (!running.get()) return
            if (pacingMode == FramePacingMode.BALANCED) {
                renderNextBalanced(frameTimeNanos)
            }
            Choreographer.getInstance().postFrameCallback(this)
        }
    }

    init {
        handler.post {
            startCodecAtCurrentStep()
            Choreographer.getInstance().postFrameCallback(vsyncCallback)
        }
    }

    fun submitFrame(frame: ReassembledVideoFrame) {
        if (!running.get()) return
        if (pendingFrames.size >= 8) {
            pendingFrames.poll() // Avoid unbounded queue latency snowball
        }
        pendingFrames.offer(frame)
        firstInputAtNs.compareAndSet(0L, System.nanoTime())
        handler.post {
            drainInputs()
            checkStallWatchdog()
        }
    }

    fun currentQueueDepth(): Int = pendingFrames.size + pendingOutputBuffers.size

    private fun startCodecAtCurrentStep() {
        releaseCodecOnly()
        val profile = ladder[ladderIdx.coerceIn(0, ladder.lastIndex)]
        val mime = HardwareDecoderSelector.mimeTypeFor(profile.codec)
        val candidate = HardwareDecoderSelector.findBestHardwareDecoder(mime)
        val format = HardwareDecoderSelector.configureVideoFormat(profile, width, height, targetFps, candidate)

        val codec = runCatching {
            if (candidate != null) {
                MediaCodec.createByCodecName(candidate.name)
            } else {
                MediaCodec.createDecoderByType(mime)
            }
        }.getOrElse {
            MediaCodec.createDecoderByType(mime)
        }

        activeCodecName = "${candidate?.name ?: mime} (ll=${profile.preferLowLatency})"
        firstInputAtNs.set(0L)
        firstOutputRendered.set(false)

        codec.setCallback(
            object : MediaCodec.Callback() {
                override fun onInputBufferAvailable(mc: MediaCodec, index: Int) {
                    if (!running.get() || mc !== mediaCodec) return
                    availableInputIndices.offer(index)
                    drainInputs()
                }

                override fun onOutputBufferAvailable(
                    mc: MediaCodec,
                    index: Int,
                    info: MediaCodec.BufferInfo,
                ) {
                    if (!running.get() || mc !== mediaCodec) return
                    firstOutputRendered.set(true)
                    decodedFramesCount.incrementAndGet()
                    val nowNs = System.nanoTime()
                    if (info.presentationTimeUs > 0L) {
                        lastDecodeTimeUs.set(((nowNs / 1000L) - info.presentationTimeUs).coerceIn(100L, 50_000L))
                    }

                    if (pacingMode == FramePacingMode.IMMEDIATE) {
                        // Drop stale queued frames immediately if >= 1 prior frame still waits (`Zero-Snowball`).
                        while (pendingOutputBuffers.size >= 1) {
                            val stale = pendingOutputBuffers.pollFirst() ?: break
                            runCatching { mc.releaseOutputBuffer(stale.index, false) }
                            droppedStaleFramesCount.incrementAndGet()
                        }
                        runCatching { mc.releaseOutputBuffer(index, true) }
                    } else {
                        pendingOutputBuffers.offerLast(PendingOutput(index, info.presentationTimeUs, nowNs))
                    }
                }

                override fun onError(mc: MediaCodec, e: MediaCodec.CodecException) {
                    if (!running.get() || mc !== mediaCodec) return
                    stepDownDecoderAndRequestIdr()
                }

                override fun onOutputFormatChanged(mc: MediaCodec, format: MediaFormat) = Unit
            },
            handler,
        )

        codec.configure(format, surface, null, 0)
        codec.start()
        mediaCodec = codec
    }

    private fun drainInputs() {
        val codec = mediaCodec ?: return
        while (true) {
            val frame = pendingFrames.peek() ?: break
            val inputIdx = availableInputIndices.poll() ?: break
            pendingFrames.poll()

            val buf = runCatching { codec.getInputBuffer(inputIdx) }.getOrNull() ?: continue
            buf.clear()
            val len = frame.frameBytes.size.coerceAtMost(buf.capacity())
            buf.put(frame.frameBytes, 0, len)
            val ptsUs = System.nanoTime() / 1000L
            runCatching {
                codec.queueInputBuffer(inputIdx, 0, len, ptsUs, 0)
            }.onFailure {
                stepDownDecoderAndRequestIdr()
            }
        }
    }

    private fun renderNextBalanced(vsyncNs: Long) {
        val codec = mediaCodec ?: return
        // If backlog > 2 frames in Balanced mode, drop oldest to stay within 1 VSYNC.
        while (pendingOutputBuffers.size > 2) {
            val stale = pendingOutputBuffers.pollFirst() ?: break
            runCatching { codec.releaseOutputBuffer(stale.index, false) }
            droppedStaleFramesCount.incrementAndGet()
        }
        val next = pendingOutputBuffers.pollFirst() ?: return
        val intervalNs = (1_000_000_000L / targetFps.coerceAtLeast(30))
        val targetRenderNs = vsyncNs + intervalNs
        runCatching {
            codec.releaseOutputBuffer(next.index, targetRenderNs)
        }
    }

    private fun checkStallWatchdog() {
        val started = firstInputAtNs.get()
        if (started == 0L || firstOutputRendered.get()) return
        val elapsedMs = (System.nanoTime() - started) / 1_000_000L
        if (elapsedMs >= 500L) {
            stepDownDecoderAndRequestIdr()
        }
    }

    private fun stepDownDecoderAndRequestIdr() {
        if (ladderIdx + 1 < ladder.size) {
            ladderIdx += 1
        }
        availableInputIndices.clear()
        pendingOutputBuffers.clear()
        runCatching { startCodecAtCurrentStep() }
        onRequestIdr()
    }

    private fun releaseCodecOnly() {
        val old = mediaCodec
        mediaCodec = null
        if (old != null) {
            runCatching { old.stop() }
            runCatching { old.release() }
        }
        availableInputIndices.clear()
        pendingOutputBuffers.clear()
    }

    override fun close() {
        if (!running.compareAndSet(true, false)) return
        handler.post {
            runCatching { Choreographer.getInstance().removeFrameCallback(vsyncCallback) }
            releaseCodecOnly()
            codecThread.quitSafely()
        }
        runCatching { codecThread.join(1000) }
    }
}
