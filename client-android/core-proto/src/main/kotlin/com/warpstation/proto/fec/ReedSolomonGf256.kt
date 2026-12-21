package com.warpstation.proto.fec

import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

/**
 * GF(2^8) finite field + Vandermonde Reed-Solomon erasure codec matching Rust `reed-solomon-erasure 6.0`
 * byte-for-byte (primitive polynomial `x^8 + x^4 + x^3 + x^2 + 1`, `0x1D`).
 */
object Gf256 {
    private const val POLYNOMIAL: Int = 0x1D
    private val logTable = IntArray(256)
    private val expTable = IntArray(510)

    init {
        var b = 1
        for (log in 0 until 255) {
            logTable[b] = log
            b = b shl 1
            if (b >= 256) {
                b = (b - 256) xor POLYNOMIAL
            }
        }
        for (i in 1 until 256) {
            val log = logTable[i]
            expTable[log] = i
            expTable[log + 255] = i
        }
    }

    fun add(a: Int, b: Int): Int = (a xor b) and 0xFF

    fun mul(a: Int, b: Int): Int {
        if (a == 0 || b == 0) return 0
        return expTable[logTable[a and 0xFF] + logTable[b and 0xFF]]
    }

    fun div(a: Int, b: Int): Int {
        require(b != 0) { "GF(2^8) division by zero" }
        if (a == 0) return 0
        var diff = logTable[a and 0xFF] - logTable[b and 0xFF]
        if (diff < 0) diff += 255
        return expTable[diff]
    }

    fun exp(a: Int, n: Int): Int {
        if (n == 0) return 1
        if (a == 0) return 0
        var logRes = logTable[a and 0xFF] * n
        while (logRes >= 255) {
            logRes -= 255
        }
        return expTable[logRes]
    }
}

internal class GfMatrix(val rows: Int, val cols: Int) {
    private val data = IntArray(rows * cols)

    fun get(r: Int, c: Int): Int = data[r * cols + c]

    fun set(r: Int, c: Int, v: Int) {
        data[r * cols + c] = v and 0xFF
    }

    fun multiply(rhs: GfMatrix): GfMatrix {
        require(cols == rhs.rows)
        val out = GfMatrix(rows, rhs.cols)
        for (r in 0 until rows) {
            for (c in 0 until rhs.cols) {
                var acc = 0
                for (k in 0 until cols) {
                    acc = Gf256.add(acc, Gf256.mul(get(r, k), rhs.get(k, c)))
                }
                out.set(r, c, acc)
            }
        }
        return out
    }

    fun invert(): GfMatrix {
        require(rows == cols)
        val work = GfMatrix(rows, cols * 2)
        for (r in 0 until rows) {
            for (c in 0 until cols) {
                work.set(r, c, get(r, c))
            }
            work.set(r, cols + r, 1)
        }

        for (r in 0 until rows) {
            if (work.get(r, r) == 0) {
                for (rBelow in r + 1 until rows) {
                    if (work.get(rBelow, r) != 0) {
                        for (c in 0 until work.cols) {
                            val tmp = work.get(r, c)
                            work.set(r, c, work.get(rBelow, c))
                            work.set(rBelow, c, tmp)
                        }
                        break
                    }
                }
            }
            check(work.get(r, r) != 0) { "Singular GF(2^8) matrix" }
            if (work.get(r, r) != 1) {
                val scale = Gf256.div(1, work.get(r, r))
                for (c in 0 until work.cols) {
                    work.set(r, c, Gf256.mul(scale, work.get(r, c)))
                }
            }
            for (rBelow in r + 1 until rows) {
                val scale = work.get(rBelow, r)
                if (scale != 0) {
                    for (c in 0 until work.cols) {
                        val updated = Gf256.add(work.get(rBelow, c), Gf256.mul(scale, work.get(r, c)))
                        work.set(rBelow, c, updated)
                    }
                }
            }
        }

        for (d in 0 until rows) {
            for (rAbove in 0 until d) {
                val scale = work.get(rAbove, d)
                if (scale != 0) {
                    for (c in 0 until work.cols) {
                        val updated = Gf256.add(work.get(rAbove, c), Gf256.mul(scale, work.get(d, c)))
                        work.set(rAbove, c, updated)
                    }
                }
            }
        }

        val inv = GfMatrix(rows, cols)
        for (r in 0 until rows) {
            for (c in 0 until cols) {
                inv.set(r, c, work.get(r, cols + c))
            }
        }
        return inv
    }

    companion object {
        fun vandermonde(rows: Int, cols: Int): GfMatrix {
            val m = GfMatrix(rows, cols)
            for (r in 0 until rows) {
                for (c in 0 until cols) {
                    m.set(r, c, Gf256.exp(r, c))
                }
            }
            return m
        }
    }
}

