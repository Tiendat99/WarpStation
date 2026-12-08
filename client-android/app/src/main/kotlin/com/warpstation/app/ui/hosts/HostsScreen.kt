package com.warpstation.app.ui.hosts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.PairingTarget
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.cardFocusBorder
import com.warpstation.proto.ProtoConstants
import com.warpstation.proto.discovery.DiscoveredHost

@Composable
fun HostsScreen(
    pairedHosts: List<PairedHostRecord>,
    discoveredHosts: List<DiscoveredHost>,
    activeHostUuid: String?,
    pairingTarget: PairingTarget?,
    isBusy: Boolean,
    onPairDiscovered: (DiscoveredHost) -> Unit,
    onManualPair: (String, Int) -> Unit,
    onSubmitPin: (String) -> Unit,
    onDismissPin: () -> Unit,
    onConnectPaired: (PairedHostRecord) -> Unit,
    onWakeHost: (PairedHostRecord) -> Unit,
    onUnpairHost: (String) -> Unit,
) {
    var manualIp by remember { mutableStateOf("") }
    var manualPort by remember { mutableStateOf(ProtoConstants.DEFAULT_CONTROL_PORT.toString()) }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Text(
                text = "Paired Windows Hosts",
                color = WarpColors.TextPrimary,
                fontSize = 18.sp,
                fontWeight = FontWeight.Bold,
            )
        }

        if (pairedHosts.isEmpty()) {
            item {
                Text(
                    text = "No paired PCs yet. Select a discovered host below or enter LAN IP manually.",
                    color = WarpColors.TextMuted,
                    fontSize = 13.sp,
                )
            }
        } else {
            items(pairedHosts, key = { it.hostUuid }) { host ->
                var focused by remember { mutableStateOf(false) }
                val isActive = host.hostUuid == activeHostUuid
                Card(
                    modifier = Modifier
                        .fillMaxWidth()
                        .onFocusChanged { focused = it.isFocused },
                    colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                    border = cardFocusBorder(focused || isActive),
                ) {
                    Column(modifier = Modifier.padding(14.dp)) {
                        Text(
                            text = if (isActive) "${host.hostName}  [Connected]" else host.hostName,
                            color = if (isActive) WarpColors.Success else WarpColors.TextPrimary,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 16.sp,
                        )
                        Text(
                            text = "${host.address}:${host.controlPort}  •  FP ${host.certFingerprintHex.take(12)}…",
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                        Spacer(Modifier.height(10.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(
                                enabled = !isBusy,
                                onClick = { onConnectPaired(host) },
                            ) { Text("Connect") }
                            if (host.macAddress.isNotBlank()) {
                                OutlinedButton(onClick = { onWakeHost(host) }) { Text("Wake PC") }
                            }
                            TextButton(onClick = { onUnpairHost(host.hostUuid) }) { Text("Unpair") }
                        }
                    }
                }
            }
        }

        item {
            Spacer(Modifier.height(6.dp))
            Text(
                text = "Discovered via mDNS (_warpstation._udp.)",
                color = WarpColors.TextPrimary,
                fontSize = 18.sp,
                fontWeight = FontWeight.Bold,
            )
        }

        if (discoveredHosts.isEmpty()) {
            item {
                Text(
                    text = "Scanning LAN for Windows WarpStation hosts…",
                    color = WarpColors.TextMuted,
                    fontSize = 13.sp,
                )
            }
        } else {
            items(discoveredHosts, key = { it.hostUuid }) { host ->
                var focused by remember { mutableStateOf(false) }
                Card(
                    modifier = Modifier
                        .fillMaxWidth()
                        .onFocusChanged { focused = it.isFocused },
                    colors = CardDefaults.cardColors(containerColor = WarpColors.SurfaceVariant),
                    border = cardFocusBorder(focused),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(14.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(host.hostName, color = WarpColors.TextPrimary, fontWeight = FontWeight.SemiBold)
                            Text(
                                text = "${host.addresses.joinToString()}:${host.controlPort}" +
                                    if (host.busy) " (Busy)" else "",
                                color = WarpColors.TextMuted,
                                fontSize = 12.sp,
                            )
                        }
                        Button(enabled = !isBusy, onClick = { onPairDiscovered(host) }) {
                            Text("Pair PIN")
                        }
                    }
                }
            }
        }

        item {
            Spacer(Modifier.height(6.dp))
            Card(
                colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                border = cardFocusBorder(false),
            ) {
                Column(modifier = Modifier.padding(14.dp)) {
                    Text(
                        text = "Manual Connect / Emulator Loopback (10.0.2.2)",
                        color = WarpColors.TextPrimary,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedTextField(
                            value = manualIp,
                            onValueChange = { manualIp = it },
                            label = { Text("Host IP") },
                            placeholder = { Text("192.168.1.50") },
                            singleLine = true,
                            modifier = Modifier.weight(2f),
                        )
                        OutlinedTextField(
                            value = manualPort,
                            onValueChange = { manualPort = it },
                            label = { Text("Port") },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Spacer(Modifier.height(8.dp))
                    Button(
                        enabled = !isBusy && manualIp.isNotBlank(),
                        onClick = {
                            onManualPair(
                                manualIp.trim(),
                                manualPort.toIntOrNull() ?: ProtoConstants.DEFAULT_CONTROL_PORT,
                            )
                        },
                    ) {
                        Text("Pair with IP")
                    }
                }
            }
        }
    }

    if (pairingTarget != null) {
        var pinInput by remember(pairingTarget) { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = onDismissPin,
            title = { Text("Pair with ${pairingTarget.hostName}") },
            text = {
                Column {
                    Text(
                        text = "Enter the 6-digit PIN displayed on Windows WarpStation (${pairingTarget.address}:${pairingTarget.controlPort}):",
                        fontSize = 13.sp,
                    )
                    Spacer(Modifier.height(8.dp))
                    OutlinedTextField(
                        value = pinInput,
                        onValueChange = { if (it.length <= 6 && it.all(Char::isDigit)) pinInput = it },
                        label = { Text("6-digit PIN") },
                        singleLine = true,
                    )
                }
            },
            confirmButton = {
                Button(
                    enabled = pinInput.length == 6 && !isBusy,
                    onClick = { onSubmitPin(pinInput) },
                ) {
                    Text("Verify & Pair")
                }
            },
            dismissButton = {
                TextButton(onClick = onDismissPin) { Text("Cancel") }
            },
        )
    }
}
