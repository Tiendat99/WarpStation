package com.warpstation.app.ui.pairing

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.warpstation.app.ui.components.WarpIcons
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.proto.tls.QrPairingPayload
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Pure offline CameraX + ZXing QR Scanner overlay with Space-Visor reticle.
 */
@Composable
fun QrScannerSheet(
    onScannedUri: (String) -> Unit,
    onFallbackManual: () -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var hasPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED,
        )
    }
    var scanError by remember { mutableStateOf<String?>(null) }
    val consumed = remember { AtomicBoolean(false) }

    val launcher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission(),
    ) { granted ->
        hasPermission = granted
    }

    LaunchedEffect(Unit) {
        if (!hasPermission) {
            launcher.launch(Manifest.permission.CAMERA)
        }
    }

    Surface(
        modifier = Modifier.fillMaxSize(),
        color = WarpColors.Background,
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            if (hasPermission) {
                val analysisExecutor = remember { Executors.newSingleThreadExecutor() }
                DisposableEffect(Unit) {
                    onDispose { analysisExecutor.shutdown() }
                }

                AndroidView(
                    modifier = Modifier.fillMaxSize(),
                    factory = { ctx ->
                        val previewView = PreviewView(ctx)
                        val providerFuture = ProcessCameraProvider.getInstance(ctx)
                        providerFuture.addListener({
                            runCatching {
                                val provider = providerFuture.get()
                                val preview = Preview.Builder().build().also {
                                    it.surfaceProvider = previewView.surfaceProvider
                                }
                                val analyzer = ImageAnalysis.Builder()
                                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                                    .build()
                                    .also { ia ->
                                        ia.setAnalyzer(
                                            analysisExecutor,
                                            ZxingQrAnalyzer { raw ->
                                                if (raw.startsWith(QrPairingPayload.SCHEME_PREFIX)) {
                                                    if (consumed.compareAndSet(false, true)) {
                                                        previewView.post { onScannedUri(raw) }
                                                    }
                                                } else {
                                                    previewView.post {
                                                        scanError = "Not a WarpStation QR code"
                                                    }
                                                }
                                            },
                                        )
                                    }
                                provider.unbindAll()
                                provider.bindToLifecycle(
                                    lifecycleOwner,
                                    CameraSelector.DEFAULT_BACK_CAMERA,
                                    preview,
                                    analyzer,
                                )
                            }.onFailure { err ->
                                scanError = "Camera unavailable: ${err.message}"
                            }
                        }, ContextCompat.getMainExecutor(ctx))
                        previewView
                    },
                )

                SpaceVisorReticle(modifier = Modifier.align(Alignment.Center))
            } else {
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(28.dp),
                    verticalArrangement = Arrangement.Center,
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Icon(
                        imageVector = WarpIcons.QrScan,
                        contentDescription = null,
                        tint = WarpColors.Primary,
                        modifier = Modifier.size(56.dp),
                    )
                    Spacer(Modifier.height(14.dp))
                    Text(
                        text = "Camera Access Needed for Instant QR Link",
                        color = WarpColors.TextPrimary,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.Bold,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = "Point your handheld or phone at the QR code on Windows WarpStation to pair in under a second.",
                        color = WarpColors.TextMuted,
                        fontSize = 13.sp,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(Modifier.height(18.dp))
                    Button(
                        onClick = { launcher.launch(Manifest.permission.CAMERA) },
                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                    ) {
                        Text("Enable Camera", color = Color(0xFF031522), fontWeight = FontWeight.Bold)
                    }
                }
            }

            // Top HUD bar
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Color(0xCC07090F))
                    .statusBarsPadding()
                    .padding(horizontal = 16.dp, vertical = 12.dp)
                    .align(Alignment.TopCenter),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(WarpIcons.QrScan, contentDescription = null, tint = WarpColors.Primary)
                    Column {
                        Text(
                            text = "ORBITAL QR LINK",
                            color = WarpColors.Primary,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(
                            text = scanError ?: "Align the Windows Host QR inside the visor",
                            color = if (scanError != null) WarpColors.Warning else WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                    }
                }
                TextButton(onClick = onDismiss) {
                    Text("Close", color = WarpColors.TextPrimary)
                }
            }

            // Bottom action dock
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Color(0xCC07090F))
                    .navigationBarsPadding()
                    .padding(horizontal = 20.dp, vertical = 12.dp)
                    .align(Alignment.BottomCenter),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "No IP typing • TLS 1.3 Pinning",
                    color = WarpColors.Success,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Medium,
                )
                OutlinedButton(
                    onClick = onFallbackManual,
                    shape = RoundedCornerShape(10.dp),
                ) {
                    Text("Enter PIN / IP Manually", fontSize = 12.sp)
                }
            }
        }
    }
}

@Composable
private fun SpaceVisorReticle(modifier: Modifier = Modifier) {
    val transition = rememberInfiniteTransition(label = "scan_line")
    val sweep by transition.animateFloat(
        initialValue = 0.08f,
        targetValue = 0.92f,
        animationSpec = infiniteRepeatable(
            animation = tween(1600, easing = LinearEasing),
            repeatMode = RepeatMode.Reverse,
        ),
        label = "sweep",
    )

    Canvas(modifier = modifier.size(240.dp)) {
        val w = size.width
        val h = size.height
        val corner = 34.dp.toPx()
        val stroke = 4.dp.toPx()

        drawRect(
            color = Color(0x2207090F),
            size = Size(w, h),
        )

        val cyan = Color(0xFF38BDF8)
        val mint = Color(0xFF34D399)

        // Four corner brackets
        val corners = listOf(
            Offset(0f, corner) to Offset(0f, 0f),
            Offset(0f, 0f) to Offset(corner, 0f),
            Offset(w - corner, 0f) to Offset(w, 0f),
            Offset(w, 0f) to Offset(w, corner),
            Offset(w, h - corner) to Offset(w, h),
            Offset(w, h) to Offset(w - corner, h),
            Offset(corner, h) to Offset(0f, h),
            Offset(0f, h) to Offset(0f, h - corner),
        )
        for ((a, b) in corners) {
            drawLine(color = cyan, start = a, end = b, strokeWidth = stroke, cap = StrokeCap.Round)
        }

        // Animated phosphor scan beam
        val y = h * sweep
        drawLine(
            color = mint.copy(alpha = 0.85f),
            start = Offset(12.dp.toPx(), y),
            end = Offset(w - 12.dp.toPx(), y),
            strokeWidth = 2.5.dp.toPx(),
            cap = StrokeCap.Round,
        )
    }
}

private class ZxingQrAnalyzer(
    private val onResult: (String) -> Unit,
) : ImageAnalysis.Analyzer {
    private val reader = MultiFormatReader().apply {
        setHints(mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE)))
    }

    override fun analyze(image: ImageProxy) {
        try {
            val plane = image.planes.firstOrNull() ?: return
            val buf = plane.buffer
            val bytes = ByteArray(buf.remaining())
            buf.get(bytes)

            val src = PlanarYUVLuminanceSource(
                bytes,
                plane.rowStride,
                image.height,
                0,
                0,
                image.width.coerceAtMost(plane.rowStride),
                image.height,
                false,
            )
            val bitmap = BinaryBitmap(HybridBinarizer(src))
            val result = reader.decodeWithState(bitmap)
            if (!result.text.isNullOrBlank()) {
                onResult(result.text)
            }
        } catch (_: Exception) {
            // No QR code in frame
        } finally {
            reader.reset()
            image.close()
        }
    }
}
