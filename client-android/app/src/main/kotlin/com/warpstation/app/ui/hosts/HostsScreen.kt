package com.warpstation.app.ui.hosts

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.PairingTarget
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.ui.components.WarpIcons
import com.warpstation.app.ui.theme.OrbitalPill
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.cardFocusBorder
import com.warpstation.proto.ProtoConstants
import com.warpstation.proto.discovery.DiscoveredHost

/**
 * Station Dock: 1-Tap Instant QR Link hero + Paired Windows Hosts + mDNS + Collapsible Manual Fallback.
 */
@Composable
fun HostsScreen(
    pairedHosts: List<PairedHostRecord>,
    discoveredHosts: List<DiscoveredHost>,
    activeHostUuid: String?,
    pairingTarget: PairingTarget?,
    isBusy: Boolean,
    onOpenQrScanner: () -> Unit,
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
    var showAdvancedManual by remember { mutableStateOf(false) }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Primary 1-Tap QR Link Card
        item {
            Card(
                colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                border = cardFocusBorder(true),
                shape = RoundedCornerShape(16.dp),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        OrbitalPill("INSTANT LINK", WarpColors.Primary)
                        Spacer(Modifier.height(6.dp))
                        Text(
                            text = "Scan Windows Host QR",
                            color = WarpColors.TextPrimary,
                            fontSize = 18.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(
                            text = "Auto-detects LAN/VPN IP & pairs TLS 1.3 in 1 tap.",
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                    }
                    Spacer(Modifier.width(12.dp))
                    Button(
                        enabled = !isBusy,
                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                        shape = RoundedCornerShape(12.dp),
                        onClick = onOpenQrScanner,
                    ) {
                        Icon(
                            WarpIcons.QrScan,
                            contentDescription = null,
                            tint = Color(0xFF031522),
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(Modifier.width(6.dp))
                        Text("Scan QR", color = Color(0xFF031522), fontWeight = FontWeight.ExtraBold)
                    }
                }
            }
        }

        item {
            Text(
                text = "PAIRED STATIONS",
                color = WarpColors.TextMuted,
                fontSize = 11.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = 1.sp,
            )
        }

        if (pairedHosts.isEmpty()) {
            item {
                Text(
                    text = "No paired PCs yet. Scan the QR code shown on Windows WarpStation above.",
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
                    shape = RoundedCornerShape(14.dp),
                    colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                    border = cardFocusBorder(focused || isActive),
                ) {
                    Column(modifier = Modifier.padding(14.dp)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Icon(
                                    WarpIcons.DockLink,
                                    contentDescription = null,
                                    tint = if (isActive) WarpColors.Success else WarpColors.Primary,
                                    modifier = Modifier.size(20.dp),
                                )
                                Text(
                                    text = host.hostName,
                                    color = WarpColors.TextPrimary,
                                    fontWeight = FontWeight.Bold,
                                    fontSize = 16.sp,
                                )
                            }
                            OrbitalPill(
                                text = if (isActive) "CONNECTED" else "PAIRED",
                                accent = if (isActive) WarpColors.Success else WarpColors.Primary,
                            )
                        }
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = "${host.address}:${host.controlPort}",
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                        Spacer(Modifier.height(10.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(
                                enabled = !isBusy,
                                onClick = { onConnectPaired(host) },
                                shape = RoundedCornerShape(10.dp),
                            ) {
                                Text(if (isActive) "Refresh" else "Connect")
                            }
                            if (host.macAddress.isNotBlank()) {
                                OutlinedButton(
                                    onClick = { onWakeHost(host) },
                                    shape = RoundedCornerShape(10.dp),
                                ) {
                                    Icon(WarpIcons.WakePower, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("Wake")
                                }
                            }
                            TextButton(onClick = { onUnpairHost(host.hostUuid) }) { Text("Unpair") }
                        }
                    }
                }
            }
        }

        if (discoveredHosts.isNotEmpty()) {
            item {
                Spacer(Modifier.height(4.dp))
                Text(
                    text = "NEARBY ON LAN (mDNS)",
                    color = WarpColors.TextMuted,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = 1.sp,
                )
            }
            items(discoveredHosts, key = { it.hostUuid }) { host ->
                var focused by remember { mutableStateOf(false) }
                Card(
                    modifier = Modifier
                        .fillMaxWidth()
                        .onFocusChanged { focused = it.isFocused },
                    shape = RoundedCornerShape(14.dp),
                    colors = CardDefaults.cardColors(containerColor = WarpColors.SurfaceVariant),
                    border = cardFocusBorder(focused),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(14.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(host.hostName, color = WarpColors.TextPrimary, fontWeight = FontWeight.SemiBold)
                            Text(
                                text = "${host.addresses.joinToString()}:${host.controlPort}",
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

        // Collapsible Advanced Manual IP + PIN Fallback
        item {
            Card(
                shape = RoundedCornerShape(14.dp),
                colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                border = cardFocusBorder(false),
            ) {
                Column(modifier = Modifier.padding(14.dp)) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { showAdvancedManual = !showAdvancedManual },
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "Advanced: Manual IP / 6-Digit PIN Fallback",
                            color = WarpColors.TextMuted,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 13.sp,
                        )
                        Text(
                            text = if (showAdvancedManual) "Hide" else "Show",
                            color = WarpColors.Primary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                    if (showAdvancedManual) {
                        Spacer(Modifier.height(10.dp))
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
                            Text("Connect & Enter PIN")
                        }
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
                        text = "Enter the 6-digit PIN from Windows WarpStation (${pairingTarget.address}:${pairingTarget.controlPort}):",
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
