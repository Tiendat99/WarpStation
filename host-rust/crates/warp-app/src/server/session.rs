//! Active streaming session orchestrator:
//! Out-of-process `--guardian`, `Ctrl+Alt+Shift+R` panic hotkey, `OsPerfTuner`, `FocusDisplaySession`,
//! `EmbeddedXInputShim` / `SendInput`, DXGI/WGC -> D3D11 -> MF HW MFT video loop,
//! WASAPI -> Opus `N-1` audio loop, 15s Instant Resume grace window, and `NativeProcessTracker`.

use std::net::{SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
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
    compute_parity_shards, new_aead_cipher, open_with_cipher, packet_flags, packetize_video_frame,
    seal_with_cipher,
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
    GamepadToKbMouseMapper, OptionalViGemAdapter, SendInputInjector,
};
use warp_win::power::{HighResTimer, MmcssThreadGuard, OsPerfTunerGuard};
#[cfg(test)]
use warp_win::process::is_pid_alive;
use warp_win::watchdog::{GuardianChildGuard, PanicHotkeyGuard, cleanup_shims, format_guid_braced};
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
#[derive(Debug, Clone)]
pub struct NativeProcessTracker {
    #[cfg(test)]
    pub pid: Option<u32>,
    #[allow(dead_code)]
    pub long_app_id: Option<u64>,
}

impl NativeProcessTracker {
    /// Creates a tracker monitoring a specific spawned OS process ID.
    #[cfg(test)]
    #[must_use]
    pub fn from_pid(pid: u32) -> Self {
        Self {
            pid: Some(pid),
            long_app_id: None,
        }
    }

    /// Launches a Steam game via `steam://rungameid/<LongAppID>` (`ShellExecuteW`).
    pub fn launch_steam_rungameid(long_app_id: u64) -> Result<Self, String> {
        let uri = format!("steam://rungameid/{long_app_id}");
        shell_open_target(&uri, None)?;
        Ok(Self {
            #[cfg(test)]
            pid: None,
            long_app_id: Some(long_app_id),
        })
    }

    /// Launches Steam Big Picture Mode via `steam://open/bigpicture`.
    pub fn launch_steam_big_picture() -> Result<(), String> {
        shell_open_target("steam://open/bigpicture", None)
    }

    /// Launches a launcher URI (`com.epicgames.launcher://`, `uplay://`, `shell:AppsFolder\...`)
    /// or Windows `.lnk` shortcut directly via `ShellExecuteW`.
    pub fn launch_uri(uri: &str) -> Result<(), String> {
        shell_open_target(uri, None)
    }

    /// Launches a non-Steam game `.exe` directly in its parent working directory.
    pub fn launch_executable(exe_path: &Path, launch_options: &str) -> Result<(), String> {
        let exe_str = exe_path.to_string_lossy();
        let params = if launch_options.trim().is_empty() {
            None
        } else {
            Some(launch_options.trim())
        };
        shell_open_target(&exe_str, params)
    }

    /// Returns `true` if a known PID is still alive (or when tracking URI-launched desktop/Steam mode).
    #[cfg(test)]
    #[must_use]
    pub fn is_alive(&self) -> bool {
        match self.pid {
            Some(pid) => is_pid_alive(pid),
            None => true,
        }
    }
}

fn shell_open_target(target: &str, params: Option<&str>) -> Result<(), String> {
    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let target_w: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let params_w: Option<Vec<u16>> =
        params.map(|p| p.encode_utf16().chain(std::iter::once(0)).collect());
    let work_dir_w: Option<Vec<u16>> = if target.contains("://") {
        None
    } else {
        std::path::Path::new(target)
            .parent()
            .filter(|p| p.is_dir())
            .map(|p| {
                p.to_string_lossy()
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect()
            })
    };
    // SAFETY: Invokes Windows shell `ShellExecuteW` with null-terminated UTF-16 strings.
    let rc = unsafe {
        ShellExecuteW(
            0 as HWND,
            op.as_ptr(),
            target_w.as_ptr(),
            params_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            work_dir_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            1,
        )
    };
    if (rc as isize) <= 32 {
        return Err(format!(
            "ShellExecuteW({target}) failed with code {}",
            rc as isize
        ));
    }
    Ok(())
}

/// State machine enforcing the 15-second Instant Resume grace period (`docs/PLAN.md`).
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
    pub focus_dpi_scale_percent: u32,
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

