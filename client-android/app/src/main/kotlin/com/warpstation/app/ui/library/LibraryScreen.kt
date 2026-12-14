package com.warpstation.app.ui.library

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.ui.components.WarpIcons
import com.warpstation.app.ui.theme.OrbitalPill
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.cardFocusBorder
import com.warpstation.app.ui.theme.orbitalFocusScale
import com.warpstation.proto.tls.GameCompatibilityBadge
import com.warpstation.proto.tls.GameEntry

private fun desktopEntry() = GameEntry(
    gameId = "desktop",
    name = "Windows Desktop",
    longAppId = 0L,
    compatibility = GameCompatibilityBadge.ZeroDriverXInputReady,
)

/**
 * SteamOS-inspired Console Home: Full-Bleed Hero Banner + Transparent Logo + PLAY CTA + Horizontal Jump-Back-In Shelf.
 */
@Composable
fun ConsoleHomeScreen(
    activeHost: PairedHostRecord?,
    games: List<GameEntry>,
    posterBytes: Map<String, ByteArray>,
    heroBytes: Map<String, ByteArray>,
    logoBytes: Map<String, ByteArray>,
    settings: ClientSettings,
    onOpenDock: () -> Unit,
    onOpenQr: () -> Unit,
    onOpenTune: () -> Unit,
    onInspectGame: (GameEntry) -> Unit,
    onLaunchGame: (GameEntry) -> Unit,
) {
    if (activeHost == null) {
        EmptyStationPrompt(onOpenDock = onOpenDock, onOpenQr = onOpenQr)
        return
    }

    val shelfGames = remember(games) { games + desktopEntry() }
    var focusedIndex by remember(shelfGames.size) { mutableIntStateOf(0) }
    val featuredGame = shelfGames.getOrElse(focusedIndex) { desktopEntry() }

    val heroBmp = remember(featuredGame.gameId, heroBytes[featuredGame.gameId]) {
        heroBytes[featuredGame.gameId]?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }
    }
    val logoBmp = remember(featuredGame.gameId, logoBytes[featuredGame.gameId]) {
        logoBytes[featuredGame.gameId]?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
    ) {
        // Full-bleed Steam Console Hero Showcase
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(250.dp)
                .background(WarpColors.Surface),
        ) {
            if (heroBmp != null) {
                Image(
                    bitmap = heroBmp,
                    contentDescription = featuredGame.name,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            }
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(
                        Brush.verticalGradient(
                            colors = listOf(
                                WarpColors.Background.copy(alpha = 0.25f),
                                WarpColors.Background.copy(alpha = 0.80f),
                                WarpColors.Background,
                            ),
                        ),
                    ),
            )

            // Station metadata top-right pills
            Row(
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OrbitalPill("${settings.fpsTier}Hz", WarpColors.Primary)
                if (settings.focusEnabled) {
                    OrbitalPill("FOCUS", WarpColors.Success)
                }
            }

            // Hero Logo + Play CTA bottom-left
            Column(
                modifier = Modifier
                    .align(Alignment.BottomStart)
                    .padding(horizontal = 20.dp, vertical = 14.dp),
            ) {
                if (logoBmp != null) {
                    Image(
                        bitmap = logoBmp,
                        contentDescription = featuredGame.name,
                        contentScale = ContentScale.Fit,
                        modifier = Modifier
                            .height(62.dp)
                            .padding(bottom = 6.dp),
                    )
                } else {
                    Text(
                        text = featuredGame.name,
                        color = WarpColors.TextPrimary,
                        fontSize = 26.sp,
                        fontWeight = FontWeight.ExtraBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                Spacer(Modifier.height(6.dp))
                Row(
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Button(
                        onClick = { onLaunchGame(featuredGame) },
                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier.height(44.dp),
                    ) {
                        Icon(
                            WarpIcons.Play,
                            contentDescription = null,
                            tint = Color(0xFF031522),
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(Modifier.width(6.dp))
                        Text(
                            text = "WARP IN",
                            color = Color(0xFF031522),
                            fontWeight = FontWeight.ExtraBold,
                            fontSize = 14.sp,
                        )
                    }
                    OutlinedButton(
                        onClick = { onInspectGame(featuredGame) },
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier.height(44.dp),
                    ) {
                        Icon(WarpIcons.Info, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Details", fontSize = 13.sp)
                    }
                    OutlinedButton(
                        onClick = onOpenTune,
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier.height(44.dp),
                    ) {
                        Icon(WarpIcons.Tune, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Tune", fontSize = 13.sp)
                    }
                }
            }
        }

        // Jump Back In Horizontal Shelf
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = "JUMP BACK IN // CARTRIDGES",
                color = WarpColors.TextMuted,
                fontSize = 11.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = 1.1.sp,
            )
            Text(
                text = "${games.size} PC Games + Desktop",
                color = WarpColors.Primary,
                fontSize = 11.sp,
                fontWeight = FontWeight.SemiBold,
            )
        }

        LazyRow(
            modifier = Modifier
                .fillMaxWidth()
                .focusGroup(),
            contentPadding = PaddingValues(horizontal = 20.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            itemsIndexed(shelfGames, key = { _, g -> g.gameId }) { index, game ->
                PosterCartridgeCard(
                    game = game,
                    posterBytes = posterBytes[game.gameId],
                    isFocusedExternally = focusedIndex == index,
                    modifier = Modifier.width(138.dp),
                    onFocused = { focusedIndex = index },
                    onClick = { onLaunchGame(game) },
                    onInspect = { onInspectGame(game) },
                )
            }
        }
        Spacer(Modifier.height(16.dp))
    }
}

/**
 * Clean 2:3 Poster Vault with Search & Compatibility Filters.
 */
@Composable
fun LibraryScreen(
    activeHost: PairedHostRecord?,
    games: List<GameEntry>,
    artworkBytes: Map<String, ByteArray>,
    onOpenDock: () -> Unit,
    onOpenQr: () -> Unit,
    onRefreshLibrary: () -> Unit,
    onInspectGame: (GameEntry) -> Unit,
    onLaunchGame: (GameEntry) -> Unit,
) {
    if (activeHost == null) {
        EmptyStationPrompt(onOpenDock = onOpenDock, onOpenQr = onOpenQr)
        return
    }

    var searchQuery by remember { mutableStateOf("") }
    var filterBadge by remember { mutableStateOf<GameCompatibilityBadge?>(null) }

    val allGames = remember(games) { games + desktopEntry() }
    val filtered = remember(allGames, searchQuery, filterBadge) {
        allGames.filter { game ->
            val matchesQuery = searchQuery.isBlank() || game.name.contains(searchQuery.trim(), ignoreCase = true)
            val matchesBadge = filterBadge == null || game.compatibility == filterBadge
            matchesQuery && matchesBadge
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 16.dp, vertical = 10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = searchQuery,
                onValueChange = { searchQuery = it },
                placeholder = { Text("Search vault...", fontSize = 13.sp) },
                leadingIcon = { Icon(WarpIcons.Search, contentDescription = null, modifier = Modifier.size(18.dp)) },
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier.weight(1f),
            )
            OutlinedButton(
                onClick = onRefreshLibrary,
                shape = RoundedCornerShape(12.dp),
            ) {
                Icon(WarpIcons.Refresh, contentDescription = "Sync", modifier = Modifier.size(18.dp))
            }
        }

        Spacer(Modifier.height(8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(
                selected = filterBadge == null,
                onClick = { filterBadge = null },
                label = { Text("All (${allGames.size})", fontSize = 11.sp) },
            )
            FilterChip(
                selected = filterBadge == GameCompatibilityBadge.ZeroDriverXInputReady,
                onClick = {
                    filterBadge = if (filterBadge == GameCompatibilityBadge.ZeroDriverXInputReady) null else GameCompatibilityBadge.ZeroDriverXInputReady
                },
                label = { Text("XInput Ready", fontSize = 11.sp) },
            )
            FilterChip(
                selected = filterBadge == GameCompatibilityBadge.KbMouseOrDirectInput,
                onClick = {
                    filterBadge = if (filterBadge == GameCompatibilityBadge.KbMouseOrDirectInput) null else GameCompatibilityBadge.KbMouseOrDirectInput
                },
                label = { Text("KB/M", fontSize = 11.sp) },
            )
        }

        Spacer(Modifier.height(10.dp))
        LazyVerticalGrid(
            columns = GridCells.Adaptive(minSize = 136.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            modifier = Modifier.fillMaxSize().focusGroup(),
        ) {
            items(filtered, key = { it.gameId }) { game ->
                PosterCartridgeCard(
                    game = game,
                    posterBytes = artworkBytes[game.gameId],
                    isFocusedExternally = false,
                    modifier = Modifier.fillMaxWidth(),
                    onFocused = {},
                    onClick = { onLaunchGame(game) },
                    onInspect = { onInspectGame(game) },
                )
            }
        }
    }
}

@Composable
private fun PosterCartridgeCard(
    game: GameEntry,
    posterBytes: ByteArray?,
    isFocusedExternally: Boolean,
    modifier: Modifier = Modifier,
    onFocused: () -> Unit,
    onClick: () -> Unit,
    onInspect: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val bmp = remember(posterBytes) {
        posterBytes?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }
    }
    val activeFocus = focused || isFocusedExternally

    Card(
        modifier = modifier
            .orbitalFocusScale(activeFocus)
            .onFocusChanged {
                focused = it.isFocused
                if (it.isFocused) onFocused()
            }
            .onKeyEvent { ev ->
                if (ev.type == KeyEventType.KeyUp && ev.key == Key.ButtonX) {
                    onInspect()
                    true
                } else {
                    false
                }
            }
            .clickable(onClick = onClick),
        shape = RoundedCornerShape(14.dp),
        colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
        border = cardFocusBorder(activeFocus),
    ) {
        Column {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(0.68f)
                    .clip(RoundedCornerShape(topStart = 14.dp, topEnd = 14.dp))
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
                    Icon(
                        imageVector = if (game.gameId == "desktop") WarpIcons.DockLink else WarpIcons.Gamepad,
                        contentDescription = null,
                        tint = WarpColors.Primary,
                        modifier = Modifier.size(36.dp),
                    )
                }

                Box(
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(6.dp)
                        .clip(RoundedCornerShape(6.dp))
                        .background(WarpColors.Background.copy(alpha = 0.78f))
                        .clickable(onClick = onInspect)
                        .padding(4.dp),
                ) {
                    Icon(
                        WarpIcons.Info,
                        contentDescription = "Details",
                        tint = WarpColors.TextMuted,
                        modifier = Modifier.size(14.dp),
                    )
                }
            }

            Column(modifier = Modifier.padding(10.dp)) {
                Text(
                    text = game.name,
                    color = WarpColors.TextPrimary,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 13.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(4.dp))
                val (badgeLabel, badgeColor) = when (game.compatibility) {
                    GameCompatibilityBadge.ZeroDriverXInputReady -> "XINPUT" to WarpColors.Success
                    GameCompatibilityBadge.KbMouseOrDirectInput -> "KB/M" to WarpColors.Primary
                    GameCompatibilityBadge.AntiCheatOrUwpWarning -> "ANTI-CHEAT" to WarpColors.Warning
                }
                OrbitalPill(badgeLabel, badgeColor)
            }
        }
    }
}

