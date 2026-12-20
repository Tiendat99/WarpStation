package com.warpstation.app.ui.pairing

import android.Manifest
import android.content.pm.PackageManager
import android.util.Size
import android.view.MotionEvent
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.FocusMeteringAction
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.AspectRatioStrategy
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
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
import androidx.compose.foundation.layout.BoxWithConstraints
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
import androidx.compose.ui.geometry.Size as ComposeSize
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.GlobalHistogramBinarizer
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import com.warpstation.app.data.AppLanguage
import com.warpstation.app.ui.components.WarpIcons
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.proto.tls.QrPairingPayload
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * High-reliability CameraX + ZXing QR Scanner (1280x720 analysis, TRY_HARDER + ALSO_INVERTED,
 * safe Y-stride copy, 90-degree fallback, tap-to-focus). 100% QR-Only with zero manual IP/PIN UI.
 */
@Composable
fun QrScannerSheet(
    language: AppLanguage = AppLanguage.VI,
    onScannedUri: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val isVi = language == AppLanguage.VI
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

    BackHandler(onBack = onDismiss)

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
                        val previewView = PreviewView(ctx).apply {
                            implementationMode = PreviewView.ImplementationMode.COMPATIBLE
                            scaleType = PreviewView.ScaleType.FILL_CENTER
                        }
                        val providerFuture = ProcessCameraProvider.getInstance(ctx)
                        providerFuture.addListener({
                            runCatching {
                                val provider = providerFuture.get()
                                val resSelector = ResolutionSelector.Builder()
                                    .setAspectRatioStrategy(AspectRatioStrategy.RATIO_16_9_FALLBACK_AUTO_STRATEGY)
                                    .setResolutionStrategy(
                                        ResolutionStrategy(
                                            Size(1280, 720),
                                            ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER,
                                        ),
                                    )
                                    .build()

                                val preview = Preview.Builder()
                                    .setResolutionSelector(resSelector)
                                    .build()
                                    .also { it.surfaceProvider = previewView.surfaceProvider }

                                val analyzer = ImageAnalysis.Builder()
                                    .setResolutionSelector(resSelector)
                                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                                    .build()
                                    .also { ia ->
                                        ia.setAnalyzer(
                                            analysisExecutor,
                                            ZxingQrAnalyzer { raw ->
                                                if (raw.trim().startsWith(QrPairingPayload.SCHEME_PREFIX)) {
                                                    if (consumed.compareAndSet(false, true)) {
                                                        previewView.post { onScannedUri(raw.trim()) }
                                                    }
                                                } else {
                                                    previewView.post {
                                                        scanError = if (isVi) {
                                                            "Không phải mã QR của WarpStation"
                                                        } else {
                                                            "Not a WarpStation QR code"
                                                        }
                                                    }
                                                }
                                            },
                                        )
                                    }
                                provider.unbindAll()
                                val camera = provider.bindToLifecycle(
                                    lifecycleOwner,
                                    CameraSelector.DEFAULT_BACK_CAMERA,
                                    preview,
                                    analyzer,
                                )
                                previewView.setOnTouchListener { v, ev ->
                                    if (ev.action == MotionEvent.ACTION_UP) {
                                        val point = previewView.meteringPointFactory.createPoint(ev.x, ev.y)
                                        val action = FocusMeteringAction.Builder(point).build()
                                        camera.cameraControl.startFocusAndMetering(action)
                                        v.performClick()
                                    }
                                    true
                                }
                            }.onFailure { err ->
                                scanError = if (isVi) {
                                    "Không mở được camera: ${err.message}"
                                } else {
                                    "Camera unavailable: ${err.message}"
                                }
                            }
                        }, ContextCompat.getMainExecutor(ctx))
                        previewView
                    },
                )

                BoxWithConstraints(
                    modifier = Modifier.fillMaxSize(),
                    contentAlignment = Alignment.Center,
                ) {
                    val reticleSize = (min(maxWidth, maxHeight) * 0.52f).coerceIn(148.dp, 240.dp)
                    SteamQrReticle(modifier = Modifier.size(reticleSize))
                }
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
                        text = if (isVi) "Cần quyền Camera để quét QR PC" else "Camera Access Needed",
                        color = WarpColors.TextPrimary,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.Bold,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = if (isVi) {
                            "Đưa camera vào mã QR trên WarpStation PC để kết nối ngay trong 1 giây."
                        } else {
                            "Point your camera at the QR code on Windows WarpStation to link instantly."
                        },
                        color = WarpColors.TextMuted,
                        fontSize = 13.sp,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(Modifier.height(18.dp))
                    Button(
                        onClick = { launcher.launch(Manifest.permission.CAMERA) },
                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                        shape = RoundedCornerShape(10.dp),
                    ) {
                        Text(
                            text = if (isVi) "Cấp quyền Camera" else "Enable Camera",
                            color = WarpColors.Background,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                }
            }

            // Top SteamOS HUD bar
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(WarpColors.Background.copy(alpha = 0.86f))
                    .statusBarsPadding()
                    .padding(horizontal = 18.dp, vertical = 12.dp)
                    .align(Alignment.TopCenter),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = Modifier.weight(1f),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(WarpIcons.QrScan, contentDescription = null, tint = WarpColors.Primary)
                    Column {
                        Text(
                            text = if (isVi) "Quét QR ghép nối PC" else "Scan PC QR Code",
                            color = WarpColors.TextPrimary,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(
                            text = scanError ?: if (isVi) {
                                "Đưa mã QR trên PC vào khung ngắm"
                            } else {
                                "Point at the QR code on your PC"
                            },
                            color = if (scanError != null) WarpColors.Warning else WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                    }
                }
                TextButton(onClick = onDismiss) {
                    Text(
                        text = if (isVi) "Đóng" else "Close",
                        color = WarpColors.TextPrimary,
                        maxLines = 1,
                        softWrap = false,
                    )
                }
            }

            // Bottom Space-GameBoy guidance dock (QR-Only, zero manual IP/PIN)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(WarpColors.Background.copy(alpha = 0.88f))
                    .navigationBarsPadding()
                    .padding(horizontal = 18.dp, vertical = 14.dp)
                    .align(Alignment.BottomCenter),
                horizontalArrangement = Arrangement.Center,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = if (isVi) {
                        "Mở WarpStation trên PC để hiện mã QR"
                    } else {
                        "Open WarpStation on PC to show its QR code"
                    },
                    color = WarpColors.TextSecondary,
                    fontSize = 12.sp,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