class ReedSolomonGf256(
    val dataShardCount: Int,
    val parityShardCount: Int,
) {
    val totalShardCount: Int = dataShardCount + parityShardCount
    private val matrix: GfMatrix

    init {
        require(dataShardCount >= 1) { "dataShardCount must be >= 1" }
        require(parityShardCount >= 1) { "parityShardCount must be >= 1" }
        require(totalShardCount <= 255) { "totalShardCount exceeds GF(2^8) limit 255" }

        val vandermonde = GfMatrix.vandermonde(totalShardCount, dataShardCount)
        val top = GfMatrix(dataShardCount, dataShardCount)
        for (r in 0 until dataShardCount) {
            for (c in 0 until dataShardCount) {
                top.set(r, c, vandermonde.get(r, c))
            }
        }
        matrix = vandermonde.multiply(top.invert())
    }

    fun encode(shards: Array<ByteArray>) {
        require(shards.size == totalShardCount) { "Expected $totalShardCount shards" }
        val shardLen = shards[0].size
        require(shards.all { it.size == shardLen }) { "All shards must have equal size" }

        for (p in 0 until parityShardCount) {
            val parityRow = dataShardCount + p
            val out = shards[parityRow]
            out.fill(0)
            for (c in 0 until dataShardCount) {
                val coeff = matrix.get(parityRow, c)
                if (coeff == 0) continue
                val src = shards[c]
                for (i in 0 until shardLen) {
                    out[i] = Gf256.add(out[i].toInt(), Gf256.mul(coeff, src[i].toInt())).toByte()
                }
            }
        }
    }

    fun reconstructData(shards: Array<ByteArray?>): Int {
        require(shards.size == totalShardCount) { "Expected $totalShardCount shard slots" }
        val presentIndices = ArrayList<Int>(dataShardCount)
        var shardLen = -1
        for (i in 0 until totalShardCount) {
            val s = shards[i]
            if (s != null) {
                if (shardLen == -1) shardLen = s.size else require(s.size == shardLen)
                if (presentIndices.size < dataShardCount) {
                    presentIndices.add(i)
                }
            }
        }
        require(presentIndices.size == dataShardCount && shardLen >= 0) {
            "Too few shards present for reconstruction"
        }

        val missingData = (0 until dataShardCount).filter { shards[it] == null }
        if (missingData.isEmpty()) return 0

        val sub = GfMatrix(dataShardCount, dataShardCount)
        for (r in 0 until dataShardCount) {
            val srcRow = presentIndices[r]
            for (c in 0 until dataShardCount) {
                sub.set(r, c, matrix.get(srcRow, c))
            }
        }
        val decodeMatrix = sub.invert()

        for (missingIdx in missingData) {
            val recovered = ByteArray(shardLen)
            for (c in 0 until dataShardCount) {
                val coeff = decodeMatrix.get(missingIdx, c)
                if (coeff == 0) continue
                val src = shards[presentIndices[c]]!!
                for (i in 0 until shardLen) {
                    recovered[i] =
                        Gf256.add(recovered[i].toInt(), Gf256.mul(coeff, src[i].toInt())).toByte()
                }
            }
            shards[missingIdx] = recovered
        }
        return missingData.size
    }

    companion object {
        private val codecCache = ConcurrentHashMap<Int, ReedSolomonGf256>()

        fun cached(dataShardCount: Int, parityShardCount: Int): ReedSolomonGf256 {
            val key = (dataShardCount shl 8) or parityShardCount
            return codecCache.getOrPut(key) { ReedSolomonGf256(dataShardCount, parityShardCount) }
        }
    }
}

data class VideoShardHeader(
    val frameId: Long,
    val shardIndex: Int,
    val dataShards: Int,
    val parityShards: Int,
    val shardPayloadLen: Int,
    val frameByteLen: Int,
    val captureTimestampUs: Long,
) {
    companion object {
        const val HEADER_LEN: Int = 24

        fun fromBytes(bytes: ByteArray): VideoShardHeader {
            require(bytes.size >= HEADER_LEN) { "Short video shard header: ${bytes.size}" }
            val buf = ByteBuffer.wrap(bytes, 0, HEADER_LEN).order(ByteOrder.BIG_ENDIAN)
            return VideoShardHeader(
                frameId = buf.getInt().toLong() and 0xFFFF_FFFFL,
                shardIndex = buf.getShort().toInt() and 0xFFFF,
                dataShards = buf.getShort().toInt() and 0xFFFF,
                parityShards = buf.getShort().toInt() and 0xFFFF,
                shardPayloadLen = buf.getShort().toInt() and 0xFFFF,
                frameByteLen = buf.getInt(),
                captureTimestampUs = buf.getLong(),
            )
        }
    }
}

