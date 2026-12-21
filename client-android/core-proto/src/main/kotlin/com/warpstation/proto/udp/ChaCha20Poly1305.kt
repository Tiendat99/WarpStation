package com.warpstation.proto.udp

import java.math.BigInteger
import java.security.GeneralSecurityException
import javax.crypto.Cipher
import javax.crypto.spec.IvParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * RFC 8439 ChaCha20-Poly1305 AEAD implementation matching Rust `chacha20poly1305`.
 *
 * Uses native JCA `ChaCha20-Poly1305` (JVM 11+ / Android API 28+ Conscrypt) when available,
 * with a pure-Kotlin RFC 8439 fallback for Android API 26–27.
 */
object ChaCha20Poly1305 {
    const val KEY_LEN: Int = 32
    const val NONCE_LEN: Int = 12
    const val TAG_LEN: Int = 16

    private val P_130_5: BigInteger = BigInteger.ONE.shiftLeft(130).subtract(BigInteger.valueOf(5))

    private val jcaCipherAvailable: Boolean by lazy {
        runCatching {
            val c = Cipher.getInstance("ChaCha20-Poly1305")
            c.init(
                Cipher.ENCRYPT_MODE,
                SecretKeySpec(ByteArray(KEY_LEN), "ChaCha20"),
                IvParameterSpec(ByteArray(NONCE_LEN)),
            )
            c.doFinal(ByteArray(0)).size == TAG_LEN
        }.getOrDefault(false)
    }

    private val threadLocalEncCipher: ThreadLocal<Cipher?> = ThreadLocal.withInitial {
        if (jcaCipherAvailable) {
            runCatching { Cipher.getInstance("ChaCha20-Poly1305") }.getOrNull()
        } else {
            null
        }
    }

    private val threadLocalDecCipher: ThreadLocal<Cipher?> = ThreadLocal.withInitial {
        if (jcaCipherAvailable) {
            runCatching { Cipher.getInstance("ChaCha20-Poly1305") }.getOrNull()
        } else {
            null
        }
    }

    fun seal(
        key: ByteArray,
        nonce: ByteArray,
        plaintext: ByteArray,
        aad: ByteArray,
    ): ByteArray {
        require(key.size == KEY_LEN) { "Key must be 32 bytes" }
        require(nonce.size == NONCE_LEN) { "Nonce must be 12 bytes" }

        val jca = threadLocalEncCipher.get()
        if (jca != null) {
            return try {
                jca.init(Cipher.ENCRYPT_MODE, SecretKeySpec(key, "ChaCha20"), IvParameterSpec(nonce))
                if (aad.isNotEmpty()) jca.updateAAD(aad)
                jca.doFinal(plaintext)
            } catch (e: GeneralSecurityException) {
                throw SecurityException("ChaCha20-Poly1305 encryption failed", e)
            }
        }

        val polyKey = chacha20Block(key, 0, nonce).copyOfRange(0, 32)
        val ciphertext = chacha20Xor(key, 1, nonce, plaintext)
        val tag = poly1305AeadTag(polyKey, aad, ciphertext)

        val out = ByteArray(ciphertext.size + TAG_LEN)
        System.arraycopy(ciphertext, 0, out, 0, ciphertext.size)
        System.arraycopy(tag, 0, out, ciphertext.size, TAG_LEN)
        return out
    }

