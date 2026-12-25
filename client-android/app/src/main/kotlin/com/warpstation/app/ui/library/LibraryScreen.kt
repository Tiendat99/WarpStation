package com.warpstation.app.ui.library

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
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
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.R
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.PairedHostRecord
import com.warpstation.app.ui.components.WarpIcons
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.cardFocusBorder
import com.warpstation.app.ui.theme.orbitalFocusScale
import com.warpstation.app.ui.theme.rememberAsyncArtwork
import com.warpstation.app.ui.theme.warpTactileClick
import com.warpstation.proto.tls.GameCompatibilityBadge
import com.warpstation.proto.tls.GameEntry

private fun steamBigPictureEntry() = GameEntry(
    gameId = "steam_big_picture",
    name = "Steam Big Picture",
    longAppId = 0L,
    compatibility = GameCompatibilityBadge.ZeroDriverXInputReady,
)

private fun desktopEntry(desktopLabel: String) = GameEntry(
    gameId = "desktop",
    name = desktopLabel,
    longAppId = 0L,
    compatibility = GameCompatibilityBadge.ZeroDriverXInputReady,
)

internal fun builtInEntryById(gameId: String, desktopLabel: String): GameEntry? =
    when (gameId) {
        "steam_big_picture" -> steamBigPictureEntry()
        "desktop" -> desktopEntry(desktopLabel)
        else -> null
    }

private fun mergeBuiltInEntries(games: List<GameEntry>, desktopLabel: String): List<GameEntry> {
    val base = games.filterNot { it.gameId == "steam_big_picture" || it.gameId == "desktop" }
    return (base + steamBigPictureEntry() + desktopEntry(desktopLabel)).distinctBy { it.gameId }
}

