package com.warpstation.app.ui.components

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.R
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.app.ui.theme.OrbitalPill
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.rememberAsyncArtwork
import com.warpstation.proto.tls.GameCompatibilityBadge
import com.warpstation.proto.tls.GameEntry

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun GameDetailSheet(
    game: GameEntry,
    heroBytes: ByteArray?,
    logoBytes: ByteArray?,
    settings: ClientSettings,
    onPlay: () -> Unit,
    onOpenTune: () -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val heroBmp = rememberAsyncArtwork("detail_hero_${game.gameId}_${heroBytes?.size}", heroBytes)
    val logoBmp = rememberAsyncArtwork("detail_logo_${game.gameId}_${logoBytes?.size}", logoBytes)

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = WarpColors.Surface,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .displayCutoutPadding()
                .navigationBarsPadding()
                .padding(horizontal = 20.dp)
                .padding(bottom = 26.dp),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(176.dp)
                    .clip(RoundedCornerShape(14.dp))
                    .background(WarpColors.SurfaceVariant),
            ) {
                if (heroBmp != null) {
                    Image(
                        bitmap = heroBmp,
                        contentDescription = game.name,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(
                            Brush.verticalGradient(
                                colors = listOf(Color.Transparent, WarpColors.Surface.copy(alpha = 0.95f)),
                            ),
                        ),
                )
                Box(
                    modifier = Modifier
                        .align(Alignment.BottomStart)
                        .padding(14.dp),
                ) {
                    if (logoBmp != null) {
                        Image(
                            bitmap = logoBmp,
                            contentDescription = game.name,
                            contentScale = ContentScale.Fit,
                            modifier = Modifier.height(54.dp),
                        )
                    } else {
                        Text(
                            text = game.name,
                            color = WarpColors.TextPrimary,
                            fontSize = 22.sp,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                }
            }

            Spacer(Modifier.height(14.dp))
            Text(
                text = game.name,
                color = WarpColors.TextPrimary,
                fontSize = 20.sp,
                fontWeight = FontWeight.Bold,
            )
            Spacer(Modifier.height(8.dp))

            val (badgeLabel, badgeColor) = when (game.compatibility) {
                GameCompatibilityBadge.ZeroDriverXInputReady ->
                    warpString(R.string.compat_controller) to WarpColors.Success
                GameCompatibilityBadge.KbMouseOrDirectInput ->
                    warpString(R.string.compat_kb_mouse) to WarpColors.Secondary
                GameCompatibilityBadge.AntiCheatOrUwpWarning ->
                    warpString(R.string.compat_notice) to WarpColors.Warning
            }
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                OrbitalPill(badgeLabel, badgeColor)
                OrbitalPill("${settings.fpsTier} FPS", WarpColors.Secondary)
            }

            if (game.compatibility == GameCompatibilityBadge.AntiCheatOrUwpWarning) {
                Spacer(Modifier.height(10.dp))
                Text(
                    text = warpString(R.string.compat_notice_desc),
                    color = WarpColors.TextMuted,
                    fontSize = 12.sp,
                )
            }

            Spacer(Modifier.height(18.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Button(
                    modifier = Modifier
                        .weight(1f)
                        .height(48.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                    shape = RoundedCornerShape(10.dp),
                    onClick = {
                        onDismiss()
                        onPlay()
                    },
                ) {
                    Icon(WarpIcons.Play, contentDescription = null, tint = WarpColors.Background, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(
                        text = warpString(R.string.home_play_now),
                        color = WarpColors.Background,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        softWrap = false,
                    )
                }
                OutlinedButton(
                    modifier = Modifier.height(48.dp),
                    shape = RoundedCornerShape(10.dp),
                    onClick = onOpenTune,
                ) {
                    Icon(WarpIcons.Tune, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(warpString(R.string.btn_quality), maxLines = 1, softWrap = false)
                }
            }
        }
    }
}
