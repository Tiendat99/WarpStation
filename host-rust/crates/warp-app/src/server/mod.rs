//! Host control + pairing server (`TCP TLS 1.3`) and UDP AEAD streaming orchestrator (`docs/PLAN.md`).

pub mod clipboard;
pub mod session;
pub mod tls;

use std::collections::BTreeMap;
#[cfg(test)]
use std::net::SocketAddr;
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand_core::{OsRng, RngCore};
use rustls::{ServerConnection, StreamOwned};
use warp_proto::control::{ArtworkKind, ControlMessage, GameEntry, UpdatePhase};
use warp_proto::discovery::{LAN_DISCOVERY_PROBE_MAGIC, LanDiscoveryBeacon};
use warp_proto::pairing::{
    CertFingerprint, PairingMessage, QR_TOKEN_TTL_SECS, QrPairingPayload, generate_qr_token,
    verify_pairing_proof,
};
use warp_proto::{DEFAULT_DISCOVERY_PORT, PROTOCOL_VERSION};
use warp_proto::{decode_hex, encode_hex_lower};
use warp_steam::artwork::GeneratedArtSet;
use warp_stream::display::{VddBackendKind, detect_vdd_backend};
use warp_win::network::enumerate_host_network;

use crate::config::{HostConfig, PortablePaths};
use crate::server::clipboard::ClipboardSyncState;
use crate::server::session::{ActiveStreamSession, SessionStartParams};
use crate::server::tls::{
    FramedJsonStream, HostTlsIdentity, PairedClientRecord, PairedClientStore, PolledFrame,
};
use crate::updater::{
    OFFICIAL_UPDATE_REPO, StagedHostUpdate, check_latest_release, download_and_stage_update,
};

struct PairingChallengeState {
    client_uuid: String,
    device_name: String,
    client_nonce: [u8; 16],
    host_nonce: [u8; 16],
    client_fp: CertFingerprint,
}

/// Auxiliary host metadata per game (executable/URI launch spec and generated artwork files)
/// kept server-side for `StartSession` and `GetArtwork`.
#[derive(Debug, Clone)]
pub struct ServerGameAssetMeta {
    pub long_app_id: u64,
    pub launch_via_steam: bool,
    pub exe_path: PathBuf,
    pub launch_uri: Option<String>,
    pub launch_args: String,
    pub art_set: Option<GeneratedArtSet>,
}

#[derive(Debug, Clone)]
struct PendingSecret {
    secret: String,
    expires_at: Instant,
}

struct ServerSharedState {
    paths: PortablePaths,
    config: Mutex<HostConfig>,
    identity: HostTlsIdentity,
    host_uuid: String,
    host_name: String,
    paired_store: Mutex<PairedClientStore>,
    pending_qr: Mutex<Option<PendingSecret>>,
    prev_qr: Mutex<Option<PendingSecret>>,
    games_catalog: Mutex<Vec<GameEntry>>,
    game_assets: Mutex<BTreeMap<String, ServerGameAssetMeta>>,
    active_session: Mutex<Option<ActiveStreamSession>>,
    next_session_id: AtomicU32,
    next_socket_id: AtomicU64,
    clipboard: Mutex<ClipboardSyncState>,
    clipboard_seq: AtomicU64,
    pending_update_restart: Mutex<Option<StagedHostUpdate>>,
    update_in_progress: AtomicBool,
}

/// Running background TLS 1.3 control + pairing server for `warp-station.exe`.
pub struct WarpHostServer {
    #[cfg(test)]
    local_addr: SocketAddr,
    stop_flag: Arc<AtomicBool>,
    shared: Arc<ServerSharedState>,
    accept_thread: Option<JoinHandle<()>>,
    discovery_thread: Option<JoinHandle<()>>,
}

impl WarpHostServer {
    /// Binds TCP TLS 1.3 control port and starts accepting Android pairing/session connections.
    pub fn start(
        paths: PortablePaths,
        config: HostConfig,
        bind_control_port: u16,
    ) -> Result<Self, String> {
        let host_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "WarpStation".to_string());
        let identity = HostTlsIdentity::load_or_generate(&paths.certs_dir, &host_name)?;
        let paired_store = PairedClientStore::load_or_default(&paths.paired_clients_json);

        let host_uuid = format!(
            "host-{}",
            &identity.cert_fingerprint_sha256[..16.min(identity.cert_fingerprint_sha256.len())]
        );