/**
 * Steam Console Home: Full-Bleed Hero Banner + Clean PLAY CTA + Horizontal Jump-Back-In Shelf.
 * When unpaired, prompts 1-tap QR Scan (100% QR-Only).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ConsoleHomeScreen(
    activeHost: PairedHostRecord?,
    games: List<GameEntry>,
    posterBytes: Map<String, ByteArray>,
    heroBytes: Map<String, ByteArray>,
    logoBytes: Map<String, ByteArray>,
    settings: ClientSettings,
    focusVddAvailable: Boolean = false,
    onToggleFocus: (Boolean) -> Unit = {},
    onSelectTouchMode: (com.warpstation.input.touch.TouchInputMode) -> Unit = {},
    onOpenDock: () -> Unit,
    onOpenQr: () -> Unit,
    onOpenTune: () -> Unit,
    onInspectGame: (GameEntry) -> Unit,
    onLaunchGame: (GameEntry) -> Unit,
) {
    if (activeHost == null) {
        EmptyStationPrompt(
            onOpenDock = onOpenDock,
            onOpenQr = onOpenQr,
        )
        return
    }

    val desktopLabel = warpString(R.string.desktop_name)
    val shelfGames = remember(games, desktopLabel) {
        mergeBuiltInEntries(games, desktopLabel)
    }
    var focusedIndex by remember(shelfGames.size) { mutableIntStateOf(0) }
    val featuredGame = shelfGames.getOrElse(focusedIndex) { desktopEntry(desktopLabel) }

    val heroBmp = rememberAsyncArtwork("hero_${featuredGame.gameId}_${heroBytes[featuredGame.gameId]?.size}", heroBytes[featuredGame.gameId])
    val logoBmp = rememberAsyncArtwork("logo_${featuredGame.gameId}_${logoBytes[featuredGame.gameId]?.size}", logoBytes[featuredGame.gameId])

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(258.dp)
                .background(WarpColors.Surface),
        ) {
            Crossfade(
                targetState = heroBmp,
                animationSpec = tween(260),
                label = "hero_crossfade",
            ) { bmp ->
                if (bmp != null) {
                    Image(
                        bitmap = bmp,
                        contentDescription = featuredGame.name,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(
                        Brush.verticalGradient(
                            colors = listOf(
                                WarpColors.Background.copy(alpha = 0.12f),
                                WarpColors.Background.copy(alpha = 0.72f),
                                WarpColors.Background,
                            ),
                        ),
                    ),
            )

            Column(
                modifier = Modifier
                    .align(Alignment.BottomStart)
                    .padding(horizontal = 22.dp, vertical = 16.dp),
            ) {
                if (logoBmp != null) {
                    Image(
                        bitmap = logoBmp,
                        contentDescription = featuredGame.name,
                        contentScale = ContentScale.Fit,
                        modifier = Modifier
                            .height(64.dp)
                            .padding(bottom = 8.dp),
                    )
                } else {
                    Text(
                        text = featuredGame.name,
                        color = WarpColors.TextPrimary,
                        fontSize = 28.sp,
                        fontWeight = FontWeight.ExtraBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                Spacer(Modifier.height(8.dp))
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Button(
                        onClick = { onLaunchGame(featuredGame) },
                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                        shape = RoundedCornerShape(10.dp),
                        modifier = Modifier.height(48.dp),
                    ) {
                        Icon(
                            WarpIcons.Play,
                            contentDescription = null,
                            tint = WarpColors.OnAccent,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(Modifier.width(8.dp))
                        Text(
                            text = warpString(R.string.home_play_now),
                            color = WarpColors.OnAccent,
                            fontWeight = FontWeight.Bold,
                            fontSize = 14.sp,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                    OutlinedButton(
                        onClick = { onInspectGame(featuredGame) },
                        shape = RoundedCornerShape(10.dp),
                        modifier = Modifier.height(48.dp),
                    ) {
                        Icon(WarpIcons.Info, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(warpString(R.string.home_details), fontSize = 13.sp, maxLines = 1, softWrap = false)
                    }
                    OutlinedButton(
                        onClick = onOpenTune,
                        shape = RoundedCornerShape(10.dp),
                        modifier = Modifier.height(48.dp),
                    ) {
                        Icon(WarpIcons.Tune, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("${settings.fpsTier} FPS", fontSize = 13.sp, maxLines = 1, softWrap = false)
                    }
                }
            }
        }

        // Hero Focus Mode & Quick Touch Mode Control Card (impossible to miss!)
        Card(
            colors = CardDefaults.cardColors(containerColor = WarpColors.Surface),
            shape = RoundedCornerShape(14.dp),
            border = androidx.compose.foundation.BorderStroke(
                1.dp,
                if (settings.focusEnabled) WarpColors.Primary.copy(alpha = 0.65f) else WarpColors.Hairline,
            ),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 22.dp, vertical = 10.dp),
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                        Text(
                            text = warpString(R.string.settings_focus_mode_toggle),
                            color = WarpColors.TextPrimary,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(
                            text = if (focusVddAvailable) {
                                warpString(R.string.settings_focus_ready)
                            } else {
                                warpString(R.string.settings_focus_mirror)
                            },
                            color = if (focusVddAvailable && settings.focusEnabled) WarpColors.Success else WarpColors.TextMuted,
                            fontSize = 11.sp,
                        )
                    }
                    Switch(
                        checked = settings.focusEnabled,
                        onCheckedChange = onToggleFocus,
                    )
                }
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    listOf(
                        com.warpstation.input.touch.TouchInputMode.DIRECT_TOUCH to warpString(R.string.touch_direct),
                        com.warpstation.input.touch.TouchInputMode.TRACKPAD to warpString(R.string.touch_trackpad),
                        com.warpstation.input.touch.TouchInputMode.VIRTUAL_PAD to warpString(R.string.touch_virtual_pad),
                    ).forEach { (mode, label) ->
                        FilterChip(
                            selected = settings.touchMode == mode,
                            onClick = { onSelectTouchMode(mode) },
                            label = { Text(label, fontSize = 11.sp, maxLines = 1, softWrap = false) },
                        )
                    }
                    OutlinedButton(
                        onClick = onOpenDock,
                        shape = RoundedCornerShape(8.dp),
                    ) {
                        Text(activeHost.hostName, fontSize = 11.sp, maxLines = 1, softWrap = false)
                    }
                }
            }
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 22.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = warpString(R.string.home_recent_games),
                color = WarpColors.TextPrimary,
                fontSize = 15.sp,
                fontWeight = FontWeight.Bold,
            )
            Text(
                text = warpString(R.string.home_game_count, shelfGames.size),
                color = WarpColors.TextMuted,
                fontSize = 12.sp,
            )
        }

        LazyRow(
            modifier = Modifier
                .fillMaxWidth()
                .focusGroup(),
            contentPadding = PaddingValues(horizontal = 22.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            itemsIndexed(shelfGames, key = { _, g -> g.gameId }) { index, game ->
                SteamPosterCard(
                    game = game,
                    posterBytes = posterBytes[game.gameId],
                    isFocusedExternally = focusedIndex == index,
                    modifier = Modifier.width(136.dp),
                    onFocused = { focusedIndex = index },
                    onClick = {
                        if (focusedIndex == index) {
                            onLaunchGame(game)
                        } else {
                            focusedIndex = index
                        }
                    },
                    onInspect = { onInspectGame(game) },
                )
            }
        }
        Spacer(Modifier.height(18.dp))
    }
}

/**
 * Clean 2:3 Poster Library Grid with clearable search, controller filter, and empty states.
 */
