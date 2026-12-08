//! Host control + pairing server (`TCP TLS 1.3`) and UDP AEAD streaming orchestrator (`PLAN.md §4.2`).

pub mod clipboard;
pub mod session;
pub mod tls;

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand_core::{OsRng, RngCore};
use rustls::{ServerConnection, StreamOwned};
use warp_proto::PROTOCOL_VERSION;
use warp_proto::control::{ControlMessage, GameEntry};
use warp_proto::pairing::{
    CertFingerprint, PIN_TTL_SECS, PairingMessage, generate_pairing_pin, verify_pin_proof,
};
use warp_proto::{decode_hex, encode_hex_lower};
use warp_stream::display::{VddBackendKind, detect_vdd_backend};

use crate::config::{HostConfig, PortablePaths};
use crate::server::clipboard::ClipboardSyncState;
use crate::server::session::{ActiveStreamSession, SessionStartParams};
use crate::server::tls::{
    FramedJsonStream, HostTlsIdentity, PairedClientRecord, PairedClientStore, PolledFrame,
};

struct PairingChallengeState {
    client_uuid: String,
    device_name: String,
    client_nonce: [u8; 16],
    host_nonce: [u8; 16],
    client_fp: CertFingerprint,
}

#[derive(Debug, Clone)]
struct PendingPin {
    pin: String,
    expires_at: Instant,
}

struct ServerSharedState {
    paths: PortablePaths,
    config: HostConfig,
    identity: HostTlsIdentity,
    host_uuid: String,
    host_name: String,
    paired_store: Mutex<PairedClientStore>,
    pending_pin: Mutex<Option<PendingPin>>,
    games_catalog: Mutex<Vec<GameEntry>>,
    active_session: Mutex<Option<ActiveStreamSession>>,
    next_session_id: AtomicU32,
    clipboard: Mutex<ClipboardSyncState>,
}

