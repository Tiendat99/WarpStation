package com.warpstation.app.stream

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
import android.os.Bundle
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.WindowManager
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.warpstation.app.data.AppLanguage
import com.warpstation.app.data.ClientPrefsStore
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.DisplayFramingMode
import com.warpstation.app.display.DisplayProfileProbe
import com.warpstation.app.display.StreamPowerAndWifiGuard
import com.warpstation.app.stream.quickmenu.InStreamQuickMenuOverlay
import com.warpstation.app.stream.quickmenu.VirtualGamepadOverlay
import com.warpstation.app.stream.quickmenu.dispatchShortcutToHost
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.WarpStationTheme
import com.warpstation.input.gamepad.GamepadInputMapper
import com.warpstation.input.gyro.GyroAimController
import com.warpstation.input.haptics.HapticsController
import com.warpstation.input.touch.TouchInputMode
import com.warpstation.input.touch.TouchTrackpadHandler
import com.warpstation.media.audio.LowLatencyAudioPlayer
import com.warpstation.media.session.LiveStreamStats
import com.warpstation.media.session.MediaStreamClient
import com.warpstation.media.video.LowLatencyVideoDecoder
import com.warpstation.proto.HexCodec
import com.warpstation.proto.ProtoConstants
import com.warpstation.proto.tls.ControlMessage
import com.warpstation.proto.tls.FocusModeConfig
import com.warpstation.proto.tls.HdrMode
import com.warpstation.proto.tls.HostTlsClient
import com.warpstation.proto.tls.SafeInsets
import com.warpstation.proto.udp.InputEventKind
import com.warpstation.proto.udp.PointerUpdate
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/**
 * Fullscreen low-latency `SurfaceView` streaming activity (`PLAN.md §5.2 & §7 Phase 5`):
 * - `MediaCodec` (`KEY_LOW_LATENCY`, 2-mode frame pacing, `500ms` stall fallback)
 * - `AudioTrack` (`PERFORMANCE_MODE_LOW_LATENCY`)
 * - Unbuffered `GamepadInputMapper`, `HapticsController`, `GyroAimController` (ADS L2 / Always),
 *   `TouchTrackpadHandler`, `VirtualGamepadOverlay`, and `InStreamQuickMenuOverlay` (`L1+R1+Start+Back` / Back).
 */
class StreamActivity : ComponentActivity(), SurfaceHolder.Callback {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val shuttingDown = AtomicBoolean(false)

    private lateinit var prefsStore: ClientPrefsStore
    private lateinit var surfaceView: SurfaceView
    private lateinit var powerWifiGuard: StreamPowerAndWifiGuard
    private lateinit var gamepadMapper: GamepadInputMapper
    private lateinit var hapticsController: HapticsController
    private lateinit var gyroController: GyroAimController
    private lateinit var trackpadHandler: TouchTrackpadHandler

    private var tlsClient: HostTlsClient? = null
    private var mediaClient: MediaStreamClient? = null
    private var videoDecoder: LowLatencyVideoDecoder? = null
    private var audioPlayer: LowLatencyAudioPlayer? = null

    private var activeSessionId: Long = 0L
    private var streamWidth: Int = 1920
    private var streamHeight: Int = 1080
    private var lastSafeInsets = SafeInsets()

    private var settingsState by mutableStateOf(ClientSettings())
    private var focusActiveState by mutableStateOf(false)
    private var uacActiveState by mutableStateOf(false)
    private var hostEncodeMsState by mutableStateOf(0f)
    private var negotiatedSummary by mutableStateOf("Connecting…")
    private var showQuickMenu by mutableStateOf(false)
    private var reconnectingState by mutableStateOf(false)
    private var lastRemoteClipboardText: String? = null
    private val liveStats = MutableStateFlow(LiveStreamStats())
    private val pointerOverlayState = MutableStateFlow<PointerUpdate?>(null)

    @SuppressLint("ClickableViewAccessibility")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        prefsStore = ClientPrefsStore(this)
        settingsState = prefsStore.loadSettings()
        powerWifiGuard = StreamPowerAndWifiGuard(this)
        hapticsController = HapticsController(this).apply { enabled = settingsState.hapticsEnabled }

        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        WindowInsetsControllerCompat(window, window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }

