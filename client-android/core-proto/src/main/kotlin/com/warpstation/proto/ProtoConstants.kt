package com.warpstation.proto

/**
 * Shared protocol constants and byte/hex helpers matching Rust `warp-proto`.
 */
object ProtoConstants {
    const val PROTOCOL_VERSION: Int = 1
    const val DEFAULT_CONTROL_PORT: Int = 48100
    const val DEFAULT_MEDIA_PORT: Int = 48101
    const val DEFAULT_DISCOVERY_PORT: Int = 48102
    const val WOL_PORT: Int = 9
    const val MAX_CONTROL_FRAME_BYTES: Int = 4 * 1024 * 1024
    const val DEFAULT_MAX_SHARD_BYTES: Int = 1152
}

object HexCodec {
    private val HEX_LOWER = "0123456789abcdef".toCharArray()

    fun encodeLower(bytes: ByteArray): String {
        val out = CharArray(bytes.size * 2)
        for (i in bytes.indices) {
            val v = bytes[i].toInt() and 0xFF
            out[i * 2] = HEX_LOWER[v ushr 4]
            out[i * 2 + 1] = HEX_LOWER[v and 0x0F]
        }
        return String(out)
    }

    fun decode(hex: String): ByteArray {
        val trimmed = hex.trim()
        require(trimmed.length % 2 == 0) { "Odd hex length: ${trimmed.length}" }
        val out = ByteArray(trimmed.length / 2)
        for (i in out.indices) {
            val hi = hexNibble(trimmed[i * 2])
            val lo = hexNibble(trimmed[i * 2 + 1])
            out[i] = ((hi shl 4) or lo).toByte()
        }
        return out
    }

    private fun hexNibble(ch: Char): Int =
        when (ch) {
            in '0'..'9' -> ch - '0'
            in 'a'..'f' -> ch - 'a' + 10
            in 'A'..'F' -> ch - 'A' + 10
            else -> throw IllegalArgumentException("Invalid hex character: $ch")
        }
}
