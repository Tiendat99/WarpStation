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
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import com.warpstation.app.debug.CrashGuard
import com.warpstation.app.display.DisplayProfileProbe
import com.warpstation.app.network.MdnsDiscoveryManager
import com.warpstation.app.ui.components.ConsoleShell
import com.warpstation.app.ui.components.ConsoleTab
import com.warpstation.app.ui.components.GameDetailSheet
import com.warpstation.app.ui.components.StreamTuneSheet
import com.warpstation.app.ui.hosts.HostsScreen
import com.warpstation.app.ui.i18n.ProvideWarpLanguage
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.app.ui.library.ConsoleHomeScreen
import com.warpstation.app.ui.library.LibraryScreen
import com.warpstation.app.ui.library.builtInEntryById
import com.warpstation.app.ui.pairing.QrScannerSheet
import com.warpstation.app.ui.settings.SettingsScreen
import com.warpstation.app.ui.theme.WarpStationTheme

class MainActivity : ComponentActivity() {
    private lateinit var controller: WarpClientController
    private lateinit var mdns: MdnsDiscoveryManager

    private var selectedTab by mutableStateOf(ConsoleTab.Station)
    private var showQrScanner by mutableStateOf(false)
    private var showTuneSheet by mutableStateOf(false)
    private var inspectedGameId by mutableStateOf<String?>(null)
    private var librarySearchFocused by mutableStateOf(false)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        CrashGuard.install(this)
        savedInstanceState?.getString(KEY_SELECTED_TAB)?.let { name ->
            ConsoleTab.entries.firstOrNull { it.name == name }?.let { selectedTab = it }
        }
        showQrScanner = savedInstanceState?.getBoolean(KEY_SHOW_QR, false) ?: false
        showTuneSheet = savedInstanceState?.getBoolean(KEY_SHOW_TUNE, false) ?: false
        inspectedGameId = savedInstanceState?.getString(KEY_INSPECTED_GAME_ID)

        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
        )
        controller = WarpClientController(this)
        mdns = MdnsDiscoveryManager(this)

        setContent {
            val uiState by controller.state.collectAsState()
            val discovered by mdns.hosts.collectAsState()
            var initialLaunchHandled by rememberSaveable { mutableStateOf(false) }

            // Preserved tab scroll / search / filter states across tab switches & rotation
            val libraryGridState = rememberLazyGridState()
            var librarySearchQuery by rememberSaveable { mutableStateOf("") }
            var libraryOnlyController by rememberSaveable { mutableStateOf(false) }
            val hostsListState = rememberLazyListState()
            val settingsListState = rememberLazyListState()

            WarpStationTheme(isLight = uiState.settings.themeMode == com.warpstation.app.data.ThemeMode.LIGHT) {
                ProvideWarpLanguage(uiState.settings.language) {
                    val desktopLabel = warpString(R.string.desktop_name)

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
                                controller.autoConnectLastHost()
                            }
                            else -> {
                                // Show clean EmptyStationPrompt without ambushing user with camera prompt
                                initialLaunchHandled = true
                                selectedTab = ConsoleTab.Station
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
                            activity = this@MainActivity,
                            clientUuid = uiState.clientUuid,
                            renderScalePreset = uiState.settings.renderScalePreset,
                            preferredFps = uiState.settings.fpsTier,
                        )
                    }
                    val maxDeviceHz = remember(displayProfile) {
                        displayProfile.supportedRefreshRates.maxOrNull()?.toInt() ?: 60
                    }

                    val inspectedGame = inspectedGameId?.let { id ->
                        uiState.games.firstOrNull { it.gameId == id } ?: builtInEntryById(id, desktopLabel)
                    }

                    ConsoleShell(
                        selectedTab = selectedTab,
                        onSelectTab = { selectedTab = it },
                        hostName = uiState.activeHost?.hostName,
                        statusMessage = uiState.statusMessage,
                        isBusy = uiState.isBusy,
                        onOpenTune = { showTuneSheet = true },
                        onOpenQr = { showQrScanner = true },
                        isLightTheme = uiState.settings.themeMode == com.warpstation.app.data.ThemeMode.LIGHT,
                        onToggleTheme = {
                            controller.updateSettings { s ->
                                val next = if (s.themeMode == com.warpstation.app.data.ThemeMode.DARK) {
                                    com.warpstation.app.data.ThemeMode.LIGHT
                                } else {
                                    com.warpstation.app.data.ThemeMode.DARK
                                }
                                s.copy(themeMode = next)
                            }
                        },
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
                                    focusVddAvailable = uiState.focusVddAvailable,
                                    onToggleFocus = { enabled ->
                                        controller.updateSettings { it.copy(focusEnabled = enabled) }
                                    },
                                    onSelectTouchMode = { mode ->
                                        controller.updateSettings { it.copy(touchMode = mode) }
                                    },
                                    onOpenDock = { selectedTab = ConsoleTab.Dock },
                                    onOpenQr = { showQrScanner = true },
                                    onOpenTune = { showTuneSheet = true },
                                    onInspectGame = { inspectedGameId = it.gameId },
                                    onLaunchGame = { controller.launchStream(this@MainActivity, it) },
                                )
                                ConsoleTab.Vault -> LibraryScreen(
                                    activeHost = uiState.activeHost,
                                    games = uiState.games,
                                    artworkBytes = uiState.posterBytesByGameId,
                                    gridState = libraryGridState,
                                    searchQuery = librarySearchQuery,
                                    onSearchQueryChange = { librarySearchQuery = it },
                                    onlyController = libraryOnlyController,
                                    onOnlyControllerChange = { libraryOnlyController = it },
                                    onSearchFocusChange = { librarySearchFocused = it },
                                    onOpenDock = { selectedTab = ConsoleTab.Dock },
                                    onOpenQr = { showQrScanner = true },
                                    onRefreshLibrary = {
                                        uiState.activeHost?.let { controller.connectHost(it) }
                                    },
                                    onInspectGame = { inspectedGameId = it.gameId },
                                    onLaunchGame = { controller.launchStream(this@MainActivity, it) },
                                )
                                ConsoleTab.Dock -> HostsScreen(
                                    listState = hostsListState,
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
                                    listState = settingsListState,
                                    activeHost = uiState.activeHost,
                                    activeHostVersion = uiState.activeHostVersion,
                                    displayProfile = displayProfile,
                                    settings = uiState.settings,
                                    androidReleaseInfo = uiState.androidReleaseInfo,
                                    androidUpdateStatus = uiState.androidUpdateStatus,
                                    androidUpdateProgress = uiState.androidUpdateProgress,
                                    isCheckingAndroidUpdate = uiState.isCheckingAndroidUpdate,
                                    isDownloadingAndroidUpdate = uiState.isDownloadingAndroidUpdate,
                                    hostUpdateStatus = uiState.hostUpdateStatus,
                                    isCheckingHostUpdate = uiState.isCheckingHostUpdate,
                                    isUpdatingHost = uiState.isUpdatingHost,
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
                        BackHandler { inspectedGameId = null }
                    } else if (showTuneSheet) {
                        BackHandler { showTuneSheet = false }
                    } else if (selectedTab != ConsoleTab.Station && !showQrScanner) {
                        BackHandler { selectedTab = ConsoleTab.Station }
                    }

                    inspectedGame?.let { game ->
                        LaunchedEffect(game.gameId) {
                            controller.ensureGameDetailArtwork(game)
                        }
                        GameDetailSheet(
                            game = game,
                            heroBytes = uiState.heroBytesByGameId[game.gameId],
                            logoBytes = uiState.logoBytesByGameId[game.gameId],
                            settings = uiState.settings,
                            onPlay = { controller.launchStream(this@MainActivity, game) },
                            onOpenTune = {
                                inspectedGameId = null
                                showTuneSheet = true
                            },
                            onDismiss = { inspectedGameId = null },
                        )
                    }
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        mdns.start()
    }

    override fun onStop() {
        mdns.stop()
        super.onStop()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        val modalOpen = showQrScanner || showTuneSheet || inspectedGameId != null
        if (modalOpen || librarySearchFocused) {
            return super.onKeyDown(keyCode, event)
        }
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
                showTuneSheet = true
                true
            }
            else -> super.onKeyDown(keyCode, event)
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(KEY_SELECTED_TAB, selectedTab.name)
        outState.putBoolean(KEY_SHOW_QR, showQrScanner)
        outState.putBoolean(KEY_SHOW_TUNE, showTuneSheet)
        inspectedGameId?.let { outState.putString(KEY_INSPECTED_GAME_ID, it) }
    }

    override fun onDestroy() {
        controller.destroy()
        super.onDestroy()
    }

    companion object {
        const val EXTRA_TEST_QR_URI = "com.warpstation.app.EXTRA_TEST_QR_URI"
        private const val KEY_SELECTED_TAB = "selected_tab"
        private const val KEY_SHOW_QR = "show_qr"
        private const val KEY_SHOW_TUNE = "show_tune"
        private const val KEY_INSPECTED_GAME_ID = "inspected_game_id"
    }
}
