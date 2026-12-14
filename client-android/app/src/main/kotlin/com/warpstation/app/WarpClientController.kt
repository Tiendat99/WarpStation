package com.warpstation.app

import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Base64
import com.warpstation.app.data.ClientPrefsStore
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.stream.StreamActivity
import com.warpstation.app.update.AndroidReleaseInfo
import com.warpstation.app.update.AndroidUpdateResult
import com.warpstation.app.update.GitHubReleaseUpdater
import com.warpstation.proto.discovery.DiscoveredHost
import com.warpstation.proto.discovery.WakeOnLan
import com.warpstation.proto.tls.ArtworkKind
import com.warpstation.proto.tls.ControlMessage
import com.warpstation.proto.tls.GameEntry
import com.warpstation.proto.tls.HostTlsClient
import com.warpstation.proto.tls.QrPairingPayload
import com.warpstation.proto.tls.UpdatePhase
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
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
    val activeHostVersion: String = "",
    val focusVddAvailable: Boolean = false,
    val games: List<GameEntry> = emptyList(),
    val posterBytesByGameId: Map<String, ByteArray> = emptyMap(),
    val heroBytesByGameId: Map<String, ByteArray> = emptyMap(),
    val logoBytesByGameId: Map<String, ByteArray> = emptyMap(),
    val pairingTarget: PairingTarget? = null,
    val androidReleaseInfo: AndroidReleaseInfo? = null,
    val androidUpdateStatus: String = "",
    val androidUpdateProgress: Int = 0,
    val hostUpdateStatus: ControlMessage.HostUpdateStatus? = null,
    val statusMessage: String = "Orbital Station Ready",
    val isBusy: Boolean = false,
)

class WarpClientController(context: Context) {
    private val appContext = context.applicationContext
    private val store = ClientPrefsStore(appContext)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val artCacheDir = File(appContext.cacheDir, "art").apply { mkdirs() }

    private val _state = MutableStateFlow(
        WarpUiState(
            clientUuid = store.getOrCreateClientUuid(),
            clientCertFingerprintHex = store.getOrCreateClientFingerprintHex(),
            settings = store.loadSettings(),
            pairedHosts = store.loadPairedHosts(),
        ),
    )
    val state: StateFlow<WarpUiState> = _state.asStateFlow()

    fun autoConnectLastHost(onConnected: () -> Unit = {}) {
        if (_state.value.activeHost != null) return
        val last = _state.value.pairedHosts.lastOrNull() ?: return
        connectHost(last, silentFail = true, onConnected = onConnected)
    }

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

    /**
     * Instant QR Code pairing: parses `warpstation://pair/v1?...`, probes all advertised LAN/VPN IPs,
     * verifies the pinned host TLS fingerprint, exchanges HMAC proof, and enters Console Home.
     */
    fun pairWithQrUri(rawUri: String, onPaired: () -> Unit = {}) {
        val payload = QrPairingPayload.fromUri(rawUri).getOrElse { err ->
            _state.value = _state.value.copy(statusMessage = "Invalid QR: ${err.message}")
            return
        }
        val cur = _state.value
        _state.value = cur.copy(
            isBusy = true,
            statusMessage = "Linking ${payload.hostName} via QR...",
        )

        scope.launch {
            runCatching {
                val matched = payload.addresses.map { ip ->
                    async {
                        runCatching {
                            val tls = HostTlsClient.connect(
                                host = ip,
                                port = payload.controlPort,
                                expectedFingerprintHex = payload.hostFingerprintHex,
                                connectTimeoutMs = 2200,
                                readTimeoutMs = 8000,
                            )
                            ip to tls
                        }.getOrNull()
                    }
                }.awaitAll().filterNotNull()

                val winner = matched.firstOrNull()
                    ?: error("Could not reach ${payload.hostName} on ${payload.addresses.joinToString()}")
                // Close any secondary winning sockets
                matched.drop(1).forEach { (_, extraTls) -> runCatching { extraTls.close() } }

                val (bestIp, tls) = winner
                tls.use { conn ->
                    val res = conn.performQrTokenPairing(
                        clientUuid = cur.clientUuid,
                        deviceName = "${Build.MANUFACTURER} ${Build.MODEL}",
                        clientCertFingerprintHex = cur.clientCertFingerprintHex,
                        qrToken = payload.pairingToken,
                    )
                    require(res.paired) { res.reason ?: "QR pairing rejected" }
                    val ack = conn.hello(cur.clientUuid, Build.MODEL)
                    val record = PairedHostRecord(
                        hostUuid = ack.hostUuid,
                        hostName = ack.hostName,
                        address = bestIp,
                        controlPort = payload.controlPort,
                        mediaPort = payload.controlPort + 1,
                        macAddress = payload.macAddress,
                        certFingerprintHex = conn.peerCertFingerprintHex,
                    )
                    val updatedList = store.upsertPairedHost(record)
                    val games = runCatching { conn.listGames() }.getOrDefault(emptyList())
                    Triple(record, updatedList, Triple(ack.focusVddAvailable, ack.hostVersion, games))
                }
            }.onSuccess { (record, updatedList, meta) ->
                _state.value = _state.value.copy(
                    isBusy = false,
                    pairingTarget = null,
                    pairedHosts = updatedList,
                    activeHost = record,
                    focusVddAvailable = meta.first,
                    activeHostVersion = meta.second,
                    games = meta.third,
                    statusMessage = "Linked to ${record.hostName}",
                )
                fetchAndCacheArtwork(record, meta.third)
                onPaired()
            }.onFailure { err ->
                _state.value = _state.value.copy(
                    isBusy = false,
                    statusMessage = "QR link failed: ${err.message}",
                )
            }
        }
    }

