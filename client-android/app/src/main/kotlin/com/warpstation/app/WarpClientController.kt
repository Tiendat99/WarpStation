package com.warpstation.app

import android.content.Context
import android.content.Intent
import android.media.MediaCodecList
import android.os.Build
import android.util.Base64
import android.util.Log
import com.warpstation.app.data.ClientPrefsStore
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.data.QualityPreset
import com.warpstation.app.stream.StreamActivity
import com.warpstation.app.ui.i18n.localizedString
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
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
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
    val isCheckingAndroidUpdate: Boolean = false,
    val isDownloadingAndroidUpdate: Boolean = false,
    val hostUpdateStatus: ControlMessage.HostUpdateStatus? = null,
    val isCheckingHostUpdate: Boolean = false,
    val isUpdatingHost: Boolean = false,
    val statusMessage: String = "",
    val isBusy: Boolean = false,
)

class WarpClientController(context: Context) {
    private val appContext = context.applicationContext
    private val store = ClientPrefsStore(appContext)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val artCacheDir = File(appContext.cacheDir, "art").apply { mkdirs() }

    private val reconnectBackoffByUuid = ConcurrentHashMap<String, BackoffEntry>()
    private val checkAndroidInFlight = AtomicBoolean(false)
    private val downloadAndroidInFlight = AtomicBoolean(false)
    private val checkHostInFlight = AtomicBoolean(false)
    private val updateHostInFlight = AtomicBoolean(false)

    private data class BackoffEntry(val failures: Int, val nextAttemptAtMs: Long)

    private val initialSettings = store.loadSettings()

    private val _state = MutableStateFlow(
        WarpUiState(
            clientUuid = store.getOrCreateClientUuid(),
            clientCertFingerprintHex = store.getOrCreateClientFingerprintHex(),
            settings = initialSettings,
            pairedHosts = store.loadPairedHosts(),
            statusMessage = str(initialSettings, R.string.status_ready),
        ),
    )
    val state: StateFlow<WarpUiState> = _state.asStateFlow()

    private fun str(settings: ClientSettings, resId: Int, vararg args: Any): String =
        localizedString(appContext, settings.language, resId, *args)

    fun autoConnectLastHost() {
        val cur = _state.value
        if (cur.activeHost != null) return
        val lastUuid = store.getLastActiveHostUuid()
        val last = (if (lastUuid != null) cur.pairedHosts.firstOrNull { it.hostUuid == lastUuid } else null)
            ?: cur.pairedHosts.lastOrNull()
            ?: return
        connectHost(last, silentFail = true)
    }