/// Running background TLS 1.3 control + pairing server for `warp-station.exe`.
pub struct WarpHostServer {
    #[allow(dead_code)]
    local_addr: SocketAddr,
    stop_flag: Arc<AtomicBool>,
    shared: Arc<ServerSharedState>,
    accept_thread: Option<JoinHandle<()>>,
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
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("control local_addr: {e}"))?;

        let shared = Arc::new(ServerSharedState {
            paths,
            config,
            identity,
            host_uuid,
            host_name,
            paired_store: Mutex::new(paired_store),
            pending_pin: Mutex::new(None),
            games_catalog: Mutex::new(Vec::new()),
            active_session: Mutex::new(None),
            next_session_id: AtomicU32::new(1),
            clipboard: Mutex::new(ClipboardSyncState::default()),
        });

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let shared_clone = Arc::clone(&shared);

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
                            let st = Arc::clone(&shared_clone);
                            std::thread::spawn(move || {
                                let _ = handle_tls_client(tcp, st);
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("spawn warp-tls-accept: {e}"))?;

        Ok(Self {
            local_addr,
            stop_flag,
            shared,
            accept_thread: Some(accept_thread),
        })
    }

    /// Returns the bound TLS control socket address (`ip:port`).
    #[allow(dead_code)]
    #[must_use]
    pub const fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Returns Host TLS certificate SHA-256 hex fingerprint.
    #[must_use]
    pub fn cert_fingerprint_hex(&self) -> &str {
        &self.shared.identity.cert_fingerprint_sha256
    }

    /// Generates a fresh 6-digit PIN valid for `PIN_TTL_SECS` (60s) and returns it for UI display.
    #[must_use]
    pub fn begin_pin_pairing(&self) -> String {
        let pin = generate_pairing_pin();
        if let Ok(mut guard) = self.shared.pending_pin.lock() {
            *guard = Some(PendingPin {
                pin: pin.clone(),
                expires_at: Instant::now() + Duration::from_secs(PIN_TTL_SECS),
            });
        }
        pin
    }

    /// Replaces the advertised game library returned to Android on `ListGames`.
    pub fn set_game_catalog(&self, games: Vec<GameEntry>) {
        if let Ok(mut guard) = self.shared.games_catalog.lock() {
            *guard = games;
        }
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
    #[allow(dead_code)]
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.accept_thread.take() {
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

fn handle_tls_client(tcp: TcpStream, shared: Arc<ServerSharedState>) -> Result<(), String> {
    let _ = tcp.set_nonblocking(false);
    let _ = tcp.set_read_timeout(Some(Duration::from_millis(20)));
    let conn = ServerConnection::new(Arc::clone(&shared.identity.server_config))
        .map_err(|e| format!("ServerConnection::new: {e}"))?;
    let mut stream = FramedJsonStream::new(StreamOwned::new(conn, tcp));

    let mut pairing_ctx: Option<PairingChallengeState> = None;
    let mut last_telemetry_push = Instant::now();

    loop {
        // Forward any XInput rumble feedback from the active stream session immediately.
        let (rumbles, telemetry_due) = shared
            .active_session
            .lock()
            .ok()
            .and_then(|g| {
                g.as_ref().map(|sess| {
                    let r = sess.drain_rumbles();
                    let t = if last_telemetry_push.elapsed() >= Duration::from_millis(500) {
                        Some(sess.host_telemetry_message())
                    } else {
                        None
                    };
                    (r, t)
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
        if let Some(telemetry_msg) = telemetry_due {
            last_telemetry_push = Instant::now();
            stream.write_control(&telemetry_msg)?;
            if let Ok(mut cb) = shared.clipboard.lock() {
                if let Some(text) = cb.poll_local_change() {
                    stream.write_control(&ControlMessage::ClipboardSync {
                        text,
                        sequence: last_telemetry_push.elapsed().as_millis() as u64,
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
                    let nonce_bytes = decode_hex(&client_nonce_hex).map_err(|e| e.to_string())?;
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
                    let client_fp = CertFingerprint::from_hex_str(&client_cert_fingerprint)
                        .map_err(|e| e.to_string())?;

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
                        pin_ttl_secs: PIN_TTL_SECS,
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

                    let pin_opt = shared
                        .pending_pin
                        .lock()
                        .ok()
                        .and_then(|mut g| g.take())
                        .filter(|p| Instant::now() <= p.expires_at);

                    let Some(pending) = pin_opt else {
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("pairing PIN expired or not active".into()),
                        })?;
                        continue;
                    };

                    let proof_bytes = decode_hex(&proof_hex).map_err(|e| e.to_string())?;
                    if proof_bytes.len() != 32 {
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("invalid proof length".into()),
                        })?;
                        continue;
                    }
                    let mut proof = [0u8; 32];
                    proof.copy_from_slice(&proof_bytes);

                    let verified = verify_pin_proof(
                        &pending.pin,
                        &c_nonce,
                        &h_nonce,
                        &client_fp,
                        &shared.identity.cert_fingerprint,
                        &proof,
                    )
                    .unwrap_or(false);

                    if verified {
                        let now_ms = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);
                        if let Ok(mut store) = shared.paired_store.lock() {
                            store.upsert(PairedClientRecord {
                                client_uuid,
                                device_name,
                                cert_fingerprint_hex: encode_hex_lower(&client_fp.0),
                                paired_unix_ms: now_ms,
                            });
                            let _ = store.save(&shared.paths.paired_clients_json);
                        }
                        stream.write_json(&PairingMessage::Result {
                            paired: true,
                            reason: None,
                        })?;
                    } else {
                        stream.write_json(&PairingMessage::Result {
                            paired: false,
                            reason: Some("invalid PIN proof".into()),
                        })?;
                    }
                }
                _ => {}
            }
            continue;
        }

        let ctrl: ControlMessage =
            serde_json::from_slice(&raw).map_err(|e| format!("invalid JSON message: {e}"))?;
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
                    continue;
                }
                let focus_vdd_available =
                    detect_vdd_backend().kind != VddBackendKind::SoftFocusFallback;
                stream.write_control(&ControlMessage::HelloAck {
                    protocol_version: PROTOCOL_VERSION,
                    host_name: shared.host_name.clone(),
                    host_uuid: shared.host_uuid.clone(),
                    focus_vdd_available,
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
                let params = SessionStartParams {
                    session_id,
                    client_uuid,
                    game_id,
                    game_exe: None,
                    display_profile,
                    focus_mode,
                    initial_bitrate_kbps: if bitrate_kbps == 0 {
                        shared.config.default_bitrate_kbps
                    } else {
                        bitrate_kbps
                    },
                    codec,
                    hdr_mode,
                    controller_mode,
                    enable_power_plan_tweak: false,
                    opt_in_vigem: false,
                    udp_bind_port: shared.config.media_port,
                };

                if let Ok(app_id) = params.game_id.parse::<u64>() {
                    if app_id > 0 {
                        let _ =
                            crate::server::session::NativeProcessTracker::launch_steam_rungameid(
                                app_id,
                            );
                    }
                }
                match ActiveStreamSession::start(&shared.paths, params) {
                    Ok(session) => {
                        let ack = ControlMessage::StartSessionAck {
                            session_id: session.info.session_id,
                            udp_port: session.info.udp_port,
                            aead_session_key_hex: encode_hex_lower(&session.info.aead_key),
                            negotiated_width: session.info.negotiated.width,
                            negotiated_height: session.info.negotiated.height,
                            negotiated_fps: session.info.negotiated.refresh_hz.round() as u32,
                            codec,
                            hdr_mode: session.info.negotiated.hdr_mode,
                            focus_active: session.info.focus_active,
                        };
                        if let Ok(mut guard) = shared.active_session.lock() {
                            if let Some(old) = guard.take() {
                                old.stop();
                            }
                            *guard = Some(session);
                        }
                        stream.write_control(&ack)?;
                    }
                    Err(err) => {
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
                if let Ok(guard) = shared.active_session.lock() {
                    if let Some(sess) = guard.as_ref() {
                        if sess.client_uuid == client_uuid && sess.try_resume() {
                            stream.write_control(&ControlMessage::SessionResumeAvailable {
                                session_id: sess.info.session_id,
                                game_id: sess.game_id.clone(),
                                udp_port: sess.info.udp_port,
                            })?;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if let Ok(guard) = shared.active_session.lock() {
        if let Some(sess) = guard.as_ref() {
            sess.pause_for_grace();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, ServerName};
    use rustls::{
        ClientConfig, ClientConnection, DigitallySignedStruct, Error as TlsError, SignatureScheme,
        StreamOwned,
    };
    use warp_proto::pairing::compute_pin_proof;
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
    fn server_pairing_flow_verifies_6_digit_pin_and_persists_paired_client() {
        let root = std::env::temp_dir().join(format!("warp_srv_pair_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = PortablePaths::resolve(Some(&root));
        paths.ensure_dirs().unwrap();

        let server =
            WarpHostServer::start(paths.clone(), HostConfig::default(), 0).expect("start server");
        let pin = server.begin_pin_pairing();
        assert_eq!(pin.len(), 6);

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
            compute_pin_proof(&pin, &client_nonce, &host_nonce, &client_fp, &host_fp).unwrap();

        client
            .write_json(&PairingMessage::verify_from_bytes("pixel-9-pro", &proof))
            .unwrap();
        let res_raw = client.read_raw_payload().unwrap().unwrap();
        let PairingMessage::Result { paired, reason } = serde_json::from_slice(&res_raw).unwrap()
        else {
            panic!("expected PairingMessage::Result");
        };
        assert!(paired, "pairing rejected: {reason:?}");

        let saved = PairedClientStore::load_or_default(&paths.paired_clients_json);
        assert!(saved.contains_uuid("pixel-9-pro"));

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
}
