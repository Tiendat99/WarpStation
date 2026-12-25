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
 * Implements 2-mode frame pacing (`IMMEDIATE` / `BALANCED`) and `500ms` stall fallback (`docs/PLAN.md §8.3`).
 */
class LowLatencyVideoDecoder(
    @Volatile private var surface: Surface,
    private val width: Int,
    private val height: Int,
    private val targetFps: Int,
    initialCodec: VideoCodec,
    hdr10: Boolean,
    initialPacingMode: FramePacingMode = FramePacingMode.IMMEDIATE,
    private val onRequestIdr: () -> Unit = {},
) : Closeable {
    private val ladder = HardwareDecoderSelector.buildFallbackLadder(initialCodec, hdr10)
    private var ladderIdx = 0
    private var lastStepRetries = 0
    private val failedCodecNames = LinkedHashSet<String>()
    private var currentCodecRawName: String? = null

    @Volatile
    var pacingMode: FramePacingMode = initialPacingMode
        set(value) {
            val prev = field
            field = value
            if (prev != value && value == FramePacingMode.BALANCED && running.get()) {
                handler.post { scheduleChoreographerIfNeeded() }
            }
        }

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
    private val lastOutputAtNs = AtomicLong(0L)
    private val lastInputAtNs = AtomicLong(0L)
    private val firstOutputRendered = AtomicBoolean(false)
    private val waitingForKeyframe = AtomicBoolean(false)
    private val waitingSinceMs = AtomicLong(0L)
    private var choreographerActive = false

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

    private val stallWatchdogRunnable = Runnable {
        if (!running.get()) return@Runnable
        if (!firstOutputRendered.get()) {
            if (firstInputAtNs.get() != 0L) {
                stepDownDecoderAndRequestIdr()
            }
            return@Runnable
        }
        val lastIn = lastInputAtNs.get()
        val lastOut = lastOutputAtNs.get()
        if (lastIn > lastOut) {
            val stalledMs = (System.nanoTime() - lastOut.coerceAtLeast(firstInputAtNs.get())) / 1_000_000L
            if (stalledMs >= MID_STREAM_STALL_TIMEOUT_MS) {
                stepDownDecoderAndRequestIdr()
            }
        }
    }

    /** Rebinds the live `MediaCodec` output surface after Android recreates `SurfaceView` on resume. */
    fun updateOutputSurface(newSurface: Surface) {
        if (!running.get() || !newSurface.isValid) return
        surface = newSurface
        handler.post {
            val codec = mediaCodec ?: return@post
            if (running.get() && newSurface.isValid) {
                runCatching { codec.setOutputSurface(newSurface) }
                    .onFailure { stepDownDecoderAndRequestIdr() }
            }
        }
    }

    private val vsyncCallback = object : Choreographer.FrameCallback {
        override fun doFrame(frameTimeNanos: Long) {
            choreographerActive = false
            if (!running.get()) return
            if (pacingMode == FramePacingMode.BALANCED) {
                renderNextBalanced(frameTimeNanos)
                scheduleChoreographerIfNeeded()
            }
        }
    }

    init {
        handler.post {
            startInitialCodecWithFallback()
            scheduleChoreographerIfNeeded()
        }
    }

    private fun scheduleChoreographerIfNeeded() {
        if (!running.get() || choreographerActive || pacingMode != FramePacingMode.BALANCED) return
        choreographerActive = true
        Choreographer.getInstance().postFrameCallback(vsyncCallback)
    }

    fun submitFrame(frame: ReassembledVideoFrame, isKeyframe: Boolean = false) {
        if (!running.get()) return
        if (waitingForKeyframe.get()) {
            if (isKeyframe) {
                waitingForKeyframe.set(false)
            } else {
                val waitedMs = (System.nanoTime() / 1_000_000L) - waitingSinceMs.get()
                if (waitedMs < 1500L) {
                    droppedStaleFramesCount.incrementAndGet()
                    return
                }
                // Fallback if host never flagged KEYFRAME bit on IDR packets
                waitingForKeyframe.set(false)
            }
        }
        if (pendingFrames.size >= 8) {
            pendingFrames.clear()
            droppedStaleFramesCount.incrementAndGet()
            if (!isKeyframe) {
                waitingForKeyframe.set(true)
                waitingSinceMs.set(System.nanoTime() / 1_000_000L)
                onRequestIdr()
                return
            }
        }
        pendingFrames.offer(frame)
        val nowNs = System.nanoTime()
        lastInputAtNs.set(nowNs)
        if (firstInputAtNs.compareAndSet(0L, nowNs)) {
            handler.postDelayed(stallWatchdogRunnable, STALL_TIMEOUT_MS)
        } else if (firstOutputRendered.get()) {
            handler.removeCallbacks(stallWatchdogRunnable)
            handler.postDelayed(stallWatchdogRunnable, MID_STREAM_STALL_TIMEOUT_MS)
        }
        handler.post {
            drainInputs()
        }
    }

    fun currentQueueDepth(): Int = pendingFrames.size + pendingOutputBuffers.size

    private fun startInitialCodecWithFallback() {
        while (running.get()) {
            val started = runCatching { startCodecAtCurrentStep() }.isSuccess
            if (started) return
            if (ladderIdx + 1 < ladder.size) {
                ladderIdx += 1
            } else {
                activeCodecName = "unavailable"
                onRequestIdr()
                return
            }
        }
    }

    private fun startCodecAtCurrentStep() {
        releaseCodecOnly()
        val profile = ladder[ladderIdx.coerceIn(0, ladder.lastIndex)]
        val mime = HardwareDecoderSelector.mimeTypeFor(profile.codec)
        val candidate = HardwareDecoderSelector.findBestHardwareDecoder(mime, failedCodecNames)
            ?: HardwareDecoderSelector.findBestHardwareDecoder(mime)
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

        val resolvedName = runCatching { codec.name }.getOrNull() ?: candidate?.name ?: mime
        currentCodecRawName = resolvedName
        activeCodecName = "$resolvedName (ll=${profile.preferLowLatency})"
        firstInputAtNs.set(0L)
        lastOutputAtNs.set(0L)
        lastInputAtNs.set(0L)
        firstOutputRendered.set(false)
        handler.removeCallbacks(stallWatchdogRunnable)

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
                    val nowNs = System.nanoTime()
                    lastOutputAtNs.set(nowNs)
                    if (firstOutputRendered.compareAndSet(false, true)) {
                        handler.removeCallbacks(stallWatchdogRunnable)
                        lastStepRetries = 0
                    } else {
                        handler.removeCallbacks(stallWatchdogRunnable)
                    }
                    decodedFramesCount.incrementAndGet()
                    if (info.presentationTimeUs > 0L) {
                        val decodeUs = ((nowNs / 1000L) - info.presentationTimeUs).coerceIn(100L, 500_000L)
                        lastDecodeTimeUs.set(decodeUs)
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
                        scheduleChoreographerIfNeeded()
                    }
                }

                override fun onError(mc: MediaCodec, e: MediaCodec.CodecException) {
                    if (!running.get() || mc !== mediaCodec) return
                    stepDownDecoderAndRequestIdr()
                }

                override fun onOutputFormatChanged(mc: MediaCodec, format: MediaFormat) {
                    val std = runCatching { format.getInteger(MediaFormat.KEY_COLOR_STANDARD) }.getOrNull()
                    val tr = runCatching { format.getInteger(MediaFormat.KEY_COLOR_TRANSFER) }.getOrNull()
                    val rng = runCatching { format.getInteger(MediaFormat.KEY_COLOR_RANGE) }.getOrNull()
                    android.util.Log.i("WarpDecoder", "onOutputFormatChanged codec=$resolvedName std=$std tr=$tr rng=$rng")
                }
            },
            handler,
        )

        codec.configure(format, surface, null, 0)
        codec.start()
        mediaCodec = codec
    }

    private fun drainInputs() {
        val codec = mediaCodec ?: return
        while (running.get()) {
            val frame = pendingFrames.peek() ?: break
            val inputIdx = availableInputIndices.poll() ?: break

            val buf = runCatching { codec.getInputBuffer(inputIdx) }.getOrNull()
            if (buf == null) {
                // Keep frame queued; drop invalid buffer index and stop spinning on this pass
                break
            }
            if (frame.frameBytes.size > buf.capacity()) {
                pendingFrames.poll()
                droppedStaleFramesCount.incrementAndGet()
                availableInputIndices.offer(inputIdx)
                waitingForKeyframe.set(true)
                waitingSinceMs.set(System.nanoTime() / 1_000_000L)
                onRequestIdr()
                continue
            }

            pendingFrames.poll()
            buf.clear()
            buf.put(frame.frameBytes, 0, frame.frameBytes.size)
            val ptsUs = System.nanoTime() / 1000L
            runCatching {
                codec.queueInputBuffer(inputIdx, 0, frame.frameBytes.size, ptsUs, 0)
            }.onFailure {
                stepDownDecoderAndRequestIdr()
                return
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
        runCatching {
            codec.releaseOutputBuffer(next.index, vsyncNs)
        }
    }

    private fun stepDownDecoderAndRequestIdr() {
        handler.removeCallbacks(stallWatchdogRunnable)
        currentCodecRawName?.let { failedCodecNames.add(it) }
        while (running.get()) {
            if (ladderIdx + 1 < ladder.size) {
                ladderIdx += 1
                lastStepRetries = 0
            } else {
                if (lastStepRetries >= MAX_LAST_STEP_RETRIES) {
                    return
                }
                failedCodecNames.clear()
                lastStepRetries += 1
            }
            pendingFrames.clear()
            availableInputIndices.clear()
            pendingOutputBuffers.clear()
            waitingForKeyframe.set(true)
            waitingSinceMs.set(System.nanoTime() / 1_000_000L)
            if (runCatching { startCodecAtCurrentStep() }.isSuccess) {
                onRequestIdr()
                return
            }
        }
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
            handler.removeCallbacks(stallWatchdogRunnable)
            if (choreographerActive) {
                choreographerActive = false
                runCatching { Choreographer.getInstance().removeFrameCallback(vsyncCallback) }
            }
            releaseCodecOnly()
            codecThread.quitSafely()
        }
        runCatching { codecThread.join(1000) }
    }

    companion object {
        private const val STALL_TIMEOUT_MS = 500L
        private const val MID_STREAM_STALL_TIMEOUT_MS = 1800L
        private const val MAX_LAST_STEP_RETRIES = 1
    }
}