    /**
     * Silently updates stored LAN IPs for already-paired PCs when mDNS/UDP discovery detects
     * a DHCP address change, and auto-connects (with per-host backoff) if no host is active.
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
                val mergedAddresses = (listOf(freshIp) + discovered.addresses + existing.allAddresses())
                    .map { it.trim() }
                    .filter { it.isNotEmpty() }
                    .distinct()
                val refreshed = existing.copy(
                    hostName = discovered.hostName.ifBlank { existing.hostName },
                    address = freshIp,
                    controlPort = discovered.controlPort,
                    mediaPort = discovered.mediaPort,
                    macAddress = discovered.macAddress.ifBlank { existing.macAddress },
                    addresses = mergedAddresses,
                )
                updatedList = store.upsertPairedHost(refreshed)
                reconnectBackoffByUuid.remove(discovered.hostUuid)
                changed = true
            }
        }
        if (changed) {
            _state.update { s ->
                val updatedActive = s.activeHost?.let { active ->
                    updatedList.firstOrNull { it.hostUuid == active.hostUuid } ?: active
                }
                s.copy(pairedHosts = updatedList, activeHost = updatedActive)
            }
        }
        val latest = _state.value
        if (latest.activeHost == null && !latest.isBusy) {
            val now = System.currentTimeMillis()
            val reachableLast = updatedList.lastOrNull { p ->
                val discoveredMatch = discoveredHosts.any { it.hostUuid == p.hostUuid }
                val backoff = reconnectBackoffByUuid[p.hostUuid]
                discoveredMatch && (backoff == null || now >= backoff.nextAttemptAtMs)
            }
            if (reachableLast != null) {
                connectHost(reachableLast, silentFail = true)
            }
        }
    }

    fun updateSettings(transform: (ClientSettings) -> ClientSettings) {
        var savedNext: ClientSettings? = null
        _state.update { prev ->
            val rawNext = transform(prev.settings)
            val qualityChanged = rawNext.preset == prev.settings.preset && (
                rawNext.fpsTier != prev.settings.fpsTier ||
                    rawNext.renderScalePreset != prev.settings.renderScalePreset ||
                    rawNext.codec != prev.settings.codec ||
                    rawNext.bitrateKbps != prev.settings.bitrateKbps ||
                    rawNext.pacingMode != prev.settings.pacingMode ||
                    rawNext.perfPreset != prev.settings.perfPreset
                )
            val next = if (qualityChanged) rawNext.copy(preset = QualityPreset.CUSTOM) else rawNext
            savedNext = next
            val readyOld = str(prev.settings, R.string.status_ready)
            val refreshedStatus = if (prev.settings.language != next.language && prev.statusMessage == readyOld) {
                str(next, R.string.status_ready)
            } else {
                prev.statusMessage
            }
            prev.copy(settings = next, statusMessage = refreshedStatus)
        }
        savedNext?.let { store.saveSettings(it) }
    }

    fun applyQualityPreset(preset: QualityPreset, maxDeviceHz: Int) {
        scope.launch {
            val supportsHevc = hasHardwareDecoder("video/hevc")
            updateSettings { it.withPreset(preset, maxDeviceHz = maxDeviceHz, supportsHevc = supportsHevc) }
        }
    }

    private fun hasHardwareDecoder(mime: String): Boolean = runCatching {
        MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.any { info ->
            if (info.isEncoder) return@any false
            val isSw = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                info.isSoftwareOnly
            } else {
                val lower = info.name.lowercase()
                lower.startsWith("omx.google.") || lower.startsWith("c2.android.")
            }
            !isSw && info.supportedTypes.any { it.equals(mime, ignoreCase = true) }
        }
    }.getOrDefault(false)

    /**
     * Instant QR Code pairing: parses `warpstation://pair/v1?...`, races advertised LAN/VPN IPs
     * to take the first reachable winner, verifies the pinned host TLS fingerprint, exchanges HMAC proof,
     * and enters Console Home.
     */
    fun pairWithQrUri(rawUri: String, onPaired: () -> Unit = {}) {
        val payload = QrPairingPayload.fromUri(rawUri).getOrElse { err ->
            Log.w(TAG, "Invalid QR URI: ${err.javaClass.simpleName}")
            _state.update { s ->
                s.copy(statusMessage = str(s.settings, R.string.status_invalid_qr))
            }
            return
        }
        val cur = _state.value
        _state.update { s ->
            s.copy(
                isBusy = true,
                statusMessage = str(s.settings, R.string.status_connecting_to, payload.hostName),
            )
        }

        scope.launch {
            runCatching {
                val winner = raceFirstReachableHost(
                    addresses = payload.addresses,
                    port = payload.controlPort,
                    expectedFingerprintHex = payload.hostFingerprintHex,
                    connectTimeoutMs = 2200,
                    readTimeoutMs = 8000,
                ) ?: error("unreachable")

                val (bestIp, tls) = winner
                tls.use { conn ->
                    val res = conn.performQrTokenPairing(
                        clientUuid = cur.clientUuid,
                        deviceName = "${Build.MANUFACTURER} ${Build.MODEL}",
                        clientCertFingerprintHex = cur.clientCertFingerprintHex,
                        qrToken = payload.pairingToken,
                    )
                    require(res.paired) { "pair_rejected" }
                    val ack = conn.hello(cur.clientUuid, Build.MODEL)
                    val record = PairedHostRecord(
                        hostUuid = ack.hostUuid,
                        hostName = ack.hostName,
                        address = bestIp,
                        controlPort = payload.controlPort,
                        mediaPort = payload.controlPort + 1,
                        macAddress = payload.macAddress,
                        certFingerprintHex = conn.peerCertFingerprintHex,
                        addresses = (listOf(bestIp) + payload.addresses)
                            .map { it.trim() }
                            .filter { it.isNotEmpty() }
                            .distinct(),
                    )
                    val updatedList = store.upsertPairedHost(record)
                    store.setLastActiveHostUuid(record.hostUuid)
                    val games = runCatching { conn.listGames() }.getOrDefault(emptyList())
                    Triple(record, updatedList, Triple(ack.focusVddAvailable, ack.hostVersion, games))
                }
            }.onSuccess { (record, updatedList, meta) ->
                reconnectBackoffByUuid.remove(record.hostUuid)
                _state.update { s ->
                    val switchedHost = s.activeHost?.hostUuid != record.hostUuid
                    s.copy(
                        isBusy = false,
                        pairedHosts = updatedList,
                        activeHost = record,
                        focusVddAvailable = meta.first,
                        activeHostVersion = meta.second,
                        games = meta.third,
                        posterBytesByGameId = if (switchedHost) emptyMap() else s.posterBytesByGameId,
                        heroBytesByGameId = if (switchedHost) emptyMap() else s.heroBytesByGameId,
                        logoBytesByGameId = if (switchedHost) emptyMap() else s.logoBytesByGameId,
                        hostUpdateStatus = if (switchedHost) null else s.hostUpdateStatus,
                        statusMessage = str(s.settings, R.string.status_connected_to, record.hostName),
                    )
                }
                fetchAndCacheArtwork(record, meta.third)
                onPaired()
            }.onFailure { err ->
                Log.w(TAG, "QR pairing failed: ${err.javaClass.simpleName}")
                val resId = if (err.message == "unreachable") {
                    R.string.status_unreachable_pc
                } else {
                    R.string.status_qr_link_failed
                }
                _state.update { s ->
                    s.copy(isBusy = false, statusMessage = str(s.settings, resId))
                }
            }
        }
    }

