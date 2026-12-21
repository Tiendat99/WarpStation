package com.warpstation.app.ui.hosts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.R
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.ui.components.WarpIcons
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.app.ui.theme.OrbitalPill
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.cardFocusBorder
import com.warpstation.proto.discovery.DiscoveredHost

/**
 * 100% QR-Only PC Linking screen: 1-Tap QR Scan Hero + Saved PCs (with silent LAN online badge & WoL).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun HostsScreen(
    listState: LazyListState = rememberLazyListState(),
    pairedHosts: List<PairedHostRecord>,
    discoveredHosts: List<DiscoveredHost>,
    activeHostUuid: String?,
    isBusy: Boolean,
    onOpenQrScanner: () -> Unit,
    onConnectPaired: (PairedHostRecord) -> Unit,
    onWakeHost: (PairedHostRecord) -> Unit,
    onUnpairHost: (String) -> Unit,
) {
    var pendingRemove by remember { mutableStateOf<PairedHostRecord?>(null) }

    LazyColumn(
        state = listState,
        modifier = Modifier
            .fillMaxSize()
            .padding(18.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // 1-Click QR Hero (single primary CTA)
        item {
            Card(
                colors = CardDefaults.cardColors(containerColor = WarpColors.SurfaceVariant),
                border = cardFocusBorder(true),
                shape = RoundedCornerShape(14.dp),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(18.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = warpString(R.string.hosts_connect_title),
                            color = WarpColors.TextPrimary,
                            fontSize = 18.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = if (pairedHosts.isEmpty()) {
                                warpString(R.string.hosts_none_yet)
                            } else {
                                warpString(R.string.hosts_connect_desc)
                            },
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                    }
                    Spacer(Modifier.width(12.dp))
                    Button(
                        enabled = !isBusy,
                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                        shape = RoundedCornerShape(10.dp),
                        modifier = Modifier.height(48.dp),
                        onClick = onOpenQrScanner,
                    ) {
                        Icon(WarpIcons.QrScan, contentDescription = null, tint = WarpColors.Background, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(
                            text = warpString(R.string.hosts_scan_qr),
                            color = WarpColors.Background,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                }
            }
        }

        if (pairedHosts.isNotEmpty()) {
            item {
                Text(
                    text = warpString(R.string.hosts_linked_section),
                    color = WarpColors.TextSecondary,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Bold,
                )
            }
            items(pairedHosts, key = { it.hostUuid }) { host ->
                val isActive = host.hostUuid == activeHostUuid
                val isOnlineOnLan = isActive || discoveredHosts.any { it.hostUuid == host.hostUuid }
                Card(
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(12.dp),
                    colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                    border = cardFocusBorder(isActive),
                ) {
                    Column(modifier = Modifier.padding(14.dp)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                text = host.hostName,
                                color = WarpColors.TextPrimary,
                                fontWeight = FontWeight.Bold,
                                fontSize = 15.sp,
                            )
                            OrbitalPill(
                                text = when {
                                    isActive -> warpString(R.string.hosts_badge_connected)
                                    isOnlineOnLan -> warpString(R.string.hosts_badge_online)
                                    else -> warpString(R.string.hosts_badge_offline)
                                },
                                accent = when {
                                    isActive -> WarpColors.Success
                                    isOnlineOnLan -> WarpColors.Secondary
                                    else -> WarpColors.TextMuted
                                },
                            )
                        }
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = when {
                                isActive -> warpString(R.string.hosts_sub_connected)
                                isOnlineOnLan -> warpString(R.string.hosts_sub_online)
                                else -> warpString(R.string.hosts_sub_offline)
                            },
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                        Spacer(Modifier.height(10.dp))
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            if (isActive) {
                                OutlinedButton(
                                    enabled = !isBusy,
                                    onClick = { onConnectPaired(host) },
                                    shape = RoundedCornerShape(8.dp),
                                ) {
                                    Text(warpString(R.string.action_refresh), maxLines = 1, softWrap = false)
                                }
                            } else {
                                Button(
                                    enabled = !isBusy,
                                    onClick = { onConnectPaired(host) },
                                    shape = RoundedCornerShape(8.dp),
                                ) {
                                    Text(warpString(R.string.hosts_btn_connect), maxLines = 1, softWrap = false)
                                }
                            }
                            if (!isOnlineOnLan && host.macAddress.isNotBlank()) {
                                OutlinedButton(
                                    onClick = { onWakeHost(host) },
                                    shape = RoundedCornerShape(8.dp),
                                ) {
                                    Icon(WarpIcons.WakePower, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text(warpString(R.string.hosts_btn_wake), maxLines = 1, softWrap = false)
                                }
                            }
                            TextButton(onClick = { pendingRemove = host }) {
                                Text(
                                    text = warpString(R.string.action_remove),
                                    color = WarpColors.Error,
                                    maxLines = 1,
                                    softWrap = false,
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    pendingRemove?.let { host ->
        AlertDialog(
            onDismissRequest = { pendingRemove = null },
            containerColor = WarpColors.Surface,
            title = {
                Text(warpString(R.string.hosts_confirm_remove_title), color = WarpColors.TextPrimary, fontWeight = FontWeight.Bold)
            },
            text = {
                Text(warpString(R.string.hosts_confirm_remove_body, host.hostName), color = WarpColors.TextSecondary)
            },
            dismissButton = {
                TextButton(onClick = { pendingRemove = null }) {
                    Text(warpString(R.string.action_cancel), color = WarpColors.TextSecondary)
                }
            },
            confirmButton = {
                Button(
                    colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Error),
                    onClick = {
                        pendingRemove = null
                        onUnpairHost(host.hostUuid)
                    },
                ) {
                    Text(warpString(R.string.action_remove), color = WarpColors.Background, fontWeight = FontWeight.Bold)
                }
            },
        )
    }
}
