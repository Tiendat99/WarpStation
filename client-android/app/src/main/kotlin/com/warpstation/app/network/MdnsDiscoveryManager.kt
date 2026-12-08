package com.warpstation.app.network

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import com.warpstation.proto.discovery.DiscoveredHost
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Discovers Windows WarpStation hosts over LAN via Android `NsdManager` (`_warpstation._udp.`).
 */
class MdnsDiscoveryManager(context: Context) {
    private val nsdManager = context.getSystemService(Context.NSD_SERVICE) as? NsdManager
    private val _hosts = MutableStateFlow<List<DiscoveredHost>>(emptyList())
    val hosts: StateFlow<List<DiscoveredHost>> = _hosts.asStateFlow()

    private val discoveredByKey = LinkedHashMap<String, DiscoveredHost>()
    private var discoveryListener: NsdManager.DiscoveryListener? = null

    fun start() {
        val mgr = nsdManager ?: return
        if (discoveryListener != null) return

        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) = Unit

            override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                resolveService(mgr, serviceInfo)
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo) {
                synchronized(discoveredByKey) {
                    discoveredByKey.remove(serviceInfo.serviceName)
                    _hosts.value = discoveredByKey.values.toList()
                }
            }

            override fun onDiscoveryStopped(serviceType: String) = Unit

            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                stop()
            }

            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) = Unit
        }

        discoveryListener = listener
        runCatching {
            mgr.discoverServices(NSD_SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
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

                    synchronized(discoveredByKey) {
                        discoveredByKey[resolved.serviceName] = parsed
                        _hosts.value = discoveredByKey.values.toList()
                    }
                }
            },
        )
    }

    fun stop() {
        val mgr = nsdManager ?: return
        val listener = discoveryListener ?: return
        discoveryListener = null
        runCatching { mgr.stopServiceDiscovery(listener) }
    }

    companion object {
        const val NSD_SERVICE_TYPE: String = "_warpstation._udp."
    }
}