    fun open(
        key: ByteArray,
        nonce: ByteArray,
        ciphertextAndTag: ByteArray,
        aad: ByteArray,
    ): ByteArray {
        require(key.size == KEY_LEN) { "Key must be 32 bytes" }
        require(nonce.size == NONCE_LEN) { "Nonce must be 12 bytes" }
        if (ciphertextAndTag.size < TAG_LEN) {
            throw SecurityException("Ciphertext shorter than 16-byte Poly1305 tag")
        }

        val jca = threadLocalDecCipher.get()
        if (jca != null) {
            val spec = SecretKeySpec(key, "ChaCha20")
            val iv = IvParameterSpec(nonce)
            return try {
                try {
                    jca.init(Cipher.DECRYPT_MODE, spec, iv)
                } catch (_: java.security.InvalidKeyException) {
                    // SunJCE forbids reusing the exact same (key, nonce) on one Cipher instance even in DECRYPT_MODE.
                    val fresh = Cipher.getInstance("ChaCha20-Poly1305")
                    fresh.init(Cipher.DECRYPT_MODE, spec, iv)
                    if (aad.isNotEmpty()) fresh.updateAAD(aad)
                    return fresh.doFinal(ciphertextAndTag)
                }
                if (aad.isNotEmpty()) jca.updateAAD(aad)
                jca.doFinal(ciphertextAndTag)
            } catch (e: GeneralSecurityException) {
                throw SecurityException("ChaCha20-Poly1305 authentication failed", e)
            }
        }

        val ctLen = ciphertextAndTag.size - TAG_LEN
        val ciphertext = ciphertextAndTag.copyOfRange(0, ctLen)
        val presentedTag = ciphertextAndTag.copyOfRange(ctLen, ciphertextAndTag.size)

        val polyKey = chacha20Block(key, 0, nonce).copyOfRange(0, 32)
        val expectedTag = poly1305AeadTag(polyKey, aad, ciphertext)

        var diff = 0
        for (i in 0 until TAG_LEN) {
            diff = diff or ((expectedTag[i].toInt() xor presentedTag[i].toInt()) and 0xFF)
        }
        if (diff != 0) {
            throw SecurityException("ChaCha20-Poly1305 authentication failed")
        }

        return chacha20Xor(key, 1, nonce, ciphertext)
    }

    private fun chacha20Xor(
        key: ByteArray,
        initialCounter: Int,
        nonce: ByteArray,
        input: ByteArray,
    ): ByteArray {
        val out = ByteArray(input.size)
        var offset = 0
        var counter = initialCounter
        while (offset < input.size) {
            val block = chacha20Block(key, counter, nonce)
            val take = minOf(64, input.size - offset)
            for (i in 0 until take) {
                out[offset + i] = (input[offset + i].toInt() xor block[i].toInt()).toByte()
            }
            offset += take
            counter += 1
        }
        return out
    }

    private fun chacha20Block(key: ByteArray, counter: Int, nonce: ByteArray): ByteArray {
        val state = IntArray(16)
        state[0] = 0x61707865
        state[1] = 0x3320646e
        state[2] = 0x79622d32
        state[3] = 0x6b206574
        for (i in 0 until 8) {
            state[4 + i] = readLe32(key, i * 4)
        }
        state[12] = counter
        for (i in 0 until 3) {
            state[13 + i] = readLe32(nonce, i * 4)
        }

        val working = state.copyOf()
        repeat(10) {
            quarterRound(working, 0, 4, 8, 12)
            quarterRound(working, 1, 5, 9, 13)
            quarterRound(working, 2, 6, 10, 14)
            quarterRound(working, 3, 7, 11, 15)
            quarterRound(working, 0, 5, 10, 15)
            quarterRound(working, 1, 6, 11, 12)
            quarterRound(working, 2, 7, 8, 13)
            quarterRound(working, 3, 4, 9, 14)
        }

        val out = ByteArray(64)
        for (i in 0 until 16) {
            writeLe32(out, i * 4, working[i] + state[i])
        }
        return out
    }

    private fun quarterRound(x: IntArray, a: Int, b: Int, c: Int, d: Int) {
        x[a] += x[b]; x[d] = Integer.rotateLeft(x[d] xor x[a], 16)
        x[c] += x[d]; x[b] = Integer.rotateLeft(x[b] xor x[c], 12)
        x[a] += x[b]; x[d] = Integer.rotateLeft(x[d] xor x[a], 8)
        x[c] += x[d]; x[b] = Integer.rotateLeft(x[b] xor x[c], 7)
    }

