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
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.WindowManager
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.displayCutoutPadding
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.warpstation.app.R
import com.warpstation.app.debug.CrashGuard
import com.warpstation.app.data.ClientPrefsStore
import com.warpstation.app.data.ClientSettings
import com.warpstation.app.data.DisplayFramingMode
import com.warpstation.app.display.DisplayProfileProbe
import com.warpstation.app.display.StreamPowerAndWifiGuard
import com.warpstation.app.stream.quickmenu.InStreamQuickMenuOverlay
import com.warpstation.app.stream.quickmenu.VirtualGamepadOverlay
import com.warpstation.app.stream.quickmenu.dispatchShortcutToHost
import com.warpstation.app.ui.i18n.ProvideWarpLanguage
import com.warpstation.app.ui.i18n.localizedString
import com.warpstation.app.ui.i18n.warpString
import com.warpstation.app.ui.theme.WarpColors
import com.warpstation.app.ui.theme.WarpStationTheme
import com.warpstation.input.gamepad.GamepadInputMapper
import com.warpstation.input.gyro.GyroAimController
import com.warpstation.input.haptics.HapticsController
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import com.warpstation.input.touch.DirectTouchHandler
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
import java.util.Locale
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
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Fullscreen low-latency `SurfaceView` streaming activity (`docs/PLAN.md §5.2 & §7 Phase 5`):
 * - `MediaCodec` (`KEY_LOW_LATENCY`, 2-mode frame pacing, `500ms` stall fallback)
 * - `AudioTrack` (`PERFORMANCE_MODE_LOW_LATENCY`)
 * - Unbuffered `GamepadInputMapper`, `HapticsController`, `GyroAimController` (ADS L2 / Always),
 *   `TouchTrackpadHandler`, `VirtualGamepadOverlay`, and `InStreamQuickMenuOverlay` (`L1+R1+Start+Back` / Back).
 */
class StreamActivity : ComponentActivity(), SurfaceHolder.Callback {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val shuttingDown = AtomicBoolean(false)
    private val sessionStarting = AtomicBoolean(false)

    private lateinit var prefsStore: ClientPrefsStore
    private lateinit var surfaceView: SurfaceView
    private lateinit var powerWifiGuard: StreamPowerAndWifiGuard
    private lateinit var gamepadMapper: GamepadInputMapper
    private lateinit var hapticsController: HapticsController
    private lateinit var gyroController: GyroAimController
    private lateinit var trackpadHandler: TouchTrackpadHandler
    private lateinit var directTouchHandler: DirectTouchHandler
    private var touchTickScheduled = false
    private var lastTouchTickMs = 0L
    private val touchTickRunnable = object : Runnable {
        override fun run() {
            touchTickScheduled = false
            if (shuttingDown.get()) return
            val now = SystemClock.uptimeMillis()
            val dtMs = (now - lastTouchTickMs).coerceIn(1L, 50L).toFloat()
            lastTouchTickMs = now
            var keepGoing = false
            if (trackpadHandler.hasActiveMomentum()) {
                keepGoing = trackpadHandler.stepMomentum(dtMs) || keepGoing
            }
            if (directTouchHandler.hasActiveMomentum()) {
                keepGoing = directTouchHandler.stepMomentum(dtMs) || keepGoing
            }
            if (directTouchHandler.needsLongPressCheck()) {
                directTouchHandler.checkLongPress(now)
                keepGoing = directTouchHandler.needsLongPressCheck() || keepGoing
            }
            if (keepGoing) {
                scheduleTouchTick()
            }
        }
    }

    private fun scheduleTouchTick() {
        if (!touchTickScheduled && ::surfaceView.isInitialized && !shuttingDown.get()) {
            touchTickScheduled = true
            lastTouchTickMs = SystemClock.uptimeMillis()
            surfaceView.postOnAnimation(touchTickRunnable)
        }
    }

