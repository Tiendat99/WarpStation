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
import java.util.ArrayDeque
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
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

    private data class TrackedHost(val host: DiscoveredHost, val lastSeenMs: Long)

    private val stateLock = Any()
    private val discoveredByUuid = LinkedHashMap<String, TrackedHost>()
    private val pendingResolves = ArrayDeque<NsdServiceInfo>()
    private var isResolving = false

    @Volatile
    private var discoveryListener: NsdManager.DiscoveryListener? = null

    @Volatile
    private var multicastLock: WifiManager.MulticastLock? = null

    @Volatile
    private var scope: CoroutineScope? = null

    @Volatile
    private var udpProbeJob: Job? = null

    private val json = Json { ignoreUnknownKeys = true }

    fun start() {
        val activeScope = synchronized(stateLock) {
            scope ?: CoroutineScope(SupervisorJob() + Dispatchers.IO).also { scope = it }
        }
        startUdpLanProbe(activeScope)
        val mgr = nsdManager ?: return
        val listener = synchronized(stateLock) {
            if (discoveryListener != null) return
            runCatching {
                multicastLock = wifiManager?.createMulticastLock("warpstation_mdns")?.apply {
                    setReferenceCounted(false)
                    acquire()
                }
            }
            val newListener = object : NsdManager.DiscoveryListener {
                override fun onDiscoveryStarted(serviceType: String) = Unit

                override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                    enqueueResolve(mgr, serviceInfo)
                }

                override fun onServiceLost(serviceInfo: NsdServiceInfo) {
                    synchronized(stateLock) {
                        val toRemove = discoveredByUuid.entries
                            .firstOrNull {
                                it.value.host.hostName == serviceInfo.serviceName ||
                                    it.key == serviceInfo.serviceName
                            }
                            ?.key
                        if (toRemove != null) {
                            discoveredByUuid.remove(toRemove)
                            _hosts.value = discoveredByUuid.values.map { it.host }
                        }
                    }
                }

                override fun onDiscoveryStopped(serviceType: String) = Unit

                override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                    stopNsdOnly()
                }

                override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) = Unit
            }
            discoveryListener = newListener
            newListener
        }

        runCatching {
            mgr.discoverServices(NSD_SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
        }.onFailure {
            stopNsdOnly()
        }
    }

    private fun startUdpLanProbe(targetScope: CoroutineScope) {
        synchronized(stateLock) {
            if (udpProbeJob?.isActive == true) return
            udpProbeJob = targetScope.launch {
                while (isActive) {
                    sendUdpBroadcastProbeOnce()
                    pruneStaleHosts()
                    delay(PROBE_INTERVAL_MS)
                }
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
                    val host = preferIpv4Addresses(beacon.toDiscoveredHost(senderIp))
                    upsertDiscovered(host)
                }
            }
        }
    }

    private fun pruneStaleHosts() {
        val cutoff = System.currentTimeMillis() - HOST_STALE_MS
        synchronized(stateLock) {
            val removed = discoveredByUuid.entries.removeAll { it.value.lastSeenMs < cutoff }
            if (removed) {
                _hosts.value = discoveredByUuid.values.map { it.host }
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
        val normalized = preferIpv4Addresses(host)
        val now = System.currentTimeMillis()
        synchronized(stateLock) {
            discoveredByUuid[normalized.hostUuid] = TrackedHost(normalized, now)
            _hosts.value = discoveredByUuid.values.map { it.host }
        }
    }

    private fun preferIpv4Addresses(host: DiscoveredHost): DiscoveredHost {
        val sorted = host.addresses
            .filter { it.isNotBlank() }
            .distinct()
            .sortedBy { ipRank(it) }
        return if (sorted == host.addresses) host else host.copy(addresses = sorted)
    }

    private fun ipRank(ip: String): Int {
        if (ip.contains(':')) return 3 // IPv6 last
        if (ip.startsWith("192.168.") || ip.startsWith("10.")) return 0
        if (ip.startsWith("172.")) {
            val second = ip.removePrefix("172.").substringBefore('.').toIntOrNull()
            if (second != null && second in 16..31) return 0
        }
        if (ip.startsWith("169.254.") || ip.startsWith("127.")) return 2
        return 1
    }

    private fun enqueueResolve(mgr: NsdManager, serviceInfo: NsdServiceInfo) {
        val next = synchronized(stateLock) {
            if (isResolving) {
                pendingResolves.addLast(serviceInfo)
                null
            } else {
                isResolving = true
                serviceInfo
            }
        } ?: return
        resolveServiceSequential(mgr, next)
    }

    private fun resolveNext(mgr: NsdManager) {
        val next = synchronized(stateLock) {
            if (discoveryListener == null) {
                pendingResolves.clear()
                isResolving = false
                null
            } else {
                val polled = pendingResolves.pollFirst()
                if (polled == null) isResolving = false
                polled
            }
        } ?: return
        resolveServiceSequential(mgr, next)
    }

    @Suppress("DEPRECATION")
    private fun resolveServiceSequential(mgr: NsdManager, serviceInfo: NsdServiceInfo) {
        runCatching {
            mgr.resolveService(
                serviceInfo,
                object : NsdManager.ResolveListener {
                    override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {
                        resolveNext(mgr)
                    }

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
                        }.getOrNull()
                        if (parsed != null) {
                            upsertDiscovered(parsed)
                        }
                        resolveNext(mgr)
                    }
                },
            )
        }.onFailure {
            resolveNext(mgr)
        }
    }

    private fun stopNsdOnly() {
        val mgr = nsdManager ?: return
        val listener = synchronized(stateLock) {
            val cur = discoveryListener
            discoveryListener = null
            pendingResolves.clear()
            isResolving = false
            cur
        } ?: return
        runCatching { mgr.stopServiceDiscovery(listener) }
    }

    fun stop() {
        val oldScope: CoroutineScope?
        val oldLock: WifiManager.MulticastLock?
        synchronized(stateLock) {
            udpProbeJob?.cancel()
            udpProbeJob = null
            oldScope = scope
            scope = null
            oldLock = multicastLock
            multicastLock = null
        }
        oldScope?.cancel()
        stopNsdOnly()
        runCatching {
            if (oldLock?.isHeld == true) {
                oldLock.release()
            }
        }
    }

    companion object {
        const val NSD_SERVICE_TYPE: String = "_warpstation._udp."
        private const val PROBE_INTERVAL_MS: Long = 2_500L
        private const val HOST_STALE_MS: Long = 12_000L
    }
}