    private suspend fun raceFirstReachableHost(
        addresses: List<String>,
        port: Int,
        expectedFingerprintHex: String,
        connectTimeoutMs: Int,
        readTimeoutMs: Int,
    ): Pair<String, HostTlsClient>? = coroutineScope {
        if (addresses.isEmpty()) return@coroutineScope null
        val channel = Channel<Pair<String, HostTlsClient>?>(capacity = Channel.UNLIMITED)
        val jobs = addresses.map { ip ->
            async(Dispatchers.IO) {
                val res = runCatching {
                    val tls = HostTlsClient.connect(
                        host = ip,
                        port = port,
                        expectedFingerprintHex = expectedFingerprintHex,
                        connectTimeoutMs = connectTimeoutMs,
                        readTimeoutMs = readTimeoutMs,
                    )
                    ip to tls
                }.getOrNull()
                if (!channel.trySend(res).isSuccess) {
                    runCatching { res?.second?.close() }
                }
            }
        }

        var winner: Pair<String, HostTlsClient>? = null
        var received = 0
        while (received < jobs.size) {
            val candidate = channel.receive()
            received += 1
            if (candidate != null) {
                winner = candidate
                break
            }
        }
        jobs.forEach { it.cancel() }
        channel.close()
        // Drain and close any secondary sockets that completed before cancellation
        while (true) {
            val extra = channel.tryReceive().getOrNull() ?: break
            if (extra !== winner) {
                runCatching { extra.second.close() }
            }
        }
        winner
    }

