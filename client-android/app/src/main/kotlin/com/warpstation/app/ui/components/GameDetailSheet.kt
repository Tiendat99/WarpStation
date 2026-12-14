package com.warpstation.app.ui.components

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.ui.theme.OrbitalPill
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.proto.tls.GameCompatibilityBadge
import com.warpstation.proto.tls.GameEntry

@OptIn(ExperimentalMaterial3Api::class)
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
    val heroBmp = remember(heroBytes) {
        heroBytes?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }
    }
    val logoBmp = remember(logoBytes) {
        logoBytes?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = WarpColors.Surface,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp)
                .padding(bottom = 26.dp),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(170.dp)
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
                                colors = listOf(Color.Transparent, WarpColors.Surface.copy(alpha = 0.94f)),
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

            Spacer(Modifier.height(12.dp))
            Text(
                text = game.name,
                color = WarpColors.TextPrimary,
                fontSize = 18.sp,
                fontWeight = FontWeight.Bold,
            )
            Spacer(Modifier.height(6.dp))

            val (badgeLabel, badgeColor, badgeDesc) = when (game.compatibility) {
                GameCompatibilityBadge.ZeroDriverXInputReady -> Triple(
                    "XINPUT READY",
                    WarpColors.Success,
                    "Embedded Zero-Driver XInput shim supported with analog triggers & rumble.",
                )
                GameCompatibilityBadge.KbMouseOrDirectInput -> Triple(
                    "KB+M / DIRECTINPUT",
                    WarpColors.Primary,
                    "Uses keyboard/mouse or trackpad mapping cleanly.",
                )
                GameCompatibilityBadge.AntiCheatOrUwpWarning -> Triple(
                    "ANTI-CHEAT / UWP",
                    WarpColors.Warning,
                    "Kernel Anti-Cheat/UWP may block local DLL shims; KB+M or optional ViGEm recommended.",
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OrbitalPill(badgeLabel, badgeColor)
                OrbitalPill("${settings.fpsTier}Hz • ${settings.codec.name}", WarpColors.Primary)
                if (settings.focusEnabled) {
                    OrbitalPill("FOCUS", WarpColors.Success)
                }
            }
            Spacer(Modifier.height(6.dp))
            Text(text = badgeDesc, color = WarpColors.TextMuted, fontSize = 12.sp)

            Spacer(Modifier.height(16.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Button(
                    modifier = Modifier.weight(1f).height(46.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                    shape = RoundedCornerShape(12.dp),
                    onClick = {
                        onDismiss()
                        onPlay()
                    },
                ) {
                    Icon(WarpIcons.Play, contentDescription = null, tint = Color(0xFF031522), modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("WARP IN", color = Color(0xFF031522), fontWeight = FontWeight.ExtraBold)
                }
                OutlinedButton(
                    modifier = Modifier.height(46.dp),
                    shape = RoundedCornerShape(12.dp),
                    onClick = onOpenTune,
                ) {
                    Icon(WarpIcons.Tune, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("Tune")
                }
            }
        }
    }
}
