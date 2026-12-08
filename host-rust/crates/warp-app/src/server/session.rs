//! Active streaming session orchestrator:
//! Out-of-process `--guardian`, `Ctrl+Alt+Shift+R` panic hotkey, `OsPerfTuner`, `FocusDisplaySession`,
//! `EmbeddedXInputShim` / `SendInput`, DXGI/WGC -> D3D11 -> MF HW MFT video loop,
//! WASAPI -> Opus `N-1` audio loop, 15s Instant Resume grace window, and `NativeProcessTracker`.

use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rand_core::{OsRng, RngCore};
use warp_proto::DEFAULT_MAX_SHARD_BYTES;
use warp_proto::control::{
    ClientDisplayProfile, ControllerMode, FocusModeConfig, HdrMode, VideoCodec,
};
use warp_proto::input::{InputEventKind, InputPacket, TelemetryFeedback};
use warp_proto::media::{
    AEAD_KEY_LEN, AudioRedundancyEncoder, PacketDirection, PacketType, ReplayWindow, UdpHeader,
    compute_parity_shards, open_udp_packet, packet_flags, packetize_video_frame, seal_udp_packet,
};
use warp_proto::pacing::{AdaptivePacer, AdaptivePacerConfig};
use warp_proto::qos::attach_qwave_flow;
use warp_stream::audio::{OpusEncoderWrapper, WasapiCaptureRequest, WasapiLoopbackCapturer};
use warp_stream::capture::{CaptureStatus, DesktopCapturer, DxgiDesktopCapturer, WgcCapturer};
use warp_stream::display::{DisplayNegotiator, FocusDisplaySession, NegotiatedDisplayMode};
use warp_stream::encode::{
    AbrConfig, AimdAbrController, D3D11VideoConverter, EncoderConfig, MfEncodeThread,
};
use warp_stream::input::{
    EmbeddedShimImages, EmbeddedXInputShimBackend, GamepadBackend, GamepadRumble,
    OptionalViGemAdapter, SendInputInjector,
};
use warp_win::power::{MmcssThreadGuard, OsPerfTunerGuard};
use warp_win::process::is_pid_alive;
use warp_win::watchdog::{GuardianChildGuard, PanicHotkeyGuard, cleanup_shims};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::ShellExecuteW;

use crate::config::PortablePaths;

/// Embedded 64-bit XInput shim DLL compiled into `warp-station.exe`.
pub static EMBEDDED_XINPUT_SHIM_X64: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/warp_xinput_shim_x64.dll"));
/// Embedded 32-bit XInput shim DLL compiled into `warp-station.exe`.
pub static EMBEDDED_XINPUT_SHIM_X86: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/warp_xinput_shim_x86.dll"));

/// Instant Resume grace period after sudden disconnect or mobile backgrounding (`PLAN.md §4.6`).
pub const INSTANT_RESUME_GRACE: Duration = Duration::from_secs(15);

/// Returns embedded `x64` / `x86` `warp_xinput_shim.dll` payloads.
#[must_use]
pub const fn embedded_shim_images() -> EmbeddedShimImages<'static> {
    EmbeddedShimImages {
        x64_dll: EMBEDDED_XINPUT_SHIM_X64,
        x86_dll: EMBEDDED_XINPUT_SHIM_X86,
    }
}

/// Tracks the launched game process without polling Steam APIs aggressively.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct NativeProcessTracker {
    pub pid: Option<u32>,
    pub long_app_id: Option<u64>,
    started_at: Instant,
}

impl NativeProcessTracker {
    /// Creates a tracker monitoring a specific spawned OS process ID.
    #[allow(dead_code)]
    #[must_use]
    pub fn from_pid(pid: u32) -> Self {
        Self {
            pid: Some(pid),
            long_app_id: None,
            started_at: Instant::now(),
        }
    }