    fun submitPinPairing(pin: String, onPaired: () -> Unit = {}) {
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
                    Triple(record, updatedList, Triple(ack.focusVddAvailable, ack.hostVersion, games))
                }
            }.onSuccess { (record, updatedList, meta) ->
                _state.value = _state.value.copy(
                    isBusy = false,
                    pairingTarget = null,
                    pairedHosts = updatedList,
                    activeHost = record,
                    focusVddAvailable = meta.first,
                    activeHostVersion = meta.second,
                    games = meta.third,
                    statusMessage = "Paired & linked to ${record.hostName}",
                )
                fetchAndCacheArtwork(record, meta.third)
                onPaired()
            }.onFailure { err ->
                _state.value = _state.value.copy(
                    isBusy = false,
                    statusMessage = "Pairing failed: ${err.message}",
                )
            }
        }
    }

    fun connectHost(record: PairedHostRecord, silentFail: Boolean = false, onConnected: () -> Unit = {}) {
        val cur = _state.value
        if (!silentFail) {
            _state.value = cur.copy(isBusy = true, statusMessage = "Connecting to ${record.hostName}...")
        }
        scope.launch {
            runCatching {
                HostTlsClient.connect(
                    record.address,
                    record.controlPort,
                    expectedFingerprintHex = record.certFingerprintHex,
                    connectTimeoutMs = if (silentFail) 2000 else 5000,
                ).use { tls ->
                    val ack = tls.hello(cur.clientUuid, Build.MODEL)
                    val resumable = tls.sessionResumeCheck(cur.clientUuid)
                    val games = tls.listGames()
                    Triple(ack, games, resumable)
                }
            }.onSuccess { (ack, games, resumable) ->
                val msg = if (resumable != null) {
                    "Linked to ${record.hostName} • Instant Resume Ready"
                } else {
                    "Linked to ${record.hostName} (${games.size} games)"
                }
                _state.value = _state.value.copy(
                    isBusy = false,
                    activeHost = record,
                    activeHostVersion = ack.hostVersion,
                    focusVddAvailable = ack.focusVddAvailable,
                    games = games,
                    statusMessage = msg,
                )
                fetchAndCacheArtwork(record, games)
                onConnected()
            }.onFailure { err ->
                _state.value = _state.value.copy(
                    isBusy = false,
                    statusMessage = if (silentFail) cur.statusMessage else "Connect failed: ${err.message}",
                )
            }
        }
    }

    /**
     * Loads disk-cached `Poster`, `Hero`, and `Logo` images immediately, then fetches any missing
     * or hash-updated artwork over TLS 1.3 (`ControlMessage.GetArtwork`).
     */
    private fun fetchAndCacheArtwork(record: PairedHostRecord, games: List<GameEntry>) {
        if (games.isEmpty()) return
        scope.launch {
            val posters = _state.value.posterBytesByGameId.toMutableMap()
            val heroes = _state.value.heroBytesByGameId.toMutableMap()
            val logos = _state.value.logoBytesByGameId.toMutableMap()

            fun cacheFile(game: GameEntry, kind: ArtworkKind): File {
                val hashTag = game.artSha256?.take(12) ?: "local"
                val safeId = game.gameId.replace(Regex("[^A-Za-z0-9_-]"), "_")
                return File(artCacheDir, "${safeId}_${kind.name.lowercase()}_$hashTag.png")
            }

            // 1. Hydrate from Android disk cache first for instant zero-lag Console display
            for (game in games) {
                cacheFile(game, ArtworkKind.Poster).takeIf { it.isFile }?.let {
                    posters[game.gameId] = it.readBytes()
                }
                cacheFile(game, ArtworkKind.Hero).takeIf { it.isFile }?.let {
                    heroes[game.gameId] = it.readBytes()
                }
                cacheFile(game, ArtworkKind.Logo).takeIf { it.isFile }?.let {
                    logos[game.gameId] = it.readBytes()
                }
            }
            _state.value = _state.value.copy(
                posterBytesByGameId = posters.toMap(),
                heroBytesByGameId = heroes.toMap(),
                logoBytesByGameId = logos.toMap(),
            )

            // 2. Fetch missing assets over TLS (Hero/Logo for top games + Posters for all)
            runCatching {
                HostTlsClient.connect(
                    record.address,
                    record.controlPort,
                    expectedFingerprintHex = record.certFingerprintHex,
                ).use { tls ->
                    tls.hello(_state.value.clientUuid, Build.MODEL)
                    for ((index, game) in games.withIndex()) {
                        val kinds = if (index < 12) {
                            listOf(ArtworkKind.Poster, ArtworkKind.Hero, ArtworkKind.Logo)
                        } else {
                            listOf(ArtworkKind.Poster)
                        }
                        for (kind in kinds) {
                            val map = when (kind) {
                                ArtworkKind.Poster -> posters
                                ArtworkKind.Hero -> heroes
                                ArtworkKind.Logo -> logos
                                else -> posters
                            }
                            if (map.containsKey(game.gameId)) continue
                            runCatching {
                                val art = tls.requestArtwork(game.gameId, kind)
                                val bytes = Base64.decode(art.dataBase64, Base64.DEFAULT)
                                if (bytes.isNotEmpty()) {
                                    cacheFile(game, kind).writeBytes(bytes)
                                    map[game.gameId] = bytes
                                }
                            }
                        }
                        if (index % 4 == 3 || index == games.lastIndex) {
                            _state.value = _state.value.copy(
                                posterBytesByGameId = posters.toMap(),
                                heroBytesByGameId = heroes.toMap(),
                                logoBytesByGameId = logos.toMap(),
                            )
                        }
                    }
                }
            }
        }
    }

    fun checkAndroidUpdate() {
        _state.value = _state.value.copy(androidUpdateStatus = "Checking GitHub Releases...")
        scope.launch {
            GitHubReleaseUpdater.checkLatestRelease().onSuccess { info ->
                _state.value = _state.value.copy(
                    androidReleaseInfo = info,
                    androidUpdateStatus = if (info.updateAvailable) {
                        "New mobile build ${info.latestVersion} available"
                    } else {
                        "Mobile app is up to date (${info.currentVersion})"
                    },
                )
            }.onFailure { err ->
                _state.value = _state.value.copy(
                    androidUpdateStatus = "Check failed: ${err.message}",
                )
            }
        }
    }

    fun downloadAndInstallAndroidUpdate(activityContext: Context) {
        val info = _state.value.androidReleaseInfo ?: return
        _state.value = _state.value.copy(
            androidUpdateStatus = "Downloading ${info.latestVersion}...",
            androidUpdateProgress = 5,
        )
        scope.launch {
            when (
                val res = GitHubReleaseUpdater.downloadAndVerifyApk(appContext, info) { pct ->
                    _state.value = _state.value.copy(
                        androidUpdateProgress = pct,
                        androidUpdateStatus = "Downloading & verifying SHA-256 ($pct%)...",
                    )
                }
            ) {
                is AndroidUpdateResult.NeedsInstallPermission -> {
                    _state.value = _state.value.copy(
                        androidUpdateStatus = "Grant 'Install unknown apps' permission, then tap Update again",
                        androidUpdateProgress = 0,
                    )
                    activityContext.startActivity(res.settingsIntent)
                }
                is AndroidUpdateResult.ReadyToInstall -> {
                    _state.value = _state.value.copy(
                        androidUpdateProgress = 100,
                        androidUpdateStatus = if (res.signingCertMatches) {
                            "SHA-256 verified. Launching Android installer..."
                        } else {
                            "SHA-256 verified (different signing cert — may ask to reinstall)."
                        },
                    )
                    GitHubReleaseUpdater.launchApkInstaller(activityContext, res.apkFile)
                }
                is AndroidUpdateResult.Error -> {
                    _state.value = _state.value.copy(
                        androidUpdateProgress = 0,
                        androidUpdateStatus = "Update error: ${res.message}",
                    )
                }
            }
        }
    }

    fun checkHostUpdate() {
        val host = _state.value.activeHost ?: return
        _state.value = _state.value.copy(statusMessage = "Checking PC updates...")
        scope.launch {
            runCatching {
                HostTlsClient.connect(host.address, host.controlPort, expectedFingerprintHex = host.certFingerprintHex).use { tls ->
                    tls.hello(_state.value.clientUuid, Build.MODEL)
                    tls.sendControl(ControlMessage.CheckHostUpdate)
                    tls.readControl() as? ControlMessage.HostUpdateStatus
                        ?: error("Unexpected response to CheckHostUpdate")
                }
            }.onSuccess { status ->
                _state.value = _state.value.copy(
                    hostUpdateStatus = status,
                    statusMessage = if (status.updateAvailable) {
                        "PC update ${status.latestVersion} available"
                    } else {
                        "PC Host v${status.currentVersion} is up to date"
                    },
                )
            }.onFailure { err ->
                _state.value = _state.value.copy(statusMessage = "PC update check failed: ${err.message}")
            }
        }
    }

    fun triggerHostUpdate() {
        val host = _state.value.activeHost ?: return
        val target = _state.value.hostUpdateStatus?.latestVersion
        _state.value = _state.value.copy(
            statusMessage = "Triggering update on ${host.hostName}...",
        )
        scope.launch {
            var restarting = false
            runCatching {
                HostTlsClient.connect(
                    host.address,
                    host.controlPort,
                    expectedFingerprintHex = host.certFingerprintHex,
                    readTimeoutMs = 60_000,
                ).use { tls ->
                    tls.hello(_state.value.clientUuid, Build.MODEL)
                    tls.sendControl(ControlMessage.TriggerHostUpdate(target))
                    while (true) {
                        val msg = tls.readControl()
                        if (msg is ControlMessage.HostUpdateStatus) {
                            _state.value = _state.value.copy(
                                hostUpdateStatus = msg,
                                statusMessage = when (msg.phase) {
                                    UpdatePhase.Downloading -> "PC downloading (${msg.progressPct}%)..."
                                    UpdatePhase.Verifying -> "PC verifying SHA-256..."
                                    UpdatePhase.Applying -> "PC staging files..."
                                    UpdatePhase.Restarting -> "PC restarting into new version..."
                                    UpdatePhase.UpToDate -> "PC is already up to date"
                                    UpdatePhase.Failed -> "PC update failed: ${msg.error}"
                                    else -> "PC updating..."
                                },
                            )
                            if (msg.phase == UpdatePhase.Restarting) {
                                restarting = true
                                break
                            }
                            if (msg.phase == UpdatePhase.Failed || msg.phase == UpdatePhase.UpToDate) {
                                break
                            }
                        }
                    }
                }
            }.onFailure { err ->
                if (!restarting) {
                    _state.value = _state.value.copy(statusMessage = "Remote PC update error: ${err.message}")
                }
            }

            if (restarting) {
                // Wait briefly for Windows Host swap + relaunch, then auto-reconnect
                delay(3800)
                connectHost(host, silentFail = false)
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
                _state.value = _state.value.copy(statusMessage = "Sent Wake-on-LAN packet to ${record.hostName}")
            }.onFailure { err ->
                _state.value = _state.value.copy(statusMessage = "WoL failed: ${err.message}")
            }
        }
    }

    fun launchStream(activityContext: Context, game: GameEntry) {
        val host = _state.value.activeHost ?: run {
            _state.value = _state.value.copy(statusMessage = "Link a Windows Host first")
            return
        }
        val intent = Intent(activityContext, StreamActivity::class.java).apply {
            putExtra(StreamActivity.EXTRA_HOST_ADDRESS, host.address)
            putExtra(StreamActivity.EXTRA_CONTROL_PORT, host.controlPort)
            putExtra(StreamActivity.EXTRA_CERT_FP, host.certFingerprintHex)
            putExtra(StreamActivity.EXTRA_GAME_ID, game.gameId)
            putExtra(StreamActivity.EXTRA_GAME_NAME, game.name)
        }
        activityContext.startActivity(intent)
    }

    fun destroy() {
        scope.cancel()
    }
}
