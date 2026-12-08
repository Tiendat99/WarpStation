package com.warpstation.app.stream

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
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
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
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
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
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
    private var lastRemoteClipboardText: String? = null
    private val liveStats = MutableStateFlow(LiveStreamStats())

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
                    val stats by liveStats.collectAsState()
                    Box(modifier = Modifier.fillMaxSize()) {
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
                                    text = "$negotiatedSummary • ${stats.fps} fps • ${stats.rxBitrateKbps / 1000f} Mbps • Host ${"%.1f".format(hostEncodeMsState)}ms",
                                    color = WarpColors.TextMuted,
                                    fontSize = 11.sp,
                                )
                                if (focusActiveState) {
                                    Text("FOCUS", color = WarpColors.Success, fontWeight = FontWeight.Bold, fontSize = 11.sp)
                                }
                                if (uacActiveState) {
                                    Text("UAC/LOCK", color = WarpColors.Warning, fontWeight = FontWeight.Bold, fontSize = 11.sp)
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

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) = Unit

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
            negotiatedSummary = "Missing Host IP"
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
                negotiatedSummary = "${ack.negotiatedWidth}×${ack.negotiatedHeight}@${ack.negotiatedFps} ${ack.codec.name}"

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
                // Listen for Host -> Client TLS control messages (`RumbleEvent`, `HostTelemetry`, `StopSession`).
                scope.launch {
                    listenControlEvents(tls)
                }
            }.onFailure { err ->
                negotiatedSummary = "Error: ${err.message}"
            }
        }
    }

    private fun listenControlEvents(tls: HostTlsClient) {
        tls.setReadTimeout(250)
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
                    finishCleanly("host_stopped: ${msg.reason}")
                    break
                }
                else -> Unit
            }
        }
    }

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

        val streamRatio = streamWidth.toFloat() / streamHeight.coerceAtLeast(1).toFloat()
        val viewRatio = availW.toFloat() / availH.toFloat()

        val (targetW, targetH) = when (framing) {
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
        const val EXTRA_NATIVE_W = "native_w"
        const val EXTRA_NATIVE_H = "native_h"
        const val EXTRA_RATES = "supported_rates"
        const val EXTRA_HDR10 = "hdr10"
        const val EXTRA_MAX_NITS = "max_nits"
    }
}
