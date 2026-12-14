package com.warpstation.app

import android.graphics.Color
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import com.warpstation.app.display.DisplayProfileProbe
import com.warpstation.app.network.MdnsDiscoveryManager
import com.warpstation.app.ui.components.ConsoleShell
import com.warpstation.app.ui.components.ConsoleTab
import com.warpstation.app.ui.components.GameDetailSheet
import com.warpstation.app.ui.components.StreamTuneSheet
import com.warpstation.app.ui.hosts.HostsScreen
import com.warpstation.app.ui.library.ConsoleHomeScreen
import com.warpstation.app.ui.library.LibraryScreen
import com.warpstation.app.ui.pairing.QrScannerSheet
import com.warpstation.app.ui.settings.SettingsScreen
import com.warpstation.app.ui.theme.WarpStationTheme
import com.warpstation.proto.tls.GameEntry

class MainActivity : ComponentActivity() {
    private lateinit var controller: WarpClientController
    private lateinit var mdns: MdnsDiscoveryManager

    private var selectedTab by mutableStateOf(ConsoleTab.Station)
    private var showQrScanner by mutableStateOf(false)
    private var showTuneSheet by mutableStateOf(false)
    private var inspectedGame by mutableStateOf<GameEntry?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
        )
        controller = WarpClientController(this)
        mdns = MdnsDiscoveryManager(this)
        mdns.start()

        setContent {
            WarpStationTheme {
                val uiState by controller.state.collectAsState()
                val discovered by mdns.hosts.collectAsState()

                LaunchedEffect(Unit) {
                    if (uiState.pairedHosts.isNotEmpty()) {
                        controller.autoConnectLastHost {
                            runOnUiThread { selectedTab = ConsoleTab.Station }
                        }
                    } else {
                        selectedTab = ConsoleTab.Dock
                    }
                }

                val displayProfile = remember(
                    uiState.settings.renderScalePreset,
                    uiState.settings.fpsTier,
                ) {
                    DisplayProfileProbe.inspectProfile(
                        activity = this,
                        clientUuid = uiState.clientUuid,
                        renderScalePreset = uiState.settings.renderScalePreset,
                        preferredFps = uiState.settings.fpsTier,
                    )
                }

                ConsoleShell(
                    selectedTab = selectedTab,
                    onSelectTab = { selectedTab = it },
                    hostName = uiState.activeHost?.hostName,
                    statusMessage = uiState.statusMessage,
                    isBusy = uiState.isBusy,
                    onOpenTune = { showTuneSheet = true },
                    onOpenQr = { showQrScanner = true },
                ) {
                    when (selectedTab) {
                        ConsoleTab.Station -> ConsoleHomeScreen(
                            activeHost = uiState.activeHost,
                            games = uiState.games,
                            posterBytes = uiState.posterBytesByGameId,
                            heroBytes = uiState.heroBytesByGameId,
                            logoBytes = uiState.logoBytesByGameId,
                            settings = uiState.settings,
                            onOpenDock = { selectedTab = ConsoleTab.Dock },
                            onOpenQr = { showQrScanner = true },
                            onOpenTune = { showTuneSheet = true },
                            onInspectGame = { inspectedGame = it },
                            onLaunchGame = { controller.launchStream(this, it) },
                        )
                        ConsoleTab.Vault -> LibraryScreen(
                            activeHost = uiState.activeHost,
                            games = uiState.games,
                            artworkBytes = uiState.posterBytesByGameId,
                            onOpenDock = { selectedTab = ConsoleTab.Dock },
                            onOpenQr = { showQrScanner = true },
                            onRefreshLibrary = {
                                uiState.activeHost?.let { controller.connectHost(it) }
                            },
                            onInspectGame = { inspectedGame = it },
                            onLaunchGame = { controller.launchStream(this, it) },
                        )
                        ConsoleTab.Dock -> HostsScreen(
                            pairedHosts = uiState.pairedHosts,
                            discoveredHosts = discovered,
                            activeHostUuid = uiState.activeHost?.hostUuid,
                            pairingTarget = uiState.pairingTarget,
                            isBusy = uiState.isBusy,
                            onOpenQrScanner = { showQrScanner = true },
                            onPairDiscovered = { controller.openPinDialog(it) },
                            onManualPair = { ip, port -> controller.openManualPairing(ip, ip, port) },
                            onSubmitPin = { pin ->
                                controller.submitPinPairing(pin) {
                                    runOnUiThread { selectedTab = ConsoleTab.Station }
                                }
                            },
                            onDismissPin = { controller.dismissPinDialog() },
                            onConnectPaired = { record ->
                                controller.connectHost(record) {
                                    runOnUiThread { selectedTab = ConsoleTab.Station }
                                }
                            },
                            onWakeHost = { controller.wakeHost(it) },
                            onUnpairHost = { controller.removePairedHost(it) },
                        )
                        ConsoleTab.Settings -> SettingsScreen(
                            clientUuid = uiState.clientUuid,
                            activeHost = uiState.activeHost,
                            activeHostVersion = uiState.activeHostVersion,
                            displayProfile = displayProfile,
                            settings = uiState.settings,
                            androidReleaseInfo = uiState.androidReleaseInfo,
                            androidUpdateStatus = uiState.androidUpdateStatus,
                            androidUpdateProgress = uiState.androidUpdateProgress,
                            hostUpdateStatus = uiState.hostUpdateStatus,
                            onUpdateSettings = { controller.updateSettings(it) },
                            onCheckAndroidUpdate = { controller.checkAndroidUpdate() },
                            onInstallAndroidUpdate = { controller.downloadAndInstallAndroidUpdate(this) },
                            onCheckHostUpdate = { controller.checkHostUpdate() },
                            onTriggerHostUpdate = { controller.triggerHostUpdate() },
                        )
                    }
                }

                if (showQrScanner) {
                    QrScannerSheet(
                        onScannedUri = { uri ->
                            showQrScanner = false
                            controller.pairWithQrUri(uri) {
                                runOnUiThread { selectedTab = ConsoleTab.Station }
                            }
                        },
                        onFallbackManual = {
                            showQrScanner = false
                            selectedTab = ConsoleTab.Dock
                        },
                        onDismiss = { showQrScanner = false },
                    )
                }

                if (showTuneSheet) {
                    StreamTuneSheet(
                        focusVddAvailable = uiState.focusVddAvailable,
                        settings = uiState.settings,
                        onUpdateSettings = { controller.updateSettings(it) },
                        onDismiss = { showTuneSheet = false },
                    )
                }

                inspectedGame?.let { game ->
                    GameDetailSheet(
                        game = game,
                        heroBytes = uiState.heroBytesByGameId[game.gameId],
                        logoBytes = uiState.logoBytesByGameId[game.gameId],
                        settings = uiState.settings,
                        onPlay = { controller.launchStream(this, game) },
                        onOpenTune = {
                            inspectedGame = null
                            showTuneSheet = true
                        },
                        onDismiss = { inspectedGame = null },
                    )
                }
            }
        }
    }

    override fun onKeyUp(keyCode: Int, event: KeyEvent?): Boolean {
        val tabs = ConsoleTab.entries
        when (keyCode) {
            KeyEvent.KEYCODE_BUTTON_L1 -> {
                val idx = (tabs.indexOf(selectedTab) - 1 + tabs.size) % tabs.size
                selectedTab = tabs[idx]
                return true
            }
            KeyEvent.KEYCODE_BUTTON_R1 -> {
                val idx = (tabs.indexOf(selectedTab) + 1) % tabs.size
                selectedTab = tabs[idx]
                return true
            }
            KeyEvent.KEYCODE_BUTTON_Y -> {
                showTuneSheet = !showTuneSheet
                return true
            }
        }
        return super.onKeyUp(keyCode, event)
    }

    override fun onDestroy() {
        mdns.stop()
        controller.destroy()
        super.onDestroy()
    }
}
