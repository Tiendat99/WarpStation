package com.warpstation.app.ui.library

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.cardFocusBorder
import com.warpstation.proto.tls.GameCompatibilityBadge
import com.warpstation.proto.tls.GameEntry
import com.warpstation.proto.tls.RenderScalePreset

@Composable
fun LibraryScreen(
    activeHost: PairedHostRecord?,
    focusVddAvailable: Boolean,
    games: List<GameEntry>,
    artworkBytes: Map<String, ByteArray>,
    settings: ClientSettings,
    onUpdateSettings: ((ClientSettings) -> ClientSettings) -> Unit,
    onRefreshLibrary: () -> Unit,
    onLaunchGame: (GameEntry) -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(14.dp),
    ) {
        // Quick Stream & FOCUS Mode Negotiation Bar
        Card(
            colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
            border = cardFocusBorder(false),
        ) {
            Column(modifier = Modifier.padding(12.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = activeHost?.let { "Host: ${it.hostName}" } ?: "No Host Connected",
                            color = WarpColors.TextPrimary,
                            fontWeight = FontWeight.Bold,
                            fontSize = 15.sp,
                        )
                        Text(
                            text = if (focusVddAvailable) {
                                "FOCUS Virtual Display Driver detected on PC"
                            } else {
                                "Soft FOCUS Mode (Standard Zero-Driver)"
                            },
                            color = if (focusVddAvailable) WarpColors.Success else WarpColors.TextMuted,
                            fontSize = 11.sp,
                        )
                    }
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("FOCUS", color = WarpColors.TextPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                        Switch(
                            checked = settings.focusEnabled,
                            onCheckedChange = { checked ->
                                onUpdateSettings { it.copy(focusEnabled = checked) }
                            },
                        )
                        if (activeHost != null) {
                            Button(onClick = onRefreshLibrary) { Text("Sync") }
                        }
                    }
                }

                Spacer(Modifier.height(8.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    for (hz in listOf(60, 90, 120, 144)) {
                        FilterChip(
                            selected = settings.fpsTier == hz,
                            onClick = { onUpdateSettings { it.copy(fpsTier = hz) } },
                            label = { Text("${hz}Hz", fontSize = 11.sp) },
                        )
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    listOf(
                        RenderScalePreset.Native to "Native 1:1",
                        RenderScalePreset.Balanced75 to "75% Scale",
                        RenderScalePreset.Aspect1080p to "1080p Match",
                    ).forEach { (preset, label) ->
                        FilterChip(
                            selected = settings.renderScalePreset == preset,
                            onClick = { onUpdateSettings { it.copy(renderScalePreset = preset) } },
                            label = { Text(label, fontSize = 11.sp) },
                        )
                    }
                }
            }
        }

        Spacer(Modifier.height(12.dp))

        if (activeHost == null) {
            Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text("Connect to a paired Windows Host in the Hosts tab.", color = WarpColors.TextMuted)
            }
        } else {
            // Always offer Desktop / Direct Launch alongside scanned Steam games
            val desktopEntry = remember {
                GameEntry(
                    gameId = "desktop",
                    name = "Windows Desktop / Current Window",
                    longAppId = 0L,
                    compatibility = GameCompatibilityBadge.ZeroDriverXInputReady,
                )
            }
            val displayList = remember(games) { listOf(desktopEntry) + games }

            LazyVerticalGrid(
                columns = GridCells.Adaptive(minSize = 150.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                items(displayList, key = { it.gameId }) { game ->
                    var focused by remember { mutableStateOf(false) }
                    val bmp = remember(artworkBytes[game.gameId]) {
                        artworkBytes[game.gameId]?.let { bytes ->
                            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
                        }
                    }
                    Card(
                        modifier = Modifier
                            .fillMaxWidth()
                            .onFocusChanged { focused = it.isFocused }
                            .clickable { onLaunchGame(game) },
                        colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
                        border = cardFocusBorder(focused),
                    ) {
                        Column {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .aspectRatio(0.75f)
                                    .background(WarpColors.SurfaceVariant),
                                contentAlignment = Alignment.Center,
                            ) {
                                if (bmp != null) {
                                    Image(
                                        bitmap = bmp,
                                        contentDescription = game.name,
                                        contentScale = ContentScale.Crop,
                                        modifier = Modifier.fillMaxSize(),
                                    )
                                } else {
                                    Text(
                                        text = game.name.take(2).uppercase(),
                                        color = WarpColors.Primary,
                                        fontSize = 26.sp,
                                        fontWeight = FontWeight.Bold,
                                    )
                                }
                            }
                            Column(modifier = Modifier.padding(10.dp)) {
                                Text(
                                    text = game.name,
                                    color = WarpColors.TextPrimary,
                                    fontWeight = FontWeight.SemiBold,
                                    fontSize = 13.sp,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                val (badgeLabel, badgeColor) = when (game.compatibility) {
                                    GameCompatibilityBadge.ZeroDriverXInputReady ->
                                        "Zero-Driver XInput" to WarpColors.Success
                                    GameCompatibilityBadge.KbMouseOrDirectInput ->
                                        "KB/M / DirectInput" to WarpColors.Primary
                                    GameCompatibilityBadge.AntiCheatOrUwpWarning ->
                                        "Anti-Cheat / UWP" to WarpColors.Warning
                                }
                                Text(text = badgeLabel, color = badgeColor, fontSize = 10.sp)
                            }
                        }
                    }
                }
            }
        }
    }
}
