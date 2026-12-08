package com.warpstation.proto.discovery

import com.warpstation.proto.HexCodec
import com.warpstation.proto.ProtoConstants

const val MDNS_SERVICE_TYPE: String = "_warpstation._udp.local."

data class DiscoveredHost(
    val hostUuid: String,
    val hostName: String,
    val protocolVersion: Int,
    val controlPort: Int,
    val mediaPort: Int,
    val macAddress: String,
    val busy: Boolean,
    val addresses: List<String>,
) {
    fun toTxtProperties(): Map<String, String> =
        mapOf(
            "ver" to protocolVersion.toString(),
            "uuid" to hostUuid,
            "name" to hostName,
            "ctrl" to controlPort.toString(),
            "media" to mediaPort.toString(),
            "mac" to macAddress,
            "busy" to if (busy) "1" else "0",
        )

    companion object {
        fun fromTxtProperties(
            props: Map<String, String>,
            addresses: List<String>,
        ): DiscoveredHost {
            val uuid = props["uuid"]?.takeIf { it.isNotEmpty() }
                ?: throw IllegalArgumentException("Missing uuid TXT property")
            return DiscoveredHost(
                hostUuid = uuid,
                hostName = props["name"]?.takeIf { it.isNotEmpty() } ?: "WarpStation Host",
                protocolVersion = props["ver"]?.toIntOrNull() ?: ProtoConstants.PROTOCOL_VERSION,
                controlPort = props["ctrl"]?.toIntOrNull() ?: ProtoConstants.DEFAULT_CONTROL_PORT,
                mediaPort = props["media"]?.toIntOrNull() ?: ProtoConstants.DEFAULT_MEDIA_PORT,
                macAddress = props["mac"].orEmpty(),
                busy = props["busy"] == "1" || props["busy"] == "true",
                addresses = addresses,
            )
        }
    }
}

object WakeOnLan {
    fun parseMacAddress(input: String): ByteArray {
        val cleaned = input.filter { it !in charArrayOf(':', '-', '.', ' ') }
        require(cleaned.length == 12) { "Invalid MAC address: $input" }
        return HexCodec.decode(cleaned)
    }

    fun formatMacAddress(mac: ByteArray): String {
        require(mac.size == 6) { "MAC address must be 6 bytes" }
        return mac.joinToString(":") { "%02X".format(it.toInt() and 0xFF) }
    }

    fun buildMagicPacket(mac: ByteArray): ByteArray {
        require(mac.size == 6) { "MAC address must be 6 bytes" }
        val pkt = ByteArray(102)
        for (i in 0 until 6) {
            pkt[i] = 0xFF.toByte()
        }
        for (i in 0 until 16) {
            System.arraycopy(mac, 0, pkt, 6 + i * 6, 6)
        }
        return pkt
    }

    fun sendMagicPacket(
        macAddress: String,
        targetAddress: String = "255.255.255.255",
        port: Int = ProtoConstants.WOL_PORT,
    ) {
        val pkt = buildMagicPacket(parseMacAddress(macAddress))
        java.net.DatagramSocket().use { sock ->
            sock.broadcast = true
            val addr = java.net.InetAddress.getByName(targetAddress)
            sock.send(java.net.DatagramPacket(pkt, pkt.size, addr, port))
        }
    }
}