    /// Launches a Steam game via `steam://rungameid/<LongAppID>` (`ShellExecuteW`).
    pub fn launch_steam_rungameid(long_app_id: u64) -> Result<Self, String> {
        let uri = format!("steam://rungameid/{long_app_id}");
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = uri.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: Invokes Windows shell URI handler for `steam://rungameid/<id>`.
        let rc = unsafe {
            ShellExecuteW(
                0 as HWND,
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if (rc as isize) <= 32 {
            return Err(format!("ShellExecuteW({uri}) failed with code {rc:?}"));
        }
        Ok(Self {
            pid: None,
            long_app_id: Some(long_app_id),
            started_at: Instant::now(),
        })
    }

    /// Returns `true` if a known PID is still alive (or when tracking URI-launched desktop/Steam mode).
    #[allow(dead_code)]
    #[must_use]
    pub fn is_alive(&self) -> bool {
        match self.pid {
            Some(pid) => is_pid_alive(pid),
            None => true,
        }
    }

    /// Returns elapsed stream launch uptime.
    #[allow(dead_code)]
    #[must_use]
    pub fn uptime(&self) -> Duration {
        self.started_at.elapsed()
    }
}

/// State machine enforcing the 15-second Instant Resume grace period (`PLAN.md §4.6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstantResumeState {
    Active,
    PausedGrace { disconnected_at: Instant },
    Expired,
}

impl InstantResumeState {
    /// Transitions into paused grace window when UDP/TLS client disconnects abruptly.
    #[must_use]
    pub fn enter_grace(&self, now: Instant) -> Self {
        match *self {
            Self::Active => Self::PausedGrace {
                disconnected_at: now,
            },
            other => other,
        }
    }

    /// Evaluates whether the 15-second grace deadline has elapsed.
    #[must_use]
    pub fn poll(&self, now: Instant) -> Self {
        match *self {
            Self::PausedGrace { disconnected_at }
                if now.saturating_duration_since(disconnected_at) >= INSTANT_RESUME_GRACE =>
            {
                Self::Expired
            }
            other => other,
        }
    }