@Composable
private fun SteamQrReticle(modifier: Modifier = Modifier) {
    val transition = rememberInfiniteTransition(label = "scan_line")
    val sweep by transition.animateFloat(
        initialValue = 0.08f,
        targetValue = 0.92f,
        animationSpec = infiniteRepeatable(
            animation = tween(1500, easing = LinearEasing),
            repeatMode = RepeatMode.Reverse,
        ),
        label = "sweep",
    )

    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val corner = 32.dp.toPx()
        val stroke = 4.dp.toPx()

        drawRect(
            color = Color(0x180E141B),
            size = ComposeSize(w, h),
        )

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
            drawLine(color = WarpColors.Primary, start = a, end = b, strokeWidth = stroke, cap = StrokeCap.Round)
        }

        val y = h * sweep
        drawLine(
            color = WarpColors.Secondary.copy(alpha = 0.85f),
            start = Offset(14.dp.toPx(), y),
            end = Offset(w - 14.dp.toPx(), y),
            strokeWidth = 2.5.dp.toPx(),
            cap = StrokeCap.Round,
        )
    }
}

private class ZxingQrAnalyzer(
    private val onResult: (String) -> Unit,
) : ImageAnalysis.Analyzer {
    private val reader = QRCodeReader()
    private val hints = mapOf(
        DecodeHintType.TRY_HARDER to true,
        DecodeHintType.ALSO_INVERTED to true,
        DecodeHintType.CHARACTER_SET to "UTF-8",
    )
    private var frameCounter = 0

    override fun analyze(image: ImageProxy) {
        try {
            val plane = image.planes.firstOrNull() ?: return
            val w = image.width
            val h = image.height
            if (w <= 0 || h <= 0) return

            val compact = extractCompactYPlane(plane, w, h)
            val decoded = decodeBytes(compact, w, h)
                ?: if (frameCounter++ % 2 == 1) {
                    val rotated = rotate90Clockwise(compact, w, h)
                    decodeBytes(rotated, h, w)
                } else {
                    null
                }

            if (!decoded.isNullOrBlank()) {
                onResult(decoded)
            }
        } catch (_: Exception) {
            // No QR code found in this frame
        } finally {
            reader.reset()
            image.close()
        }
    }

    private fun decodeBytes(yData: ByteArray, width: Int, height: Int): String? {
        val src = PlanarYUVLuminanceSource(yData, width, height, 0, 0, width, height, false)
        return runCatching {
            reader.decode(BinaryBitmap(HybridBinarizer(src)), hints).text
        }.getOrNull() ?: runCatching {
            reader.reset()
            reader.decode(BinaryBitmap(GlobalHistogramBinarizer(src)), hints).text
        }.getOrNull()
    }

    private fun extractCompactYPlane(
        plane: ImageProxy.PlaneProxy,
        width: Int,
        height: Int,
    ): ByteArray {
        val buf = plane.buffer
        buf.rewind()
        val rowStride = plane.rowStride
        val pixelStride = plane.pixelStride
        val out = ByteArray(width * height)
        val remaining = buf.remaining()

        if (pixelStride == 1 && rowStride == width && remaining >= out.size) {
            buf.get(out)
            return out
        }

        val rowBuf = ByteArray(rowStride.coerceAtLeast(width))
        for (row in 0 until height) {
            val avail = buf.remaining()
            if (avail <= 0) break
            val toRead = if (row < height - 1) rowStride.coerceAtMost(avail) else width.coerceAtMost(avail)
            buf.get(rowBuf, 0, toRead)
            val dstOffset = row * width
            if (pixelStride == 1) {
                System.arraycopy(rowBuf, 0, out, dstOffset, width.coerceAtMost(toRead))
            } else {
                var col = 0
                var srcIdx = 0
                while (col < width && srcIdx < toRead) {
                    out[dstOffset + col] = rowBuf[srcIdx]
                    col++
                    srcIdx += pixelStride
                }
            }
        }
        return out
    }

    private fun rotate90Clockwise(src: ByteArray, width: Int, height: Int): ByteArray {
        val out = ByteArray(src.size)
        for (y in 0 until height) {
            val rowOff = y * width
            val dstCol = height - 1 - y
            for (x in 0 until width) {
                out[x * height + dstCol] = src[rowOff + x]
            }
        }
        return out
    }
}