    fun connectHost(record: PairedHostRecord, silentFail: Boolean = false, onConnected: () -> Unit = {}) {
        val cur = _state.value
        if (!silentFail) {
            _state.update { s ->
                s.copy(
                    isBusy = true,
                    statusMessage = str(s.settings, R.string.status_connecting_to, record.hostName),
                )
            }
        }
        scope.launch {
            runCatching {
                val winner = raceFirstReachableHost(
                    addresses = record.allAddresses(),
                    port = record.controlPort,
                    expectedFingerprintHex = record.certFingerprintHex,
                    connectTimeoutMs = if (silentFail) 2000 else 5000,
                    readTimeoutMs = 15_000,
                ) ?: error("unreachable")
                val (bestIp, tls) = winner
                val effectiveRecord = if (bestIp != record.address) {
                    record.copy(address = bestIp)
                } else {
                    record
                }
                tls.use { conn ->
                    val ack = conn.hello(cur.clientUuid, Build.MODEL)
                    val resumable = conn.sessionResumeCheck(cur.clientUuid)
                    val games = conn.listGames()
                    Pair(effectiveRecord, Triple(ack, games, resumable))
                }
            }.onSuccess { (effectiveRecord, meta) ->
                val (ack, games, resumable) = meta
                val updatedHosts = if (effectiveRecord.address != record.address) {
                    store.upsertPairedHost(effectiveRecord)
                } else {
                    _state.value.pairedHosts
                }
                store.setLastActiveHostUuid(effectiveRecord.hostUuid)
                reconnectBackoffByUuid.remove(effectiveRecord.hostUuid)
                _state.update { s ->
                    val switchedHost = s.activeHost?.hostUuid != effectiveRecord.hostUuid
                    val msg = if (resumable != null) {
                        str(s.settings, R.string.status_connected_resume)
                    } else {
                        str(s.settings, R.string.status_connected_games, games.size)
                    }
                    s.copy(
                        isBusy = false,
                        pairedHosts = updatedHosts,
                        activeHost = effectiveRecord,
                        activeHostVersion = ack.hostVersion,
                        focusVddAvailable = ack.focusVddAvailable,
                        games = games,
                        posterBytesByGameId = if (switchedHost) emptyMap() else s.posterBytesByGameId,
                        heroBytesByGameId = if (switchedHost) emptyMap() else s.heroBytesByGameId,
                        logoBytesByGameId = if (switchedHost) emptyMap() else s.logoBytesByGameId,
                        hostUpdateStatus = if (switchedHost) null else s.hostUpdateStatus,
                        statusMessage = msg,
                    )
                }
                fetchAndCacheArtwork(effectiveRecord, games)
                onConnected()
            }.onFailure { err ->
                Log.w(TAG, "Connect failed for ${record.hostUuid}: ${err.javaClass.simpleName}")
                val prev = reconnectBackoffByUuid[record.hostUuid]?.failures ?: 0
                val nextFailures = (prev + 1).coerceAtMost(6)
                val cooldownMs = (5_000L shl (nextFailures - 1)).coerceAtMost(60_000L)
                reconnectBackoffByUuid[record.hostUuid] = BackoffEntry(
                    failures = nextFailures,
                    nextAttemptAtMs = System.currentTimeMillis() + cooldownMs,
                )
                _state.update { s ->
                    s.copy(
                        isBusy = false,
                        statusMessage = if (silentFail) s.statusMessage else str(s.settings, R.string.status_could_not_reach_pc),
                    )
                }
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
            if (_state.value.activeHost?.hostUuid != record.hostUuid) return@launch
            pruneOldArtworkCache()

            val posters = _state.value.posterBytesByGameId.toMutableMap()
            val heroes = _state.value.heroBytesByGameId.toMutableMap()
            val logos = _state.value.logoBytesByGameId.toMutableMap()

            fun cacheFile(game: GameEntry, kind: ArtworkKind): File {
                val hashTag = game.artSha256?.take(12) ?: "local"
                val safeId = game.gameId.replace(Regex("[^A-Za-z0-9_-]"), "_")
                return File(artCacheDir, "${safeId}_${kind.name.lowercase()}_$hashTag.png")
            }

            fun writeAtomic(target: File, bytes: ByteArray) {
                val tmp = File(artCacheDir, "${target.name}.tmp")
                runCatching {
                    tmp.writeBytes(bytes)
                    if (target.exists()) target.delete()
                    tmp.renameTo(target)
                }.onFailure {
                    tmp.delete()
                }
            }

            // 1. Hydrate from Android disk cache first for instant zero-lag Console display
            for (game in games) {
                cacheFile(game, ArtworkKind.Poster).takeIf { it.isFile }?.let {
                    runCatching { posters[game.gameId] = it.readBytes() }
                }
                cacheFile(game, ArtworkKind.Hero).takeIf { it.isFile }?.let {
                    runCatching { heroes[game.gameId] = it.readBytes() }
                }
                cacheFile(game, ArtworkKind.Logo).takeIf { it.isFile }?.let {
                    runCatching { logos[game.gameId] = it.readBytes() }
                }
            }
            _state.update { s ->
                if (s.activeHost?.hostUuid != record.hostUuid) {
                    s
                } else {
                    s.copy(
                        posterBytesByGameId = posters.toMap(),
                        heroBytesByGameId = heroes.toMap(),
                        logoBytesByGameId = logos.toMap(),
                    )
                }
            }

            // 2. Fetch missing assets over TLS (Hero/Logo for top games + Posters for all)
            runCatching {
                HostTlsClient.connect(
                    record.address,
                    record.controlPort,
                    expectedFingerprintHex = record.certFingerprintHex,
                ).use { tls ->
                    tls.hello(_state.value.clientUuid, Build.MODEL)
                    for ((index, game) in games.withIndex()) {
                        if (_state.value.activeHost?.hostUuid != record.hostUuid) return@use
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
                                    writeAtomic(cacheFile(game, kind), bytes)
                                    map[game.gameId] = bytes
                                }
                            }
                        }
                        if (index % 4 == 3 || index == games.lastIndex) {
                            _state.update { s ->
                                if (s.activeHost?.hostUuid != record.hostUuid) {
                                    s
                                } else {
                                    s.copy(
                                        posterBytesByGameId = posters.toMap(),
                                        heroBytesByGameId = heroes.toMap(),
                                        logoBytesByGameId = logos.toMap(),
                                    )
                                }
                            }
                        }
                    }
                }
            }.onFailure { err ->
                Log.w(TAG, "Artwork fetch stopped: ${err.javaClass.simpleName}")
            }
        }
    }

    /** On-demand Hero/Logo fetch when opening GameDetailSheet for games beyond the initial preload batch. */
    fun ensureGameDetailArtwork(game: GameEntry) {
        val host = _state.value.activeHost ?: return
        if (game.gameId == "desktop" || game.gameId == "steam_big_picture") return
        val curState = _state.value
        val needHero = !curState.heroBytesByGameId.containsKey(game.gameId)
        val needLogo = !curState.logoBytesByGameId.containsKey(game.gameId)
        if (!needHero && !needLogo) return
        scope.launch {
            runCatching {
                HostTlsClient.connect(
                    host.address,
                    host.controlPort,
                    expectedFingerprintHex = host.certFingerprintHex,
                ).use { tls ->
                    tls.hello(_state.value.clientUuid, Build.MODEL)
                    val fetchedHero = if (needHero) {
                        runCatching {
                            Base64.decode(tls.requestArtwork(game.gameId, ArtworkKind.Hero).dataBase64, Base64.DEFAULT)
                                .takeIf { it.isNotEmpty() }
                        }.getOrNull()
                    } else {
                        null
                    }
                    val fetchedLogo = if (needLogo) {
                        runCatching {
                            Base64.decode(tls.requestArtwork(game.gameId, ArtworkKind.Logo).dataBase64, Base64.DEFAULT)
                                .takeIf { it.isNotEmpty() }
                        }.getOrNull()
                    } else {
                        null
                    }
                    if (fetchedHero != null || fetchedLogo != null) {
                        _state.update { s ->
                            if (s.activeHost?.hostUuid != host.hostUuid) {
                                s
                            } else {
                                s.copy(
                                    heroBytesByGameId = if (fetchedHero != null) {
                                        s.heroBytesByGameId + (game.gameId to fetchedHero)
                                    } else {
                                        s.heroBytesByGameId
                                    },
                                    logoBytesByGameId = if (fetchedLogo != null) {
                                        s.logoBytesByGameId + (game.gameId to fetchedLogo)
                                    } else {
                                        s.logoBytesByGameId
                                    },
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    private fun pruneOldArtworkCache() {
        runCatching {
            val files = artCacheDir.listFiles()?.toList().orEmpty()
            val cutoffMs = System.currentTimeMillis() - ART_CACHE_MAX_AGE_MS
            for (f in files) {
                if (f.name.endsWith(".tmp") || f.lastModified() < cutoffMs) {
                    f.delete()
                }
            }
            val remaining = artCacheDir.listFiles()?.sortedByDescending { it.lastModified() }.orEmpty()
            if (remaining.size > ART_CACHE_MAX_FILES) {
                remaining.drop(ART_CACHE_MAX_FILES).forEach { it.delete() }
            }
        }
    }

    fun checkAndroidUpdate() {
        if (!checkAndroidInFlight.compareAndSet(false, true)) return
        _state.update { s ->
            s.copy(
                isCheckingAndroidUpdate = true,
                androidUpdateStatus = str(s.settings, R.string.update_checking),
            )
        }
        scope.launch {
            try {
                GitHubReleaseUpdater.checkLatestRelease().onSuccess { info ->
                    _state.update { s ->
                        val msg = if (info.updateAvailable) {
                            str(s.settings, R.string.update_available_ver, info.latestVersion)
                        } else {
                            str(s.settings, R.string.update_up_to_date)
                        }
                        s.copy(androidReleaseInfo = info, androidUpdateStatus = msg)
                    }
                }.onFailure { err ->
                    Log.w(TAG, "Android update check failed: ${err.javaClass.simpleName}")
                    _state.update { s ->
                        s.copy(androidUpdateStatus = str(s.settings, R.string.update_check_failed))
                    }
                }
            } finally {
                checkAndroidInFlight.set(false)
                _state.update { it.copy(isCheckingAndroidUpdate = false) }
            }
        }
    }

    fun downloadAndInstallAndroidUpdate(activityContext: Context) {
        val info = _state.value.androidReleaseInfo ?: return
        if (!downloadAndroidInFlight.compareAndSet(false, true)) return
        _state.update { s ->
            s.copy(
                isDownloadingAndroidUpdate = true,
                androidUpdateStatus = str(s.settings, R.string.update_downloading_ver, info.latestVersion),
                androidUpdateProgress = 5,
            )
        }
        scope.launch {
            try {
                when (
                    val res = GitHubReleaseUpdater.downloadAndVerifyApk(appContext, info) { pct ->
                        _state.update { s ->
                            s.copy(
                                androidUpdateProgress = pct,
                                androidUpdateStatus = str(s.settings, R.string.update_downloading_pct, pct),
                            )
                        }
                    }
                ) {
                    is AndroidUpdateResult.NeedsInstallPermission -> {
                        _state.update { s ->
                            s.copy(
                                androidUpdateStatus = str(s.settings, R.string.update_allow_install),
                                androidUpdateProgress = 0,
                            )
                        }
                        runCatching { activityContext.startActivity(res.settingsIntent) }
                    }
                    is AndroidUpdateResult.ReadyToInstall -> {
                        if (!res.signingCertMatches) {
                            runCatching { res.apkFile.delete() }
                            _state.update { s ->
                                s.copy(
                                    androidUpdateProgress = 0,
                                    androidUpdateStatus = str(s.settings, R.string.update_signature_mismatch),
                                )
                            }
                        } else {
                            _state.update { s ->
                                s.copy(
                                    androidUpdateProgress = 100,
                                    androidUpdateStatus = str(s.settings, R.string.update_ready_install),
                                )
                            }
                            runCatching { GitHubReleaseUpdater.launchApkInstaller(activityContext, res.apkFile) }
                        }
                    }
                    is AndroidUpdateResult.Error -> {
                        Log.w(TAG, "Android APK download failed: ${res.message}")
                        _state.update { s ->
                            s.copy(
                                androidUpdateProgress = 0,
                                androidUpdateStatus = str(s.settings, R.string.update_failed),
                            )
                        }
                    }
                }
            } finally {
                downloadAndroidInFlight.set(false)
                _state.update { it.copy(isDownloadingAndroidUpdate = false) }
            }
        }
    }

    fun checkHostUpdate() {
        val host = _state.value.activeHost ?: return
        if (!checkHostInFlight.compareAndSet(false, true)) return
        _state.update { s ->
            s.copy(
                isCheckingHostUpdate = true,
                statusMessage = str(s.settings, R.string.update_pc_checking),
            )
        }
        scope.launch {
            try {
                runCatching {
                    HostTlsClient.connect(host.address, host.controlPort, expectedFingerprintHex = host.certFingerprintHex).use { tls ->
                        tls.hello(_state.value.clientUuid, Build.MODEL)
                        tls.sendControl(ControlMessage.CheckHostUpdate)
                        tls.readControl() as? ControlMessage.HostUpdateStatus
                            ?: error("unexpected_response")
                    }
                }.onSuccess { status ->
                    _state.update { s ->
                        val msg = if (status.updateAvailable) {
                            str(s.settings, R.string.update_pc_available, status.latestVersion.orEmpty())
                        } else {
                            str(s.settings, R.string.update_pc_up_to_date)
                        }
                        s.copy(hostUpdateStatus = status, statusMessage = msg)
                    }
                }.onFailure { err ->
                    Log.w(TAG, "Host update check failed: ${err.javaClass.simpleName}")
                    _state.update { s ->
                        s.copy(statusMessage = str(s.settings, R.string.update_pc_check_failed))
                    }
                }
            } finally {
                checkHostInFlight.set(false)
                _state.update { it.copy(isCheckingHostUpdate = false) }
            }
        }
    }

    fun triggerHostUpdate() {
        val host = _state.value.activeHost ?: return
        val target = _state.value.hostUpdateStatus?.latestVersion
        if (!updateHostInFlight.compareAndSet(false, true)) return
        _state.update { s ->
            s.copy(
                isUpdatingHost = true,
                statusMessage = str(s.settings, R.string.update_pc_updating, host.hostName),
            )
        }
        scope.launch {
            var restarting = false
            try {
                runCatching {
                    HostTlsClient.connect(
                        host.address,
                        host.controlPort,
                        expectedFingerprintHex = host.certFingerprintHex,
                        readTimeoutMs = 60_000,
                    ).use { tls ->
                        tls.hello(_state.value.clientUuid, Build.MODEL)
                        tls.sendControl(ControlMessage.TriggerHostUpdate(target))
                        while (currentCoroutineContext().isActive) {
                            val msg = tls.readControl()
                            if (msg is ControlMessage.HostUpdateStatus) {
                                _state.update { s ->
                                    val phaseText = when (msg.phase) {
                                        UpdatePhase.Downloading -> str(s.settings, R.string.update_pc_downloading, msg.progressPct)
                                        UpdatePhase.Verifying -> str(s.settings, R.string.update_pc_preparing)
                                        UpdatePhase.Applying -> str(s.settings, R.string.update_pc_installing)
                                        UpdatePhase.Restarting -> str(s.settings, R.string.update_pc_restarting)
                                        UpdatePhase.UpToDate -> str(s.settings, R.string.update_pc_up_to_date)
                                        UpdatePhase.Failed -> str(s.settings, R.string.update_pc_failed)
                                        else -> str(s.settings, R.string.update_pc_updating, host.hostName)
                                    }
                                    s.copy(hostUpdateStatus = msg, statusMessage = phaseText)
                                }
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
                    Log.w(TAG, "Host update failed: ${err.javaClass.simpleName}")
                    if (!restarting) {
                        _state.update { s ->
                            s.copy(statusMessage = str(s.settings, R.string.update_pc_failed))
                        }
                    }
                }
            } finally {
                updateHostInFlight.set(false)
                _state.update { it.copy(isUpdatingHost = false) }
            }

            if (restarting && currentCoroutineContext().isActive) {
                delay(3800)
                connectHost(host, silentFail = false)
            }
        }
    }

    fun removePairedHost(hostUuid: String) {
        val updated = store.removePairedHost(hostUuid)
        reconnectBackoffByUuid.remove(hostUuid)
        _state.update { s ->
            val removedActive = s.activeHost?.hostUuid == hostUuid
            if (removedActive) {
                s.copy(
                    pairedHosts = updated,
                    activeHost = null,
                    activeHostVersion = "",
                    focusVddAvailable = false,
                    games = emptyList(),
                    posterBytesByGameId = emptyMap(),
                    heroBytesByGameId = emptyMap(),
                    logoBytesByGameId = emptyMap(),
                    hostUpdateStatus = null,
                    statusMessage = str(s.settings, R.string.status_ready),
                )
            } else {
                s.copy(pairedHosts = updated)
            }
        }
    }

    fun wakeHost(record: PairedHostRecord) {
        if (record.macAddress.isBlank()) {
            _state.update { s ->
                s.copy(statusMessage = str(s.settings, R.string.status_cannot_wake))
            }
            return
        }
        scope.launch {
            runCatching {
                WakeOnLan.sendMagicPacket(record.macAddress)
            }.onSuccess {
                _state.update { s ->
                    s.copy(statusMessage = str(s.settings, R.string.status_waking_pc, record.hostName))
                }
            }.onFailure { err ->
                Log.w(TAG, "WoL failed: ${err.javaClass.simpleName}")
                _state.update { s ->
                    s.copy(statusMessage = str(s.settings, R.string.status_wake_failed))
                }
            }
        }
    }

    fun launchStream(activityContext: Context, game: GameEntry) {
        val host = _state.value.activeHost ?: run {
            _state.update { s ->
                s.copy(statusMessage = str(s.settings, R.string.status_connect_pc_first))
            }
            return
        }
        val intent = Intent(activityContext, StreamActivity::class.java).apply {
            putExtra(StreamActivity.EXTRA_HOST_ADDRESS, host.address)
            putExtra(StreamActivity.EXTRA_FALLBACK_ADDRESSES, host.allAddresses().toTypedArray())
            putExtra(StreamActivity.EXTRA_CONTROL_PORT, host.controlPort)
            putExtra(StreamActivity.EXTRA_CERT_FP, host.certFingerprintHex)
            putExtra(StreamActivity.EXTRA_GAME_ID, game.gameId)
            putExtra(StreamActivity.EXTRA_GAME_NAME, game.name)
        }
        runCatching { activityContext.startActivity(intent) }
            .onFailure { err ->
                _state.update { s ->
                    s.copy(statusMessage = err.message ?: "Unable to launch stream")
                }
            }
    }

    fun destroy() {
        scope.cancel()
    }

    companion object {
        private const val TAG = "WarpClientController"
        private const val ART_CACHE_MAX_AGE_MS = 14L * 24L * 60L * 60L * 1000L
        private const val ART_CACHE_MAX_FILES = 200
    }
}
