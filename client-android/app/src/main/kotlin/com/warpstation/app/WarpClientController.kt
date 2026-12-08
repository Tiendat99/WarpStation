package com.warpstation.app

import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Base64
import com.warpstation.app.data.ClientPrefsStore
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.stream.StreamActivity
import com.warpstation.proto.discovery.DiscoveredHost
import com.warpstation.proto.discovery.WakeOnLan
import com.warpstation.proto.tls.ArtworkKind
import com.warpstation.proto.tls.ClientDisplayProfile
import com.warpstation.proto.tls.GameEntry
import com.warpstation.proto.tls.HostTlsClient
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

data class PairingTarget(
    val hostName: String,
    val address: String,
    val controlPort: Int,
    val mediaPort: Int,
    val macAddress: String,
)

data class WarpUiState(
    val clientUuid: String,
    val clientCertFingerprintHex: String,
    val settings: ClientSettings,
    val pairedHosts: List<PairedHostRecord>,
    val activeHost: PairedHostRecord? = null,
    val focusVddAvailable: Boolean = false,
    val games: List<GameEntry> = emptyList(),
    val artworkBytesByGameId: Map<String, ByteArray> = emptyMap(),
    val pairingTarget: PairingTarget? = null,
    val statusMessage: String = "Ready",
    val isBusy: Boolean = false,
)

class WarpClientController(context: Context) {
    private val appContext = context.applicationContext
    private val store = ClientPrefsStore(appContext)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    private val _state = MutableStateFlow(
        WarpUiState(
            clientUuid = store.getOrCreateClientUuid(),
            clientCertFingerprintHex = store.getOrCreateClientFingerprintHex(),
            settings = store.loadSettings(),
            pairedHosts = store.loadPairedHosts(),
        ),
    )
    val state: StateFlow<WarpUiState> = _state.asStateFlow()

    fun updateSettings(transform: (ClientSettings) -> ClientSettings) {
        val next = transform(_state.value.settings)
        store.saveSettings(next)
        _state.value = _state.value.copy(settings = next)
    }

    fun openPinDialog(host: DiscoveredHost) {
        val addr = host.addresses.firstOrNull().orEmpty()
        if (addr.isBlank()) {
            _state.value = _state.value.copy(statusMessage = "Host ${host.hostName} has no IP address")
            return
        }
        _state.value = _state.value.copy(
            pairingTarget = PairingTarget(
                hostName = host.hostName,
                address = addr,
                controlPort = host.controlPort,
                mediaPort = host.mediaPort,
                macAddress = host.macAddress,
            ),
        )
    }

    fun openManualPairing(hostName: String, address: String, port: Int) {
        _state.value = _state.value.copy(
            pairingTarget = PairingTarget(
                hostName = hostName.ifBlank { address },
                address = address.trim(),
                controlPort = port,
                mediaPort = port + 1,
                macAddress = "",
            ),
        )
    }

    fun dismissPinDialog() {
        _state.value = _state.value.copy(pairingTarget = null)
    }

    fun submitPinPairing(pin: String) {
        val target = _state.value.pairingTarget ?: return
        val cur = _state.value
        _state.value = cur.copy(isBusy = true, statusMessage = "Pairing with ${target.address}...")

        scope.launch {
            runCatching {
                HostTlsClient.connect(target.address, target.controlPort, expectedFingerprintHex = null).use { tls ->
                    val res = tls.performPinPairing(
                        clientUuid = cur.clientUuid,
                        deviceName = "${Build.MANUFACTURER} ${Build.MODEL}",
                        clientCertFingerprintHex = cur.clientCertFingerprintHex,
                        pin = pin.trim(),
                    )
                    require(res.paired) { res.reason ?: "Invalid PIN" }
                    val ack = tls.hello(cur.clientUuid, Build.MODEL)
                    val record = PairedHostRecord(
                        hostUuid = ack.hostUuid,
                        hostName = ack.hostName,
                        address = target.address,
                        controlPort = target.controlPort,
                        mediaPort = target.mediaPort,
                        macAddress = target.macAddress,
                        certFingerprintHex = tls.peerCertFingerprintHex,
                    )
                    val updatedList = store.upsertPairedHost(record)
                    val games = runCatching { tls.listGames() }.getOrDefault(emptyList())
                    Triple(record, updatedList, ack.focusVddAvailable to games)
                }
            }.onSuccess { (record, updatedList, meta) ->
                _state.value = _state.value.copy(
                    isBusy = false,
                    pairingTarget = null,
                    pairedHosts = updatedList,
                    activeHost = record,
                    focusVddAvailable = meta.first,
                    games = meta.second,
                    statusMessage = "Paired & connected to ${record.hostName}",
                )
                fetchMissingArtwork(record, meta.second)
            }.onFailure { err ->
                _state.value = _state.value.copy(
                    isBusy = false,
                    statusMessage = "Pairing failed: ${err.message}",
                )
            }
        }
    }

