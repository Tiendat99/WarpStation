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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.ui.theme.OrbitalPill
import com.warpstation.app.ui.theme.SpaceGridBackdrop
import com.warpstation.app.ui.theme.WarpColors

enum class ConsoleTab(val label: String, val icon: ImageVector) {
    Station("Station", WarpIcons.Station),
    Vault("Vault", WarpIcons.Vault),
    Dock("Link PC", WarpIcons.DockLink),
    Settings("System", WarpIcons.Settings),
}

/**
 * Adaptive Steam-Console navigation shell:
 * - Landscape / Tablet (`screenWidthDp >= 600`): Left Orbital Rail + Fullscreen Content + Controller Hint Bar
 * - Portrait Handheld: Top Telemetry Strip + Floating Bottom Pill Navigation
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
    content: @Composable () -> Unit,
) {
    val config = LocalConfiguration.current
    val isLandscapeConsole = config.screenWidthDp >= 600

    SpaceGridBackdrop(modifier = Modifier.fillMaxSize()) {
        if (isLandscapeConsole) {
            Row(modifier = Modifier.fillMaxSize()) {
                // Left Orbital Rail
                Column(
                    modifier = Modifier
                        .width(96.dp)
                        .fillMaxHeight()
                        .background(WarpColors.Surface.copy(alpha = 0.94f))
                        .border(1.dp, WarpColors.Hairline)
                        .statusBarsPadding()
                        .navigationBarsPadding()
                        .verticalScroll(rememberScrollState())
                        .padding(vertical = 8.dp, horizontal = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        OrbitalPill(
                            text = if (hostName != null) "ONLINE" else "OFFLINE",
                            accent = if (hostName != null) WarpColors.Success else WarpColors.Warning,
                        )
                        Spacer(Modifier.height(4.dp))
                        for (tab in ConsoleTab.entries) {
                            RailNavButton(
                                tab = tab,
                                selected = selectedTab == tab,
                                onClick = { onSelectTab(tab) },
                            )
                        }
                    }

                    Spacer(Modifier.height(6.dp))
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        IconChipButton(
                            icon = WarpIcons.QrScan,
                            accent = WarpColors.Primary,
                            onClick = onOpenQr,
                            modifier = Modifier.weight(1f),
                            contentDescription = "QR Link",
                        )
                        IconChipButton(
                            icon = WarpIcons.Tune,
                            accent = WarpColors.Success,
                            onClick = onOpenTune,
                            modifier = Modifier.weight(1f),
                            contentDescription = "Stream Tune",
                        )
                    }
                }

                Column(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .statusBarsPadding()
                        .navigationBarsPadding(),
                ) {
                    if (isBusy) {
                        LinearProgressIndicator(
                            modifier = Modifier.fillMaxWidth().height(2.dp),
                            color = WarpColors.Primary,
                        )
                    }
                    Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                        content()
                    }
                    ControllerHintBar(
                        hostName = hostName,
                        statusMessage = statusMessage,
                        onOpenTune = onOpenTune,
                    )
                }
            }
        } else {
            // Portrait Handheld Mode
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .statusBarsPadding()
                    .navigationBarsPadding(),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(WarpColors.Surface.copy(alpha = 0.92f))
                        .padding(horizontal = 16.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "WARPSTATION",
                            color = WarpColors.Primary,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.ExtraBold,
                            letterSpacing = 1.sp,
                        )
                        Text(
                            text = statusMessage,
                            color = WarpColors.TextMuted,
                            fontSize = 11.sp,
                            maxLines = 1,
                        )
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        IconChipButton(
                            icon = WarpIcons.QrScan,
                            accent = WarpColors.Primary,
                            onClick = onOpenQr,
                        )
                        IconChipButton(
                            icon = WarpIcons.Tune,
                            accent = WarpColors.Success,
                            onClick = onOpenTune,
                        )
                    }
                }
                if (isBusy) {
                    LinearProgressIndicator(
                        modifier = Modifier.fillMaxWidth().height(2.dp),
                        color = WarpColors.Primary,
                    )
                }

                Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                    content()
                }

                // Floating Space Pill Bottom Nav
                Surface(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 14.dp, vertical = 8.dp),
                    shape = RoundedCornerShape(18.dp),
                    color = WarpColors.Surface.copy(alpha = 0.96f),
                    border = androidx.compose.foundation.BorderStroke(1.dp, WarpColors.Hairline),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 8.dp, vertical = 6.dp),
                        horizontalArrangement = Arrangement.SpaceEvenly,
                    ) {
                        for (tab in ConsoleTab.entries) {
                            val active = selectedTab == tab
                            val tint = if (active) WarpColors.Primary else WarpColors.TextMuted
                            Column(
                                modifier = Modifier
                                    .clip(RoundedCornerShape(12.dp))
                                    .background(if (active) WarpColors.SurfaceVariant else Color.Transparent)
                                    .clickable { onSelectTab(tab) }
                                    .padding(horizontal = 14.dp, vertical = 6.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                            ) {
                                Icon(tab.icon, contentDescription = tab.label, tint = tint, modifier = Modifier.size(20.dp))
                                Spacer(Modifier.height(2.dp))
                                Text(tab.label, color = tint, fontSize = 10.sp, fontWeight = FontWeight.SemiBold)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun RailNavButton(
    tab: ConsoleTab,
    selected: Boolean,
    onClick: () -> Unit,
) {
    val bg = if (selected) WarpColors.SurfaceVariant else Color.Transparent
    val border = if (selected) WarpColors.Primary else Color.Transparent
    val tint = if (selected) WarpColors.Primary else WarpColors.TextMuted

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(bg)
            .border(1.dp, border, RoundedCornerShape(12.dp))
            .clickable(onClick = onClick)
            .padding(vertical = 7.dp, horizontal = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(tab.icon, contentDescription = tab.label, tint = tint, modifier = Modifier.size(18.dp))
        Spacer(Modifier.height(2.dp))
        Text(tab.label, color = tint, fontSize = 10.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun IconChipButton(
    icon: ImageVector,
    accent: Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    contentDescription: String? = null,
) {
    Box(
        modifier = modifier
            .size(36.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(accent.copy(alpha = 0.14f))
            .border(1.dp, accent.copy(alpha = 0.45f), RoundedCornerShape(10.dp))
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = contentDescription, tint = accent, modifier = Modifier.size(18.dp))
    }
}

@Composable
private fun ControllerHintBar(
    hostName: String?,
    statusMessage: String,
    onOpenTune: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(WarpColors.Surface.copy(alpha = 0.90f))
            .border(1.dp, WarpColors.Hairline)
            .padding(horizontal = 16.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = hostName?.let { "$it  •  $statusMessage" } ?: statusMessage,
            color = WarpColors.TextMuted,
            fontSize = 11.sp,
            maxLines = 1,
        )
        Row(
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GlyphHint("A", "Play", WarpColors.Success)
            GlyphHint("X", "Details", WarpColors.Primary)
            Row(modifier = Modifier.clickable(onClick = onOpenTune)) {
                GlyphHint("Y", "Tune", WarpColors.Warning)
            }
            GlyphHint("LB/RB", "Tab", WarpColors.TextMuted)
        }
    }
}

@Composable
private fun GlyphHint(key: String, action: String, color: Color) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Box(
            modifier = Modifier
                .background(color.copy(alpha = 0.16f), RoundedCornerShape(6.dp))
                .border(1.dp, color.copy(alpha = 0.6f), RoundedCornerShape(6.dp))
                .padding(horizontal = 6.dp, vertical = 1.dp),
        ) {
            Text(key, color = color, fontSize = 10.sp, fontWeight = FontWeight.Bold)
        }
        Text(action, color = WarpColors.TextMuted, fontSize = 11.sp)
    }
}