    @Volatile
    private var tlsClient: HostTlsClient? = null

    @Volatile
    private var mediaClient: MediaStreamClient? = null

    @Volatile
    private var videoDecoder: LowLatencyVideoDecoder? = null

    @Volatile
    private var audioPlayer: LowLatencyAudioPlayer? = null

    @Volatile
    private var activeSessionId: Long = 0L

    @Volatile
    private var streamWidth: Int = 1920

    @Volatile
    private var streamHeight: Int = 1080

    @Volatile
    private var lastSafeInsets = SafeInsets()

    @Volatile
    private var lastRemoteClipboardText: String? = null

    @Volatile
    private var lastHeartbeatRttUs: Long = 0L

    private var settingsState by mutableStateOf(ClientSettings())
    private var focusActiveState by mutableStateOf(false)
    private var uacActiveState by mutableStateOf(false)
    private var negotiatedSummary by mutableStateOf("")
    private var connectFailedState by mutableStateOf(false)
    private var showQuickMenu by mutableStateOf(false)
    private var reconnectingState by mutableStateOf(false)
    private val liveStats = MutableStateFlow(LiveStreamStats())
    private val pointerOverlayState = MutableStateFlow<PointerUpdate?>(null)

    private fun s(resId: Int, vararg args: Any): String =
        localizedString(this, settingsState.language, resId, *args)

    @SuppressLint("ClickableViewAccessibility")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        CrashGuard.install(this)
        prefsStore = ClientPrefsStore(this)
        settingsState = prefsStore.loadSettings()
        negotiatedSummary = s(R.string.stream_connecting)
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

        val currentRot = DisplayProfileProbe.currentDisplay(this)?.rotation ?: Surface.ROTATION_90
        gyroController = GyroAimController(
            context = this,
            mode = settingsState.gyroMode,
            sensitivity = settingsState.gyroSensitivity,
            displayRotation = currentRot,
            isAdsHeld = { gamepadMapper.isLeftTriggerHeld() },
            onGyroAim = { gyroEv -> mediaClient?.sendInputEvent(gyroEv) },
        )

        trackpadHandler = TouchTrackpadHandler { touchEv ->
            mediaClient?.sendInputEvent(touchEv)
        }
        directTouchHandler = DirectTouchHandler(
            onHapticTick = {
                if (::surfaceView.isInitialized) {
                    runCatching {
                        surfaceView.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                    }
                }
            },
            onInput = { touchEv ->
                mediaClient?.sendInputEvent(touchEv)
            },
        )

