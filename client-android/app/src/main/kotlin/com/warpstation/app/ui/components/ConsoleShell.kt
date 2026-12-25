package com.warpstation.app.ui.components

import androidx.annotation.StringRes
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
import com.warpstation.app.R
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.app.ui.theme.OrbitalPulseDot
import com.warpstation.app.ui.theme.SpaceGridBackdrop
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.warpTactileClick

enum class ConsoleTab(
    @StringRes val labelRes: Int,
    val icon: ImageVector,
) {
    Station(R.string.tab_home, WarpIcons.Station),
    Vault(R.string.tab_library, WarpIcons.Vault),
    Dock(R.string.tab_link_pc, WarpIcons.DockLink),
    Settings(R.string.tab_settings, WarpIcons.Settings),
}

/**
 * Steam Console Mode shell (responsive top header + bottom bar on phones / left rail on landscape).
 */
@Composable
fun ConsoleShell(
    selectedTab: ConsoleTab,
    onSelectTab: (ConsoleTab) -> Unit,
    hostName: String?,
    statusMessage: String,
    isBusy: Boolean,
    onOpenTune: () -> Unit,
    onOpenQr: () -> Unit,
    isLightTheme: Boolean = false,
    onToggleTheme: () -> Unit = {},
    content: @Composable () -> Unit,
) {
    val isWide = LocalConfiguration.current.screenWidthDp >= 600

    SpaceGridBackdrop(modifier = Modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding(),
        ) {
            // Top Status Header Bar
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(WarpColors.Surface.copy(alpha = 0.94f))
                    .border(1.dp, WarpColors.Hairline.copy(alpha = 0.55f))
                    .padding(horizontal = if (isWide) 18.dp else 12.dp, vertical = 6.dp),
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

                // Right-side status pill + >=48dp QR & Quality buttons
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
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
                                text = if (hostName != null) {
                                    warpString(R.string.status_linked)
                                } else {
                                    warpString(R.string.status_not_linked)
                                },
                                color = if (hostName != null) WarpColors.Primary else WarpColors.Warning,
                                fontSize = 10.sp,
                                fontWeight = FontWeight.Bold,
                                maxLines = 1,
                            )
                        }
                    }

                    Text(
                        text = if (isLightTheme) "Tối" else "Sáng",
                        color = WarpColors.Primary,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier
                            .clip(RoundedCornerShape(999.dp))
                            .background(WarpColors.SurfaceVariant)
                            .border(1.dp, WarpColors.Primary.copy(alpha = 0.45f), RoundedCornerShape(999.dp))
                            .clickable(onClick = onToggleTheme)
                            .padding(horizontal = 10.dp, vertical = 5.dp),
                    )
                    TopActionIcon(
                        icon = WarpIcons.QrScan,
                        contentDescription = warpString(R.string.cd_scan_qr),
                        tint = WarpColors.Primary,
                        onClick = onOpenQr,
                    )
                    TopActionIcon(
                        icon = WarpIcons.Tune,
                        contentDescription = warpString(R.string.cd_quality),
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
                // Wide/Handheld Landscape: Left Navigation Rail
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
                            for (tab in listOf(ConsoleTab.Station, ConsoleTab.Vault, ConsoleTab.Settings)) {
                                val active = selectedTab == tab
                                val label = warpString(tab.labelRes)
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .height(48.dp)
                                        .clip(RoundedCornerShape(10.dp))
                                        .background(if (active) WarpColors.SurfaceVariant else Color.Transparent)
                                        .border(
                                            width = 1.dp,
                                            color = if (active) WarpColors.Primary else Color.Transparent,
                                            shape = RoundedCornerShape(10.dp),
                                        )
                                        .warpTactileClick { onSelectTab(tab) }
                                        .padding(horizontal = 10.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .width(3.dp)
                                            .height(16.dp)
                                            .clip(RoundedCornerShape(99.dp))
                                            .background(if (active) WarpColors.Primary else Color.Transparent),
                                    )
                                    Icon(
                                        tab.icon,
                                        contentDescription = null,
                                        tint = if (active) WarpColors.Primary else WarpColors.TextMuted,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Text(
                                        text = label,
                                        color = if (active) WarpColors.TextPrimary else WarpColors.TextMuted,
                                        fontSize = 13.sp,
                                        fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
                                        maxLines = 1,
                                    )
                                }
                            }
                        }

                        if (hostName == null) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(10.dp))
                                    .background(WarpColors.SurfaceVariant.copy(alpha = 0.7f))
                                    .border(1.dp, WarpColors.Hairline, RoundedCornerShape(10.dp))
                                    .warpTactileClick(onClick = onOpenQr)
                                    .padding(10.dp),
                            ) {
                                Text(
                                    text = warpString(R.string.shell_scan_and_play),
                                    color = WarpColors.Primary,
                                    fontSize = 12.sp,
                                    fontWeight = FontWeight.Bold,
                                )
                            }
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
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(WarpColors.Surface.copy(alpha = 0.96f))
                        .border(1.dp, WarpColors.Hairline.copy(alpha = 0.4f))
                        .padding(horizontal = 4.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    for (tab in listOf(ConsoleTab.Station, ConsoleTab.Vault, ConsoleTab.Settings)) {
                        val active = selectedTab == tab
                        val tint = if (active) WarpColors.Primary else WarpColors.TextMuted
                        val label = warpString(tab.labelRes)
                        Column(
                            modifier = Modifier
                                .weight(1f)
                                .height(48.dp)
                                .clip(RoundedCornerShape(10.dp))
                                .background(if (active) WarpColors.SurfaceVariant else Color.Transparent)
                                .warpTactileClick { onSelectTab(tab) },
                            verticalArrangement = Arrangement.Center,
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Icon(tab.icon, contentDescription = null, tint = tint, modifier = Modifier.size(20.dp))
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
                        KeyLegend("A", warpString(R.string.legend_play))
                        KeyLegend("X", warpString(R.string.legend_info))
                        if (isVeryWide) {
                            KeyLegend("Y", warpString(R.string.legend_quality))
                            KeyLegend("LB/RB", warpString(R.string.legend_tab))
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
            .size(48.dp)
            .warpTactileClick(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .size(36.dp)
                .clip(RoundedCornerShape(10.dp))
                .background(WarpColors.SurfaceVariant)
                .border(1.dp, tint.copy(alpha = 0.28f), RoundedCornerShape(10.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, contentDescription = contentDescription, tint = tint, modifier = Modifier.size(18.dp))
        }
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