    fun connectHost(record: PairedHostRecord, onConnected: () -> Unit = {}) {
        val cur = _state.value
        _state.value = cur.copy(isBusy = true, statusMessage = "Connecting to ${record.hostName}...")
        scope.launch {
            runCatching {
                HostTlsClient.connect(
                    record.address,
                    record.controlPort,
                    expectedFingerprintHex = record.certFingerprintHex,
                ).use { tls ->
                    val ack = tls.hello(cur.clientUuid, Build.MODEL)
                    val resumable = tls.sessionResumeCheck(cur.clientUuid)
                    val games = tls.listGames()
                    Triple(ack, games, resumable)
                }
            }.onSuccess { (ack, games, resumable) ->
                val msg = if (resumable != null) {
                    "Connected to ${record.hostName} — Instant Resume ready (${resumable.gameId})"
                } else {
                    "Connected to ${record.hostName} (${games.size} games)"
                }
                _state.value = _state.value.copy(
                    isBusy = false,
                    activeHost = record,
                    focusVddAvailable = ack.focusVddAvailable,
                    games = games,
                    statusMessage = msg,
                )
                fetchMissingArtwork(record, games)
                onConnected()
            }.onFailure { err ->
                _state.value = _state.value.copy(
                    isBusy = false,
                    statusMessage = "Connect failed: ${err.message}",
                )
            }
        }
    }

    private fun fetchMissingArtwork(record: PairedHostRecord, games: List<GameEntry>) {
        if (games.isEmpty()) return
        scope.launch {
            runCatching {
                HostTlsClient.connect(
                    record.address,
                    record.controlPort,
                    expectedFingerprintHex = record.certFingerprintHex,
                ).use { tls ->
                    tls.hello(_state.value.clientUuid, Build.MODEL)
                    val artMap = _state.value.artworkBytesByGameId.toMutableMap()
                    for (game in games.take(24)) {
                        if (artMap.containsKey(game.gameId)) continue
                        runCatching {
                            val art = tls.requestArtwork(game.gameId, ArtworkKind.Poster)
                            val bytes = Base64.decode(art.dataBase64, Base64.DEFAULT)
                            if (bytes.isNotEmpty()) {
                                artMap[game.gameId] = bytes
                            }
                        }
                    }
                    artMap.toMap()
                }
            }.onSuccess { updatedArt ->
                _state.value = _state.value.copy(artworkBytesByGameId = updatedArt)
            }
        }
    }

    fun removePairedHost(hostUuid: String) {
        val updated = store.removePairedHost(hostUuid)
        val active = _state.value.activeHost?.takeIf { it.hostUuid != hostUuid }
        _state.value = _state.value.copy(pairedHosts = updated, activeHost = active)
    }

    fun wakeHost(record: PairedHostRecord) {
        if (record.macAddress.isBlank()) {
            _state.value = _state.value.copy(statusMessage = "No MAC address stored for ${record.hostName}")
            return
        }
        scope.launch {
            runCatching {
                WakeOnLan.sendMagicPacket(record.macAddress)
            }.onSuccess {
                _state.value = _state.value.copy(statusMessage = "Sent Wake-on-LAN magic packet to ${record.hostName}")
            }.onFailure { err ->
                _state.value = _state.value.copy(statusMessage = "WoL failed: ${err.message}")
            }
        }
    }

    fun launchStream(activityContext: Context, game: GameEntry, displayProfile: ClientDisplayProfile) {
        val host = _state.value.activeHost ?: run {
            _state.value = _state.value.copy(statusMessage = "Select and connect a Windows Host first")
            return
        }
        val intent = Intent(activityContext, StreamActivity::class.java).apply {
            putExtra(StreamActivity.EXTRA_HOST_ADDRESS, host.address)
            putExtra(StreamActivity.EXTRA_CONTROL_PORT, host.controlPort)
            putExtra(StreamActivity.EXTRA_CERT_FP, host.certFingerprintHex)
            putExtra(StreamActivity.EXTRA_GAME_ID, game.gameId)
            putExtra(StreamActivity.EXTRA_GAME_NAME, game.name)
            putExtra(StreamActivity.EXTRA_NATIVE_W, displayProfile.nativeWidth)
            putExtra(StreamActivity.EXTRA_NATIVE_H, displayProfile.nativeHeight)
            putExtra(StreamActivity.EXTRA_RATES, displayProfile.supportedRefreshRates.toFloatArray())
            putExtra(StreamActivity.EXTRA_HDR10, displayProfile.hdrCapabilities.hdr10)
            putExtra(StreamActivity.EXTRA_MAX_NITS, displayProfile.hdrCapabilities.maxLuminanceNits)
        }
        activityContext.startActivity(intent)
    }

    fun destroy() {
        scope.cancel()
    }
}