        gamepadMapper = GamepadInputMapper(
            faceLayout = settingsState.faceButtonLayout,
            onQuickMenuChord = { runOnUiThread { showQuickMenu = !showQuickMenu } },
            onStateChanged = { gpState ->
                mediaClient?.sendInputEvent(InputEventKind.Gamepad(gpState))
            },
        )

        gyroController = GyroAimController(
            context = this,
            mode = settingsState.gyroMode,
            sensitivity = settingsState.gyroSensitivity,
            isAdsHeld = { gamepadMapper.isLeftTriggerHeld() },
            onGyroAim = { gyroEv -> mediaClient?.sendInputEvent(gyroEv) },
        )

        trackpadHandler = TouchTrackpadHandler { touchEv ->
            mediaClient?.sendInputEvent(touchEv)
        }

        val container = FrameLayout(this).apply {
            setBackgroundColor(AndroidColor.BLACK)
        }
        surfaceView = SurfaceView(this).apply {
            holder.addCallback(this@StreamActivity)
            isFocusable = true
            isFocusableInTouchMode = true
            gamepadMapper.attachUnbufferedDispatch(this)
            setOnTouchListener { _, ev ->
                if (settingsState.touchMode == TouchInputMode.TRACKPAD && !showQuickMenu) {
                    trackpadHandler.onTouchEvent(ev)
                } else {
                    false
                }
            }
        }
        container.addView(
            surfaceView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT,
                Gravity.CENTER,
            ),
        )

        val gameName = intent.getStringExtra(EXTRA_GAME_NAME) ?: "WarpStation"
        val hudCompose = ComposeView(this).apply {
            setContent {
                WarpStationTheme {
                    val isVi = settingsState.language == AppLanguage.VI
                    val density = LocalDensity.current
                    val stats by liveStats.collectAsState()
                    val pointer by pointerOverlayState.collectAsState()
                    var cachedCursorShapeId by remember { mutableStateOf(-1L) }
                    var cachedCursorBitmap by remember { mutableStateOf<ImageBitmap?>(null) }
                    pointer?.let { ptr ->
                        if (ptr.shapeId != cachedCursorShapeId && ptr.bgraPixels.isNotEmpty() && ptr.width > 0 && ptr.height > 0) {
                            cachedCursorShapeId = ptr.shapeId
                            cachedCursorBitmap = bgraToImageBitmap(ptr.width, ptr.height, ptr.bgraPixels)
                        }
                    }

                    Box(modifier = Modifier.fillMaxSize()) {
                        // Decoupled zero-lag Hardware Cursor Overlay
                        pointer?.let { ptr ->
                            val bmp = cachedCursorBitmap
                            if (ptr.visible && bmp != null && streamWidth > 0 && streamHeight > 0) {
                                val viewW = surfaceView.width.takeIf { it > 0 } ?: streamWidth
                                val viewH = surfaceView.height.takeIf { it > 0 } ?: streamHeight
                                val leftOff = surfaceView.left
                                val topOff = surfaceView.top
                                val px = leftOff + (ptr.x.toFloat() / streamWidth * viewW).roundToInt() - ptr.hotspotX
                                val py = topOff + (ptr.y.toFloat() / streamHeight * viewH).roundToInt() - ptr.hotspotY
                                val wDp = with(density) { ptr.width.toDp() }.coerceAtMost(42.dp)
                                val hDp = with(density) { ptr.height.toDp() }.coerceAtMost(42.dp)
                                Image(
                                    bitmap = bmp,
                                    contentDescription = null,
                                    modifier = Modifier
                                        .offset { IntOffset(px, py) }
                                        .size(wDp, hDp),
                                )
                            }
                        }

                        if (settingsState.touchMode == TouchInputMode.VIRTUAL_PAD && !showQuickMenu) {
                            VirtualGamepadOverlay(
                                opacity = settingsState.virtualPadOpacity,
                                scale = settingsState.virtualPadScale,
                                onVirtualGamepad = { gp ->
                                    mediaClient?.sendInputEvent(InputEventKind.Gamepad(gp))
                                },
                                onShortcut = { act ->
                                    dispatchShortcutToHost(
                                        act,
                                        sendInput = { mediaClient?.sendInputEvent(it) },
                                        onRequestIdr = {
                                            scope.launch {
                                                runCatching { tlsClient?.requestIdr(activeSessionId, "pad_idr") }
                                            }
                                        },
                                    )
                                },
                            )
                        }

                        if (settingsState.showTelemetryPill) {
                            Row(
                                modifier = Modifier
                                    .align(Alignment.TopStart)
                                    .padding(12.dp)
                                    .background(Color(0xAA0B0E14), RoundedCornerShape(10.dp))
                                    .clickable { showQuickMenu = !showQuickMenu }
                                    .padding(horizontal = 12.dp, vertical = 6.dp),
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(gameName, color = WarpColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                                Text(
                                    text = "${stats.fps} FPS • ${"%.1f".format(stats.rxBitrateKbps / 1000f)} Mbps",
                                    color = WarpColors.TextMuted,
                                    fontSize = 11.sp,
                                )
                                if (uacActiveState) {
                                    Text(
                                        text = if (isVi) "Màn hình khóa" else "Lock Screen",
                                        color = WarpColors.Warning,
                                        fontWeight = FontWeight.Bold,
                                        fontSize = 11.sp,
                                    )
                                }
                            }
                        }

                        OutlinedButton(
                            modifier = Modifier
                                .align(Alignment.TopEnd)
                                .padding(12.dp),
                            onClick = { showQuickMenu = !showQuickMenu },
                        ) {
                            Text("Menu", fontSize = 11.sp)
                        }

                        if (reconnectingState) {
                            Box(
                                modifier = Modifier
                                    .fillMaxSize()
                                    .background(WarpColors.Background.copy(alpha = 0.84f)),
                                contentAlignment = Alignment.Center,
                            ) {
                                Column(
                                    modifier = Modifier
                                        .background(WarpColors.Surface, RoundedCornerShape(16.dp))
                                        .border(1.5.dp, WarpColors.Primary, RoundedCornerShape(16.dp))
                                        .padding(24.dp),
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                ) {
                                    Text(
                                        text = if (isVi) "ĐANG KẾT NỐI LẠI" else "RECONNECTING",
                                        color = WarpColors.Secondary,
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.Bold,
                                    )
                                    Spacer(Modifier.height(8.dp))
                                    Text(
                                        text = if (isVi) "Đang đưa bạn trở lại game..." else "Bringing you back into your game...",
                                        color = WarpColors.TextPrimary,
                                        fontSize = 16.sp,
                                        fontWeight = FontWeight.Bold,
                                    )
                                    Spacer(Modifier.height(14.dp))
                                    Button(
                                        colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Error),
                                        onClick = { finishCleanly("instant_resume_cancelled") },
                                    ) {
                                        Text(
                                            text = if (isVi) "Thoát" else "Leave",
                                            color = WarpColors.Background,
                                            fontWeight = FontWeight.Bold,
                                        )
                                    }
                                }
                            }
                        }

                        if (showQuickMenu) {
                            InStreamQuickMenuOverlay(
                                gameName = gameName,
                                focusActive = focusActiveState,
                                stats = stats,
                                settings = settingsState,
                                onUpdateSettings = { transform ->
                                    val next = transform(settingsState)
                                    settingsState = next
                                    prefsStore.saveSettings(next)
                                    applyRuntimeSettings(next)
                                },
                                onShortcut = { act ->
                                    dispatchShortcutToHost(
                                        act,
                                        sendInput = { mediaClient?.sendInputEvent(it) },
                                        onRequestIdr = {
                                            scope.launch {
                                                runCatching { tlsClient?.requestIdr(activeSessionId, "quick_menu") }
                                            }
                                        },
                                        onSyncClipboard = { pushLocalClipboardToHost() },
                                    )
                                },
                                onDisconnect = { quitGame ->
                                    finishCleanly(if (quitGame) "quit_game" else "user_disconnect")
                                },
                                onDismiss = { showQuickMenu = false },
                            )
                        }
                    }
                }
            }
        }
        container.addView(
            hudCompose,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT,
            ),
        )
        setContentView(container)
        gyroController.start()
    }

    private fun applyRuntimeSettings(next: ClientSettings) {
        gamepadMapper.faceLayout = next.faceButtonLayout
        hapticsController.enabled = next.hapticsEnabled
        gyroController.mode = next.gyroMode
        gyroController.sensitivity = next.gyroSensitivity
        videoDecoder?.pacingMode = next.pacingMode
        runOnUiThread {
            applyDisplayFramingLayout(next.framingMode, next.avoidCameraCutout, lastSafeInsets)
        }
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        startSessionOnSurface(holder)
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        runOnUiThread {
            applyDisplayFramingLayout(settingsState.framingMode, settingsState.avoidCameraCutout, lastSafeInsets)
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        finishCleanly("surface_destroyed")
    }

    private fun startSessionOnSurface(holder: SurfaceHolder) {
        val settings = settingsState
        val clientUuid = prefsStore.getOrCreateClientUuid()
        val hostAddr = intent.getStringExtra(EXTRA_HOST_ADDRESS).orEmpty()
        val controlPort = intent.getIntExtra(EXTRA_CONTROL_PORT, ProtoConstants.DEFAULT_CONTROL_PORT)
        val certFp = intent.getStringExtra(EXTRA_CERT_FP)
        val gameId = intent.getStringExtra(EXTRA_GAME_ID) ?: "desktop"

        if (hostAddr.isBlank()) {
            negotiatedSummary = if (settings.language == AppLanguage.VI) "Chưa kết nối PC" else "No PC linked"
            return
        }

        val displayProfile = DisplayProfileProbe.inspectProfile(
            activity = this,
            clientUuid = clientUuid,
            renderScalePreset = settings.renderScalePreset,
            preferredFps = settings.fpsTier,
        )
        lastSafeInsets = displayProfile.safeInsets

        scope.launch {
            runCatching {
                val tls = HostTlsClient.connect(hostAddr, controlPort, expectedFingerprintHex = certFp)
                tlsClient = tls
                tls.hello(clientUuid, android.os.Build.MODEL)

                val hdrMode = if (displayProfile.hdrCapabilities.hdr10) HdrMode.Hdr10 else HdrMode.Sdr8Bit
                val ack = tls.startSession(
                    ControlMessage.StartSession(
                        gameId = gameId,
                        displayProfile = displayProfile,
                        focusMode = FocusModeConfig(
                            enabled = settings.focusEnabled,
                            disablePhysicalMonitors = settings.disablePhysicalMonitors,
                            audioFirstIsolation = settings.audioFirstIsolation,
                            fpsTier = settings.fpsTier,
                        ),
                        bitrateKbps = settings.bitrateKbps,
                        codec = settings.codec,
                        hdrMode = hdrMode,
                        perfPreset = settings.perfPreset,
                        controllerMode = settings.controllerMode,
                    ),
                )
                tls to ack
            }.onSuccess { (tls, ack) ->
                activeSessionId = ack.sessionId
                streamWidth = ack.negotiatedWidth
                streamHeight = ack.negotiatedHeight
                focusActiveState = ack.focusActive
                negotiatedSummary = "${ack.negotiatedFps} FPS"

                runOnUiThread {
                    applyDisplayFramingLayout(settings.framingMode, settings.avoidCameraCutout, displayProfile.safeInsets)
                    DisplayProfileProbe.lockRefreshRate(this@StreamActivity, holder.surface, ack.negotiatedFps)
                    powerWifiGuard.acquire()
                }

                val dec = LowLatencyVideoDecoder(
                    surface = holder.surface,
                    width = ack.negotiatedWidth,
                    height = ack.negotiatedHeight,
                    targetFps = ack.negotiatedFps,
                    initialCodec = ack.codec,
                    hdr10 = ack.hdrMode == HdrMode.Hdr10,
                    pacingMode = settings.pacingMode,
                    onRequestIdr = {
                        scope.launch { runCatching { tlsClient?.requestIdr(activeSessionId, "decoder_idr") } }
                    },
                )
                videoDecoder = dec
                val aud = LowLatencyAudioPlayer()
                audioPlayer = aud
                val keyBytes = HexCodec.decode(ack.aeadSessionKeyHex)
                val mc = MediaStreamClient(
                    hostAddress = hostAddr,
                    udpPort = ack.udpPort,
                    sessionId = ack.sessionId,
                    aeadKey = keyBytes,
                    videoDecoder = dec,
                    audioPlayer = aud,
                )
                mediaClient = mc
                scope.launch {
                    mc.stats.collect { liveStats.value = it }
                }
                scope.launch {
                    mc.pointerState.collect { pointerOverlayState.value = it }
                }
                // Listen for Host -> Client TLS control messages (`RumbleEvent`, `HostTelemetry`, `StopSession`).
                scope.launch {
                    listenControlEvents(tls, hostAddr, controlPort, certFp, clientUuid)
                }
            }.onFailure {
                negotiatedSummary = if (settings.language == AppLanguage.VI) "Không kết nối được PC" else "Could not connect to PC"
            }
        }
    }

    private suspend fun listenControlEvents(
        initialTls: HostTlsClient,
        hostAddr: String,
        controlPort: Int,
        certFp: String?,
        clientUuid: String,
    ) {
        var tls = initialTls
        while (!shuttingDown.get() && scope.isActive) {
            tls.setReadTimeout(250)
            var explicitStop = false
            while (!shuttingDown.get() && scope.isActive) {
                val msg = try {
                    tls.readControl()
                } catch (_: java.net.SocketTimeoutException) {
                    continue
                } catch (_: Exception) {
                    break
                }

                when (msg) {
                    is ControlMessage.RumbleEvent -> {
                        hapticsController.applyRumble(
                            lowFreqMotor = msg.lowFreqMotor,
                            highFreqMotor = msg.highFreqMotor,
                            activeDeviceIds = gamepadMapper.activeDeviceIds(),
                        )
                    }
                    is ControlMessage.HostTelemetry -> {
                        focusActiveState = msg.focusActive
                        uacActiveState = msg.uacSecureDesktop
                        hostEncodeMsState = msg.encodeTimeUs / 1000f
                    }
                    is ControlMessage.ClipboardSync -> {
                        if (msg.text.isNotEmpty() && msg.text != lastRemoteClipboardText) {
                            lastRemoteClipboardText = msg.text
                            runOnUiThread {
                                val cm = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                                cm?.setPrimaryClip(ClipData.newPlainText("WarpStation", msg.text))
                            }
                        }
                    }
                    is ControlMessage.StopSession -> {
                        explicitStop = true
                        finishCleanly("host_stopped: ${msg.reason}")
                        break
                    }
                    else -> Unit
                }
            }

            if (explicitStop || shuttingDown.get() || !scope.isActive) break

            // Seamless 15-second Instant Resume loop without dropping StreamActivity or flashing PC monitors
            reconnectingState = true
            negotiatedSummary = if (settingsState.language == AppLanguage.VI) "Đang kết nối lại..." else "Reconnecting..."
            runCatching { tls.close() }
            var resumedTls: HostTlsClient? = null
            val deadline = System.currentTimeMillis() + 15_000L
            while (!shuttingDown.get() && scope.isActive && System.currentTimeMillis() < deadline) {
                val candidate = runCatching {
                    val c = HostTlsClient.connect(hostAddr, controlPort, expectedFingerprintHex = certFp, connectTimeoutMs = 1500)
                    c.hello(clientUuid, android.os.Build.MODEL)
                    val avail = c.sessionResumeCheck(clientUuid)
                    if (avail != null) {
                        c.requestIdr(activeSessionId, "instant_resume")
                        c
                    } else {
                        c.close()
                        null
                    }
                }.getOrNull()
                if (candidate != null) {
                    resumedTls = candidate
                    break
                }
                delay(1000)
            }

            if (resumedTls != null) {
                tls = resumedTls
                tlsClient = resumedTls
                reconnectingState = false
                mediaClient?.sendInputEvent(InputEventKind.MouseMove(0, 0, 0, 0, isAbsolute = false))
                negotiatedSummary = if (settingsState.language == AppLanguage.VI) "Đã trở lại game" else "Back in game"
            } else {
                reconnectingState = false
                finishCleanly("instant_resume_timeout")
                break
            }
        }
    }

    private fun bgraToImageBitmap(width: Int, height: Int, bgra: ByteArray): ImageBitmap? =
        runCatching {
            val count = width * height
            if (bgra.size < count * 4) return null
            val argb = IntArray(count)
            for (i in 0 until count) {
                val base = i * 4
                val b = bgra[base].toInt() and 0xFF
                val g = bgra[base + 1].toInt() and 0xFF
                val r = bgra[base + 2].toInt() and 0xFF
                val a = bgra[base + 3].toInt() and 0xFF
                argb[i] = (a shl 24) or (r shl 16) or (g shl 8) or b
            }
            Bitmap.createBitmap(argb, width, height, Bitmap.Config.ARGB_8888).asImageBitmap()
        }.getOrNull()

    private fun pushLocalClipboardToHost() {
        runOnUiThread {
            val cm = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return@runOnUiThread
            val text = cm.primaryClip?.getItemAt(0)?.coerceToText(this)?.toString().orEmpty()
            if (text.isNotEmpty() && text != lastRemoteClipboardText) {
                lastRemoteClipboardText = text
                scope.launch {
                    runCatching {
                        tlsClient?.sendControl(
                            ControlMessage.ClipboardSync(
                                text = text,
                                sequence = System.currentTimeMillis(),
                            ),
                        )
                    }
                }
            }
        }
    }

    private fun applyDisplayFramingLayout(
        framing: DisplayFramingMode,
        avoidCutout: Boolean,
        safeInsets: SafeInsets,
    ) {
        val parent = surfaceView.parent as? FrameLayout ?: return
        val totalW = parent.width.takeIf { it > 0 } ?: resources.displayMetrics.widthPixels
        val totalH = parent.height.takeIf { it > 0 } ?: resources.displayMetrics.heightPixels

        val padL = if (avoidCutout) safeInsets.left else 0
        val padT = if (avoidCutout) safeInsets.top else 0
        val padR = if (avoidCutout) safeInsets.right else 0
        val padB = if (avoidCutout) safeInsets.bottom else 0
        val availW = (totalW - padL - padR).coerceAtLeast(1)
        val availH = (totalH - padT - padB).coerceAtLeast(1)

        // Strict aspect-ratio protection:
        // When mirroring the PC physical monitor (non-FOCUS / no dedicated virtual display),
        // ALWAYS preserve exact aspect ratio (FIT) so the image never stretches horizontally!
        // FILL/STRETCH are only allowed when GPU renders natively for the phone in FOCUS Mode.
        val effectiveFraming = if (focusActiveState) framing else DisplayFramingMode.FIT

        val streamRatio = streamWidth.toFloat() / streamHeight.coerceAtLeast(1).toFloat()
        val viewRatio = availW.toFloat() / availH.toFloat()

        val (targetW, targetH) = when (effectiveFraming) {
            DisplayFramingMode.STRETCH -> availW to availH
            DisplayFramingMode.FIT -> {
                if (streamRatio > viewRatio) {
                    availW to (availW / streamRatio).roundToInt()
                } else {
                    (availH * streamRatio).roundToInt() to availH
                }
            }
            DisplayFramingMode.FILL -> {
                if (streamRatio > viewRatio) {
                    (availH * streamRatio).roundToInt() to availH
                } else {
                    availW to (availW / streamRatio).roundToInt()
                }
            }
        }

        parent.setPadding(padL, padT, padR, padB)
        surfaceView.layoutParams = FrameLayout.LayoutParams(targetW, targetH, Gravity.CENTER)
    }

    @SuppressLint("RestrictedApi")
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (!showQuickMenu && gamepadMapper.onKeyEvent(event)) return true
        if (event.keyCode == KeyEvent.KEYCODE_BACK && event.action == KeyEvent.ACTION_UP) {
            showQuickMenu = !showQuickMenu
            return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun dispatchGenericMotionEvent(ev: MotionEvent): Boolean {
        if (!showQuickMenu && gamepadMapper.onGenericMotionEvent(surfaceView, ev)) return true
        return super.dispatchGenericMotionEvent(ev)
    }

    private fun finishCleanly(reason: String) {
        if (!shuttingDown.compareAndSet(false, true)) return
        gyroController.stop()
        hapticsController.stopAll()
        powerWifiGuard.release()
        scope.launch {
            runCatching { tlsClient?.stopSession(activeSessionId, reason) }
            runCatching { tlsClient?.close() }
        }
        runCatching { mediaClient?.close() }
        runCatching { videoDecoder?.close() }
        runCatching { audioPlayer?.close() }
        if (!isFinishing) {
            runOnUiThread { finish() }
        }
    }

    override fun onDestroy() {
        finishCleanly("activity_destroyed")
        scope.cancel()
        super.onDestroy()
    }

    companion object {
        const val EXTRA_HOST_ADDRESS = "host_address"
        const val EXTRA_CONTROL_PORT = "control_port"
        const val EXTRA_CERT_FP = "cert_fp"
        const val EXTRA_GAME_ID = "game_id"
        const val EXTRA_GAME_NAME = "game_name"
    }
}
