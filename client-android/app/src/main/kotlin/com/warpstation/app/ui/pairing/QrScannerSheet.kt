package com.warpstation.app.ui.pairing

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import android.util.Size
import android.view.MotionEvent
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.Camera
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
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size as ComposeSize
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.GlobalHistogramBinarizer
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import com.warpstation.app.R
import com.warpstation.app.ui.components.WarpIcons
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.proto.tls.QrPairingPayload
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.delay

/**
 * High-reliability CameraX + ZXing QR Scanner (1280x720 analysis, TRY_HARDER + ALSO_INVERTED,
 * reusable Y-stride buffers, 90-degree fallback, vignette, flashlight toggle, tap-to-focus).
 */
@Composable
fun QrScannerSheet(
    onScannedUri: (String) -> Unit,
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
    var permanentlyDenied by remember { mutableStateOf(false) }
    var scanError by remember { mutableStateOf<String?>(null) }
    var torchOn by remember { mutableStateOf(false) }
    var activeCamera by remember { mutableStateOf<Camera?>(null) }
    val consumed = remember { AtomicBoolean(false) }
    val disposed = remember { AtomicBoolean(false) }

    val notWarpMsg = warpString(R.string.qr_not_warpstation)
    val camUnavailMsg = warpString(R.string.qr_camera_unavailable)

    // Auto-clear transient scan error after 2.5s
    LaunchedEffect(scanError) {
        if (scanError != null) {
            delay(2500L)
            scanError = null
        }
    }

    val launcher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission(),
    ) { granted ->
        hasPermission = granted
        if (!granted) {
            val activity = context as? Activity
            if (activity != null && !ActivityCompat.shouldShowRequestPermissionRationale(activity, Manifest.permission.CAMERA)) {
                permanentlyDenied = true
            }
        }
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
                var cameraProviderRef by remember { mutableStateOf<ProcessCameraProvider?>(null) }

                DisposableEffect(Unit) {
                    onDispose {
                        disposed.set(true)
                        runCatching { cameraProviderRef?.unbindAll() }
                        analysisExecutor.shutdown()
                    }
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
                            if (disposed.get()) return@addListener
                            runCatching {
                                val provider = providerFuture.get()
                                if (disposed.get()) return@addListener
                                cameraProviderRef = provider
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
                                                if (disposed.get()) return@ZxingQrAnalyzer
                                                val trimmed = raw.trim()
                                                if (trimmed.startsWith("${QrPairingPayload.SCHEME_PREFIX}?")) {
                                                    if (consumed.compareAndSet(false, true)) {
                                                        previewView.post { onScannedUri(trimmed) }
                                                    }
                                                } else {
                                                    previewView.post { scanError = notWarpMsg }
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
                                activeCamera = camera
                                previewView.setOnTouchListener { v, ev ->
                                    if (ev.action == MotionEvent.ACTION_UP) {
                                        val point = previewView.meteringPointFactory.createPoint(ev.x, ev.y)
                                        val action = FocusMeteringAction.Builder(point).build()
                                        runCatching { camera.cameraControl.startFocusAndMetering(action) }
                                        v.performClick()
                                    }
                                    true
                                }
                            }.onFailure {
                                if (!disposed.get()) {
                                    scanError = camUnavailMsg
                                }
                            }
                        }, ContextCompat.getMainExecutor(ctx))
                        previewView
                    },
                )

                // Dark vignette with clear reticle cutout + animated scan beam
                BoxWithConstraints(
                    modifier = Modifier.fillMaxSize(),
                    contentAlignment = Alignment.Center,
                ) {
                    val reticleSize = (min(maxWidth, maxHeight) * 0.56f).coerceIn(160.dp, 260.dp)
                    SteamQrReticleOverlay(
                        reticleSizePxProvider = null,
                        modifier = Modifier.fillMaxSize(),
                        reticleDp = reticleSize,
                    )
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
                        text = warpString(R.string.qr_perm_title),
                        color = WarpColors.TextPrimary,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.Bold,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = if (permanentlyDenied) {
                            warpString(R.string.qr_perm_denied_desc)
                        } else {
                            warpString(R.string.qr_perm_desc)
                        },
                        color = WarpColors.TextMuted,
                        fontSize = 13.sp,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(Modifier.height(18.dp))
                    Button(
                        onClick = {
                            if (permanentlyDenied) {
                                val intent = Intent(
                                    Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                                    Uri.fromParts("package", context.packageName, null),
                                ).apply { addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) }
                                runCatching { context.startActivity(intent) }
                            } else {
                                launcher.launch(Manifest.permission.CAMERA)
                            }
                        },
                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                        shape = RoundedCornerShape(10.dp),
                        modifier = Modifier.height(48.dp),
                    ) {
                        Text(
                            text = if (permanentlyDenied) {
                                warpString(R.string.qr_open_settings)
                            } else {
                                warpString(R.string.qr_enable_camera)
                            },
                            color = WarpColors.Background,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                }
            }

            // Top HUD bar with flashlight toggle & close
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(WarpColors.Background.copy(alpha = 0.86f))
                    .statusBarsPadding()
                    .padding(horizontal = 16.dp, vertical = 10.dp)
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
                            text = warpString(R.string.qr_title),
                            color = WarpColors.TextPrimary,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(
                            text = scanError ?: warpString(R.string.qr_hint),
                            color = if (scanError != null) WarpColors.Warning else WarpColors.TextMuted,
                            fontSize = 12.sp,
                        )
                    }
                }
                if (hasPermission && activeCamera?.cameraInfo?.hasFlashUnit() == true) {
                    IconButton(
                        onClick = {
                            val next = !torchOn
                            torchOn = next
                            runCatching { activeCamera?.cameraControl?.enableTorch(next) }
                        },
                    ) {
                        Icon(
                            imageVector = WarpIcons.Flash,
                            contentDescription = warpString(R.string.cd_flash),
                            tint = if (torchOn) WarpColors.Warning else WarpColors.TextSecondary,
                        )
                    }
                }
                TextButton(onClick = onDismiss) {
                    Text(
                        text = warpString(R.string.action_close),
                        color = WarpColors.TextPrimary,
                        maxLines = 1,
                        softWrap = false,
                    )
                }
            }

            // Bottom subtle instruction dock (only distinct guidance, no duplicate text)
            if (hasPermission) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(WarpColors.Background.copy(alpha = 0.82f))
                        .navigationBarsPadding()
                        .padding(horizontal = 18.dp, vertical = 12.dp)
                        .align(Alignment.BottomCenter),
                    horizontalArrangement = Arrangement.Center,
                ) {
                    Text(
                        text = warpString(R.string.qr_bottom_hint),
                        color = WarpColors.TextSecondary,
                        fontSize = 12.sp,
                        textAlign = TextAlign.Center,
                    )
                }
            }
        }
    }
}