    /// Resumes active media transmission if client reconnects before grace expiration.
    #[must_use]
    pub fn try_resume(&self, now: Instant) -> Self {
        match self.poll(now) {
            Self::PausedGrace { .. } | Self::Active => Self::Active,
            Self::Expired => Self::Expired,
        }
    }
}

/// Request parameters to start an active host streaming session.
#[derive(Debug, Clone)]
pub struct SessionStartParams {
    pub session_id: u32,
    pub client_uuid: String,
    pub game_id: String,
    pub game_exe: Option<PathBuf>,
    pub display_profile: ClientDisplayProfile,
    pub focus_mode: FocusModeConfig,
    pub initial_bitrate_kbps: u32,
    pub codec: VideoCodec,
    pub hdr_mode: HdrMode,
    pub controller_mode: ControllerMode,
    pub enable_power_plan_tweak: bool,
    pub opt_in_vigem: bool,
    pub udp_bind_port: u16,
}

/// Live streaming session metadata returned in `StartSessionAck`.
#[derive(Debug, Clone)]
pub struct StartedSessionInfo {
    pub session_id: u32,
    pub udp_port: u16,
    pub aead_key: [u8; AEAD_KEY_LEN],
    pub negotiated: NegotiatedDisplayMode,
    pub focus_active: bool,
}

/// Owned streaming runtime coordinating worker threads, guards, and atomic teardown.
pub struct ActiveStreamSession {
    pub info: StartedSessionInfo,
    pub client_uuid: String,
    pub game_id: String,
    stop_flag: Arc<AtomicBool>,
    panic_triggered: Arc<AtomicBool>,
    paused_flag: Arc<AtomicBool>,
    idr_requested: Arc<AtomicBool>,
    #[allow(dead_code)]
    client_udp_addr: Arc<Mutex<Option<SocketAddr>>>,
    resume_state: Arc<Mutex<InstantResumeState>>,
    guardian: Option<GuardianChildGuard>,
    _panic_hotkey: PanicHotkeyGuard,
    _perf_tuner: OsPerfTunerGuard,
    focus_session: Option<FocusDisplaySession>,
    gamepad_backend: Arc<Mutex<Option<Box<dyn GamepadBackend>>>>,
    rumble_queue: Arc<Mutex<Vec<GamepadRumble>>>,
    last_encode_us: Arc<std::sync::atomic::AtomicU32>,
    target_bitrate_kbps: Arc<std::sync::atomic::AtomicU32>,
    uac_secure_desktop: Arc<AtomicBool>,
    shim_journal_path: PathBuf,
    workers: Vec<JoinHandle<()>>,
}

impl ActiveStreamSession {
    /// Initializes OS guards, FOCUS mode, controller backend, UDP AEAD media/input socket,
    /// and video/audio/input worker threads.
    pub fn start(paths: &PortablePaths, params: SessionStartParams) -> Result<Self, String> {
        let mut aead_key = [0u8; AEAD_KEY_LEN];
        OsRng.fill_bytes(&mut aead_key);

        let negotiated = DisplayNegotiator::negotiate(
            &params.display_profile,
            &params.focus_mode,
            params.hdr_mode == HdrMode::Hdr10,
        );

        let guardian = std::env::current_exe()
            .ok()
            .and_then(|exe| GuardianChildGuard::spawn(&exe, &paths.root_data_dir).ok());

        let panic_triggered = Arc::new(AtomicBool::new(false));
        let panic_hotkey = PanicHotkeyGuard::start(Arc::clone(&panic_triggered));
        let perf_tuner = OsPerfTunerGuard::activate(params.enable_power_plan_tweak);

        let focus_session = FocusDisplaySession::activate(
            &paths.active_focus_snapshot_json,
            &params.display_profile,
            &params.focus_mode,
            params.hdr_mode == HdrMode::Hdr10,
        )
        .map_err(|e| format!("FocusDisplaySession::activate: {e}"))?;

        let gamepad: Box<dyn GamepadBackend> = match params.controller_mode {
            ControllerMode::EmbeddedXInputShim => {
                if let Some(exe) = &params.game_exe {
                    if let Ok(shim) = EmbeddedXInputShimBackend::deploy_for_game(
                        exe,
                        &paths.active_shims_json,
                        embedded_shim_images(),
                    ) {
                        Box::new(shim)
                    } else {
                        Box::new(
                            EmbeddedXInputShimBackend::new_ipc_only()
                                .map_err(|e| format!("EmbeddedXInputShim: {e}"))?,
                        )
                    }
                } else {
                    Box::new(
                        EmbeddedXInputShimBackend::new_ipc_only()
                            .map_err(|e| format!("EmbeddedXInputShim: {e}"))?,
                    )
                }
            }
            ControllerMode::OptionalViGEm => {
                match OptionalViGemAdapter::try_enable(params.opt_in_vigem) {
                    Ok(vigem) => Box::new(vigem),
                    Err(_) => Box::new(
                        EmbeddedXInputShimBackend::new_ipc_only()
                            .map_err(|e| format!("EmbeddedXInputShim fallback: {e}"))?,
                    ),
                }
            }
            ControllerMode::SendInputKbMouse => Box::new(
                EmbeddedXInputShimBackend::new_ipc_only()
                    .map_err(|e| format!("EmbeddedXInputShim: {e}"))?,
            ),
        };

        let udp_socket = UdpSocket::bind(("0.0.0.0", params.udp_bind_port))
            .map_err(|e| format!("bind UDP port {}: {e}", params.udp_bind_port))?;
        let udp_port = udp_socket
            .local_addr()
            .map_err(|e| format!("udp local_addr: {e}"))?
            .port();
        let _ = udp_socket.set_read_timeout(Some(Duration::from_millis(20)));

        let stop_flag = Arc::new(AtomicBool::new(false));
        let paused_flag = Arc::new(AtomicBool::new(false));
        let idr_requested = Arc::new(AtomicBool::new(true));
        let client_udp_addr = Arc::new(Mutex::new(None));
        let resume_state = Arc::new(Mutex::new(InstantResumeState::Active));
        let shared_packet_seq = Arc::new(AtomicU64::new(1));
        let target_bitrate_kbps = Arc::new(std::sync::atomic::AtomicU32::new(
            params.initial_bitrate_kbps.max(6_000),
        ));
        let last_encode_us = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let uac_secure_desktop = Arc::new(AtomicBool::new(false));
        let gamepad_backend = Arc::new(Mutex::new(Some(gamepad)));
        let rumble_queue = Arc::new(Mutex::new(Vec::new()));

        let mut workers = Vec::new();

        // Worker 1: UDP AEAD Input + 200ms AIMD ABR Telemetry receiver.
        {
            let rx_sock = udp_socket
                .try_clone()
                .map_err(|e| format!("clone udp rx: {e}"))?;
            let tx_sock = udp_socket
                .try_clone()
                .map_err(|e| format!("clone udp tx: {e}"))?;
            let stop = Arc::clone(&stop_flag);
            let panic_flag = Arc::clone(&panic_triggered);
            let client_addr_ref = Arc::clone(&client_udp_addr);
            let gp_ref = Arc::clone(&gamepad_backend);
            let rumble_ref = Arc::clone(&rumble_queue);
            let bitrate_ref = Arc::clone(&target_bitrate_kbps);
            let initial_kbps = params.initial_bitrate_kbps;
            let session_id = params.session_id;
            let resume_ref = Arc::clone(&resume_state);
            let paused_ref = Arc::clone(&paused_flag);

            workers.push(
                std::thread::Builder::new()
                    .name("warp-udp-input".into())
                    .spawn(move || {
                        run_input_telemetry_loop(
                            rx_sock,
                            tx_sock,
                            aead_key,
                            session_id,
                            initial_kbps,
                            stop,
                            panic_flag,
                            client_addr_ref,
                            gp_ref,
                            rumble_ref,
                            bitrate_ref,
                            resume_ref,
                            paused_ref,
                        );
                    })
                    .map_err(|e| format!("spawn warp-udp-input: {e}"))?,
            );
        }

        // Worker 2: WASAPI 3-Tier Loopback + 10ms Opus In-Band FEC / N-1 Redundancy sender.
        {
            let tx_sock = udp_socket
                .try_clone()
                .map_err(|e| format!("clone udp audio: {e}"))?;
            let stop = Arc::clone(&stop_flag);
            let panic_flag = Arc::clone(&panic_triggered);
            let paused = Arc::clone(&paused_flag);
            let client_addr_ref = Arc::clone(&client_udp_addr);
            let seq_ref = Arc::clone(&shared_packet_seq);
            let audio_iso = params.focus_mode.audio_first_isolation;
            let session_id = params.session_id;

            workers.push(
                std::thread::Builder::new()
                    .name("warp-audio-tx".into())
                    .spawn(move || {
                        run_audio_loop(
                            tx_sock,
                            aead_key,
                            session_id,
                            audio_iso,
                            stop,
                            panic_flag,
                            paused,
                            client_addr_ref,
                            seq_ref,
                        );
                    })
                    .map_err(|e| format!("spawn warp-audio-tx: {e}"))?,
            );
        }

        // Worker 3: DXGI DuplicateOutput1 (+WGC fallback) -> D3D11 -> MF HW MFT -> FEC -> Paced UDP.
        {
            let tx_sock = udp_socket;
            let stop = Arc::clone(&stop_flag);
            let panic_flag = Arc::clone(&panic_triggered);
            let paused = Arc::clone(&paused_flag);
            let idr = Arc::clone(&idr_requested);
            let client_addr_ref = Arc::clone(&client_udp_addr);
            let seq_ref = Arc::clone(&shared_packet_seq);
            let bitrate_ref = Arc::clone(&target_bitrate_kbps);
            let encode_us_ref = Arc::clone(&last_encode_us);
            let uac_ref = Arc::clone(&uac_secure_desktop);
            let neg_clone = negotiated.clone();
            let codec = params.codec;
            let session_id = params.session_id;

            workers.push(
                std::thread::Builder::new()
                    .name("warp-video-tx".into())
                    .spawn(move || {
                        run_video_loop(
                            tx_sock,
                            aead_key,
                            session_id,
                            neg_clone,
                            codec,
                            stop,
                            panic_flag,
                            paused,
                            idr,
                            client_addr_ref,
                            seq_ref,
                            bitrate_ref,
                            encode_us_ref,
                            uac_ref,
                        );
                    })
                    .map_err(|e| format!("spawn warp-video-tx: {e}"))?,
            );
        }

        let info = StartedSessionInfo {
            session_id: params.session_id,
            udp_port,
            aead_key,
            negotiated,
            focus_active: params.focus_mode.enabled,
        };

        Ok(Self {
            info,
            client_uuid: params.client_uuid,
            game_id: params.game_id,
            stop_flag,
            panic_triggered,
            paused_flag,
            idr_requested,
            client_udp_addr,
            resume_state,
            guardian,
            _panic_hotkey: panic_hotkey,
            _perf_tuner: perf_tuner,
            focus_session: Some(focus_session),
            gamepad_backend,
            rumble_queue,
            last_encode_us,
            target_bitrate_kbps,
            uac_secure_desktop,
            shim_journal_path: paths.active_shims_json.clone(),
            workers,
        })
    }

