package com.warpstation.app.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.data.AppLanguage
import com.warpstation.app.ui.theme.OrbitalPulseDot
import com.warpstation.app.ui.theme.SpaceGridBackdrop
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.warpTactileClick

enum class ConsoleTab(
    val labelVi: String,
    val labelEn: String,
    val icon: ImageVector,
) {
    Station("Trang chủ", "Home", WarpIcons.Station),
    Vault("Thư viện", "Library", WarpIcons.Vault),
    Dock("Kết nối", "Link PC", WarpIcons.DockLink),
    Settings("Cài đặt", "System", WarpIcons.Settings),
}

/**
 * Steam Console Mode shell (SteamOS Big Picture top navigation bar + clean full-bleed canvas).
 */
@Composable
fun ConsoleShell(
    language: AppLanguage,
    selectedTab: ConsoleTab,
    onSelectTab: (ConsoleTab) -> Unit,
    hostName: String?,
    statusMessage: String,
    isBusy: Boolean,
    onOpenTune: () -> Unit,
    onOpenQr: () -> Unit,
    content: @Composable () -> Unit,
) {
    val isVi = language == AppLanguage.VI
    val isWide = LocalConfiguration.current.screenWidthDp >= 600

    SpaceGridBackdrop(modifier = Modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding(),
        ) {
            // Space Console Top Status Header Bar
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(WarpColors.Surface.copy(alpha = 0.94f))
                    .border(1.dp, WarpColors.Hairline.copy(alpha = 0.55f))
                    .padding(horizontal = if (isWide) 18.dp else 12.dp, vertical = 9.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = Modifier.weight(1f),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OrbitalPulseDot(
                        color = if (hostName != null) WarpColors.Success else WarpColors.Warning,
                        size = 8.dp,
                    )
                    Column {
                        Text(
                            text = if (hostName != null) "WarpStation • $hostName" else "WarpStation",
                            color = WarpColors.TextPrimary,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Bold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (!isWide) {
                            Text(
                                text = statusMessage,
                                color = WarpColors.TextMuted,
                                fontSize = 11.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }

                // Right-side status pill + 1-tap QR & Tune buttons
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (isWide) {
                        Row(
                            modifier = Modifier
                                .clip(RoundedCornerShape(999.dp))
                                .background(WarpColors.SurfaceVariant)
                                .border(1.dp, WarpColors.Hairline, RoundedCornerShape(999.dp))
                                .clickable { onSelectTab(ConsoleTab.Dock) }
                                .padding(horizontal = 10.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(7.dp)
                                    .clip(CircleShape)
                                    .background(if (hostName != null) WarpColors.Primary else WarpColors.Warning),
                            )
                            Text(
                                text = hostName?.let { if (isVi) "ĐÃ KẾT NỐI" else "LINKED" }
                                    ?: if (isVi) "CHỜ QUÉT QR" else "QR READY",
                                color = if (hostName != null) WarpColors.Primary else WarpColors.Warning,
                                fontSize = 10.sp,
                                fontWeight = FontWeight.Bold,
                                maxLines = 1,
                            )
                        }
                    }

                    TopActionIcon(
                        icon = WarpIcons.QrScan,
                        contentDescription = "QR",
                        tint = WarpColors.Primary,
                        onClick = onOpenQr,
                    )
                    TopActionIcon(
                        icon = WarpIcons.Tune,
                        contentDescription = "Preset",
                        tint = WarpColors.Secondary,
                        onClick = onOpenTune,
                    )
                }
            }

            if (isBusy) {
                LinearProgressIndicator(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(2.dp),
                    color = WarpColors.Primary,
                    trackColor = WarpColors.Surface,
                )
            }

            Row(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
            ) {
                // Wide/Handheld Landscape: Left Orbital Navigation Rail (1:1 parity with PC GPUI)
                if (isWide) {
                    Column(
                        modifier = Modifier
                            .width(172.dp)
                            .fillMaxHeight()
                            .background(WarpColors.Surface.copy(alpha = 0.94f))
                            .border(1.dp, WarpColors.Hairline.copy(alpha = 0.55f))
                            .padding(horizontal = 10.dp, vertical = 10.dp),
                        verticalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            for (tab in ConsoleTab.entries) {
                                val active = selectedTab == tab
                                val label = if (isVi) tab.labelVi else tab.labelEn
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clip(RoundedCornerShape(10.dp))
                                        .background(if (active) WarpColors.SurfaceVariant else Color.Transparent)
                                        .border(
                                            width = 1.dp,
                                            color = if (active) WarpColors.Primary else Color.Transparent,
                                            shape = RoundedCornerShape(10.dp),
                                        )
                                        .warpTactileClick { onSelectTab(tab) }
                                        .padding(horizontal = 10.dp, vertical = 7.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .width(3.dp)
                                            .height(15.dp)
                                            .clip(RoundedCornerShape(99.dp))
                                            .background(if (active) WarpColors.Primary else Color.Transparent),
                                    )
                                    Icon(
                                        tab.icon,
                                        contentDescription = label,
                                        tint = if (active) WarpColors.Primary else WarpColors.TextMuted,
                                        modifier = Modifier.size(16.dp),
                                    )
                                    Text(
                                        text = label,
                                        color = if (active) WarpColors.TextPrimary else WarpColors.TextMuted,
                                        fontSize = 12.sp,
                                        fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
                                        maxLines = 1,
                                    )
                                }
                            }
                        }

                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(10.dp))
                                .background(WarpColors.SurfaceVariant.copy(alpha = 0.7f))
                                .border(1.dp, WarpColors.Hairline, RoundedCornerShape(10.dp))
                                .padding(10.dp),
                        ) {
                            Text(
                                text = if (isVi) "Quét QR là chơi" else "Scan QR & Play",
                                color = WarpColors.Primary,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold,
                            )
                        }
                    }
                }

                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight(),
                ) {
                    content()
                }
            }

            if (!isWide) {
                // Clean SteamOS Bottom Navigation Bar on Portrait Phones (safe on 360dp width)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(WarpColors.Surface.copy(alpha = 0.96f))
                        .border(1.dp, WarpColors.Hairline.copy(alpha = 0.4f))
                        .padding(horizontal = 4.dp, vertical = 6.dp),
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    for (tab in ConsoleTab.entries) {
                        val active = selectedTab == tab
                        val tint = if (active) WarpColors.Primary else WarpColors.TextMuted
                        val label = if (isVi) tab.labelVi else tab.labelEn
                        Column(
                            modifier = Modifier
                                .weight(1f)
                                .clip(RoundedCornerShape(10.dp))
                                .background(if (active) WarpColors.SurfaceVariant else Color.Transparent)
                                .warpTactileClick { onSelectTab(tab) }
                                .padding(horizontal = 4.dp, vertical = 6.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Icon(tab.icon, contentDescription = label, tint = tint, modifier = Modifier.size(20.dp))
                            Spacer(Modifier.height(2.dp))
                            Text(
                                text = label,
                                color = tint,
                                fontSize = 10.sp,
                                fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
                                maxLines = 1,
                                softWrap = false,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            } else {
                // Subtle SteamOS Footer Bar on Wide / Handheld Devices
                val isVeryWide = LocalConfiguration.current.screenWidthDp >= 780
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(WarpColors.Surface.copy(alpha = 0.85f))
                        .padding(horizontal = 16.dp, vertical = 6.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = statusMessage,
                        color = WarpColors.TextMuted,
                        fontSize = 11.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        KeyLegend("A", if (isVi) "Chơi" else "Play")
                        KeyLegend("X", if (isVi) "Chi tiết" else "Info")
                        if (isVeryWide) {
                            KeyLegend("Y", if (isVi) "Chất lượng" else "Quality")
                            KeyLegend("LB/RB", if (isVi) "Tab" else "Tab")
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun TopActionIcon(
    icon: ImageVector,
    contentDescription: String,
    tint: Color,
    onClick: () -> Unit,
) {
    Box(
        modifier = Modifier
            .size(36.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(WarpColors.SurfaceVariant)
            .border(1.dp, tint.copy(alpha = 0.28f), RoundedCornerShape(10.dp))
            .warpTactileClick(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = contentDescription, tint = tint, modifier = Modifier.size(18.dp))
    }
}

@Composable
private fun KeyLegend(key: String, action: String) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Box(
            modifier = Modifier
                .background(WarpColors.SurfaceVariant, RoundedCornerShape(5.dp))
                .padding(horizontal = 6.dp, vertical = 2.dp),
        ) {
            Text(key, color = WarpColors.TextPrimary, fontSize = 10.sp, fontWeight = FontWeight.Bold)
        }
        Text(action, color = WarpColors.TextMuted, fontSize = 11.sp, maxLines = 1, softWrap = false)
    }
}