@Composable
private fun SteamQrReticleOverlay(
    @Suppress("UNUSED_PARAMETER") reticleSizePxProvider: (() -> Float)?,
    reticleDp: androidx.compose.ui.unit.Dp,
    modifier: Modifier = Modifier,
) {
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

    Canvas(
        modifier = modifier.graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen },
    ) {
        val boxSize = reticleDp.toPx()
        val left = (size.width - boxSize) / 2f
        val top = (size.height - boxSize) / 2f
        val right = left + boxSize
        val bottom = top + boxSize
        val corner = 30.dp.toPx()
        val stroke = 4.dp.toPx()

        // Dark vignette outside reticle
        drawRect(color = Color(0x9907090F))
        drawRoundRect(
            color = Color.Transparent,
            topLeft = Offset(left, top),
            size = ComposeSize(boxSize, boxSize),
            cornerRadius = CornerRadius(14.dp.toPx()),
            blendMode = BlendMode.Clear,
        )

        val corners = listOf(
            Offset(left, top + corner) to Offset(left, top),
            Offset(left, top) to Offset(left + corner, top),
            Offset(right - corner, top) to Offset(right, top),
            Offset(right, top) to Offset(right, top + corner),
            Offset(right, bottom - corner) to Offset(right, bottom),
            Offset(right, bottom) to Offset(right - corner, bottom),
            Offset(left + corner, bottom) to Offset(left, bottom),
            Offset(left, bottom) to Offset(left, bottom - corner),
        )
        for ((a, b) in corners) {
            drawLine(color = WarpColors.Primary, start = a, end = b, strokeWidth = stroke, cap = StrokeCap.Round)
        }

        val y = top + boxSize * sweep
        drawLine(
            color = WarpColors.Secondary.copy(alpha = 0.85f),
            start = Offset(left + 14.dp.toPx(), y),
            end = Offset(right - 14.dp.toPx(), y),
            strokeWidth = 2.5.dp.toPx(),
            cap = StrokeCap.Round,
        )
    }
}

internal class ZxingQrAnalyzer(
    private val onResult: (String) -> Unit,
) : ImageAnalysis.Analyzer {
    private val reader = QRCodeReader()
    private val hints = mapOf(
        DecodeHintType.TRY_HARDER to true,
        DecodeHintType.ALSO_INVERTED to true,
        DecodeHintType.CHARACTER_SET to "UTF-8",
    )
    private var frameCounter = 0
    private var yBuffer = ByteArray(0)
    private var rotBuffer = ByteArray(0)
    private var rowBuffer = ByteArray(0)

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
        val needed = width * height
        if (yBuffer.size != needed) yBuffer = ByteArray(needed)
        val out = yBuffer
        val remaining = buf.remaining()

        if (pixelStride == 1 && rowStride == width && remaining >= needed) {
            buf.get(out, 0, needed)
            return out
        }

        val minRowSize = maxOf(rowStride, width * pixelStride)
        if (rowBuffer.size < minRowSize) rowBuffer = ByteArray(minRowSize)
        val rowBuf = rowBuffer
        for (row in 0 until height) {
            val avail = buf.remaining()
            if (avail <= 0) break
            // Account for pixelStride on the last row too (avoid truncating semi-planar UV-interleaved Y buffers)
            val logicalRowBytes = if (row < height - 1) rowStride else maxOf(width, (width - 1) * pixelStride + 1)
            val toRead = logicalRowBytes.coerceAtMost(avail).coerceAtMost(rowBuf.size)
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
        val needed = width * height
        if (rotBuffer.size != needed) rotBuffer = ByteArray(needed)
        val out = rotBuffer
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