    /// Drains any pending XInput rumble motor events produced by the running game.
    #[must_use]
    pub fn drain_rumbles(&self) -> Vec<GamepadRumble> {
        self.rumble_queue
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default()
    }

    /// Builds a live `ControlMessage::HostTelemetry` snapshot for Android HUD updates.
    #[must_use]
    pub fn host_telemetry_message(&self) -> warp_proto::control::ControlMessage {
        warp_proto::control::ControlMessage::HostTelemetry {
            session_id: self.info.session_id,
            encode_time_us: self.last_encode_us.load(Ordering::Relaxed),
            capture_fps_x100: (self.info.negotiated.refresh_hz.round() as u32) * 100,
            bitrate_kbps: self.target_bitrate_kbps.load(Ordering::Relaxed),
            uac_secure_desktop: self.uac_secure_desktop.load(Ordering::Relaxed),
            focus_active: self.info.focus_active,
        }
    }

    /// Requests an immediate IDR keyframe from the video encoder.
    pub fn request_idr(&self) {
        self.idr_requested.store(true, Ordering::Release);
    }

    /// Enters the 15-second Instant Resume grace pause without tearing down Focus/Game/Shims.
    pub fn pause_for_grace(&self) {
        self.paused_flag.store(true, Ordering::Release);
        if let Ok(mut st) = self.resume_state.lock() {
            *st = st.enter_grace(Instant::now());
        }
    }

