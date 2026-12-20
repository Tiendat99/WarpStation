package com.warpstation.app

import android.content.Context
import android.content.Intent
import android.media.MediaCodecList
import android.os.Build
import android.util.Base64
import com.warpstation.app.data.AppLanguage
import com.warpstation.app.data.ClientPrefsStore
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.data.QualityPreset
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
    val androidReleaseInfo: AndroidReleaseInfo? = null,
    val androidUpdateStatus: String = "",
    val androidUpdateProgress: Int = 0,
    val hostUpdateStatus: ControlMessage.HostUpdateStatus? = null,
    val statusMessage: String = "Sẵn sàng",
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

    /**
     * Silently updates stored LAN IPs for already-paired PCs when mDNS/UDP discovery detects
     * a DHCP address change, and auto-connects if no host is currently active.
     */
    fun refreshPairedHostAddresses(discoveredHosts: List<DiscoveredHost>) {
        if (discoveredHosts.isEmpty()) return
        val cur = _state.value
        if (cur.pairedHosts.isEmpty()) return
        var updatedList = cur.pairedHosts
        var changed = false
        for (discovered in discoveredHosts) {
            val freshIp = discovered.addresses.firstOrNull { it.isNotBlank() } ?: continue
            val existing = updatedList.firstOrNull { it.hostUuid == discovered.hostUuid } ?: continue
            if (existing.address != freshIp || existing.controlPort != discovered.controlPort) {
                val refreshed = existing.copy(
                    hostName = discovered.hostName.ifBlank { existing.hostName },
                    address = freshIp,
                    controlPort = discovered.controlPort,
                    mediaPort = discovered.mediaPort,
                    macAddress = discovered.macAddress.ifBlank { existing.macAddress },
                )
                updatedList = store.upsertPairedHost(refreshed)
                changed = true
            }
        }
        if (changed) {
            _state.value = _state.value.copy(pairedHosts = updatedList)
        }
        if (_state.value.activeHost == null && !_state.value.isBusy) {
            val reachableLast = updatedList.lastOrNull { p ->
                discoveredHosts.any { it.hostUuid == p.hostUuid }
            }
            if (reachableLast != null) {
                connectHost(reachableLast, silentFail = true)
            }
        }
    }

    fun updateSettings(transform: (ClientSettings) -> ClientSettings) {
        val prev = _state.value
        val next = transform(prev.settings)
        store.saveSettings(next)
        val refreshedStatus = if (prev.settings.language != next.language &&
            (prev.statusMessage == "Sẵn sàng" || prev.statusMessage == "Ready")
        ) {
            if (next.language == AppLanguage.VI) "Sẵn sàng" else "Ready"
        } else {
            prev.statusMessage
        }
        _state.value = prev.copy(settings = next, statusMessage = refreshedStatus)
    }

    fun applyQualityPreset(preset: QualityPreset, maxDeviceHz: Int) {
        val supportsHevc = hasHardwareDecoder("video/hevc")
        updateSettings { it.withPreset(preset, maxDeviceHz = maxDeviceHz, supportsHevc = supportsHevc) }
    }

    private fun hasHardwareDecoder(mime: String): Boolean = runCatching {
        MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.any { info ->
            !info.isEncoder && info.supportedTypes.any { it.equals(mime, ignoreCase = true) }
        }
    }.getOrDefault(true)

    /**
     * Instant QR Code pairing: parses `warpstation://pair/v1?...`, probes all advertised LAN/VPN IPs,
     * verifies the pinned host TLS fingerprint, exchanges HMAC proof, and enters Console Home.
     */
    fun pairWithQrUri(rawUri: String, onPaired: () -> Unit = {}) {
        val payload = QrPairingPayload.fromUri(rawUri).getOrElse {
            val isVi = _state.value.settings.language == AppLanguage.VI
            _state.value = _state.value.copy(
                statusMessage = if (isVi) "Mã QR không hợp lệ" else "Invalid QR code",
            )
            return
        }
        val cur = _state.value
        val isVi = cur.settings.language == AppLanguage.VI
        _state.value = cur.copy(
            isBusy = true,
            statusMessage = if (isVi) "Đang kết nối ${payload.hostName}..." else "Connecting to ${payload.hostName}...",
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
                    ?: error(
                        if (isVi) {
                            "Không tìm thấy PC. Hãy dùng chung Wi-Fi và cho phép kết nối trên PC."
                        } else {
                            "Could not reach your PC. Make sure you're on the same Wi-Fi."
                        },
                    )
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
                    pairedHosts = updatedList,
                    activeHost = record,
                    focusVddAvailable = meta.first,
                    activeHostVersion = meta.second,
                    games = meta.third,
                    statusMessage = if (isVi) {
                        "Đã kết nối ${record.hostName}"
                    } else {
                        "Connected to ${record.hostName}"
                    },
                )
                fetchAndCacheArtwork(record, meta.third)
                onPaired()
            }.onFailure { err ->
                _state.value = _state.value.copy(
                    isBusy = false,
                    statusMessage = err.message?.takeIf { it.isNotBlank() && !it.contains(":") }
                        ?: if (isVi) "Kết nối QR chưa thành công, hãy thử lại" else "Could not link PC, please try again",
                )
            }
        }
    }

    fun connectHost(record: PairedHostRecord, silentFail: Boolean = false, onConnected: () -> Unit = {}) {
        val cur = _state.value
        val isVi = cur.settings.language == AppLanguage.VI
        if (!silentFail) {
            _state.value = cur.copy(
                isBusy = true,
                statusMessage = if (isVi) "Đang kết nối ${record.hostName}..." else "Connecting to ${record.hostName}...",
            )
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
                    if (isVi) "Đã kết nối • Sẵn sàng tiếp tục" else "Connected • Ready to resume"
                } else {
                    if (isVi) "Đã kết nối (${games.size} game)" else "Connected (${games.size} games)"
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
            }.onFailure {
                _state.value = _state.value.copy(
                    isBusy = false,
                    statusMessage = if (silentFail) {
                        cur.statusMessage
                    } else if (isVi) {
                        "Chưa kết nối được PC"
                    } else {
                        "Could not reach PC"
                    },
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
        val isVi = _state.value.settings.language == AppLanguage.VI
        _state.value = _state.value.copy(
            androidUpdateStatus = if (isVi) "Đang kiểm tra bản mới..." else "Checking for updates...",
        )
        scope.launch {
            GitHubReleaseUpdater.checkLatestRelease().onSuccess { info ->
                _state.value = _state.value.copy(
                    androidReleaseInfo = info,
                    androidUpdateStatus = if (info.updateAvailable) {
                        if (isVi) "Có bản mới ${info.latestVersion}" else "Update ${info.latestVersion} available"
                    } else {
                        if (isVi) "Bạn đang dùng bản mới nhất" else "You're up to date"
                    },
                )
            }.onFailure {
                _state.value = _state.value.copy(
                    androidUpdateStatus = if (isVi) "Không kiểm tra được lúc này" else "Could not check right now",
                )
            }
        }
    }

    fun downloadAndInstallAndroidUpdate(activityContext: Context) {
        val info = _state.value.androidReleaseInfo ?: return
        val isVi = _state.value.settings.language == AppLanguage.VI
        _state.value = _state.value.copy(
            androidUpdateStatus = if (isVi) "Đang tải ${info.latestVersion}..." else "Downloading ${info.latestVersion}...",
            androidUpdateProgress = 5,
        )
        scope.launch {
            when (
                val res = GitHubReleaseUpdater.downloadAndVerifyApk(appContext, info) { pct ->
                    _state.value = _state.value.copy(
                        androidUpdateProgress = pct,
                        androidUpdateStatus = if (isVi) "Đang tải ($pct%)..." else "Downloading ($pct%)...",
                    )
                }
            ) {
                is AndroidUpdateResult.NeedsInstallPermission -> {
                    _state.value = _state.value.copy(
                        androidUpdateStatus = if (isVi) "Hãy cho phép cài đặt rồi bấm Cập nhật lại" else "Allow install permission, then tap Update again",
                        androidUpdateProgress = 0,
                    )
                    activityContext.startActivity(res.settingsIntent)
                }
                is AndroidUpdateResult.ReadyToInstall -> {
                    _state.value = _state.value.copy(
                        androidUpdateProgress = 100,
                        androidUpdateStatus = if (isVi) "Sẵn sàng cài đặt" else "Ready to install",
                    )
                    GitHubReleaseUpdater.launchApkInstaller(activityContext, res.apkFile)
                }
                is AndroidUpdateResult.Error -> {
                    _state.value = _state.value.copy(
                        androidUpdateProgress = 0,
                        androidUpdateStatus = if (isVi) "Không cập nhật được lúc này" else "Could not update right now",
                    )
                }
            }
        }
    }

    fun checkHostUpdate() {
        val host = _state.value.activeHost ?: return
        val isVi = _state.value.settings.language == AppLanguage.VI
        _state.value = _state.value.copy(
            statusMessage = if (isVi) "Đang kiểm tra bản mới trên PC..." else "Checking PC updates...",
        )
        scope.launch {
            runCatching {
                HostTlsClient.connect(host.address, host.controlPort, expectedFingerprintHex = host.certFingerprintHex).use { tls ->
                    tls.hello(_state.value.clientUuid, Build.MODEL)
                    tls.sendControl(ControlMessage.CheckHostUpdate)
                    tls.readControl() as? ControlMessage.HostUpdateStatus
                        ?: error("unexpected_response")
                }
            }.onSuccess { status ->
                _state.value = _state.value.copy(
                    hostUpdateStatus = status,
                    statusMessage = if (status.updateAvailable) {
                        if (isVi) "PC có bản mới ${status.latestVersion}" else "PC update ${status.latestVersion} available"
                    } else {
                        if (isVi) "PC đã ở bản mới nhất" else "PC is up to date"
                    },
                )
            }.onFailure {
                _state.value = _state.value.copy(
                    statusMessage = if (isVi) "Chưa kiểm tra được bản cập nhật PC" else "Could not check PC updates",
                )
            }
        }
    }

    fun triggerHostUpdate() {
        val host = _state.value.activeHost ?: return
        val target = _state.value.hostUpdateStatus?.latestVersion
        val isVi = _state.value.settings.language == AppLanguage.VI
        _state.value = _state.value.copy(
            statusMessage = if (isVi) "Đang cập nhật ${host.hostName}..." else "Updating ${host.hostName}...",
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
                                    UpdatePhase.Downloading -> if (isVi) "Đang tải trên PC (${msg.progressPct}%)..." else "Downloading on PC (${msg.progressPct}%)..."
                                    UpdatePhase.Verifying -> if (isVi) "Đang chuẩn bị cài đặt trên PC..." else "Preparing PC update..."
                                    UpdatePhase.Applying -> if (isVi) "Đang cài đặt trên PC..." else "Installing on PC..."
                                    UpdatePhase.Restarting -> if (isVi) "PC đang khởi động lại..." else "PC is restarting..."
                                    UpdatePhase.UpToDate -> if (isVi) "PC đã ở bản mới nhất" else "PC is up to date"
                                    UpdatePhase.Failed -> if (isVi) "Chưa cập nhật được PC" else "Could not update PC"
                                    else -> if (isVi) "Đang cập nhật PC..." else "Updating PC..."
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
            }.onFailure {
                if (!restarting) {
                    _state.value = _state.value.copy(
                        statusMessage = if (isVi) "Chưa cập nhật được PC" else "Could not update PC",
                    )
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
        val isVi = _state.value.settings.language == AppLanguage.VI
        if (record.macAddress.isBlank()) {
            _state.value = _state.value.copy(
                statusMessage = if (isVi) "Chưa thể bật PC này từ xa" else "Cannot wake this PC remotely",
            )
            return
        }
        scope.launch {
            runCatching {
                WakeOnLan.sendMagicPacket(record.macAddress)
            }.onSuccess {
                _state.value = _state.value.copy(
                    statusMessage = if (isVi) "Đang gửi tín hiệu bật ${record.hostName}" else "Waking up ${record.hostName}",
                )
            }.onFailure {
                _state.value = _state.value.copy(
                    statusMessage = if (isVi) "Chưa gửi được tín hiệu bật PC" else "Could not wake PC",
                )
            }
        }
    }

    fun launchStream(activityContext: Context, game: GameEntry) {
        val isVi = _state.value.settings.language == AppLanguage.VI
        val host = _state.value.activeHost ?: run {
            _state.value = _state.value.copy(
                statusMessage = if (isVi) "Hãy kết nối PC trước" else "Connect your PC first",
            )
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
