package com.warpstation.app.network

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import com.warpstation.proto.ProtoConstants
import com.warpstation.proto.discovery.DiscoveredHost
import com.warpstation.proto.discovery.LAN_DISCOVERY_PROBE_MAGIC
import com.warpstation.proto.discovery.LanDiscoveryBeacon
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json

/**
 * Discovers Windows WarpStation hosts over LAN via both Android `NsdManager` (`_warpstation._udp.`)
 * and instant UDP LAN broadcast probe (`48102`), so hosts appear in <1s without Bonjour installed.
 */
class MdnsDiscoveryManager(context: Context) {
    private val appContext = context.applicationContext
    private val nsdManager = appContext.getSystemService(Context.NSD_SERVICE) as? NsdManager
    private val wifiManager = appContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
    private val _hosts = MutableStateFlow<List<DiscoveredHost>>(emptyList())
    val hosts: StateFlow<List<DiscoveredHost>> = _hosts.asStateFlow()

    private val discoveredByUuid = LinkedHashMap<String, DiscoveredHost>()
    private var discoveryListener: NsdManager.DiscoveryListener? = null
    private var multicastLock: WifiManager.MulticastLock? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var udpProbeJob: Job? = null
    private val json = Json { ignoreUnknownKeys = true }

    fun start() {
        startUdpLanProbe()
        val mgr = nsdManager ?: return
        if (discoveryListener != null) return

        runCatching {
            multicastLock = wifiManager?.createMulticastLock("warpstation_mdns")?.apply {
                setReferenceCounted(false)
                acquire()
            }
        }

        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) = Unit

            override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                resolveService(mgr, serviceInfo)
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo) {
                synchronized(discoveredByUuid) {
                    val toRemove = discoveredByUuid.entries
                        .firstOrNull { it.value.hostName == serviceInfo.serviceName || it.key == serviceInfo.serviceName }
                        ?.key
                    if (toRemove != null) {
                        discoveredByUuid.remove(toRemove)
                        _hosts.value = discoveredByUuid.values.toList()
                    }
                }
            }

            override fun onDiscoveryStopped(serviceType: String) = Unit

            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                stopNsdOnly()
            }

            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) = Unit
        }

        discoveryListener = listener
        runCatching {
            mgr.discoverServices(NSD_SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
        }
    }

    fun probeNow() {
        scope.launch {
            sendUdpBroadcastProbeOnce()
        }
    }

    private fun startUdpLanProbe() {
        if (udpProbeJob?.isActive == true) return
        udpProbeJob = scope.launch {
            while (isActive) {
                sendUdpBroadcastProbeOnce()
                delay(2500)
            }
        }
    }

    private fun sendUdpBroadcastProbeOnce() {
        runCatching {
            DatagramSocket().use { sock ->
                sock.broadcast = true
                sock.soTimeout = 600
                val payload = LAN_DISCOVERY_PROBE_MAGIC.toByteArray(Charsets.UTF_8)
                val targets = collectBroadcastTargets()
                for (addr in targets) {
                    runCatching {
                        sock.send(DatagramPacket(payload, payload.size, addr, ProtoConstants.DEFAULT_DISCOVERY_PORT))
                    }
                }
                val buf = ByteArray(2048)
                val deadline = System.currentTimeMillis() + 550
                while (System.currentTimeMillis() < deadline) {
                    val pkt = DatagramPacket(buf, buf.size)
                    try {
                        sock.receive(pkt)
                    } catch (_: Exception) {
                        break
                    }
                    val text = String(pkt.data, pkt.offset, pkt.length, Charsets.UTF_8)
                    val beacon = runCatching { json.decodeFromString<LanDiscoveryBeacon>(text) }.getOrNull()
                        ?: continue
                    val senderIp = pkt.address?.hostAddress
                    val host = beacon.toDiscoveredHost(senderIp)
                    upsertDiscovered(host)
                }
            }
        }
    }

    private fun collectBroadcastTargets(): List<InetAddress> {
        val out = LinkedHashSet<InetAddress>()
        runCatching { out.add(InetAddress.getByName("255.255.255.255")) }
        runCatching {
            val ifaces = NetworkInterface.getNetworkInterfaces()
            while (ifaces.hasMoreElements()) {
                val nif = ifaces.nextElement()
                if (!nif.isUp || nif.isLoopback) continue
                for (ia in nif.interfaceAddresses) {
                    val addr = ia.address
                    if (addr is Inet4Address) {
                        ia.broadcast?.let { out.add(it) }
                    }
                }
            }
        }
        return out.toList()
    }

    private fun upsertDiscovered(host: DiscoveredHost) {
        synchronized(discoveredByUuid) {
            discoveredByUuid[host.hostUuid] = host
            _hosts.value = discoveredByUuid.values.toList()
        }
    }

    @Suppress("DEPRECATION")
    private fun resolveService(mgr: NsdManager, serviceInfo: NsdServiceInfo) {
        mgr.resolveService(
            serviceInfo,
            object : NsdManager.ResolveListener {
                override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) = Unit

                override fun onServiceResolved(resolved: NsdServiceInfo) {
                    val attrs = resolved.attributes.mapValues { (_, bytes) ->
                        bytes?.toString(Charsets.UTF_8).orEmpty()
                    }
                    val addrs = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                        resolved.hostAddresses.mapNotNull { it.hostAddress }
                    } else {
                        listOfNotNull(resolved.host?.hostAddress)
                    }
                    val parsed = runCatching {
                        if (attrs.containsKey("uuid")) {
                            DiscoveredHost.fromTxtProperties(attrs, addrs)
                        } else {
                            DiscoveredHost(
                                hostUuid = resolved.serviceName,
                                hostName = resolved.serviceName,
                                protocolVersion = 1,
                                controlPort = resolved.port,
                                mediaPort = resolved.port + 1,
                                macAddress = "",
                                busy = false,
                                addresses = addrs,
                            )
                        }
                    }.getOrNull() ?: return

                    upsertDiscovered(parsed)
                }
            },
        )
    }

    private fun stopNsdOnly() {
        val mgr = nsdManager ?: return
        val listener = discoveryListener ?: return
        discoveryListener = null
        runCatching { mgr.stopServiceDiscovery(listener) }
    }

    fun stop() {
        udpProbeJob?.cancel()
        udpProbeJob = null
        stopNsdOnly()
        runCatching {
            if (multicastLock?.isHeld == true) {
                multicastLock?.release()
            }
        }
        multicastLock = null
    }

    companion object {
        const val NSD_SERVICE_TYPE: String = "_warpstation._udp."
    }
}