        let listener = TcpListener::bind(("0.0.0.0", bind_control_port))
            .map_err(|e| format!("bind TCP control port {bind_control_port}: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("set_nonblocking control listener: {e}"))?;
        #[cfg(test)]
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("control local_addr: {e}"))?;

        let shared = Arc::new(ServerSharedState {
            paths,
            config: Mutex::new(config),
            identity,
            host_uuid,
            host_name,
            paired_store: Mutex::new(paired_store),
            pending_qr: Mutex::new(None),
            prev_qr: Mutex::new(None),
            games_catalog: Mutex::new(Vec::new()),
            game_assets: Mutex::new(BTreeMap::new()),
            active_session: Mutex::new(None),
            next_session_id: AtomicU32::new(1),
            next_socket_id: AtomicU64::new(1),
            clipboard: Mutex::new(ClipboardSyncState::default()),
            clipboard_seq: AtomicU64::new(1),
            pending_update_restart: Mutex::new(None),
            update_in_progress: AtomicBool::new(false),
        });

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let shared_clone = Arc::clone(&shared);

        let active_clients = Arc::new(AtomicUsize::new(0));
        const MAX_CONCURRENT_CLIENTS: usize = 16;

        let accept_thread = std::thread::Builder::new()
            .name("warp-tls-accept".into())
            .spawn(move || {
                while !stop_clone.load(Ordering::Relaxed) {
                    // Poll active session health (`PanicHotkey` or expired 15s grace).
                    if let Ok(mut guard) = shared_clone.active_session.lock() {
                        if let Some(sess) = guard.as_ref() {
                            if sess.should_terminate() {
                                if let Some(s) = guard.take() {
                                    s.stop();
                                }
                            }
                        }
                    }

                    match listener.accept() {
                        Ok((tcp, _peer)) => {
                            let reserved = {
                                let mut ok = false;
                                let mut cur = active_clients.load(Ordering::Acquire);
                                while cur < MAX_CONCURRENT_CLIENTS {
                                    match active_clients.compare_exchange_weak(
                                        cur,
                                        cur + 1,
                                        Ordering::AcqRel,
                                        Ordering::Acquire,
                                    ) {
                                        Ok(_) => {
                                            ok = true;
                                            break;
                                        }
                                        Err(actual) => cur = actual,
                                    }
                                }
                                ok
                            };
                            if !reserved {
                                drop(tcp);
                                continue;
                            }
                            let st = Arc::clone(&shared_clone);
                            let ctr = Arc::clone(&active_clients);
                            let sf = Arc::clone(&stop_clone);
                            let spawn_res = std::thread::Builder::new()
                                .name("warp-tls-client".into())
                                .spawn(move || {
                                    if let Err(err) = handle_tls_client(tcp, st, sf) {
                                        crate::logger::log_warn(&format!(
                                            "TLS client ended: {err}"
                                        ));
                                    }
                                    ctr.fetch_sub(1, Ordering::AcqRel);
                                });
                            if spawn_res.is_err() {
                                active_clients.fetch_sub(1, Ordering::AcqRel);
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        Err(e) => {
                            crate::logger::log_error(&format!("TLS accept error: {e}"));
                            break;
                        }
                    }
                }
            })
            .map_err(|e| format!("spawn warp-tls-accept: {e}"))?;

        let discovery_thread = if bind_control_port != 0 {
            let stop_disc = Arc::clone(&stop_flag);
            let shared_disc = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("warp-lan-discovery".into())
                .spawn(move || run_lan_discovery_responder(stop_disc, shared_disc))
                .ok()
        } else {
            None
        };

        Ok(Self {
            #[cfg(test)]
            local_addr,
            stop_flag,
            shared,
            accept_thread: Some(accept_thread),
            discovery_thread,
        })
    }

    /// Returns the bound TLS control socket address (`ip:port`).
    #[cfg(test)]
    #[must_use]
    pub const fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Returns Host TLS certificate SHA-256 hex fingerprint.
    #[cfg(test)]
    #[must_use]
    pub fn cert_fingerprint_hex(&self) -> &str {
        &self.shared.identity.cert_fingerprint_sha256
    }

    /// Generates an ephemeral 128-bit QR pairing payload containing all active LAN/VPN IPv4 addresses,
    /// TLS fingerprint, MAC address, and secret token valid for `QR_TOKEN_TTL_SECS` (120s).
    #[must_use]
    pub fn begin_qr_pairing(&self) -> QrPairingPayload {
        let token = generate_qr_token();
        if let Ok(mut guard) = self.shared.pending_qr.lock() {
            if let Some(mut old) = guard.take() {
                // Keep prior QR token alive briefly (60s) so scans near rotation boundary still succeed.
                old.expires_at = Instant::now() + Duration::from_secs(60);
                if let Ok(mut prev) = self.shared.prev_qr.lock() {
                    *prev = Some(old);
                }
            }
            *guard = Some(PendingSecret {
                secret: token.clone(),
                expires_at: Instant::now() + Duration::from_secs(QR_TOKEN_TTL_SECS),
            });
        }
        let net = enumerate_host_network();
        let control_port = self
            .shared
            .config
            .lock()
            .map(|c| c.control_port)
            .unwrap_or(warp_proto::DEFAULT_CONTROL_PORT);
        QrPairingPayload {
            host_uuid: self.shared.host_uuid.clone(),
            host_name: self.shared.host_name.clone(),
            addresses: net.ipv4_addresses,
            control_port,
            host_fingerprint_hex: self.shared.identity.cert_fingerprint_sha256.clone(),
            mac_address: net.primary_mac,
            pairing_token: token,
            ttl_secs: QR_TOKEN_TTL_SECS,
        }
    }

    /// Updates cached server configuration cleanly.
    pub fn update_config(&self, next: HostConfig) {
        if let Ok(mut guard) = self.shared.config.lock() {
            *guard = next;
        }
    }

    /// Replaces the advertised game library and backing artwork/executable map.
    pub fn set_game_catalog(
        &self,
        games: Vec<GameEntry>,
        assets: BTreeMap<String, ServerGameAssetMeta>,
    ) {
        if let Ok(mut guard) = self.shared.games_catalog.lock() {
            *guard = games;
        }
        if let Ok(mut guard) = self.shared.game_assets.lock() {
            *guard = assets;
        }
    }

    /// Returns `true` when an active streaming session is running.
    #[must_use]
    pub fn is_streaming(&self) -> bool {
        self.shared
            .active_session
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    /// Takes a staged remote-triggered update so the app can swap & relaunch cleanly.
    pub fn take_pending_update_restart(&self) -> Option<StagedHostUpdate> {
        self.shared
            .pending_update_restart
            .lock()
            .ok()
            .and_then(|mut g| g.take())
    }

    /// Returns the list of currently paired Android devices.
    #[must_use]
    pub fn paired_clients(&self) -> Vec<PairedClientRecord> {
        self.shared
            .paired_store
            .lock()
            .map(|s| s.clients.clone())
            .unwrap_or_default()
    }

    /// Revokes a paired Android device and persists `./data/paired_clients.json`.
    pub fn revoke_paired_client(&self, client_uuid: &str) -> bool {
        let Ok(mut store) = self.shared.paired_store.lock() else {
            return false;
        };
        let removed = store.revoke(client_uuid);
        if removed {
            let _ = store.save(&self.shared.paths.paired_clients_json);
        }
        removed
    }

    /// Stops accepting connections and tears down any live stream session cleanly.
    #[cfg(test)]
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.accept_thread.take() {
            let _ = h.join();
        }
        if let Some(h) = self.discovery_thread.take() {
            let _ = h.join();
        }
        if let Ok(mut sess) = self.shared.active_session.lock() {
            if let Some(s) = sess.take() {
                s.stop();
            }
        }
    }
}

impl Drop for WarpHostServer {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

fn handle_tls_client(
    tcp: TcpStream,
    shared: Arc<ServerSharedState>,
    stop_flag: Arc<AtomicBool>,
) -> Result<(), String> {
    let _ = tcp.set_nonblocking(false);
    let _ = tcp.set_read_timeout(Some(Duration::from_millis(20)));
    let socket_conn_id = shared.next_socket_id.fetch_add(1, Ordering::Relaxed);
    let conn = ServerConnection::new(Arc::clone(&shared.identity.server_config))
        .map_err(|e| format!("ServerConnection::new: {e}"))?;
    let mut stream = FramedJsonStream::new(StreamOwned::new(conn, tcp));

    let mut pairing_ctx: Option<PairingChallengeState> = None;
    let mut authenticated_uuid: Option<String> = None;
    let mut owns_session_id: Option<u32> = None;
    let mut failed_pair_attempts: u8 = 0;
    let mut last_telemetry_push = Instant::now();

    while !stop_flag.load(Ordering::Acquire) {
        // Only push rumble/telemetry/clipboard to authenticated paired clients.
        if authenticated_uuid.is_some() {
            let (rumbles, pointer_shapes, telemetry_due) = shared
                .active_session
                .lock()
                .ok()
                .and_then(|g| {
                    g.as_ref().map(|sess| {
                        let r = sess.drain_rumbles();
                        let ps = sess.drain_pointer_shapes();
                        let t = if last_telemetry_push.elapsed() >= Duration::from_millis(500) {
                            Some(sess.host_telemetry_message())
                        } else {
                            None
                        };
                        (r, ps, t)
                    })
                })
                .unwrap_or_default();
            for rumble in rumbles {
                stream.write_control(&ControlMessage::RumbleEvent {
                    controller_index: rumble.slot,
                    low_freq_motor: rumble.left_motor,
                    high_freq_motor: rumble.right_motor,
                })?;
            }
            for shape_msg in pointer_shapes {
                stream.write_control(&shape_msg)?;
            }
            if let Some(telemetry_msg) = telemetry_due {
                last_telemetry_push = Instant::now();
                stream.write_control(&telemetry_msg)?;
                if let Ok(mut cb) = shared.clipboard.lock()
                    && let Some(text) = cb.poll_local_change()
                {
                    let seq = shared.clipboard_seq.fetch_add(1, Ordering::Relaxed);
                    stream.write_control(&ControlMessage::ClipboardSync {
                        text,
                        sequence: seq,
                    })?;
                }
            }
        }

        let raw = match stream.try_read_raw_payload()? {
            PolledFrame::Frame(bytes) => bytes,
            PolledFrame::Idle => continue,
            PolledFrame::Eof => break,
        };
        // Distinguish PairingMessage (`{"step": ...}`) vs ControlMessage (`{"type": ...}`).
        if let Ok(pair_msg) = serde_json::from_slice::<PairingMessage>(&raw) {
            match pair_msg {
                PairingMessage::Request {
                    client_uuid,
                    device_name,
                    client_nonce_hex,
                    client_cert_fingerprint,
                } => {
                    if failed_pair_attempts >= 5 {
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("Too many failed pairing attempts".into()),
                        })?;
                        break;
                    }
                    let Ok(nonce_bytes) = decode_hex(&client_nonce_hex) else {
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("Invalid client nonce format".into()),
                        })?;
                        continue;
                    };
                    if nonce_bytes.len() != 16 {
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("invalid client nonce length".into()),
                        })?;
                        continue;
                    }
                    let mut client_nonce = [0u8; 16];
                    client_nonce.copy_from_slice(&nonce_bytes);
                    let mut host_nonce = [0u8; 16];
                    OsRng.fill_bytes(&mut host_nonce);
                    let Ok(client_fp) = CertFingerprint::from_hex_str(&client_cert_fingerprint)
                    else {
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("Invalid client certificate fingerprint".into()),
                        })?;
                        continue;
                    };

                    pairing_ctx = Some(PairingChallengeState {
                        client_uuid,
                        device_name,
                        client_nonce,
                        host_nonce,
                        client_fp,
                    });

                    stream.write_json(&PairingMessage::Challenge {
                        host_uuid: shared.host_uuid.clone(),
                        host_name: shared.host_name.clone(),
                        host_nonce_hex: encode_hex_lower(&host_nonce),
                        host_cert_fingerprint: shared.identity.cert_fingerprint_sha256.clone(),
                        pin_ttl_secs: QR_TOKEN_TTL_SECS,
                    })?;
                }
                PairingMessage::Verify {
                    client_uuid,
                    proof_hex,
                } => {
                    let Some(PairingChallengeState {
                        client_uuid: ctx_uuid,
                        device_name,
                        client_nonce: c_nonce,
                        host_nonce: h_nonce,
                        client_fp,
                    }) = pairing_ctx.take()
                    else {
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("no active pairing challenge".into()),
                        })?;
                        continue;
                    };

                    if ctx_uuid != client_uuid {
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("client UUID mismatch".into()),
                        })?;
                        continue;
                    }

                    let Ok(proof_bytes) = decode_hex(&proof_hex) else {
                        failed_pair_attempts = failed_pair_attempts.saturating_add(1);
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("Invalid proof encoding".into()),
                        })?;
                        continue;
                    };
                    if proof_bytes.len() != 32 {
                        failed_pair_attempts = failed_pair_attempts.saturating_add(1);
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("invalid proof length".into()),
                        })?;
                        continue;
                    }
                    let mut proof = [0u8; 32];
                    proof.copy_from_slice(&proof_bytes);

                    let verified = {
                        let now = Instant::now();
                        // Hold both locks across check+consume so concurrent clients cannot reuse one QR token.
                        let mut p_cur = shared.pending_qr.lock().ok();
                        let mut p_prev = shared.prev_qr.lock().ok();
                        let matches_secret = |opt: &Option<PendingSecret>| {
                            opt.as_ref()
                                .filter(|p| now <= p.expires_at)
                                .is_some_and(|p| {
                                    verify_pairing_proof(
                                        &p.secret,
                                        &c_nonce,
                                        &h_nonce,
                                        &client_fp,
                                        &shared.identity.cert_fingerprint,
                                        &proof,
                                    )
                                    .unwrap_or(false)
                                })
                        };
                        let ok = p_cur.as_deref().is_some_and(matches_secret)
                            || p_prev.as_deref().is_some_and(matches_secret);
                        if ok {
                            if let Some(ref mut g) = p_cur {
                                **g = None;
                            }
                            if let Some(ref mut g) = p_prev {
                                **g = None;
                            }
                        }
                        ok
                    };

                    if verified {
                        failed_pair_attempts = 0;
                        let now_ms = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);
                        if let Ok(mut store) = shared.paired_store.lock() {
                            store.upsert(PairedClientRecord {
                                client_uuid: client_uuid.clone(),
                                device_name,
                                cert_fingerprint_hex: encode_hex_lower(&client_fp.0),
                                paired_unix_ms: now_ms,
                            });
                            let _ = store.save(&shared.paths.paired_clients_json);
                        }
                        authenticated_uuid = Some(client_uuid);
                        stream.write_json(&PairingMessage::Result {
                            paired: true,
                            reason: None,
                        })?;
                    } else {
                        failed_pair_attempts = failed_pair_attempts.saturating_add(1);
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("QR code expired or invalid".into()),
                        })?;
                        if failed_pair_attempts >= 5 {
                            break;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }

        let Ok(ctrl) = serde_json::from_slice::<ControlMessage>(&raw) else {
            let _ = stream.write_control(&ControlMessage::Error {
                code: "INVALID_MESSAGE".into(),
                message: "Malformed control frame".into(),
            });
            continue;
        };
        if !matches!(ctrl, ControlMessage::Hello { .. }) && authenticated_uuid.is_none() {
            let _ = stream.write_control(&ControlMessage::Error {
                code: "UNAUTHORIZED".into(),
                message: "Please authenticate with Hello before sending commands".into(),
            });
            break;
        }
        match ctrl {
            ControlMessage::Hello { peer_uuid, .. } => {
                let authorized = shared
                    .paired_store
                    .lock()
                    .map(|s| s.contains_uuid(&peer_uuid))
                    .unwrap_or(false);
                if !authorized {
                    stream.write_control(&ControlMessage::Error {
                        code: "UNAUTHORIZED".into(),
                        message: "client not paired with this WarpStation host".into(),
                    })?;
                    break;
                }
                authenticated_uuid = Some(peer_uuid);
                let focus_vdd_available =
                    detect_vdd_backend().kind != VddBackendKind::SoftFocusFallback;
                stream.write_control(&ControlMessage::HelloAck {
                    protocol_version: PROTOCOL_VERSION,
                    host_name: shared.host_name.clone(),
                    host_uuid: shared.host_uuid.clone(),
                    focus_vdd_available,
                    host_version: env!("CARGO_PKG_VERSION").to_string(),
                })?;
            }
            ControlMessage::ListGames => {
                let games = shared
                    .games_catalog
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                stream.write_control(&ControlMessage::GameLibrary { games })?;
            }
            ControlMessage::GetArtwork { game_id, kind } => {
                let art_path = shared.game_assets.lock().ok().and_then(|map| {
                    let meta = map.get(&game_id)?;
                    let art = meta.art_set.as_ref()?;
                    Some(match kind {
                        ArtworkKind::Poster => art.poster_path.clone(),
                        ArtworkKind::Grid => art.grid_path.clone(),
                        ArtworkKind::Hero => art.hero_path.clone(),
                        ArtworkKind::Logo => art.logo_path.clone(),
                        ArtworkKind::Icon => art.icon_path.clone(),
                    })
                });
                match art_path.and_then(|p| std::fs::read(p).ok()) {
                    Some(bytes) => {
                        stream.write_control(&ControlMessage::ArtworkData {
                            game_id,
                            kind,
                            mime_type: "image/png".to_string(),
                            data_base64: encode_base64_std(&bytes),
                        })?;
                    }
                    None => {
                        stream.write_control(&ControlMessage::Error {
                            code: "ARTWORK_NOT_FOUND".into(),
                            message: format!("Artwork {kind:?} unavailable for {game_id}"),
                        })?;
                    }
                }
            }
            ControlMessage::CheckHostUpdate => {
                let current_version = env!("CARGO_PKG_VERSION").to_string();
                let msg = match check_latest_release(OFFICIAL_UPDATE_REPO, &current_version) {
                    Ok(info) => ControlMessage::HostUpdateStatus {
                        current_version: info.current_version,
                        latest_version: Some(info.latest_version),
                        update_available: info.update_available,
                        phase: if info.update_available {
                            UpdatePhase::Idle
                        } else {
                            UpdatePhase::UpToDate
                        },
                        progress_pct: 100,
                        changelog: Some(info.changelog),
                        error: None,
                    },
                    Err(err) => ControlMessage::HostUpdateStatus {
                        current_version,
                        latest_version: None,
                        update_available: false,
                        phase: UpdatePhase::Failed,
                        progress_pct: 0,
                        changelog: None,
                        error: Some(err),
                    },
                };
                stream.write_control(&msg)?;
            }
            ControlMessage::TriggerHostUpdate { .. } => {
                let current_version = env!("CARGO_PKG_VERSION").to_string();
                let is_busy = shared
                    .active_session
                    .lock()
                    .map(|g| g.is_some())
                    .unwrap_or(false);
                if is_busy {
                    stream.write_control(&ControlMessage::HostUpdateStatus {
                        current_version,
                        latest_version: None,
                        update_available: false,
                        phase: UpdatePhase::Failed,
                        progress_pct: 0,
                        changelog: None,
                        error: Some(
                            "Cannot update Windows Host while a game stream is active".into(),
                        ),
                    })?;
                    continue;
                }
                if shared
                    .update_in_progress
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    stream.write_control(&ControlMessage::HostUpdateStatus {
                        current_version,
                        latest_version: None,
                        update_available: false,
                        phase: UpdatePhase::Downloading,
                        progress_pct: 0,
                        changelog: None,
                        error: Some("An update is already in progress".into()),
                    })?;
                    continue;
                }
                let _reset_guard = UpdateFlagGuard(&shared.update_in_progress);
                match check_latest_release(OFFICIAL_UPDATE_REPO, &current_version) {
                    Ok(info) if !info.update_available => {
                        stream.write_control(&ControlMessage::HostUpdateStatus {
                            current_version: info.current_version,
                            latest_version: Some(info.latest_version),
                            update_available: false,
                            phase: UpdatePhase::UpToDate,
                            progress_pct: 100,
                            changelog: Some(info.changelog),
                            error: None,
                        })?;
                    }
                    Ok(info) => {
                        let latest_tag = info.latest_version.clone();
                        let changelog = info.changelog.clone();
                        let stage_res = download_and_stage_update(
                            &info,
                            &shared.paths.updates_dir,
                            |phase, pct| {
                                let _ = stream.write_control(&ControlMessage::HostUpdateStatus {
                                    current_version: current_version.clone(),
                                    latest_version: Some(latest_tag.clone()),
                                    update_available: true,
                                    phase,
                                    progress_pct: pct,
                                    changelog: Some(changelog.clone()),
                                    error: None,
                                });
                            },
                        );
                        match stage_res {
                            Ok(staged) => {
                                if let Ok(mut guard) = shared.pending_update_restart.lock() {
                                    *guard = Some(staged);
                                }
                                stream.write_control(&ControlMessage::HostUpdateStatus {
                                    current_version,
                                    latest_version: Some(info.latest_version),
                                    update_available: true,
                                    phase: UpdatePhase::Restarting,
                                    progress_pct: 100,
                                    changelog: Some(info.changelog),
                                    error: None,
                                })?;
                            }
                            Err(err) => {
                                stream.write_control(&ControlMessage::HostUpdateStatus {
                                    current_version,
                                    latest_version: Some(info.latest_version),
                                    update_available: true,
                                    phase: UpdatePhase::Failed,
                                    progress_pct: 0,
                                    changelog: None,
                                    error: Some(err),
                                })?;
                            }
                        }
                    }
                    Err(err) => {
                        stream.write_control(&ControlMessage::HostUpdateStatus {
                            current_version,
                            latest_version: None,
                            update_available: false,
                            phase: UpdatePhase::Failed,
                            progress_pct: 0,
                            changelog: None,
                            error: Some(err),
                        })?;
                    }
                }
            }
            ControlMessage::StartSession {
                game_id,
                display_profile,
                focus_mode,
                bitrate_kbps,
                codec,
                hdr_mode,
                controller_mode,
                ..
            } => {
                let session_id = shared.next_session_id.fetch_add(1, Ordering::Relaxed);
                let client_uuid = display_profile.client_uuid.clone();
                let (
                    default_bitrate,
                    media_port,
                    enable_power_plan_tweak,
                    opt_in_vigem,
                    focus_dpi_scale_percent,
                ) = shared
                    .config
                    .lock()
                    .map(|c| {
                        (
                            c.default_bitrate_kbps,
                            c.media_port,
                            c.enable_power_plan_tweak,
                            c.opt_in_vigem,
                            c.focus_dpi_scale_percent,
                        )
                    })
                    .unwrap_or((30_000, warp_proto::DEFAULT_MEDIA_PORT, false, false, 150));
                let asset_meta = shared
                    .game_assets
                    .lock()
                    .ok()
                    .and_then(|m| m.get(&game_id).cloned());
                let params = SessionStartParams {
                    session_id,
                    client_uuid,
                    game_id: game_id.clone(),
                    game_exe: asset_meta.as_ref().map(|m| m.exe_path.clone()),
                    display_profile,
                    focus_mode,
                    initial_bitrate_kbps: if bitrate_kbps == 0 {
                        default_bitrate
                    } else {
                        bitrate_kbps
                    },
                    codec,
                    hdr_mode,
                    controller_mode,
                    enable_power_plan_tweak,
                    opt_in_vigem,
                    focus_dpi_scale_percent,
                    udp_bind_port: media_port,
                };

                // Stop any existing session first so binding `media_port` never hits EADDRINUSE.
                if let Ok(mut guard) = shared.active_session.lock()
                    && let Some(old) = guard.take()
                {
                    old.stop();
                }
                match ActiveStreamSession::start(&shared.paths, params) {
                    Ok(session) => {
                        let started_id = session.info.session_id;
                        session.set_owner_socket_id(socket_conn_id);
                        let ack = ControlMessage::StartSessionAck {
                            session_id: started_id,
                            udp_port: session.info.udp_port,
                            aead_session_key_hex: encode_hex_lower(&session.info.aead_key),
                            negotiated_width: session.info.negotiated.width,
                            negotiated_height: session.info.negotiated.height,
                            negotiated_fps: session.info.negotiated.refresh_hz.round().max(1.0)
                                as u32,
                            codec,
                            hdr_mode: session.info.negotiated.hdr_mode,
                            focus_active: session.info.focus_active,
                        };
                        if let Ok(mut guard) = shared.active_session.lock() {
                            *guard = Some(session);
                        }
                        owns_session_id = Some(started_id);
                        match resolve_launch_action(&game_id, asset_meta.as_ref()) {
                            ResolvedLaunchAction::SteamBigPicture => {
                                let _ = crate::server::session::NativeProcessTracker::launch_steam_big_picture();
                            }
                            ResolvedLaunchAction::SteamRunGameId(app_id) => {
                                let _ = crate::server::session::NativeProcessTracker::launch_steam_rungameid(app_id);
                            }
                            ResolvedLaunchAction::Uri(uri) => {
                                let _ =
                                    crate::server::session::NativeProcessTracker::launch_uri(&uri);
                            }
                            ResolvedLaunchAction::DirectExe { exe_path, args } => {
                                let _ =
                                    crate::server::session::NativeProcessTracker::launch_executable(
                                        &exe_path, &args,
                                    );
                            }
                            ResolvedLaunchAction::None => {}
                        }
                        stream.write_control(&ack)?;
                    }
                    Err(err) => {
                        crate::logger::log_error(&format!("Session start failed: {err}"));
                        stream.write_control(&ControlMessage::Error {
                            code: "SESSION_START_FAILED".into(),
                            message: err,
                        })?;
                    }
                }
            }
            ControlMessage::StopSession { .. } => {
                if let Ok(mut guard) = shared.active_session.lock() {
                    if let Some(old) = guard.take() {
                        old.stop();
                    }
                }
            }
            ControlMessage::RequestIdr { .. } => {
                if let Ok(guard) = shared.active_session.lock() {
                    if let Some(sess) = guard.as_ref() {
                        sess.request_idr();
                    }
                }
            }
            ControlMessage::Heartbeat { timestamp_us } => {
                stream.write_control(&ControlMessage::HeartbeatAck { timestamp_us })?;
                if let Ok(mut cb) = shared.clipboard.lock() {
                    if let Some(text) = cb.poll_local_change() {
                        stream.write_control(&ControlMessage::ClipboardSync {
                            text,
                            sequence: timestamp_us,
                        })?;
                    }
                }
            }
            ControlMessage::ClipboardSync { text, .. } => {
                if let Ok(mut cb) = shared.clipboard.lock() {
                    let _ = cb.apply_remote_text(&text);
                }
            }
            ControlMessage::SessionResumeCheck { client_uuid } => {
                if let Ok(guard) = shared.active_session.lock()
                    && let Some(sess) = guard.as_ref()
                    && sess.client_uuid == client_uuid
                    && sess.try_resume()
                {
                    sess.set_owner_socket_id(socket_conn_id);
                    owns_session_id = Some(sess.info.session_id);
                    stream.write_control(&ControlMessage::SessionResumeAvailable {
                        session_id: sess.info.session_id,
                        game_id: sess.game_id.clone(),
                        udp_port: sess.info.udp_port,
                    })?;
                }
            }
            _ => {}
        }
    }

    // Only pause the live session if this exact socket is still the active owner
    // (prevents a delayed EOF on an old socket from pausing a newly resumed socket).
    if let Some(sid) = owns_session_id
        && let Ok(guard) = shared.active_session.lock()
        && let Some(sess) = guard.as_ref()
        && sess.info.session_id == sid
        && sess.owner_socket_id() == socket_conn_id
    {
        sess.pause_for_grace();
    }
    Ok(())
}