struct SessionRuntime {
    session_id: u32,
    aead_key: [u8; AEAD_KEY_LEN],
    stop_flag: Arc<AtomicBool>,
    panic_triggered: Arc<AtomicBool>,
    paused_flag: AtomicBool,
    idr_requested: AtomicBool,
    client_udp_addr: Mutex<Option<SocketAddr>>,
    resume_state: Mutex<InstantResumeState>,
    shared_packet_seq: AtomicU64,
    target_bitrate_kbps: std::sync::atomic::AtomicU32,
    last_encode_us: std::sync::atomic::AtomicU32,
    measured_capture_fps_x100: std::sync::atomic::AtomicU32,
    owner_socket_id: AtomicU64,
    uac_secure_desktop: AtomicBool,
    gamepad_backend: Mutex<Option<Box<dyn GamepadBackend>>>,
    rumble_queue: Mutex<Vec<GamepadRumble>>,
    pointer_shape_queue: Mutex<Vec<warp_proto::control::ControlMessage>>,
    last_pointer_shape_id: std::sync::atomic::AtomicU32,
}

/// Owned streaming runtime coordinating worker threads, guards, and atomic teardown.
pub struct ActiveStreamSession {
    pub info: StartedSessionInfo,
    pub client_uuid: String,
    pub game_id: String,
    runtime: Arc<SessionRuntime>,
    guardian: Option<GuardianChildGuard>,
    _panic_hotkey: PanicHotkeyGuard,
    _perf_tuner: OsPerfTunerGuard,
    focus_session: Option<FocusDisplaySession>,
    shim_journal_path: PathBuf,
    workers: Vec<JoinHandle<()>>,
}

/// Computes aspect-preserving output dimensions fitting `(src_w, src_h)` inside `(max_w, max_h)`
/// rounded to multiples of 8 (minimum `64x64`) so mirroring a physical monitor
/// never stretches horizontally on a phone with a different aspect ratio.
#[must_use]
pub fn fit_dimensions_preserving_aspect(
    src_w: u32,
    src_h: u32,
    max_w: u32,
    max_h: u32,
) -> (u32, u32) {
    let sw = src_w.max(2) as f64;
    let sh = src_h.max(2) as f64;
    let mw = max_w.max(64) as f64;
    let mh = max_h.max(64) as f64;
    let scale = (mw / sw).min(mh / sh).min(1.0);
    let raw_w = (sw * scale).round() as u32;
    let raw_h = (sh * scale).round() as u32;
    let out_w = ((raw_w + 4) / 8).max(2) * 8;
    let out_h = ((raw_h + 4) / 8).max(2) * 8;
    (out_w.max(64), out_h.max(64))
}

fn primary_monitor_dimensions() -> Option<(u32, u32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN,
        };
        // SAFETY: Read-only Win32 query for primary display pixel dimensions.
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        if w > 0 && h > 0 {
            return Some((w as u32, h as u32));
        }
    }
    None
}

impl ActiveStreamSession {
    /// Initializes OS guards, FOCUS mode, controller backend, UDP AEAD media/input socket,
    /// and video/audio/input worker threads.
    pub fn start(paths: &PortablePaths, params: SessionStartParams) -> Result<Self, String> {
        let mut aead_key = [0u8; AEAD_KEY_LEN];
        OsRng.fill_bytes(&mut aead_key);

        let host_hdr_active = warp_win::watchdog::is_output_hdr_active(None);
        let allow_hdr = params.hdr_mode == HdrMode::Hdr10 && host_hdr_active;
        crate::logger::log_info(&format!(
            "Session {} color negotiation: client_hdr={:?}, host_hdr_active={host_hdr_active}, allow_hdr={allow_hdr}",
            params.session_id, params.hdr_mode
        ));
        let mut negotiated =
            DisplayNegotiator::negotiate(&params.display_profile, &params.focus_mode, allow_hdr);

        let guardian = std::env::current_exe()
            .ok()
            .and_then(|exe| GuardianChildGuard::spawn(&exe, &paths.root_data_dir).ok());

        let panic_triggered = Arc::new(AtomicBool::new(false));
        let panic_hotkey = PanicHotkeyGuard::start(Arc::clone(&panic_triggered));
        let perf_tuner = OsPerfTunerGuard::activate(params.enable_power_plan_tweak);

        let focus_session = FocusDisplaySession::activate_with_dpi(
            &paths.active_focus_snapshot_json,
            &params.display_profile,
            &params.focus_mode,
            allow_hdr,
            params.focus_dpi_scale_percent,
        )
        .map_err(|e| format!("FocusDisplaySession::activate: {e}"))?;

        let prev_power_guid = perf_tuner
            .previous_power_scheme()
            .as_ref()
            .map(format_guid_braced);
        let wlan_guids: Vec<String> = perf_tuner
            .wlan_disabled_interfaces()
            .iter()
            .map(format_guid_braced)
            .collect();
        focus_session.record_perf_tuner_snapshot(prev_power_guid, wlan_guids);

        let focus_actually_active = focus_session.is_virtual_display_active();
        let virtual_gdi_name = if focus_actually_active {
            focus_session.driver().gdi_device_name.clone()
        } else {
            None
        };
        if !focus_actually_active && let Some((mon_w, mon_h)) = primary_monitor_dimensions() {
            // Physical monitor mirroring: lock negotiated stream size to the monitor's exact aspect ratio
            // so clients NEVER receive a horizontally stretched frame!
            let (fit_w, fit_h) =
                fit_dimensions_preserving_aspect(mon_w, mon_h, negotiated.width, negotiated.height);
            negotiated.width = fit_w;
            negotiated.height = fit_h;
            negotiated.aspect_ratio = (fit_w as f32) / (fit_h.max(1) as f32);
        }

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
            ControllerMode::SendInputKbMouse => Box::new(GamepadToKbMouseMapper::default()),
        };