    /// Resumes an active session if the client reconnects inside the 15-second grace window.
    #[must_use]
    pub fn try_resume(&self) -> bool {
        let ok = if let Ok(mut st) = self.resume_state.lock() {
            let next = st.try_resume(Instant::now());
            *st = next;
            next == InstantResumeState::Active
        } else {
            false
        };
        if ok {
            self.paused_flag.store(false, Ordering::Release);
            self.idr_requested.store(true, Ordering::Release);
        }
        ok
    }

    /// Returns `true` if `Ctrl+Alt+Shift+R` panic hotkey fired or 15s resume grace expired.
    #[must_use]
    pub fn should_terminate(&self) -> bool {
        if self.panic_triggered.load(Ordering::Acquire) {
            return true;
        }
        if let Ok(mut st) = self.resume_state.lock() {
            let next = st.poll(Instant::now());
            *st = next;
            return next == InstantResumeState::Expired;
        }
        false
    }

    /// Performs deterministic ordered shutdown (`stop workers -> teardown Focus -> cleanup shims -> signal clean exit to Guardian`).
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
        if let Ok(mut guard) = self.gamepad_backend.lock() {
            let _ = guard.take();
        }
        if let Some(mut focus) = self.focus_session.take() {
            let _ = focus.teardown();
        }
        let _ = cleanup_shims(&self.shim_journal_path, true);
        if let Some(guardian) = self.guardian.take() {
            guardian.signal_clean_exit_and_wait();
        }
    }
}