@Composable
private fun EmptyStationPrompt(
    onOpenDock: () -> Unit,
    onOpenQr: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(28.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(
            imageVector = WarpIcons.Station,
            contentDescription = null,
            tint = WarpColors.Primary,
            modifier = Modifier.size(64.dp),
        )
        Spacer(Modifier.height(14.dp))
        Text(
            text = "LINK YOUR WINDOWS GAME STATION",
            color = WarpColors.TextPrimary,
            fontSize = 19.sp,
            fontWeight = FontWeight.ExtraBold,
        )
        Spacer(Modifier.height(6.dp))
        Text(
            text = "Open WarpStation on your PC -> Link QR -> Scan with this device to load your Steam Console library in 1 second.",
            color = WarpColors.TextMuted,
            fontSize = 13.sp,
        )
        Spacer(Modifier.height(18.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Button(
                onClick = onOpenQr,
                colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                shape = RoundedCornerShape(12.dp),
            ) {
                Icon(WarpIcons.QrScan, contentDescription = null, tint = Color(0xFF031522), modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text("Scan PC QR Code", color = Color(0xFF031522), fontWeight = FontWeight.Bold)
            }
            OutlinedButton(
                onClick = onOpenDock,
                shape = RoundedCornerShape(12.dp),
            ) {
                Text("View Paired PCs")
            }
        }
    }
}