struct UpdateFlagGuard<'a>(&'a AtomicBool);
impl Drop for UpdateFlagGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn run_lan_discovery_responder(stop_flag: Arc<AtomicBool>, shared: Arc<ServerSharedState>) {
    let sock = match UdpSocket::bind(("0.0.0.0", DEFAULT_DISCOVERY_PORT)) {
        Ok(s) => s,
        Err(err) => {
            crate::logger::log_warn(&format!(
                "LAN discovery responder could not bind port {DEFAULT_DISCOVERY_PORT}: {err}"
            ));
            return;
        }
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(250)));
    let mut buf = [0u8; 256];
    while !stop_flag.load(Ordering::Relaxed) {
        let Ok((n, src)) = sock.recv_from(&mut buf) else {
            continue;
        };
        if n >= LAN_DISCOVERY_PROBE_MAGIC.len()
            && &buf[..LAN_DISCOVERY_PROBE_MAGIC.len()] == LAN_DISCOVERY_PROBE_MAGIC
        {
            let net = enumerate_host_network();
            let (control_port, media_port) = shared
                .config
                .lock()
                .map(|c| (c.control_port, c.media_port))
                .unwrap_or((
                    warp_proto::DEFAULT_CONTROL_PORT,
                    warp_proto::DEFAULT_MEDIA_PORT,
                ));
            let busy = shared
                .active_session
                .lock()
                .map(|g| g.is_some())
                .unwrap_or(false);
            let beacon = LanDiscoveryBeacon {
                host_uuid: shared.host_uuid.clone(),
                host_name: shared.host_name.clone(),
                protocol_version: PROTOCOL_VERSION,
                control_port,
                media_port,
                mac_address: net.primary_mac,
                busy,
                addresses: net.ipv4_addresses,
            };
            if let Ok(payload) = serde_json::to_vec(&beacon) {
                let _ = sock.send_to(&payload, src);
            }
        }
    }
}

