package com.warpstation.proto.tls

/**
 * Parsed payload from a Windows Host QR code (`warpstation://pair/v1?...`),
 * bypassing fragile LAN mDNS multicast and manual IP/PIN typing.
 */
data class QrPairingPayload(
    val hostUuid: String,
    val hostName: String,
    val addresses: List<String>,
    val controlPort: Int,
    val hostFingerprintHex: String,
    val macAddress: String,
    val pairingToken: String,
    val ttlSecs: Long,
) {
    fun toUri(): String {
        val parts = listOf(
            "id=${pctEncode(hostUuid)}",
            "name=${pctEncode(hostName)}",
            "addrs=${pctEncode(addresses.joinToString(","))}",
            "port=$controlPort",
            "fp=${pctEncode(hostFingerprintHex)}",
            "mac=${pctEncode(macAddress)}",
            "tok=${pctEncode(pairingToken)}",
            "ttl=$ttlSecs",
        )
        return "$SCHEME_PREFIX?${parts.joinToString("&")}"
    }

    companion object {
        const val SCHEME_PREFIX = "warpstation://pair/v1"

        fun fromUri(uri: String): Result<QrPairingPayload> = runCatching {
            val trimmed = uri.trim()
            val expectedPrefix = "$SCHEME_PREFIX?"
            require(trimmed.startsWith(expectedPrefix)) {
                "Not a valid WarpStation QR pairing URI"
            }
            val query = trimmed.substring(expectedPrefix.length)
            val params = mutableMapOf<String, String>()
            for (pair in query.split('&')) {
                val eq = pair.indexOf('=')
                if (eq > 0) {
                    val k = pair.substring(0, eq)
                    val v = pctDecode(pair.substring(eq + 1))
                    params[k] = v
                }
            }
            val hostUuid = params["id"].orEmpty().trim()
            val hostName = params["name"].orEmpty().ifBlank { "WarpStation PC" }
            val addrs = params["addrs"].orEmpty()
                .split(',')
                .map { it.trim() }
                .filter { it.isNotEmpty() }
            val port = params["port"]?.toIntOrNull() ?: 48100
            val fp = params["fp"].orEmpty().trim()
            val mac = params["mac"].orEmpty().trim()
            val tok = params["tok"].orEmpty().trim()
            val ttl = params["ttl"]?.toLongOrNull() ?: 120L

            require(hostUuid.isNotEmpty()) { "QR payload missing host id" }
            require(addrs.isNotEmpty()) { "QR payload has no host IP addresses" }
            require(port in 1..65535) { "QR payload has invalid port: $port" }
            require(ttl in 1L..3600L) { "QR payload has invalid ttl: $ttl" }
            require(fp.length == 64 && fp.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }) {
                "QR payload has invalid host fingerprint"
            }
            require(tok.length >= 6 && tok.all { it in '0'..'9' || it in 'A'..'Z' || it in 'a'..'z' }) {
                "QR payload has invalid pairing token"
            }

            QrPairingPayload(
                hostUuid = hostUuid,
                hostName = hostName,
                addresses = addrs,
                controlPort = port,
                hostFingerprintHex = fp.lowercase(),
                macAddress = mac,
                pairingToken = tok,
                ttlSecs = ttl,
            )
        }

        private fun pctEncode(input: String): String {
            val bytes = input.toByteArray(Charsets.UTF_8)
            val sb = StringBuilder(bytes.size)
            for (b in bytes) {
                val c = b.toInt() and 0xFF
                val unreserved = (c in 'A'.code..'Z'.code) ||
                    (c in 'a'.code..'z'.code) ||
                    (c in '0'.code..'9'.code) ||
                    c == '-'.code || c == '_'.code || c == '.'.code || c == '~'.code
                if (unreserved) {
                    sb.append(c.toChar())
                } else {
                    sb.append("%%%02X".format(c))
                }
            }
            return sb.toString()
        }

        private fun pctDecode(input: String): String {
            val out = ArrayList<Byte>(input.length)
            var i = 0
            while (i < input.length) {
                val ch = input[i]
                if (ch == '%' && i + 2 < input.length) {
                    val v = input.substring(i + 1, i + 3).toIntOrNull(16)
                    if (v != null) {
                        out.add(v.toByte())
                        i += 3
                        continue
                    }
                }
                for (b in ch.toString().toByteArray(Charsets.UTF_8)) {
                    out.add(b)
                }
                i++
            }
            return out.toByteArray().toString(Charsets.UTF_8)
        }
    }
}