    private fun poly1305AeadTag(
        oneTimeKey: ByteArray,
        aad: ByteArray,
        ciphertext: ByteArray,
    ): ByteArray {
        val rBytes = oneTimeKey.copyOfRange(0, 16)
        rBytes[3] = (rBytes[3].toInt() and 15).toByte()
        rBytes[7] = (rBytes[7].toInt() and 15).toByte()
        rBytes[11] = (rBytes[11].toInt() and 15).toByte()
        rBytes[15] = (rBytes[15].toInt() and 15).toByte()
        rBytes[4] = (rBytes[4].toInt() and 252).toByte()
        rBytes[8] = (rBytes[8].toInt() and 252).toByte()
        rBytes[12] = (rBytes[12].toInt() and 252).toByte()

        val r = fromLittleEndianUnsigned(rBytes)
        val s = fromLittleEndianUnsigned(oneTimeKey.copyOfRange(16, 32))

        var acc = BigInteger.ZERO
        acc = poly1305FeedPadded(acc, r, aad)
        acc = poly1305FeedPadded(acc, r, ciphertext)

        val lengthsBlock = ByteArray(16)
        writeLe64(lengthsBlock, 0, aad.size.toLong())
        writeLe64(lengthsBlock, 8, ciphertext.size.toLong())
        acc = poly1305Step(acc, r, lengthsBlock)

        val tagValue = acc.add(s)
        return toLittleEndian16(tagValue)
    }

    private fun poly1305FeedPadded(
        initialAcc: BigInteger,
        r: BigInteger,
        data: ByteArray,
    ): BigInteger {
        var acc = initialAcc
        var offset = 0
        while (offset < data.size) {
            val end = minOf(offset + 16, data.size)
            // RFC 8439 pad16(): zero-pad every chunk to a full 16-byte block before Poly1305 0x01 framing.
            val block = ByteArray(16)
            System.arraycopy(data, offset, block, 0, end - offset)
            acc = poly1305Step(acc, r, block)
            offset += 16
        }
        return acc
    }

    private fun poly1305Step(
        acc: BigInteger,
        r: BigInteger,
        block: ByteArray,
    ): BigInteger {
        // Append 0x01 byte after the block bytes in little-endian representation.
        val padded = ByteArray(block.size + 1)
        System.arraycopy(block, 0, padded, 0, block.size)
        padded[block.size] = 1
        val n = fromLittleEndianUnsigned(padded)
        return acc.add(n).multiply(r).mod(P_130_5)
    }

    private fun fromLittleEndianUnsigned(le: ByteArray): BigInteger {
        val be = ByteArray(le.size + 1)
        for (i in le.indices) {
            be[le.size - i] = le[i]
        }
        return BigInteger(1, be)
    }

    private fun toLittleEndian16(v: BigInteger): ByteArray {
        val out = ByteArray(16)
        val bytes = v.toByteArray()
        for (i in 0 until 16) {
            val srcIdx = bytes.size - 1 - i
            out[i] = if (srcIdx >= 0) bytes[srcIdx] else 0
        }
        return out
    }

    private fun readLe32(b: ByteArray, off: Int): Int =
        (b[off].toInt() and 0xFF) or
            ((b[off + 1].toInt() and 0xFF) shl 8) or
            ((b[off + 2].toInt() and 0xFF) shl 16) or
            ((b[off + 3].toInt() and 0xFF) shl 24)

    private fun writeLe32(b: ByteArray, off: Int, v: Int) {
        b[off] = (v and 0xFF).toByte()
        b[off + 1] = ((v ushr 8) and 0xFF).toByte()
        b[off + 2] = ((v ushr 16) and 0xFF).toByte()
        b[off + 3] = ((v ushr 24) and 0xFF).toByte()
    }

    private fun writeLe64(b: ByteArray, off: Int, v: Long) {
        for (i in 0 until 8) {
            b[off + i] = ((v ushr (i * 8)) and 0xFFL).toByte()
        }
    }
}