@Composable
fun LibraryScreen(
    activeHost: PairedHostRecord?,
    games: List<GameEntry>,
    artworkBytes: Map<String, ByteArray>,
    gridState: LazyGridState = rememberLazyGridState(),
    searchQuery: String = "",
    onSearchQueryChange: (String) -> Unit = {},
    onlyController: Boolean = false,
    onOnlyControllerChange: (Boolean) -> Unit = {},
    onSearchFocusChange: (Boolean) -> Unit = {},
    onOpenDock: () -> Unit,
    onOpenQr: () -> Unit,
    onRefreshLibrary: () -> Unit,
    onInspectGame: (GameEntry) -> Unit,
    onLaunchGame: (GameEntry) -> Unit,
) {
    if (activeHost == null) {
        EmptyStationPrompt(
            onOpenDock = onOpenDock,
            onOpenQr = onOpenQr,
        )
        return
    }

    val desktopLabel = warpString(R.string.desktop_name)
    val allGames = remember(games, desktopLabel) {
        mergeBuiltInEntries(games, desktopLabel)
    }
    val filtered = remember(allGames, searchQuery, onlyController) {
        val q = searchQuery.trim()
        allGames.filter { game ->
            val matchesQuery = q.isEmpty() || game.name.contains(q, ignoreCase = true)
            val matchesCtrl = !onlyController || game.compatibility == GameCompatibilityBadge.ZeroDriverXInputReady
            matchesQuery && matchesCtrl
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 18.dp, vertical = 12.dp),
    ) {
        OutlinedTextField(
            value = searchQuery,
            onValueChange = onSearchQueryChange,
            placeholder = {
                Text(
                    warpString(R.string.library_search_hint),
                    fontSize = 13.sp,
                    maxLines = 1,
                    softWrap = false,
                )
            },
            leadingIcon = { Icon(WarpIcons.Search, contentDescription = null, modifier = Modifier.size(18.dp)) },
            trailingIcon = if (searchQuery.isNotEmpty()) {
                {
                    IconButton(onClick = { onSearchQueryChange("") }) {
                        Icon(
                            WarpIcons.Close,
                            contentDescription = warpString(R.string.cd_clear_search),
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
            } else {
                null
            },
            singleLine = true,
            shape = RoundedCornerShape(10.dp),
            modifier = Modifier
                .fillMaxWidth()
                .onFocusChanged { onSearchFocusChange(it.isFocused) },
        )
        Spacer(Modifier.height(8.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FilterChip(
                selected = !onlyController,
                onClick = { onOnlyControllerChange(false) },
                label = { Text(warpString(R.string.library_filter_all), fontSize = 12.sp, maxLines = 1) },
            )
            FilterChip(
                selected = onlyController,
                onClick = { onOnlyControllerChange(!onlyController) },
                label = { Text(warpString(R.string.library_filter_controller), fontSize = 12.sp, maxLines = 1) },
            )
            Spacer(Modifier.weight(1f))
            IconButton(
                onClick = onRefreshLibrary,
                modifier = Modifier.size(48.dp),
            ) {
                Icon(WarpIcons.Refresh, contentDescription = warpString(R.string.cd_refresh), modifier = Modifier.size(20.dp))
            }
        }

        Spacer(Modifier.height(10.dp))
        if (filtered.isEmpty()) {
            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = if (searchQuery.isNotBlank()) {
                        warpString(R.string.library_empty_search)
                    } else {
                        warpString(R.string.library_empty_filter)
                    },
                    color = WarpColors.TextMuted,
                    fontSize = 14.sp,
                    textAlign = TextAlign.Center,
                )
            }
        } else {
            LazyVerticalGrid(
                state = gridState,
                columns = GridCells.Adaptive(minSize = 132.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                modifier = Modifier
                    .fillMaxSize()
                    .focusGroup(),
            ) {
                items(filtered, key = { it.gameId }) { game ->
                    SteamPosterCard(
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
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun SteamPosterCard(
    game: GameEntry,
    posterBytes: ByteArray?,
    isFocusedExternally: Boolean,
    modifier: Modifier = Modifier,
    onFocused: () -> Unit,
    onClick: () -> Unit,
    onInspect: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val bmp = rememberAsyncArtwork("poster_${game.gameId}_${posterBytes?.size}", posterBytes)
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
            .combinedClickable(
                onClick = onClick,
                onLongClick = onInspect,
            ),
        shape = RoundedCornerShape(12.dp),
        colors = CardDefaults.cardColors(containerColor = WarpColors.SurfaceVariant),
        border = cardFocusBorder(activeFocus),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(0.67f)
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
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    modifier = Modifier.padding(12.dp),
                ) {
                    Icon(
                        imageVector = if (game.gameId == "desktop") WarpIcons.DockLink else WarpIcons.Gamepad,
                        contentDescription = null,
                        tint = WarpColors.Primary,
                        modifier = Modifier.size(34.dp),
                    )
                    Spacer(Modifier.height(8.dp))
                    Text(
                        text = game.name,
                        color = WarpColors.TextPrimary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                        textAlign = TextAlign.Center,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            // Subtle touch info badge in top-right (48dp tap target wrapping compact visual chip)
            Box(
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .size(48.dp)
                    .warpTactileClick(onClick = onInspect),
                contentAlignment = Alignment.TopEnd,
            ) {
                Box(
                    modifier = Modifier
                        .padding(6.dp)
                        .size(24.dp)
                        .clip(CircleShape)
                        .background(WarpColors.Background.copy(alpha = 0.72f)),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = WarpIcons.Info,
                        contentDescription = warpString(R.string.cd_info),
                        tint = WarpColors.TextPrimary,
                        modifier = Modifier.size(14.dp),
                    )
                }
            }

            if (bmp != null && activeFocus) {
                Box(
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .fillMaxWidth()
                        .background(
                            Brush.verticalGradient(
                                listOf(Color.Transparent, WarpColors.Background.copy(alpha = 0.92f)),
                            ),
                        )
                        .padding(horizontal = 8.dp, vertical = 8.dp),
                ) {
                    Text(
                        text = game.name,
                        color = WarpColors.TextPrimary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun EmptyStationPrompt(
    onOpenDock: () -> Unit,
    onOpenQr: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 28.dp, vertical = 20.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(
            imageVector = WarpIcons.Station,
            contentDescription = null,
            tint = WarpColors.Primary,
            modifier = Modifier.size(56.dp),
        )
        Spacer(Modifier.height(14.dp))
        Text(
            text = warpString(R.string.empty_link_title),
            color = WarpColors.TextPrimary,
            fontSize = 22.sp,
            fontWeight = FontWeight.Bold,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(6.dp))
        Text(
            text = warpString(R.string.empty_link_desc),
            color = WarpColors.TextMuted,
            fontSize = 13.sp,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(20.dp))
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Button(
                onClick = onOpenQr,
                colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.height(48.dp),
            ) {
                Icon(WarpIcons.QrScan, contentDescription = null, tint = WarpColors.OnAccent, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text(
                    text = warpString(R.string.empty_scan_qr),
                    color = WarpColors.OnAccent,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    softWrap = false,
                )
            }
            OutlinedButton(
                onClick = onOpenDock,
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.height(48.dp),
            ) {
                Text(warpString(R.string.empty_saved_pcs), maxLines = 1, softWrap = false)
            }
        }
    }
}