fn encode_base64_std(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Deterministic launch dispatch resolved from `game_id` and `ServerGameAssetMeta`.
/// Strictly prevents non-Steam `DirectExe` entries (even when carrying a non-zero shortcut `long_app_id`)
/// from ever invoking `steam://rungameid/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedLaunchAction {
    SteamBigPicture,
    SteamRunGameId(u64),
    Uri(String),
    DirectExe { exe_path: PathBuf, args: String },
    None,
}

#[must_use]
pub fn resolve_launch_action(
    game_id: &str,
    meta: Option<&ServerGameAssetMeta>,
) -> ResolvedLaunchAction {
    if game_id == "steam_big_picture" {
        return ResolvedLaunchAction::SteamBigPicture;
    }
    let Some(meta) = meta else {
        return ResolvedLaunchAction::None;
    };
    if meta.launch_via_steam && meta.long_app_id > 0 {
        return ResolvedLaunchAction::SteamRunGameId(meta.long_app_id);
    }
    if let Some(uri) = meta.launch_uri.as_deref().filter(|s| !s.is_empty()) {
        return ResolvedLaunchAction::Uri(uri.to_string());
    }
    if meta.exe_path.is_file() {
        return ResolvedLaunchAction::DirectExe {
            exe_path: meta.exe_path.clone(),
            args: meta.launch_args.clone(),
        };
    }
    ResolvedLaunchAction::None
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, ServerName};
    use rustls::{
        ClientConfig, ClientConnection, DigitallySignedStruct, Error as TlsError, SignatureScheme,
        StreamOwned,
    };
    use warp_proto::pairing::{compute_pairing_proof, compute_pin_proof};
    use warp_win::watchdog::{ActiveShimEntry, record_active_shim, run_guardian_loop};

    use super::*;
    use crate::server::session::{INSTANT_RESUME_GRACE, InstantResumeState, NativeProcessTracker};

    #[derive(Debug)]
    struct AcceptPinnedCert(String);

    impl ServerCertVerifier for AcceptPinnedCert {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: rustls::pki_types::UnixTime,
        ) -> Result<ServerCertVerified, TlsError> {
            let fp = encode_hex_lower(&CertFingerprint::from_der(end_entity.as_ref()).0);
            if fp.eq_ignore_ascii_case(&self.0) {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(TlsError::General("pin mismatch".into()))
            }
        }

        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, TlsError> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, TlsError> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![
                SignatureScheme::ECDSA_NISTP256_SHA256,
                SignatureScheme::ED25519,
                SignatureScheme::RSA_PSS_SHA256,
            ]
        }
    }

    #[test]
    fn server_rejects_pairing_when_no_qr_token_active() {
        let root = std::env::temp_dir().join(format!("warp_srv_pair_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = PortablePaths::resolve(Some(&root));
        paths.ensure_dirs().unwrap();

        let server =
            WarpHostServer::start(paths.clone(), HostConfig::default(), 0).expect("start server");

        let client_fp = CertFingerprint([0x42; 32]);
        let client_nonce = [0x11; 16];

        let provider = crate::server::tls::ring_crypto_provider();
        let client_cfg = Arc::new(
            ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(AcceptPinnedCert(
                    server.cert_fingerprint_hex().to_string(),
                )))
                .with_no_client_auth(),
        );

        let connect_addr = SocketAddr::from(([127, 0, 0, 1], server.local_addr().port()));
        let tcp = TcpStream::connect(connect_addr).unwrap();
        let conn =
            ClientConnection::new(client_cfg, ServerName::try_from("localhost").unwrap()).unwrap();
        let mut client = FramedJsonStream::new(StreamOwned::new(conn, tcp));

        client
            .write_json(&PairingMessage::Request {
                client_uuid: "pixel-9-pro".into(),
                device_name: "Pixel 9 Pro".into(),
                client_nonce_hex: encode_hex_lower(&client_nonce),
                client_cert_fingerprint: encode_hex_lower(&client_fp.0),
            })
            .unwrap();

        let challenge_raw = client.read_raw_payload().unwrap().unwrap();
        let PairingMessage::Challenge {
            host_nonce_hex,
            host_cert_fingerprint,
            ..
        } = serde_json::from_slice::<PairingMessage>(&challenge_raw).unwrap()
        else {
            panic!("expected PairingMessage::Challenge");
        };

        let host_nonce: [u8; 16] = decode_hex(&host_nonce_hex).unwrap().try_into().unwrap();
        let host_fp = CertFingerprint::from_hex_str(&host_cert_fingerprint).unwrap();
        let proof =
            compute_pin_proof("123456", &client_nonce, &host_nonce, &client_fp, &host_fp).unwrap();

        client
            .write_json(&PairingMessage::verify_from_bytes("pixel-9-pro", &proof))
            .unwrap();
        let res_raw = client.read_raw_payload().unwrap().unwrap();
        let PairingMessage::Result { paired, .. } = serde_json::from_slice(&res_raw).unwrap()
        else {
            panic!("expected PairingMessage::Result");
        };
        assert!(
            !paired,
            "server must reject pairing without active QR token"
        );

        let saved = PairedClientStore::load_or_default(&paths.paired_clients_json);
        assert!(!saved.contains_uuid("pixel-9-pro"));

        server.stop();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn server_qr_pairing_and_get_artwork_roundtrip() {
        let root = std::env::temp_dir().join(format!("warp_srv_qr_art_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = PortablePaths::resolve(Some(&root));
        paths.ensure_dirs().unwrap();

        let server =
            WarpHostServer::start(paths.clone(), HostConfig::default(), 0).expect("start server");
        let qr_payload = server.begin_qr_pairing();
        let qr_uri = qr_payload.to_uri();
        let parsed_qr = QrPairingPayload::from_uri(&qr_uri).expect("parse QR URI");

        // Prepare cached game artwork and register catalog
        let art = warp_steam::artwork::ensure_game_artwork(
            2_147_483_700,
            "Orbital Quest",
            Path::new("nonexistent.exe"),
            None,
            &warp_steam::scanner::LocalArtworkCandidates::default(),
            &paths.cache_art_dir,
        )
        .unwrap();
        let mut asset_map = BTreeMap::new();
        asset_map.insert(
            "orbital_quest".to_string(),
            ServerGameAssetMeta {
                long_app_id: 0,
                launch_via_steam: false,
                exe_path: PathBuf::from("OrbitalQuest.exe"),
                launch_uri: None,
                launch_args: String::new(),
                art_set: Some(art.clone()),
            },
        );
        server.set_game_catalog(
            vec![GameEntry {
                game_id: "orbital_quest".into(),
                name: "Orbital Quest".into(),
                long_app_id: 0,
                compatibility: warp_proto::control::GameCompatibilityBadge::ZeroDriverXInputReady,
                art_sha256: Some(art.art_sha256.clone()),
            }],
            asset_map,
        );

        let client_fp = CertFingerprint([0x55; 32]);
        let client_nonce = [0x22; 16];
        let provider = crate::server::tls::ring_crypto_provider();
        let client_cfg = Arc::new(
            ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(AcceptPinnedCert(
                    parsed_qr.host_fingerprint_hex.clone(),
                )))
                .with_no_client_auth(),
        );

        let connect_addr = SocketAddr::from(([127, 0, 0, 1], server.local_addr().port()));
        let tcp = TcpStream::connect(connect_addr).unwrap();
        let conn =
            ClientConnection::new(client_cfg, ServerName::try_from("localhost").unwrap()).unwrap();
        let mut client = FramedJsonStream::new(StreamOwned::new(conn, tcp));

        client
            .write_json(&PairingMessage::Request {
                client_uuid: "odin-2".into(),
                device_name: "AYN Odin 2".into(),
                client_nonce_hex: encode_hex_lower(&client_nonce),
                client_cert_fingerprint: encode_hex_lower(&client_fp.0),
            })
            .unwrap();
        let challenge_raw = client.read_raw_payload().unwrap().unwrap();
        let PairingMessage::Challenge {
            host_nonce_hex,
            host_cert_fingerprint,
            ..
        } = serde_json::from_slice::<PairingMessage>(&challenge_raw).unwrap()
        else {
            panic!("expected Challenge");
        };
        let host_nonce: [u8; 16] = decode_hex(&host_nonce_hex).unwrap().try_into().unwrap();
        let host_fp = CertFingerprint::from_hex_str(&host_cert_fingerprint).unwrap();
        let proof = compute_pairing_proof(
            &parsed_qr.pairing_token,
            &client_nonce,
            &host_nonce,
            &client_fp,
            &host_fp,
        )
        .unwrap();
        client
            .write_json(&PairingMessage::verify_from_bytes("odin-2", &proof))
            .unwrap();
        let res_raw = client.read_raw_payload().unwrap().unwrap();
        let PairingMessage::Result { paired, .. } = serde_json::from_slice(&res_raw).unwrap()
        else {
            panic!("expected Result");
        };
        assert!(paired);

        client
            .write_control(&ControlMessage::Hello {
                protocol_version: PROTOCOL_VERSION,
                peer_name: "AYN Odin 2".into(),
                peer_uuid: "odin-2".into(),
            })
            .unwrap();
        assert!(matches!(
            client.read_control().unwrap().unwrap(),
            ControlMessage::HelloAck { .. }
        ));

        client
            .write_control(&ControlMessage::GetArtwork {
                game_id: "orbital_quest".into(),
                kind: ArtworkKind::Hero,
            })
            .unwrap();
        let ControlMessage::ArtworkData {
            game_id,
            kind,
            data_base64,
            ..
        } = client.read_control().unwrap().unwrap()
        else {
            panic!("expected ArtworkData");
        };
        assert_eq!(game_id, "orbital_quest");
        assert_eq!(kind, ArtworkKind::Hero);
        assert!(!data_base64.is_empty());

        server.stop();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn instant_resume_state_enforces_15s_grace_and_native_process_tracker() {
        let t0 = Instant::now();
        let st = InstantResumeState::Active;
        let paused = st.enter_grace(t0);
        assert!(matches!(paused, InstantResumeState::PausedGrace { .. }));
        assert_eq!(
            paused.try_resume(t0 + Duration::from_secs(5)),
            InstantResumeState::Active
        );

        let expired = paused.poll(t0 + INSTANT_RESUME_GRACE);
        assert_eq!(expired, InstantResumeState::Expired);
        assert_eq!(
            expired.try_resume(t0 + Duration::from_secs(20)),
            InstantResumeState::Expired
        );

        let tracker = NativeProcessTracker::from_pid(std::process::id());
        assert!(tracker.is_alive());
    }

    #[test]
    fn guardian_recovers_orphaned_shims_under_500ms_on_parent_kill() {
        let root = std::env::temp_dir().join(format!("warp_guardian_rec_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = PortablePaths::resolve(Some(&root));
        paths.ensure_dirs().unwrap();

        let game_dir = root.join("fake_game");
        std::fs::create_dir_all(&game_dir).unwrap();
        let shim_dest = game_dir.join("xinput1_4.dll");
        let bak_dest = game_dir.join("xinput1_4.dll.warp.bak");
        std::fs::write(&bak_dest, b"original-game-xinput").unwrap();
        let shim_payload = b"warp-temp-shim-bytes";
        std::fs::write(&shim_dest, shim_payload).unwrap();

        // Spawn a benign dummy child representing a Host process that will die unexpectedly.
        let mut dummy_parent = std::process::Command::new("cmd.exe")
            .args(["/C", "ping -n 6 127.0.0.1 >nul"])
            .spawn()
            .expect("spawn dummy process");
        let dead_pid = dummy_parent.id();

        record_active_shim(
            &paths.active_shims_json,
            ActiveShimEntry {
                target_dll_path: shim_dest.clone(),
                shim_sha256: warp_win::sha256_hex(shim_payload),
                backup_original_path: Some(bak_dest.clone()),
                original_sha256: Some(warp_win::sha256_hex(b"original-game-xinput")),
                game_pid: dead_pid,
            },
        )
        .unwrap();

        let focus_snap = paths.active_focus_snapshot_json.clone();
        let shim_journal = paths.active_shims_json.clone();

        let guardian_thread = std::thread::spawn(move || {
            run_guardian_loop(dead_pid, &focus_snap, &shim_journal, None)
        });

        // Allow WaitForMultipleObjects to register parent handle, then kill parent abruptly.
        std::thread::sleep(Duration::from_millis(60));
        let kill_t0 = Instant::now();
        let _ = dummy_parent.kill();
        let _ = dummy_parent.wait();

        let rc = guardian_thread.join().expect("guardian loop finishes");
        let recovery_ms = kill_t0.elapsed();
        assert_eq!(rc, 0);
        assert!(
            recovery_ms < Duration::from_millis(500),
            "guardian recovery exceeded 500ms budget: {recovery_ms:?}"
        );
        assert_eq!(std::fs::read(&shim_dest).unwrap(), b"original-game-xinput");
        assert!(!bak_dest.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn non_steam_direct_exe_with_nonzero_long_app_id_never_launches_steam() {
        let tmp_exe =
            std::env::temp_dir().join(format!("warp_direct_test_{}.exe", std::process::id()));
        std::fs::write(&tmp_exe, b"stub").unwrap();

        let direct_meta = ServerGameAssetMeta {
            long_app_id: 9_876_543_210_987,
            launch_via_steam: false,
            exe_path: tmp_exe.clone(),
            launch_uri: None,
            launch_args: "-windowed".to_string(),
            art_set: None,
        };
        assert_eq!(
            resolve_launch_action("manual_mygame", Some(&direct_meta)),
            ResolvedLaunchAction::DirectExe {
                exe_path: tmp_exe.clone(),
                args: "-windowed".to_string(),
            }
        );

        let steam_meta = ServerGameAssetMeta {
            long_app_id: 1_145_350,
            launch_via_steam: true,
            exe_path: tmp_exe.clone(),
            launch_uri: None,
            launch_args: String::new(),
            art_set: None,
        };
        assert_eq!(
            resolve_launch_action("steam_1145350", Some(&steam_meta)),
            ResolvedLaunchAction::SteamRunGameId(1_145_350)
        );
        assert_eq!(
            resolve_launch_action("steam_big_picture", None),
            ResolvedLaunchAction::SteamBigPicture
        );

        let _ = std::fs::remove_file(&tmp_exe);
    }
}