        let udp_socket = UdpSocket::bind(("0.0.0.0", params.udp_bind_port))
            .map_err(|e| format!("bind UDP port {}: {e}", params.udp_bind_port))?;
        let udp_port = udp_socket
            .local_addr()
            .map_err(|e| format!("udp local_addr: {e}"))?
            .port();
        let _ = udp_socket.set_read_timeout(Some(Duration::from_millis(20)));

        let runtime = Arc::new(SessionRuntime {
            session_id: params.session_id,
            aead_key,
            stop_flag: Arc::new(AtomicBool::new(false)),
            panic_triggered,
            paused_flag: AtomicBool::new(false),
            idr_requested: AtomicBool::new(true),
            client_udp_addr: Mutex::new(None),
            resume_state: Mutex::new(InstantResumeState::Active),
            shared_packet_seq: AtomicU64::new(1),
            target_bitrate_kbps: std::sync::atomic::AtomicU32::new(
                params.initial_bitrate_kbps.max(6_000),
            ),
            last_encode_us: std::sync::atomic::AtomicU32::new(0),
            measured_capture_fps_x100: std::sync::atomic::AtomicU32::new(0),
            owner_socket_id: AtomicU64::new(0),
            uac_secure_desktop: AtomicBool::new(false),
            gamepad_backend: Mutex::new(Some(gamepad)),
            rumble_queue: Mutex::new(Vec::new()),
            pointer_shape_queue: Mutex::new(Vec::new()),
            last_pointer_shape_id: std::sync::atomic::AtomicU32::new(0),
        });

        let mut workers = Vec::new();

        // Worker 1: UDP AEAD Input + 200ms AIMD ABR Telemetry receiver.
        {
            let rx_sock = udp_socket
                .try_clone()
                .map_err(|e| format!("clone udp rx: {e}"))?;
            let rt = Arc::clone(&runtime);
            let initial_kbps = params.initial_bitrate_kbps;

            workers.push(
                std::thread::Builder::new()
                    .name("warp-udp-input".into())
                    .spawn(move || run_input_telemetry_loop(rx_sock, initial_kbps, &rt))
                    .map_err(|e| format!("spawn warp-udp-input: {e}"))?,
            );
        }

        // Worker 2: WASAPI 3-Tier Loopback + 10ms Opus In-Band FEC / N-1 Redundancy sender.
        {
            let tx_sock = udp_socket
                .try_clone()
                .map_err(|e| format!("clone udp audio: {e}"))?;
            let rt = Arc::clone(&runtime);
            let audio_iso = params.focus_mode.audio_first_isolation;

            workers.push(
                std::thread::Builder::new()
                    .name("warp-audio-tx".into())
                    .spawn(move || run_audio_loop(tx_sock, audio_iso, &rt))
                    .map_err(|e| format!("spawn warp-audio-tx: {e}"))?,
            );
        }

        // Worker 3: DXGI DuplicateOutput1 (+WGC fallback) -> D3D11 -> MF HW MFT -> FEC -> Paced UDP.
        {
            let tx_sock = udp_socket;
            let rt = Arc::clone(&runtime);
            let neg_clone = negotiated.clone();
            let codec = params.codec;

            workers.push(
                std::thread::Builder::new()
                    .name("warp-video-tx".into())
                    .spawn(move || run_video_loop(tx_sock, neg_clone, codec, virtual_gdi_name, &rt))
                    .map_err(|e| format!("spawn warp-video-tx: {e}"))?,
            );
        }

        let info = StartedSessionInfo {
            session_id: params.session_id,
            udp_port,
            aead_key,
            negotiated,
            focus_active: focus_actually_active,
        };