impl Drop for ActiveStreamSession {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_input_telemetry_loop(
    rx_sock: UdpSocket,
    _tx_sock: UdpSocket,
    aead_key: [u8; AEAD_KEY_LEN],
    session_id: u32,
    initial_kbps: u32,
    stop: Arc<AtomicBool>,
    panic_flag: Arc<AtomicBool>,
    client_addr_ref: Arc<Mutex<Option<SocketAddr>>>,
    gp_ref: Arc<Mutex<Option<Box<dyn GamepadBackend>>>>,
    rumble_ref: Arc<Mutex<Vec<GamepadRumble>>>,
    bitrate_ref: Arc<std::sync::atomic::AtomicU32>,
    resume_ref: Arc<Mutex<InstantResumeState>>,
    paused_ref: Arc<AtomicBool>,
) {
    let _mmcss = MmcssThreadGuard::enter("Games");
    let mut replay = ReplayWindow::default();
    let mut injector = SendInputInjector::default();
    let mut abr = AimdAbrController::new(initial_kbps, AbrConfig::default());
    let mut buf = [0u8; 2048];
    let mut qos_attached = false;
    let mut _qos_guard = None;

    while !stop.load(Ordering::Relaxed) && !panic_flag.load(Ordering::Relaxed) {
        match rx_sock.recv_from(&mut buf) {
            Ok((len, src_addr)) => {
                let Ok((hdr, payload)) =
                    open_udp_packet(&aead_key, PacketDirection::ClientToHost, &buf[..len])
                else {
                    continue;
                };
                if hdr.session_id != session_id || replay.check_and_record(hdr.packet_seq).is_err()
                {
                    continue;
                }

                if let Ok(mut slot) = client_addr_ref.lock() {
                    if slot.as_ref() != Some(&src_addr) {
                        *slot = Some(src_addr);
                        if !qos_attached {
                            let (_status, guard) = attach_qwave_flow(&rx_sock, Some(src_addr));
                            _qos_guard = guard;
                            qos_attached = true;
                        }
                    }
                }
                if let Ok(mut st) = resume_ref.lock() {
                    if matches!(*st, InstantResumeState::PausedGrace { .. }) {
                        *st = st.try_resume(Instant::now());
                        if *st == InstantResumeState::Active {
                            paused_ref.store(false, Ordering::Release);
                        }
                    }
                }

                match hdr.packet_type {
                    PacketType::InputEvent => {
                        if let Ok(pkt) = InputPacket::decode(&payload) {
                            match &pkt.event {
                                InputEventKind::Gamepad(gp_state) => {
                                    if let Ok(mut lock) = gp_ref.lock() {
                                        if let Some(backend) = lock.as_mut() {
                                            let _ = backend.set_state(gp_state);
                                        }
                                    }
                                }
                                other => {
                                    let _ = injector.inject(other);
                                }
                            }
                        }
                    }
                    PacketType::TelemetryFeedback => {
                        if let Ok(fb) = TelemetryFeedback::decode(&payload) {
                            if let Some(new_kbps) = abr.on_feedback(&fb) {
                                bitrate_ref.store(new_kbps, Ordering::Release);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => break,
        }

        // Poll XInput rumble motors from Shared Memory regardless of whether UDP input arrived this tick.
        if let Ok(mut lock) = gp_ref.lock() {
            if let Some(backend) = lock.as_mut() {
                let events = backend.poll_rumble();
                if !events.is_empty() {
                    if let Ok(mut q) = rumble_ref.lock() {
                        q.extend(events);
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_audio_loop(
    tx_sock: UdpSocket,
    aead_key: [u8; AEAD_KEY_LEN],
    session_id: u32,
    audio_first_isolation: bool,
    stop: Arc<AtomicBool>,
    panic_flag: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    client_addr_ref: Arc<Mutex<Option<SocketAddr>>>,
    seq_ref: Arc<AtomicU64>,
) {
    let _mmcss = MmcssThreadGuard::enter("Pro Audio");
    let Ok(mut capturer) =
        WasapiLoopbackCapturer::open(WasapiCaptureRequest::PreferIsolatedEndpoint {
            audio_first_isolation,
        })
    else {
        return;
    };
    let Ok(mut opus) = OpusEncoderWrapper::new(128_000, 5) else {
        return;
    };
    let mut red = AudioRedundancyEncoder::default();
    let start = Instant::now();

    while !stop.load(Ordering::Relaxed) && !panic_flag.load(Ordering::Relaxed) {
        if paused.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let Ok(frames) = capturer.read_10ms_frames(25) else {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        };
        let Some(dst) = client_addr_ref.lock().ok().and_then(|g| *g) else {
            continue;
        };

        for pcm in frames {
            let Ok(encoded) = opus.encode_f32(&pcm) else {
                continue;
            };
            let pkt = red.wrap_next_frame(start.elapsed().as_millis() as u32, encoded);
            let flags = if pkt.prev_opus.is_some() {
                packet_flags::HAS_PREV_AUDIO
            } else {
                0
            };
            if let Ok(payload) = pkt.encode() {
                let seq = seq_ref.fetch_add(1, Ordering::Relaxed);
                let hdr = UdpHeader::new(PacketType::AudioFrame, flags, session_id, seq);
                if let Ok(dgram) =
                    seal_udp_packet(&aead_key, PacketDirection::HostToClient, &hdr, &payload)
                {
                    let _ = tx_sock.send_to(&dgram, dst);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_video_loop(
    tx_sock: UdpSocket,
    aead_key: [u8; AEAD_KEY_LEN],
    session_id: u32,
    negotiated: NegotiatedDisplayMode,
    codec: VideoCodec,
    stop: Arc<AtomicBool>,
    panic_flag: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    idr_requested: Arc<AtomicBool>,
    client_addr_ref: Arc<Mutex<Option<SocketAddr>>>,
    seq_ref: Arc<AtomicU64>,
    bitrate_ref: Arc<std::sync::atomic::AtomicU32>,
    encode_us_ref: Arc<std::sync::atomic::AtomicU32>,
    uac_ref: Arc<AtomicBool>,
) {
    let _mmcss = MmcssThreadGuard::enter("Capture");
    let mut dxgi_opt = DxgiDesktopCapturer::open(None).ok();
    let mut wgc_opt = if dxgi_opt.is_none() {
        WgcCapturer::open_primary().ok()
    } else {
        None
    };

    let device = if let Some(d) = &dxgi_opt {
        d.d3d11_device().clone()
    } else if let Some(w) = &wgc_opt {
        w.d3d11_device().clone()
    } else {
        return;
    };
    let context = if let Some(d) = &dxgi_opt {
        d.d3d11_context().clone()
    } else if let Some(w) = &wgc_opt {
        w.d3d11_context().clone()
    } else {
        return;
    };

    let (src_w, src_h) = dxgi_opt
        .as_ref()
        .map(DesktopCapturer::output_dimensions)
        .or_else(|| wgc_opt.as_ref().map(DesktopCapturer::output_dimensions))
        .unwrap_or((negotiated.width, negotiated.height));

    let Ok(mut converter) = D3D11VideoConverter::new(
        device.clone(),
        &context,
        src_w,
        src_h,
        negotiated.width,
        negotiated.height,
        negotiated.hdr_mode != HdrMode::Sdr8Bit,
    ) else {
        return;
    };

    let Ok(enc) = MfEncodeThread::spawn(
        device,
        EncoderConfig {
            width: negotiated.width,
            height: negotiated.height,
            fps: negotiated.refresh_hz.round() as u32,
            bitrate_kbps: bitrate_ref.load(Ordering::Relaxed),
            codec,
            hdr_mode: negotiated.hdr_mode,
        },
    ) else {
        return;
    };

    let pacer = AdaptivePacer::new(AdaptivePacerConfig::default());
    let mut frame_id = 1u32;
    let mut last_bitrate = bitrate_ref.load(Ordering::Relaxed);

    while !stop.load(Ordering::Relaxed) && !panic_flag.load(Ordering::Relaxed) {
        if paused.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }

        let cur_bitrate = bitrate_ref.load(Ordering::Relaxed);
        if cur_bitrate != last_bitrate {
            enc.update_bitrate_kbps(cur_bitrate);
            last_bitrate = cur_bitrate;
        }

        let status = if let Some(dx) = &mut dxgi_opt {
            match dx.acquire_next_frame(16) {
                Ok(CaptureStatus::AccessLost) => {
                    if let Ok(reopened) = DxgiDesktopCapturer::open(None) {
                        *dx = reopened;
                    } else if let Ok(wgc) = WgcCapturer::open_primary() {
                        wgc_opt = Some(wgc);
                        dxgi_opt = None;
                    }
                    continue;
                }
                Ok(st) => st,
                Err(_) => {
                    if let Ok(wgc) = WgcCapturer::open_primary() {
                        wgc_opt = Some(wgc);
                        dxgi_opt = None;
                    }
                    continue;
                }
            }
        } else if let Some(wgc) = &mut wgc_opt {
            match wgc.acquire_next_frame(16) {
                Ok(st) => st,
                Err(_) => continue,
            }
        } else {
            break;
        };

        let CaptureStatus::Frame(captured) = status else {
            if matches!(status, CaptureStatus::SecureDesktopActive) {
                uac_ref.store(true, Ordering::Release);
            }
            continue;
        };
        uac_ref.store(false, Ordering::Release);

        let Some(dst) = client_addr_ref.lock().ok().and_then(|g| *g) else {
            continue;
        };

        let Ok(surface) = converter.convert_to_ring_surface(&captured.texture, captured.format)
        else {
            continue;
        };
        let force_idr = idr_requested.swap(false, Ordering::AcqRel);
        let Ok(pkt) = enc.encode_surface(surface, captured.capture_timestamp_us, force_idr) else {
            continue;
        };
        encode_us_ref.store(
            pkt.encode_time_us.min(u32::MAX as u64) as u32,
            Ordering::Relaxed,
        );

        let approx_data = pkt.data.len().div_ceil(DEFAULT_MAX_SHARD_BYTES);
        let parity =
            compute_parity_shards(approx_data, if pkt.is_keyframe { 20 } else { 15 }).max(1);
        let Ok(shards) = packetize_video_frame(
            frame_id,
            pkt.capture_timestamp_us,
            &pkt.data,
            DEFAULT_MAX_SHARD_BYTES,
            parity,
        ) else {
            continue;
        };
        frame_id = frame_id.wrapping_add(1);

        let window = pacer.window_for_packet_count(shards.len());
        let step_delay = if shards.len() > 1 && !window.is_zero() {
            window / (shards.len() as u32)
        } else {
            Duration::ZERO
        };

        for (idx, shard) in shards.into_iter().enumerate() {
            let mut flags = 0u8;
            if pkt.is_keyframe {
                flags |= packet_flags::KEYFRAME;
            }
            if shard.is_parity {
                flags |= packet_flags::PARITY;
            }
            let seq = seq_ref.fetch_add(1, Ordering::Relaxed);
            let hdr = UdpHeader::new(PacketType::VideoShard, flags, session_id, seq);
            let payload = shard.to_plaintext_payload();
            if let Ok(dgram) =
                seal_udp_packet(&aead_key, PacketDirection::HostToClient, &hdr, &payload)
            {
                let _ = tx_sock.send_to(&dgram, dst);
            }
            if !step_delay.is_zero() && idx > 0 {
                std::thread::sleep(step_delay);
            }
        }
    }
}