data class EncodedVideoShard(
    val header: VideoShardHeader,
    val shardBytes: ByteArray,
) {
    companion object {
        fun fromPlaintextPayload(payload: ByteArray): EncodedVideoShard {
            val header = VideoShardHeader.fromBytes(payload)
            val expectedLen = VideoShardHeader.HEADER_LEN + header.shardPayloadLen
            require(payload.size == expectedLen) {
                "Shard payload length mismatch: expected $expectedLen, got ${payload.size}"
            }
            return EncodedVideoShard(
                header = header,
                shardBytes = payload.copyOfRange(VideoShardHeader.HEADER_LEN, payload.size),
            )
        }
    }
}

data class ReassembledVideoFrame(
    val frameId: Long,
    val captureTimestampUs: Long,
    val frameBytes: ByteArray,
    val fecRecoveredShards: Int,
)

class VideoFrameReassembler(
    private val maxInFlightFrames: Int = 16,
    private val maxCompletedHistory: Int = 64,
) {
    private class FrameState(
        val dataShards: Int,
        val parityShards: Int,
        val shardLen: Int,
        val frameByteLen: Int,
        val captureTimestampUs: Long,
    ) {
        val shards = arrayOfNulls<ByteArray>(dataShards + parityShards)
        var receivedCount: Int = 0
        var receivedDataCount: Int = 0
        var completed: Boolean = false
    }

    private val inFlight = LinkedHashMap<Long, FrameState>()
    private val completedFrameIds = LinkedHashSet<Long>()
    private val unrecoveredCounter = AtomicLong(0L)

    val unrecoveredFramesCount: Long
        get() = unrecoveredCounter.get()

    fun drainUnrecoveredFrames(): Long = unrecoveredCounter.getAndSet(0L)

    fun pushShard(shard: EncodedVideoShard): ReassembledVideoFrame? {
        val h = shard.header
        val total = h.dataShards + h.parityShards
        require(
            h.dataShards > 0 &&
                h.parityShards > 0 &&
                total <= 255 &&
                h.shardIndex in 0 until total &&
                h.shardPayloadLen > 0,
        ) {
            "Invalid shard geometry"
        }
        val maxFrameBytes = h.dataShards.toLong() * h.shardPayloadLen.toLong()
        require(h.frameByteLen >= 0 && h.frameByteLen.toLong() <= maxFrameBytes) {
            "Invalid frameByteLen: ${h.frameByteLen} > $maxFrameBytes"
        }

        if (completedFrameIds.contains(h.frameId)) return null

        if (!inFlight.containsKey(h.frameId) && inFlight.size >= maxInFlightFrames) {
            val oldestKey = inFlight.keys.firstOrNull()
            if (oldestKey != null) {
                val evicted = inFlight.remove(oldestKey)
                if (evicted != null && !evicted.completed) {
                    unrecoveredCounter.incrementAndGet()
                }
            }
        }

        val state = inFlight.getOrPut(h.frameId) {
            FrameState(
                dataShards = h.dataShards,
                parityShards = h.parityShards,
                shardLen = h.shardPayloadLen,
                frameByteLen = h.frameByteLen,
                captureTimestampUs = h.captureTimestampUs,
            )
        }

        if (state.completed) return null
        if (state.dataShards != h.dataShards ||
            state.parityShards != h.parityShards ||
            state.shardLen != h.shardPayloadLen ||
            state.frameByteLen != h.frameByteLen
        ) {
            return null
        }

        if (state.shards[h.shardIndex] == null) {
            state.shards[h.shardIndex] = shard.shardBytes
            state.receivedCount += 1
            if (h.shardIndex < state.dataShards) {
                state.receivedDataCount += 1
            }
        }
        if (state.receivedCount < state.dataShards) return null

        val recoveredCount = if (state.receivedDataCount == state.dataShards) {
            0
        } else {
            val rs = ReedSolomonGf256.cached(state.dataShards, state.parityShards)
            rs.reconstructData(state.shards)
        }

        val raw = ByteArray(state.dataShards * state.shardLen)
        for (i in 0 until state.dataShards) {
            System.arraycopy(state.shards[i]!!, 0, raw, i * state.shardLen, state.shardLen)
        }
        state.completed = true
        inFlight.remove(h.frameId)
        recordCompleted(h.frameId)

        return ReassembledVideoFrame(
            frameId = h.frameId,
            captureTimestampUs = state.captureTimestampUs,
            frameBytes = raw.copyOfRange(0, state.frameByteLen),
            fecRecoveredShards = recoveredCount,
        )
    }

    private fun recordCompleted(frameId: Long) {
        completedFrameIds.add(frameId)
        while (completedFrameIds.size > maxCompletedHistory) {
            val it = completedFrameIds.iterator()
            if (it.hasNext()) {
                it.next()
                it.remove()
            } else {
                break
            }
        }
    }
}