        Ok(Self {
            info,
            client_uuid: params.client_uuid,
            game_id: params.game_id,
            runtime,
            guardian,
            _panic_hotkey: panic_hotkey,
            _perf_tuner: perf_tuner,
            focus_session: Some(focus_session),
            shim_journal_path: paths.active_shims_json.clone(),
            workers,
        })
    }

    /// Drains any pending XInput rumble motor events produced by the running game.
    #[must_use]
    pub fn drain_rumbles(&self) -> Vec<GamepadRumble> {
        self.runtime
            .rumble_queue
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default()
    }

    /// Drains pending reliable `ControlMessage::PointerShape` updates for TLS delivery.
    #[must_use]
    pub fn drain_pointer_shapes(&self) -> Vec<warp_proto::control::ControlMessage> {
        self.runtime
            .pointer_shape_queue
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default()
    }

    /// Records the TLS control socket ID currently owning this streaming session.
    pub fn set_owner_socket_id(&self, socket_id: u64) {
        self.runtime
            .owner_socket_id
            .store(socket_id, Ordering::Release);
    }

    /// Returns the TLS control socket ID currently owning this streaming session.
    #[must_use]
    pub fn owner_socket_id(&self) -> u64 {
        self.runtime.owner_socket_id.load(Ordering::Acquire)
    }

    /// Builds a live `ControlMessage::HostTelemetry` snapshot for Android HUD updates.
    #[must_use]
    pub fn host_telemetry_message(&self) -> warp_proto::control::ControlMessage {
        let measured = self
            .runtime
            .measured_capture_fps_x100
            .load(Ordering::Relaxed);
        let fallback_hz = {
            let hz = self.info.negotiated.refresh_hz;
            let safe_hz = if hz.is_finite() && hz > 0.0 {
                hz.round().min(1000.0) as u32
            } else {
                60
            };
            safe_hz.saturating_mul(100)
        };
        warp_proto::control::ControlMessage::HostTelemetry {
            session_id: self.info.session_id,
            encode_time_us: self.runtime.last_encode_us.load(Ordering::Relaxed),
            capture_fps_x100: if measured > 0 { measured } else { fallback_hz },
            bitrate_kbps: self.runtime.target_bitrate_kbps.load(Ordering::Relaxed),
            uac_secure_desktop: self.runtime.uac_secure_desktop.load(Ordering::Relaxed),
            focus_active: self.info.focus_active,
        }
    }

    /// Requests an immediate IDR keyframe from the video encoder.
    pub fn request_idr(&self) {
        self.runtime.idr_requested.store(true, Ordering::Release);
    }

    /// Enters the 15-second Instant Resume grace pause without tearing down Focus/Game/Shims.
    pub fn pause_for_grace(&self) {
        self.runtime.paused_flag.store(true, Ordering::Release);
        if let Ok(mut st) = self.runtime.resume_state.lock() {
            *st = st.enter_grace(Instant::now());
        }
    }

    /// Resumes an active session if the client reconnects inside the 15-second grace window.
    #[must_use]
    pub fn try_resume(&self) -> bool {
        let ok = if let Ok(mut st) = self.runtime.resume_state.lock() {
            let next = st.try_resume(Instant::now());
            *st = next;
            next == InstantResumeState::Active
        } else {
            false
        };
        if ok {
            self.runtime.paused_flag.store(false, Ordering::Release);
            self.runtime.idr_requested.store(true, Ordering::Release);
        }
        ok
    }

    /// Returns `true` if `Ctrl+Alt+Shift+R` panic hotkey fired or 15s resume grace expired.
    #[must_use]
    pub fn should_terminate(&self) -> bool {
        if self.runtime.panic_triggered.load(Ordering::Acquire) {
            return true;
        }
        if let Ok(mut st) = self.runtime.resume_state.lock() {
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
        self.runtime.stop_flag.store(true, Ordering::Release);
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
        if let Ok(mut guard) = self.runtime.gamepad_backend.lock() {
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

fn run_input_telemetry_loop(rx_sock: UdpSocket, initial_kbps: u32, rt: &SessionRuntime) {
    let _mmcss = MmcssThreadGuard::enter("Games");
    let cipher = new_aead_cipher(&rt.aead_key);
    let mut replay = ReplayWindow::default();
    let mut injector = SendInputInjector::default();
    let mut abr = AimdAbrController::new(initial_kbps, AbrConfig::default());
    let mut buf = [0u8; 2048];
    let mut qos_attached = false;
    let mut _qos_guard = None;

    while !rt.stop_flag.load(Ordering::Relaxed) && !rt.panic_triggered.load(Ordering::Relaxed) {
        match rx_sock.recv_from(&mut buf) {
            Ok((len, src_addr)) => {
                let Ok((hdr, payload)) =
                    open_with_cipher(&cipher, PacketDirection::ClientToHost, &buf[..len])
                else {
                    continue;
                };
                if hdr.session_id != rt.session_id
                    || replay.check_and_record(hdr.packet_seq).is_err()
                {
                    continue;
                }

                if let Ok(mut slot) = rt.client_udp_addr.lock()
                    && slot.as_ref() != Some(&src_addr)
                {
                    *slot = Some(src_addr);
                    let (_status, guard) = attach_qwave_flow(&rx_sock, Some(src_addr));
                    _qos_guard = guard;
                    qos_attached = true;
                }
                let _ = qos_attached;
                if let Ok(mut st) = rt.resume_state.lock()
                    && matches!(*st, InstantResumeState::PausedGrace { .. })
                {
                    *st = st.try_resume(Instant::now());
                    if *st == InstantResumeState::Active {
                        rt.paused_flag.store(false, Ordering::Release);
                        rt.idr_requested.store(true, Ordering::Release);
                    }
                }

                match hdr.packet_type {
                    PacketType::InputEvent => {
                        if let Ok(pkt) = InputPacket::decode(&payload) {
                            match &pkt.event {
                                InputEventKind::Gamepad(gp_state) => {
                                    if let Ok(mut lock) = rt.gamepad_backend.lock()
                                        && let Some(backend) = lock.as_mut()
                                    {
                                        let _ = backend.set_state(gp_state);
                                    }
                                }
                                other => {
                                    let _ = injector.inject(other);
                                }
                            }
                        }
                    }
                    PacketType::TelemetryFeedback => {
                        if let Ok(fb) = TelemetryFeedback::decode(&payload)
                            && let Some(new_kbps) = abr.on_feedback(&fb)
                        {
                            rt.target_bitrate_kbps.store(new_kbps, Ordering::Release);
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
        if let Ok(mut lock) = rt.gamepad_backend.lock()
            && let Some(backend) = lock.as_mut()
        {
            let events = backend.poll_rumble();
            if !events.is_empty()
                && let Ok(mut q) = rt.rumble_queue.lock()
            {
                q.extend(events);
            }
        }
    }
}

fn run_audio_loop(tx_sock: UdpSocket, audio_first_isolation: bool, rt: &SessionRuntime) {
    let _mmcss = MmcssThreadGuard::enter("Pro Audio");
    let mut capturer =
        match WasapiLoopbackCapturer::open(WasapiCaptureRequest::PreferIsolatedEndpoint {
            audio_first_isolation,
        }) {
            Ok(c) => c,
            Err(err) => {
                crate::logger::log_error(&format!("WASAPI audio capture open failed: {err}"));
                return;
            }
        };
    let mut opus = match OpusEncoderWrapper::new(128_000, 5) {
        Ok(o) => o,
        Err(err) => {
            crate::logger::log_error(&format!("Opus encoder init failed: {err}"));
            return;
        }
    };
    let mut red = AudioRedundancyEncoder::default();
    let cipher = new_aead_cipher(&rt.aead_key);
    let start = Instant::now();

    while !rt.stop_flag.load(Ordering::Relaxed) && !rt.panic_triggered.load(Ordering::Relaxed) {
        if rt.paused_flag.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let Ok(frames) = capturer.read_10ms_frames(25) else {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        };
        let Some(dst) = rt.client_udp_addr.lock().ok().and_then(|g| *g) else {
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
                let seq = rt.shared_packet_seq.fetch_add(1, Ordering::Relaxed);
                let hdr = UdpHeader::new(PacketType::AudioFrame, flags, rt.session_id, seq);
                if let Ok(dgram) =
                    seal_with_cipher(&cipher, PacketDirection::HostToClient, &hdr, &payload)
                {
                    let _ = tx_sock.send_to(&dgram, dst);
                }
            }
        }
    }
}

fn run_video_loop(
    tx_sock: UdpSocket,
    negotiated: NegotiatedDisplayMode,
    codec: VideoCodec,
    virtual_gdi_name: Option<String>,
    rt: &SessionRuntime,
) {
    let _mmcss = MmcssThreadGuard::enter("Capture");
    let cipher = new_aead_cipher(&rt.aead_key);
    let pacing_timer = HighResTimer::new().ok();
    let mut dxgi_opt = match DxgiDesktopCapturer::open(virtual_gdi_name.as_deref()) {
        Ok(d) => Some(d),
        Err(err) => {
            crate::logger::log_warn(&format!(
                "DXGI capture open failed, falling back to WGC: {err}"
            ));
            None
        }
    };
    let mut wgc_opt = if dxgi_opt.is_none() {
        match WgcCapturer::open_primary() {
            Ok(w) => Some(w),
            Err(err) => {
                crate::logger::log_error(&format!("WGC capture fallback open failed: {err}"));
                None
            }
        }
    } else {
        None
    };

    let mut device = if let Some(d) = &dxgi_opt {
        d.d3d11_device().clone()
    } else if let Some(w) = &wgc_opt {
        w.d3d11_device().clone()
    } else {
        return;
    };
    let mut context = if let Some(d) = &dxgi_opt {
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

    // Double-check aspect ratio against actual captured surface dimensions so `VideoProcessorBlt`
    // never stretches a 16:9 monitor frame into a 20:9 buffer.
    let (enc_w, enc_h) =
        fit_dimensions_preserving_aspect(src_w, src_h, negotiated.width, negotiated.height);

    let safe_fps = if negotiated.refresh_hz.is_finite() && negotiated.refresh_hz > 0.0 {
        negotiated.refresh_hz.round().clamp(1.0, 240.0) as u32
    } else {
        60
    };
    let mut converter = match D3D11VideoConverter::new_with_fps(
        device.clone(),
        &context,
        src_w,
        src_h,
        enc_w,
        enc_h,
        negotiated.hdr_mode != HdrMode::Sdr8Bit,
        safe_fps,
    ) {
        Ok(mut c) => {
            c.set_output_hdr(negotiated.hdr_mode == HdrMode::Hdr10);
            c
        }
        Err(err) => {
            crate::logger::log_error(&format!("D3D11 video converter init failed: {err}"));
            return;
        }
    };
    let mut enc = match MfEncodeThread::spawn(
        device.clone(),
        EncoderConfig {
            width: enc_w,
            height: enc_h,
            fps: safe_fps,
            bitrate_kbps: rt.target_bitrate_kbps.load(Ordering::Relaxed),
            codec,
            hdr_mode: negotiated.hdr_mode,
        },
    ) {
        Ok(e) => e,
        Err(err) => {
            crate::logger::log_error(&format!("Media Foundation encoder init failed: {err}"));
            return;
        }
    };

    let pacer = AdaptivePacer::new(AdaptivePacerConfig::default());
    let mut frame_id = 1u32;
    let mut last_bitrate = rt.target_bitrate_kbps.load(Ordering::Relaxed);
    let mut fps_window_start = Instant::now();
    let mut fps_window_frames = 0u32;

    while !rt.stop_flag.load(Ordering::Relaxed) && !rt.panic_triggered.load(Ordering::Relaxed) {
        if rt.paused_flag.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }

        let cur_bitrate = rt.target_bitrate_kbps.load(Ordering::Relaxed);
        if cur_bitrate != last_bitrate {
            enc.update_bitrate_kbps(cur_bitrate);
            last_bitrate = cur_bitrate;
        }

        let status = if let Some(dx) = &mut dxgi_opt {
            match dx.acquire_next_frame(16) {
                Ok(CaptureStatus::AccessLost) => {
                    if let Ok(reopened) = DxgiDesktopCapturer::open(virtual_gdi_name.as_deref()) {
                        *dx = reopened;
                        std::thread::sleep(Duration::from_millis(16));
                    } else if let Ok(wgc) = WgcCapturer::open_primary() {
                        device = wgc.d3d11_device().clone();
                        context = wgc.d3d11_context().clone();
                        let (nw, nh) = wgc.output_dimensions();
                        let (ew, eh) = fit_dimensions_preserving_aspect(
                            nw,
                            nh,
                            negotiated.width,
                            negotiated.height,
                        );
                        if let (Ok(mut new_conv), Ok(new_enc)) = (
                            D3D11VideoConverter::new_with_fps(
                                device.clone(),
                                &context,
                                nw,
                                nh,
                                ew,
                                eh,
                                negotiated.hdr_mode != HdrMode::Sdr8Bit,
                                safe_fps,
                            ),
                            MfEncodeThread::spawn(
                                device.clone(),
                                EncoderConfig {
                                    width: ew,
                                    height: eh,
                                    fps: safe_fps,
                                    bitrate_kbps: cur_bitrate,
                                    codec,
                                    hdr_mode: negotiated.hdr_mode,
                                },
                            ),
                        ) {
                            new_conv.set_output_hdr(negotiated.hdr_mode == HdrMode::Hdr10);
                            converter = new_conv;
                            enc = new_enc;
                            wgc_opt = Some(wgc);
                            dxgi_opt = None;
                            rt.idr_requested.store(true, Ordering::Release);
                        } else {
                            crate::logger::log_error("Failed to rebuild pipeline for WGC fallback");
                            std::thread::sleep(Duration::from_millis(50));
                        }
                    } else {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    continue;
                }
                Ok(st) => st,
                Err(err) => {
                    crate::logger::log_warn(&format!("DXGI acquire error: {err}"));
                    if let Ok(wgc) = WgcCapturer::open_primary() {
                        device = wgc.d3d11_device().clone();
                        context = wgc.d3d11_context().clone();
                        let (nw, nh) = wgc.output_dimensions();
                        let (ew, eh) = fit_dimensions_preserving_aspect(
                            nw,
                            nh,
                            negotiated.width,
                            negotiated.height,
                        );
                        if let (Ok(mut new_conv), Ok(new_enc)) = (
                            D3D11VideoConverter::new_with_fps(
                                device.clone(),
                                &context,
                                nw,
                                nh,
                                ew,
                                eh,
                                negotiated.hdr_mode != HdrMode::Sdr8Bit,
                                safe_fps,
                            ),
                            MfEncodeThread::spawn(
                                device.clone(),
                                EncoderConfig {
                                    width: ew,
                                    height: eh,
                                    fps: safe_fps,
                                    bitrate_kbps: cur_bitrate,
                                    codec,
                                    hdr_mode: negotiated.hdr_mode,
                                },
                            ),
                        ) {
                            new_conv.set_output_hdr(negotiated.hdr_mode == HdrMode::Hdr10);
                            converter = new_conv;
                            enc = new_enc;
                            wgc_opt = Some(wgc);
                            dxgi_opt = None;
                            rt.idr_requested.store(true, Ordering::Release);
                        } else {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                    } else {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    continue;
                }
            }
        } else if let Some(wgc) = &mut wgc_opt {
            match wgc.acquire_next_frame(16) {
                Ok(st) => st,
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(16));
                    continue;
                }
            }
        } else {
            break;
        };

        let captured = match status {
            CaptureStatus::Frame(captured) => captured,
            CaptureStatus::PointerOnly(ptr_update) => {
                if let Some(dst) = rt.client_udp_addr.lock().ok().and_then(|g| *g) {
                    emit_pointer_update(&tx_sock, dst, rt, &ptr_update);
                }
                continue;
            }
            CaptureStatus::SecureDesktopActive => {
                rt.uac_secure_desktop.store(true, Ordering::Release);
                std::thread::sleep(Duration::from_millis(40));
                continue;
            }
            _ => continue,
        };
        rt.uac_secure_desktop.store(false, Ordering::Release);

        let Some(dst) = rt.client_udp_addr.lock().ok().and_then(|g| *g) else {
            continue;
        };

        // Stream decoupled hardware cursor: position over UDP (tiny), bitmap shape over reliable TLS.
        if let Some(ptr_update) = &captured.pointer {
            emit_pointer_update(&tx_sock, dst, rt, ptr_update);
        }

        let Ok(surface) = converter.convert_to_ring_surface(&captured.texture, captured.format)
        else {
            continue;
        };
        let force_idr = rt.idr_requested.swap(false, Ordering::AcqRel);
        let Ok(pkt) = enc.encode_surface(surface, captured.capture_timestamp_us, force_idr) else {
            continue;
        };
        rt.last_encode_us.store(
            pkt.encode_time_us.min(u32::MAX as u64) as u32,
            Ordering::Relaxed,
        );
        fps_window_frames = fps_window_frames.saturating_add(1);
        let fps_elapsed = fps_window_start.elapsed();
        if fps_elapsed >= Duration::from_secs(1) {
            let fps_x100 =
                ((fps_window_frames as f64 * 100.0) / fps_elapsed.as_secs_f64()).round() as u32;
            rt.measured_capture_fps_x100
                .store(fps_x100, Ordering::Relaxed);
            fps_window_frames = 0;
            fps_window_start = Instant::now();
        }

        let approx_data = pkt.data.len().div_ceil(DEFAULT_MAX_SHARD_BYTES);
        let max_parity = 255usize.saturating_sub(approx_data);
        if max_parity == 0 {
            crate::logger::log_warn(&format!(
                "Encoded frame too large for RS(255) FEC ({} bytes, {approx_data} shards); trimming bitrate & requesting IDR",
                pkt.data.len()
            ));
            let lowered = cur_bitrate.saturating_mul(85) / 100;
            rt.target_bitrate_kbps
                .store(lowered.max(6_000), Ordering::Relaxed);
            rt.idr_requested.store(true, Ordering::Release);
            continue;
        }
        let parity = compute_parity_shards(approx_data, if pkt.is_keyframe { 20 } else { 15 })
            .max(1)
            .min(max_parity);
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

        let offsets = pacer.compute_offsets(shards.len());
        let frame_tx_start = Instant::now();

        for (idx, shard) in shards.into_iter().enumerate() {
            if let Some(&target_offset) = offsets.get(idx)
                && !target_offset.is_zero()
            {
                let deadline = frame_tx_start + target_offset;
                let now = Instant::now();
                if deadline > now {
                    let remaining = deadline.duration_since(now);
                    if let Some(timer) = &pacing_timer
                        && remaining > Duration::from_micros(350)
                    {
                        timer.sleep(remaining - Duration::from_micros(200));
                    }
                    while Instant::now() < deadline {
                        std::hint::spin_loop();
                    }
                }
            }
            let mut flags = 0u8;
            if pkt.is_keyframe {
                flags |= packet_flags::KEYFRAME;
            }
            if shard.is_parity {
                flags |= packet_flags::PARITY;
            }
            let seq = rt.shared_packet_seq.fetch_add(1, Ordering::Relaxed);
            let hdr = UdpHeader::new(PacketType::VideoShard, flags, rt.session_id, seq);
            let payload = shard.to_plaintext_payload();
            if let Ok(dgram) =
                seal_with_cipher(&cipher, PacketDirection::HostToClient, &hdr, &payload)
            {
                let _ = tx_sock.send_to(&dgram, dst);
            }
        }
    }
}

fn emit_pointer_update(
    tx_sock: &UdpSocket,
    dst: SocketAddr,
    rt: &SessionRuntime,
    ptr_update: &warp_proto::media::PointerUpdate,
) {
    let cipher = new_aead_cipher(&rt.aead_key);
    // 1. Send tiny position-only PointerUpdate over UDP (never fragmented / never truncated).
    let pos_only = warp_proto::media::PointerUpdate {
        visible: ptr_update.visible,
        x: ptr_update.x,
        y: ptr_update.y,
        hotspot_x: ptr_update.hotspot_x,
        hotspot_y: ptr_update.hotspot_y,
        shape_id: ptr_update.shape_id,
        width: 0,
        height: 0,
        bgra_pixels: Vec::new(),
    };
    if let Ok(ptr_payload) = pos_only.encode() {
        let seq = rt.shared_packet_seq.fetch_add(1, Ordering::Relaxed);
        let hdr = UdpHeader::new(PacketType::PointerUpdate, 0, rt.session_id, seq);
        if let Ok(dgram) =
            seal_with_cipher(&cipher, PacketDirection::HostToClient, &hdr, &ptr_payload)
        {
            let _ = tx_sock.send_to(&dgram, dst);
        }
    }

    // 2. Push bitmap shape reliably over TLS whenever shape_id changes (capped at 128x128).
    if !ptr_update.bgra_pixels.is_empty()
        && ptr_update.shape_id != 0
        && ptr_update.width > 0
        && ptr_update.height > 0
        && ptr_update.width <= 128
        && ptr_update.height <= 128
        && rt.last_pointer_shape_id.load(Ordering::Acquire) != ptr_update.shape_id
    {
        rt.last_pointer_shape_id
            .store(ptr_update.shape_id, Ordering::Release);
        let msg = warp_proto::control::ControlMessage::PointerShape {
            shape_id: ptr_update.shape_id,
            width: ptr_update.width,
            height: ptr_update.height,
            hotspot_x: ptr_update.hotspot_x,
            hotspot_y: ptr_update.hotspot_y,
            bgra_hex: warp_proto::encode_hex_lower(&ptr_update.bgra_pixels),
        };
        if let Ok(mut q) = rt.pointer_shape_queue.lock() {
            // Keep only the latest pending shape so slow TLS links never build cursor lag.
            q.clear();
            q.push(msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_dimensions_preserves_monitor_aspect_ratio_on_wide_phones() {
        // 16:9 physical monitor mirrored onto 20:9 phone -> MUST remain 16:9 (1920x1080), never 2400x1080!
        assert_eq!(
            fit_dimensions_preserving_aspect(1920, 1080, 2400, 1080),
            (1920, 1080)
        );
        // 16:9 1440p monitor downscaled into 1080p-tall phone -> 1920x1080 exact 16:9!
        assert_eq!(
            fit_dimensions_preserving_aspect(2560, 1440, 2400, 1080),
            (1920, 1080)
        );
        // 16:10 monitor into 20:9 phone -> 1728x1080 (~1.60), preserving aspect!
        let (w, h) = fit_dimensions_preserving_aspect(1920, 1200, 2400, 1080);
        let src_r = 1920.0 / 1200.0;
        let out_r = w as f64 / h as f64;
        assert!(
            (src_r - out_r).abs() < 0.02,
            "ratio mismatch: {src_r} vs {out_r}"
        );
        // Native 20:9 FOCUS virtual display stays 2400x1080.
        assert_eq!(
            fit_dimensions_preserving_aspect(2400, 1080, 2400, 1080),
            (2400, 1080)
        );
    }
}
