package com.warpstation.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.display.DisplayProfileProbe
import com.warpstation.app.network.MdnsDiscoveryManager
import com.warpstation.app.ui.hosts.HostsScreen
import com.warpstation.app.ui.library.LibraryScreen
import com.warpstation.app.ui.settings.SettingsScreen
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.WarpStationTheme

class MainActivity : ComponentActivity() {
    private lateinit var controller: WarpClientController
    private lateinit var mdns: MdnsDiscoveryManager

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        controller = WarpClientController(this)
        mdns = MdnsDiscoveryManager(this)
        mdns.start()

        setContent {
            WarpStationTheme {
                val uiState by controller.state.collectAsState()
                val discovered by mdns.hosts.collectAsState()
                var selectedTab by remember { mutableIntStateOf(0) }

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

                Scaffold(
                    containerColor = WarpColors.Background,
                    topBar = {
                        Surface(color = WarpColors.Surface) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .statusBarsPadding()
                                    .padding(horizontal = 16.dp, vertical = 12.dp),
                            ) {
                                Text(
                                    text = "WarpStation",
                                    color = WarpColors.Primary,
                                    fontSize = 20.sp,
                                    fontWeight = FontWeight.Bold,
                                )
                                Text(
                                    text = uiState.statusMessage,
                                    color = WarpColors.TextMuted,
                                    fontSize = 12.sp,
                                )
                                if (uiState.isBusy) {
                                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth().padding(top = 6.dp))
                                }
                            }
                        }
                    },
                    bottomBar = {
                        NavigationBar(containerColor = WarpColors.Surface) {
                            NavigationBarItem(
                                selected = selectedTab == 0,
                                onClick = { selectedTab = 0 },
                                icon = { Text("PC") },
                                label = { Text("Hosts") },
                            )
                            NavigationBarItem(
                                selected = selectedTab == 1,
                                onClick = { selectedTab = 1 },
                                icon = { Text("PLAY") },
                                label = { Text("Library") },
                            )
                            NavigationBarItem(
                                selected = selectedTab == 2,
                                onClick = { selectedTab = 2 },
                                icon = { Text("CFG") },
                                label = { Text("Settings") },
                            )
                        }
                    },
                ) { innerPadding ->
                    Surface(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(innerPadding),
                        color = WarpColors.Background,
                    ) {
                        when (selectedTab) {
                            0 -> HostsScreen(
                                pairedHosts = uiState.pairedHosts,
                                discoveredHosts = discovered,
                                activeHostUuid = uiState.activeHost?.hostUuid,
                                pairingTarget = uiState.pairingTarget,
                                isBusy = uiState.isBusy,
                                onPairDiscovered = { controller.openPinDialog(it) },
                                onManualPair = { ip, port -> controller.openManualPairing(ip, ip, port) },
                                onSubmitPin = { controller.submitPinPairing(it) },
                                onDismissPin = { controller.dismissPinDialog() },
                                onConnectPaired = { record ->
                                    controller.connectHost(record) {
                                        runOnUiThread { selectedTab = 1 }
                                    }
                                },
                                onWakeHost = { controller.wakeHost(it) },
                                onUnpairHost = { controller.removePairedHost(it) },
                            )
                            1 -> LibraryScreen(
                                activeHost = uiState.activeHost,
                                focusVddAvailable = uiState.focusVddAvailable,
                                games = uiState.games,
                                artworkBytes = uiState.artworkBytesByGameId,
                                settings = uiState.settings,
                                onUpdateSettings = { controller.updateSettings(it) },
                                onRefreshLibrary = {
                                    uiState.activeHost?.let { controller.connectHost(it) }
                                },
                                onLaunchGame = { game ->
                                    controller.launchStream(this, game, displayProfile)
                                },
                            )
                            else -> SettingsScreen(
                                clientUuid = uiState.clientUuid,
                                displayProfile = displayProfile,
                                settings = uiState.settings,
                                onUpdateSettings = { controller.updateSettings(it) },
                            )
                        }
                    }
                }
            }
        }
    }

    override fun onDestroy() {
        mdns.stop()
        controller.destroy()
        super.onDestroy()
    }
}
