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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.data.AppLanguage
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.ui.components.WarpIcons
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
    language: AppLanguage,
    pairedHosts: List<PairedHostRecord>,
    discoveredHosts: List<DiscoveredHost>,
    activeHostUuid: String?,
    isBusy: Boolean,
    onOpenQrScanner: () -> Unit,
    onConnectPaired: (PairedHostRecord) -> Unit,
    onWakeHost: (PairedHostRecord) -> Unit,
    onUnpairHost: (String) -> Unit,
) {
    val isVi = language == AppLanguage.VI

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(18.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // 1-Click QR Hero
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
                            text = if (isVi) "Kết nối với PC" else "Connect Your PC",
                            color = WarpColors.TextPrimary,
                            fontSize = 18.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = if (isVi) {
                                "Mở WarpStation trên PC và quét mã QR để chơi ngay."
                            } else {
                                "Open WarpStation on your PC and scan its QR code to play."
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
                        onClick = onOpenQrScanner,
                    ) {
                        Icon(WarpIcons.QrScan, contentDescription = null, tint = WarpColors.Background, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(
                            text = if (isVi) "Quét QR" else "Scan QR",
                            color = WarpColors.Background,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                }
            }
        }

        if (pairedHosts.isEmpty()) {
            item {
                Card(
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(12.dp),
                    colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(20.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            text = if (isVi) "Chưa có PC nào được liên kết" else "No PC Linked Yet",
                            color = WarpColors.TextPrimary,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Spacer(Modifier.height(6.dp))
                        Text(
                            text = if (isVi) {
                                "Mở WarpStation trên Windows PC và bấm Quét QR để bắt đầu chơi ngay."
                            } else {
                                "Open WarpStation on Windows PC and tap Scan QR to start playing immediately."
                            },
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                    }
                }
            }
        } else {
            item {
                Text(
                    text = if (isVi) "PC đã liên kết" else "Linked PCs",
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
                                    isActive -> if (isVi) "Đang kết nối" else "Connected"
                                    isOnlineOnLan -> if (isVi) "Sẵn sàng" else "Online"
                                    else -> if (isVi) "Ngoại tuyến" else "Offline"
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
                                isActive -> if (isVi) "Sẵn sàng chơi ngay" else "Ready to play"
                                isOnlineOnLan -> if (isVi) "Đã tìm thấy trên cùng mạng Wi-Fi" else "Available on your Wi-Fi"
                                else -> if (isVi) "Đang chờ PC mở WarpStation" else "Waiting for PC to come online"
                            },
                            color = WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                        Spacer(Modifier.height(10.dp))
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Button(
                                enabled = !isBusy,
                                onClick = { onConnectPaired(host) },
                                shape = RoundedCornerShape(8.dp),
                            ) {
                                Text(
                                    if (isActive) {
                                        if (isVi) "Làm mới" else "Refresh"
                                    } else {
                                        if (isVi) "Kết nối" else "Connect"
                                    },
                                    maxLines = 1,
                                    softWrap = false,
                                )
                            }
                            if (host.macAddress.isNotBlank()) {
                                OutlinedButton(
                                    onClick = { onWakeHost(host) },
                                    shape = RoundedCornerShape(8.dp),
                                ) {
                                    Icon(WarpIcons.WakePower, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text(if (isVi) "Bật PC" else "Wake", maxLines = 1, softWrap = false)
                                }
                            }
                            TextButton(onClick = { onUnpairHost(host.hostUuid) }) {
                                Text(if (isVi) "Huỷ ghép" else "Remove", color = Color(0xFFFB7185), maxLines = 1, softWrap = false)
                            }
                        }
                    }
                }
            }
        }
    }
}
