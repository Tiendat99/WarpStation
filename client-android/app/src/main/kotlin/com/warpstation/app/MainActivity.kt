package com.warpstation.app

import android.graphics.Color
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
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
        savedInstanceState?.getString("selected_tab")?.let { name ->
            ConsoleTab.entries.firstOrNull { it.name == name }?.let { selectedTab = it }
        }
        showQrScanner = savedInstanceState?.getBoolean("show_qr", false) ?: false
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
                var initialLaunchHandled by rememberSaveable { mutableStateOf(false) }

                LaunchedEffect(Unit) {
                    val debugQrUri = if (BuildConfig.DEBUG) {
                        intent?.getStringExtra(EXTRA_TEST_QR_URI)?.takeIf { it.isNotBlank() }?.also {
                            intent?.removeExtra(EXTRA_TEST_QR_URI)
                        }
                    } else {
                        null
                    }
                    when {
                        debugQrUri != null -> {
                            initialLaunchHandled = true
                            controller.pairWithQrUri(debugQrUri) {
                                runOnUiThread { selectedTab = ConsoleTab.Station }
                            }
                        }
                        initialLaunchHandled -> Unit
                        uiState.pairedHosts.isNotEmpty() -> {
                            initialLaunchHandled = true
                            controller.autoConnectLastHost {
                                runOnUiThread { selectedTab = ConsoleTab.Station }
                            }
                        }
                        else -> {
                            initialLaunchHandled = true
                            selectedTab = ConsoleTab.Station
                            showQrScanner = true
                        }
                    }
                }

                LaunchedEffect(discovered) {
                    controller.refreshPairedHostAddresses(discovered)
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
                val maxDeviceHz = remember(displayProfile) {
                    displayProfile.supportedRefreshRates.maxOrNull()?.toInt() ?: 60
                }

                ConsoleShell(
                    language = uiState.settings.language,
                    selectedTab = selectedTab,
                    onSelectTab = { selectedTab = it },
                    hostName = uiState.activeHost?.hostName,
                    statusMessage = uiState.statusMessage,
                    isBusy = uiState.isBusy,
                    onOpenTune = { showTuneSheet = true },
                    onOpenQr = { showQrScanner = true },
                ) {
                    AnimatedContent(
                        targetState = selectedTab,
                        transitionSpec = {
                            val dir = if (targetState.ordinal >= initialState.ordinal) 1 else -1
                            (fadeIn(tween(180)) + slideInHorizontally(tween(200)) { it / 16 * dir })
                                .togetherWith(
                                    fadeOut(tween(140)) + slideOutHorizontally(tween(180)) { -it / 20 * dir },
                                )
                        },
                        label = "warp_tab_transition",
                    ) { tab ->
                        when (tab) {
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
                                onLaunchGame = { controller.launchStream(this@MainActivity, it) },
                            )
                            ConsoleTab.Vault -> LibraryScreen(
                                activeHost = uiState.activeHost,
                                games = uiState.games,
                                artworkBytes = uiState.posterBytesByGameId,
                                language = uiState.settings.language,
                                onOpenDock = { selectedTab = ConsoleTab.Dock },
                                onOpenQr = { showQrScanner = true },
                                onRefreshLibrary = {
                                    uiState.activeHost?.let { controller.connectHost(it) }
                                },
                                onInspectGame = { inspectedGame = it },
                                onLaunchGame = { controller.launchStream(this@MainActivity, it) },
                            )
                            ConsoleTab.Dock -> HostsScreen(
                                language = uiState.settings.language,
                                pairedHosts = uiState.pairedHosts,
                                discoveredHosts = discovered,
                                activeHostUuid = uiState.activeHost?.hostUuid,
                                isBusy = uiState.isBusy,
                                onOpenQrScanner = { showQrScanner = true },
                                onConnectPaired = { record ->
                                    controller.connectHost(record) {
                                        runOnUiThread { selectedTab = ConsoleTab.Station }
                                    }
                                },
                                onWakeHost = { controller.wakeHost(it) },
                                onUnpairHost = { controller.removePairedHost(it) },
                            )
                            ConsoleTab.Settings -> SettingsScreen(
                                activeHost = uiState.activeHost,
                                activeHostVersion = uiState.activeHostVersion,
                                displayProfile = displayProfile,
                                settings = uiState.settings,
                                androidReleaseInfo = uiState.androidReleaseInfo,
                                androidUpdateStatus = uiState.androidUpdateStatus,
                                androidUpdateProgress = uiState.androidUpdateProgress,
                                hostUpdateStatus = uiState.hostUpdateStatus,
                                onSelectPreset = { preset ->
                                    controller.applyQualityPreset(preset, maxDeviceHz)
                                },
                                onUpdateSettings = { controller.updateSettings(it) },
                                onCheckAndroidUpdate = { controller.checkAndroidUpdate() },
                                onInstallAndroidUpdate = { controller.downloadAndInstallAndroidUpdate(this@MainActivity) },
                                onCheckHostUpdate = { controller.checkHostUpdate() },
                                onTriggerHostUpdate = { controller.triggerHostUpdate() },
                            )
                        }
                    }
                }

                if (showQrScanner) {
                    QrScannerSheet(
                        language = uiState.settings.language,
                        onScannedUri = { uri ->
                            showQrScanner = false
                            controller.pairWithQrUri(uri) {
                                runOnUiThread { selectedTab = ConsoleTab.Station }
                            }
                        },
                        onDismiss = { showQrScanner = false },
                    )
                }

                if (showTuneSheet) {
                    StreamTuneSheet(
                        focusVddAvailable = uiState.focusVddAvailable,
                        maxDeviceHz = maxDeviceHz,
                        settings = uiState.settings,
                        onSelectPreset = { preset ->
                            controller.applyQualityPreset(preset, maxDeviceHz)
                        },
                        onUpdateSettings = { controller.updateSettings(it) },
                        onDismiss = { showTuneSheet = false },
                    )
                }

                if (inspectedGame != null) {
                    BackHandler { inspectedGame = null }
                } else if (showTuneSheet) {
                    BackHandler { showTuneSheet = false }
                } else if (selectedTab != ConsoleTab.Station && !showQrScanner) {
                    BackHandler { selectedTab = ConsoleTab.Station }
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

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        val tabs = ConsoleTab.entries
        return when (keyCode) {
            KeyEvent.KEYCODE_BUTTON_L1 -> {
                val idx = (tabs.indexOf(selectedTab) - 1 + tabs.size) % tabs.size
                selectedTab = tabs[idx]
                true
            }
            KeyEvent.KEYCODE_BUTTON_R1 -> {
                val idx = (tabs.indexOf(selectedTab) + 1) % tabs.size
                selectedTab = tabs[idx]
                true
            }
            KeyEvent.KEYCODE_BUTTON_Y -> {
                showTuneSheet = !showTuneSheet
                true
            }
            else -> super.onKeyDown(keyCode, event)
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString("selected_tab", selectedTab.name)
        outState.putBoolean("show_qr", showQrScanner)
    }

    override fun onDestroy() {
        mdns.stop()
        controller.destroy()
        super.onDestroy()
    }

    companion object {
        const val EXTRA_TEST_QR_URI = "com.warpstation.app.EXTRA_TEST_QR_URI"
    }
}