        val container = FrameLayout(this).apply {
            setBackgroundColor(AndroidColor.BLACK)
        }
        surfaceView = SurfaceView(this).apply {
            holder.addCallback(this@StreamActivity)
            isFocusable = true
            isFocusableInTouchMode = true
            gamepadMapper.attachUnbufferedDispatch(this)
            setOnTouchListener { view, ev ->
                if (showQuickMenu || reconnectingState) {
                    false
                } else {
                    when (settingsState.touchMode) {
                        TouchInputMode.TRACKPAD -> {
                            val handled = trackpadHandler.onTouchEvent(ev)
                            if (trackpadHandler.hasActiveMomentum()) scheduleTouchTick()
                            handled
                        }
                        TouchInputMode.DIRECT_TOUCH -> {
                            val handled = directTouchHandler.onTouchEvent(ev, view.width, view.height)
                            if (directTouchHandler.hasActiveMomentum() || directTouchHandler.needsLongPressCheck()) {
                                scheduleTouchTick()
                            }
                            handled
                        }
                        else -> false
                    }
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
                    ProvideWarpLanguage(settingsState.language) {
                        val density = LocalDensity.current
                        val stats by liveStats.collectAsState()
                        val pointer by pointerOverlayState.collectAsState()
                        var cachedCursorShapeId by remember { mutableStateOf(-1L) }
                        var cachedCursorBitmap by remember { mutableStateOf<ImageBitmap?>(null) }

                        LaunchedEffect(pointer?.shapeId) {
                            val ptr = pointer ?: return@LaunchedEffect
                            if (ptr.shapeId != cachedCursorShapeId &&
                                ptr.bgraPixels.isNotEmpty() &&
                                ptr.width > 0 &&
                                ptr.height > 0
                            ) {
                                val bmp = withContext(Dispatchers.Default) {
                                    bgraToImageBitmap(ptr.width, ptr.height, ptr.bgraPixels)
                                }
                                cachedCursorShapeId = ptr.shapeId
                                cachedCursorBitmap = bmp
                            }
                        }

                        val hudCutoutMod = if (settingsState.avoidCameraCutout) {
                            Modifier.displayCutoutPadding()
                        } else {
                            Modifier
                        }

                        Box(modifier = Modifier.fillMaxSize()) {
                            // Decoupled zero-lag Hardware Cursor Overlay (with crisp vector fallback so cursor never vanishes!)
                            pointer?.let { ptr ->
                                val bmp = cachedCursorBitmap
                                if (ptr.visible && streamWidth > 0 && streamHeight > 0) {
                                    val viewW = surfaceView.width.takeIf { it > 0 } ?: streamWidth
                                    val viewH = surfaceView.height.takeIf { it > 0 } ?: streamHeight
                                    val leftOff = surfaceView.left
                                    val topOff = surfaceView.top
                                    if (bmp != null) {
                                        val wDp = with(density) { ptr.width.toDp() }.coerceAtMost(42.dp)
                                        val hDp = with(density) { ptr.height.toDp() }.coerceAtMost(42.dp)
                                        val wPx = with(density) { wDp.toPx() }
                                        val hPx = with(density) { hDp.toPx() }
                                        val hotXScaled = if (ptr.width > 0) ptr.hotspotX * (wPx / ptr.width) else 0f
                                        val hotYScaled = if (ptr.height > 0) ptr.hotspotY * (hPx / ptr.height) else 0f
                                        val px = (leftOff + ptr.x.toFloat() / streamWidth * viewW - hotXScaled).roundToInt()
                                        val py = (topOff + ptr.y.toFloat() / streamHeight * viewH - hotYScaled).roundToInt()
                                        Image(
                                            bitmap = bmp,
                                            contentDescription = null,
                                            modifier = Modifier
                                                .offset { IntOffset(px, py) }
                                                .size(wDp, hDp),
                                        )
                                    } else {
                                        val px = (leftOff + ptr.x.toFloat() / streamWidth * viewW).roundToInt()
                                        val py = (topOff + ptr.y.toFloat() / streamHeight * viewH).roundToInt()
                                        FallbackVectorCursor(
                                            modifier = Modifier.offset { IntOffset(px, py) },
                                        )
                                    }
                                }
                            }

                            if (settingsState.touchMode == TouchInputMode.VIRTUAL_PAD && !showQuickMenu && !reconnectingState) {
                                Box(modifier = Modifier.fillMaxSize().then(hudCutoutMod)) {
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
                            }

                            if (settingsState.showTelemetryPill) {
                                Row(
                                    modifier = Modifier
                                        .align(Alignment.TopStart)
                                        .then(hudCutoutMod)
                                        .padding(12.dp)
                                        .background(Color(0xAA0B0E14), RoundedCornerShape(10.dp))
                                        .clickable { showQuickMenu = !showQuickMenu }
                                        .padding(horizontal = 12.dp, vertical = 6.dp),
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(gameName, color = WarpColors.OnDarkScrim, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                                    val mbps = String.format(Locale.US, "%.1f", stats.rxBitrateKbps / 1000f)
                                    val hudText = if (stats.fps > 0) {
                                        val rttMs = (stats.rttUs / 1000L).toInt()
                                        val decMs = String.format(Locale.US, "%.1f", stats.avgDecodeTimeUs / 1000f)
                                        when {
                                            rttMs > 0 && stats.avgDecodeTimeUs > 0L ->
                                                warpString(R.string.stream_hud_stats_full, stats.fps, mbps, rttMs, decMs)
                                            rttMs > 0 ->
                                                warpString(R.string.stream_hud_stats_rtt, stats.fps, mbps, rttMs)
                                            else ->
                                                warpString(R.string.stream_hud_stats, stats.fps, mbps)
                                        }
                                    } else {
                                        negotiatedSummary
                                    }
                                    Text(
                                        text = hudText,
                                        color = Color(0xFFCBD5E1),
                                        fontSize = 11.sp,
                                    )
                                    if (uacActiveState) {
                                        Text(
                                            text = warpString(R.string.stream_lock_screen),
                                            color = WarpColors.Warning,
                                            fontWeight = FontWeight.Bold,
                                            fontSize = 11.sp,
                                        )
                                    }
                                }
                            }

                            Row(
                                modifier = Modifier
                                    .align(Alignment.TopEnd)
                                    .then(hudCutoutMod)
                                    .padding(12.dp),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                val modeLabel = when (settingsState.touchMode) {
                                    TouchInputMode.DIRECT_TOUCH -> "Direct"
                                    TouchInputMode.TRACKPAD -> "Trackpad"
                                    TouchInputMode.VIRTUAL_PAD -> "Pad"
                                    TouchInputMode.OFF -> "Off"
                                }
                                Box(
                                    modifier = Modifier
                                        .background(Color(0xBB0E121B), RoundedCornerShape(10.dp))
                                        .border(1.dp, WarpColors.Primary.copy(alpha = 0.7f), RoundedCornerShape(10.dp))
                                        .clickable {
                                            val nextMode = when (settingsState.touchMode) {
                                                TouchInputMode.DIRECT_TOUCH -> TouchInputMode.TRACKPAD
                                                TouchInputMode.TRACKPAD -> TouchInputMode.VIRTUAL_PAD
                                                TouchInputMode.VIRTUAL_PAD -> TouchInputMode.DIRECT_TOUCH
                                                TouchInputMode.OFF -> TouchInputMode.DIRECT_TOUCH
                                            }
                                            val updated = settingsState.copy(touchMode = nextMode)
                                            settingsState = updated
                                            prefsStore.saveSettings(updated)
                                            applyRuntimeSettings(updated)
                                        }
                                        .padding(horizontal = 10.dp, vertical = 6.dp),
                                ) {
                                    Text(
                                        text = modeLabel,
                                        color = Color(0xFFA78BFA),
                                        fontWeight = FontWeight.Bold,
                                        fontSize = 11.sp,
                                    )
                                }
                                OutlinedButton(
                                    onClick = { showQuickMenu = !showQuickMenu },
                                ) {
                                    Text(warpString(R.string.stream_menu_btn), fontSize = 11.sp)
                                }
                            }

                            if (connectFailedState && !reconnectingState) {
                                Box(
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .background(WarpColors.Background.copy(alpha = 0.88f))
                                        .clickable(
                                            interactionSource = remember { MutableInteractionSource() },
                                            indication = null,
                                            onClick = {},
                                        ),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Column(
                                        modifier = Modifier
                                            .background(WarpColors.Surface, RoundedCornerShape(16.dp))
                                            .border(1.5.dp, WarpColors.Error, RoundedCornerShape(16.dp))
                                            .padding(24.dp),
                                        horizontalAlignment = Alignment.CenterHorizontally,
                                        verticalArrangement = Arrangement.spacedBy(12.dp),
                                    ) {
                                        Text(
                                            text = negotiatedSummary.ifBlank { warpString(R.string.stream_connect_failed) },
                                            color = WarpColors.TextPrimary,
                                            fontSize = 16.sp,
                                            fontWeight = FontWeight.Bold,
                                        )
                                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                            OutlinedButton(onClick = { finishCleanly("connect_failed_leave") }) {
                                                Text(warpString(R.string.action_leave))
                                            }
                                            Button(
                                                colors = ButtonDefaults.buttonColors(containerColor = WarpColors.Primary),
                                                onClick = {
                                                    connectFailedState = false
                                                    negotiatedSummary = s(R.string.stream_connecting)
                                                    startSessionOnSurface(surfaceView.holder)
                                                },
                                            ) {
                                                Text(
                                                    text = warpString(R.string.action_retry),
                                                    color = WarpColors.OnAccent,
                                                    fontWeight = FontWeight.Bold,
                                                )
                                            }
                                        }
                                    }
                                }
                            }

                            if (reconnectingState) {
                                Box(
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .background(WarpColors.Background.copy(alpha = 0.84f))
                                        .clickable(
                                            interactionSource = remember { MutableInteractionSource() },
                                            indication = null,
                                            onClick = {},
                                        ),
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
                                            text = warpString(R.string.stream_reconnecting_badge),
                                            color = WarpColors.Secondary,
                                            fontSize = 12.sp,
                                            fontWeight = FontWeight.Bold,
                                        )
                                        Spacer(Modifier.height(8.dp))
                                        Text(
                                            text = warpString(R.string.stream_reconnecting_desc),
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
                                                text = warpString(R.string.action_leave),
                                                color = WarpColors.OnAccent,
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
        }
        container.addView(
            hudCompose,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT,
            ),
        )
        setContentView(container)
    }

    override fun onResume() {
        super.onResume()
        gyroController.displayRotation = DisplayProfileProbe.currentDisplay(this)?.rotation ?: Surface.ROTATION_90
        if (!shuttingDown.get()) {
            gyroController.start()
        }
    }

    override fun onPause() {
        trackpadHandler.cancelMomentum()
        directTouchHandler.cancelMomentum()
        if (::surfaceView.isInitialized) {
            surfaceView.removeCallbacks(touchTickRunnable)
            touchTickScheduled = false
        }
        gyroController.stop()
        hapticsController.stopAll()
        super.onPause()
    }

    private fun applyRuntimeSettings(next: ClientSettings) {
        gamepadMapper.faceLayout = next.faceButtonLayout
        hapticsController.enabled = next.hapticsEnabled
        gyroController.mode = next.gyroMode
        gyroController.sensitivity = next.gyroSensitivity
        videoDecoder?.pacingMode = next.pacingMode
        runOnUiThread {
            if (!isDestroyed && !isFinishing) {
                applyDisplayFramingLayout(next.framingMode, next.avoidCameraCutout, lastSafeInsets)
            }
        }
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        if (activeSessionId == 0L) {
            startSessionOnSurface(holder)
        } else {
            // Rebind the live MediaCodec output surface after returning from brief backgrounding.
            videoDecoder?.updateOutputSurface(holder.surface)
        }
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        runOnUiThread {
            if (!isDestroyed && !isFinishing) {
                applyDisplayFramingLayout(settingsState.framingMode, settingsState.avoidCameraCutout, lastSafeInsets)
            }
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (isFinishing || isDestroyed) {
            finishCleanly("surface_destroyed")
        }
    }

    private fun startSessionOnSurface(holder: SurfaceHolder) {
        if (shuttingDown.get() || !holder.surface.isValid) return
        if (!sessionStarting.compareAndSet(false, true)) return

        val settings = settingsState
        val clientUuid = prefsStore.getOrCreateClientUuid()
        val hostAddr = intent.getStringExtra(EXTRA_HOST_ADDRESS).orEmpty()
        val fallbackAddresses = (
            listOf(hostAddr) +
                intent.getStringArrayExtra(EXTRA_FALLBACK_ADDRESSES)?.toList().orEmpty()
            ).map { it.trim() }.filter { it.isNotEmpty() }.distinct()
        val controlPort = intent.getIntExtra(EXTRA_CONTROL_PORT, ProtoConstants.DEFAULT_CONTROL_PORT)
        val certFp = intent.getStringExtra(EXTRA_CERT_FP)
        val gameId = intent.getStringExtra(EXTRA_GAME_ID) ?: "desktop"

        if (hostAddr.isBlank()) {
            sessionStarting.set(false)
            negotiatedSummary = s(R.string.status_no_pc_linked)
            connectFailedState = true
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
            var localTls: HostTlsClient? = null
            runCatching {
                val tls = HostTlsClient.connect(hostAddr, controlPort, expectedFingerprintHex = certFp)
                if (shuttingDown.get() || !holder.surface.isValid) {
                    runCatching { tls.close() }
                    return@launch
                }
                localTls = tls
                tlsClient = tls
                tls.hello(clientUuid, android.os.Build.MODEL)

                // Only request HDR10 when user explicitly enabled HDR AND device supports HDR10.
                // Prevents washed-out colors on HDR OLED phones streaming from SDR Windows desktops.
                val hdrMode = if (settings.enableHdr && displayProfile.hdrCapabilities.hdr10) HdrMode.Hdr10 else HdrMode.Sdr8Bit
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
                if (shuttingDown.get() || !holder.surface.isValid) {
                    runCatching { tls.stopSession(ack.sessionId, "surface_aborted") }
                    runCatching { tls.close() }
                    return@launch
                }
                tls to ack
            }.onSuccess { (tls, ack) ->
                activeSessionId = ack.sessionId
                streamWidth = ack.negotiatedWidth
                streamHeight = ack.negotiatedHeight
                focusActiveState = ack.focusActive
                connectFailedState = false
                negotiatedSummary = "${ack.negotiatedFps} FPS"

                runOnUiThread {
                    if (!isDestroyed && !isFinishing) {
                        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
                            window.colorMode = if (ack.hdrMode == HdrMode.Hdr10) {
                                android.content.pm.ActivityInfo.COLOR_MODE_HDR
                            } else {
                                android.content.pm.ActivityInfo.COLOR_MODE_DEFAULT
                            }
                        }
                        applyDisplayFramingLayout(settings.framingMode, settings.avoidCameraCutout, displayProfile.safeInsets)
                        DisplayProfileProbe.lockRefreshRate(this@StreamActivity, holder.surface, ack.negotiatedFps)
                        powerWifiGuard.acquire()
                    }
                }

                val dec = LowLatencyVideoDecoder(
                    surface = holder.surface,
                    width = ack.negotiatedWidth,
                    height = ack.negotiatedHeight,
                    targetFps = ack.negotiatedFps,
                    initialCodec = ack.codec,
                    hdr10 = ack.hdrMode == HdrMode.Hdr10,
                    initialPacingMode = settings.pacingMode,
                    onRequestIdr = {
                        scope.launch { runCatching { tlsClient?.requestIdr(activeSessionId, "decoder_idr") } }
                    },
                )
                videoDecoder = dec
                val aud = LowLatencyAudioPlayer(this@StreamActivity)
                audioPlayer = aud
                val keyBytes = HexCodec.decode(ack.aeadSessionKeyHex)
                val mc = MediaStreamClient(
                    hostAddress = hostAddr,
                    udpPort = ack.udpPort,
                    sessionId = ack.sessionId,
                    aeadKey = keyBytes,
                    videoDecoder = dec,
                    audioPlayer = aud,
                    rttUsProvider = { lastHeartbeatRttUs },
                )
                keyBytes.fill(0)
                mediaClient = mc
                scope.launch {
                    mc.stats.collect { liveStats.value = it }
                }
                scope.launch {
                    mc.pointerState.collect { pointerOverlayState.value = it }
                }
                scope.launch {
                    listenControlEvents(tls, fallbackAddresses, controlPort, certFp, clientUuid)
                }
            }.onFailure {
                runCatching { localTls?.close() }
                if (!shuttingDown.get()) {
                    negotiatedSummary = s(R.string.stream_connect_failed)
                    connectFailedState = true
                }
            }
            sessionStarting.set(false)
        }
    }

    private suspend fun listenControlEvents(
        initialTls: HostTlsClient,
        hostAddresses: List<String>,
        controlPort: Int,
        certFp: String?,
        clientUuid: String,
    ) {
        var tls = initialTls
        var lastHeartbeatSentMs = 0L
        var lastHeartbeatAckMs = System.currentTimeMillis()
        while (!shuttingDown.get() && scope.isActive) {
            tls.setReadTimeout(250)
            var explicitStop = false
            lastHeartbeatAckMs = System.currentTimeMillis()
            while (!shuttingDown.get() && scope.isActive) {
                val nowMs = System.currentTimeMillis()
                // Detect silent Wi-Fi drops (no FIN/RST) promptly instead of stalling on TCP write timeouts.
                if (nowMs - lastHeartbeatAckMs > HEARTBEAT_ACK_TIMEOUT_MS) {
                    break
                }
                if (nowMs - lastHeartbeatSentMs >= 2000L) {
                    lastHeartbeatSentMs = nowMs
                    runCatching {
                        tls.sendControl(ControlMessage.Heartbeat(timestampUs = System.nanoTime() / 1000L))
                    }
                }
                val msg = try {
                    tls.readControl()
                } catch (_: java.net.SocketTimeoutException) {
                    continue
                } catch (_: Exception) {
                    break
                }

                when (msg) {
                    is ControlMessage.HeartbeatAck -> {
                        lastHeartbeatAckMs = System.currentTimeMillis()
                        val rtt = (System.nanoTime() / 1000L) - msg.timestampUs
                        if (rtt in 1L..5_000_000L) {
                            lastHeartbeatRttUs = rtt
                        }
                    }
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
                    }
                    is ControlMessage.PointerShape -> {
                        if (msg.width in 1..128 && msg.height in 1..128) {
                            runCatching {
                                val pixels = HexCodec.decode(msg.bgraHex)
                                mediaClient?.updatePointerShape(
                                    shapeId = msg.shapeId,
                                    width = msg.width,
                                    height = msg.height,
                                    hotspotX = msg.hotspotX,
                                    hotspotY = msg.hotspotY,
                                    bgraPixels = pixels,
                                )
                            }
                        }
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
                        finishCleanly("host_stopped")
                        break
                    }
                    else -> Unit
                }
            }

            if (explicitStop || shuttingDown.get() || !scope.isActive) break

            // Seamless 15-second Instant Resume loop without dropping StreamActivity
            reconnectingState = true
            negotiatedSummary = s(R.string.stream_reconnecting_desc)
            runCatching { tls.close() }
            var resumedTls: HostTlsClient? = null
            val deadline = System.currentTimeMillis() + 15_000L
            while (!shuttingDown.get() && scope.isActive && System.currentTimeMillis() < deadline) {
                var candidate: HostTlsClient? = null
                for (addr in hostAddresses) {
                    if (shuttingDown.get() || !scope.isActive) break
                    candidate = runCatching {
                        val c = HostTlsClient.connect(addr, controlPort, expectedFingerprintHex = certFp, connectTimeoutMs = 1500)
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
                    if (candidate != null) break
                }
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
                negotiatedSummary = s(R.string.stream_back_in_game)
            } else {
                reconnectingState = false
                finishCleanly("instant_resume_timeout")
                break
            }
        }
    }

    private fun bgraToImageBitmap(width: Int, height: Int, bgra: ByteArray): ImageBitmap? =
        runCatching {
            if (width !in 1..128 || height !in 1..128) return null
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
            val clip = cm.primaryClip ?: return@runOnUiThread
            if (clip.itemCount <= 0) return@runOnUiThread
            val text = clip.getItemAt(0)?.coerceToText(this)?.toString().orEmpty()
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

        // When mirroring the PC physical monitor (non-FOCUS / no dedicated virtual display),
        // ALWAYS preserve exact aspect ratio (FIT) so the image never distorts.
        val effectiveFraming = if (focusActiveState) framing else DisplayFramingMode.FIT

        val streamRatio = streamWidth.toFloat() / streamHeight.coerceAtLeast(1).toFloat()
        val viewRatio = availW.toFloat() / availH.toFloat()

        val (targetW, targetH) = when (effectiveFraming) {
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

        // Apply cutout margin ONLY to surfaceView (never root scrim/HUD overlays)
        surfaceView.layoutParams = FrameLayout.LayoutParams(targetW, targetH, Gravity.CENTER).apply {
            setMargins(padL, padT, padR, padB)
        }
    }

    @SuppressLint("RestrictedApi")
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (!showQuickMenu && !reconnectingState && gamepadMapper.onKeyEvent(event)) return true
        if (event.keyCode == KeyEvent.KEYCODE_BACK && event.action == KeyEvent.ACTION_UP) {
            showQuickMenu = !showQuickMenu
            return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun dispatchGenericMotionEvent(ev: MotionEvent): Boolean {
        if (!showQuickMenu && !reconnectingState && gamepadMapper.onGenericMotionEvent(surfaceView, ev)) return true
        return super.dispatchGenericMotionEvent(ev)
    }

    private fun finishCleanly(reason: String) {
        if (!shuttingDown.compareAndSet(false, true)) return
        gyroController.stop()
        hapticsController.stopAll(gamepadMapper.activeDeviceIds())
        powerWifiGuard.release()

        val tls = tlsClient
        val sessId = activeSessionId
        tlsClient = null
        val mc = mediaClient
        mediaClient = null
        val dec = videoDecoder
        videoDecoder = null
        val aud = audioPlayer
        audioPlayer = null

        val cleanupScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        cleanupScope.launch {
            withTimeoutOrNull(1500L) {
                runCatching { tls?.stopSession(sessId, reason) }
                runCatching { tls?.close() }
                runCatching { mc?.close() }
                runCatching { dec?.close() }
                runCatching { aud?.close() }
            }
            cleanupScope.cancel()
        }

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
        private const val HEARTBEAT_ACK_TIMEOUT_MS = 6500L
        const val EXTRA_HOST_ADDRESS = "com.warpstation.app.EXTRA_HOST_ADDRESS"
        const val EXTRA_FALLBACK_ADDRESSES = "com.warpstation.app.EXTRA_FALLBACK_ADDRESSES"
        const val EXTRA_CONTROL_PORT = "com.warpstation.app.EXTRA_CONTROL_PORT"
        const val EXTRA_CERT_FP = "com.warpstation.app.EXTRA_CERT_FP"
        const val EXTRA_GAME_ID = "com.warpstation.app.EXTRA_GAME_ID"
        const val EXTRA_GAME_NAME = "com.warpstation.app.EXTRA_GAME_NAME"
    }
}

@androidx.compose.runtime.Composable
private fun FallbackVectorCursor(modifier: Modifier = Modifier) {
    Canvas(modifier = modifier.size(22.dp)) {
        val w = size.width
        val h = size.height
        val path = Path().apply {
            moveTo(0f, 0f)
            lineTo(0f, h * 0.88f)
            lineTo(w * 0.28f, h * 0.64f)
            lineTo(w * 0.48f, h * 0.96f)
            lineTo(w * 0.60f, h * 0.90f)
            lineTo(w * 0.40f, h * 0.58f)
            lineTo(w * 0.76f, h * 0.58f)
            close()
        }
        drawPath(path = path, color = Color(0xFF07090F), style = Stroke(width = 3.2f))
        drawPath(path = path, color = Color(0xFFF8FAFC))
    }
}
