//! TLS 1.3 Host identity certificates (`./data/certs/`), paired client store (`./data/paired_clients.json`),
//! and `[u32 BE len][UTF-8 JSON]` `ControlMessage` frame transport (`docs/PLAN.md`).

use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::sync::Arc;

use rcgen::{CertificateParams, DnType, KeyPair, SanType};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use warp_proto::ProtoError;
#[cfg(test)]
use warp_proto::control::decode_control_frame;
use warp_proto::control::{ControlMessage, encode_control_frame};
use warp_proto::encode_hex_lower;
use warp_proto::pairing::CertFingerprint;
use warp_win::{WinError, atomic_write_bytes};

/// Persistent paired Android client record stored in `./data/paired_clients.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedClientRecord {
    pub client_uuid: String,
    pub device_name: String,
    pub cert_fingerprint_hex: String,
    pub paired_unix_ms: u64,
}

/// Returns the configured `rustls` crypto provider (`ring`).
#[allow(deprecated)]
#[must_use]
pub fn ring_crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Persistent Host self-signed TLS 1.3 identity (`host.crt.pem` + `host.key.pem`).
pub struct HostTlsIdentity {
    pub cert_fingerprint: CertFingerprint,
    pub cert_fingerprint_sha256: String,
    pub server_config: Arc<ServerConfig>,
}

impl HostTlsIdentity {
    /// Loads existing cert/key from `certs_dir` or generates and persists a new self-signed ECDSA/PKCS8 pair.
    pub fn load_or_generate(certs_dir: &Path, host_name: &str) -> Result<Self, String> {
        std::fs::create_dir_all(certs_dir).map_err(|e| format!("create certs_dir: {e}"))?;
        let cert_path = certs_dir.join("host.crt.pem");
        let key_path = certs_dir.join("host.key.pem");

        if !cert_path.is_file() || !key_path.is_file() {
            generate_and_save_host_cert(&cert_path, &key_path, host_name)?;
        }

        let cert_pem = std::fs::read(&cert_path).map_err(|e| format!("read host.crt.pem: {e}"))?;
        let key_pem = std::fs::read(&key_path).map_err(|e| format!("read host.key.pem: {e}"))?;

        let mut cert_reader = BufReader::new(cert_pem.as_slice());
        let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut cert_reader)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("parse host.crt.pem: {e}"))?;
        let first_cert = certs
            .first()
            .ok_or_else(|| "host.crt.pem contains no certificates".to_string())?;
        let cert_fingerprint = CertFingerprint::from_der(first_cert.as_ref());
        let cert_fingerprint_sha256 = encode_hex_lower(&cert_fingerprint.0);

        let mut key_reader = BufReader::new(key_pem.as_slice());
        let key: PrivateKeyDer<'static> = rustls_pemfile::private_key(&mut key_reader)
            .map_err(|e| format!("parse host.key.pem: {e}"))?
            .ok_or_else(|| "host.key.pem contains no private key".to_string())?;

        let provider = ring_crypto_provider();
        let server_config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("rustls protocol versions: {e}"))?
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .map_err(|e| format!("rustls with_single_cert: {e}"))?;

        Ok(Self {
            cert_fingerprint,
            cert_fingerprint_sha256,
            server_config: Arc::new(server_config),
        })
    }
}

fn generate_and_save_host_cert(
    cert_path: &Path,
    key_path: &Path,
    host_name: &str,
) -> Result<(), String> {
    let mut params = CertificateParams::new(vec![
        "localhost".to_string(),
        host_name.to_string(),
        "warp-station.local".to_string(),
    ])
    .map_err(|e| format!("CertificateParams::new: {e}"))?;
    params
        .distinguished_name
        .push(DnType::CommonName, format!("WarpStation ({host_name})"));
    params
        .subject_alt_names
        .push(SanType::IpAddress(std::net::IpAddr::V4(
            std::net::Ipv4Addr::LOCALHOST,
        )));

    let key_pair = KeyPair::generate().map_err(|e| format!("KeyPair::generate: {e}"))?;
    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| format!("self_signed cert: {e}"))?;

    atomic_write_bytes(cert_path, cert.pem().as_bytes())
        .map_err(|e| format!("save host.crt.pem: {e}"))?;
    atomic_write_bytes(key_path, key_pair.serialize_pem().as_bytes())
        .map_err(|e| format!("save host.key.pem: {e}"))?;
    Ok(())
}

/// On-disk store for paired Android devices (`./data/paired_clients.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PairedClientStore {
    pub clients: Vec<PairedClientRecord>,
}

impl PairedClientStore {
    /// Loads paired client records from `path`, returning empty if absent (backs up corrupt files).
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        match serde_json::from_str(&raw) {
            Ok(store) => store,
            Err(err) => {
                crate::logger::log_warn(&format!(
                    "Corrupt paired_clients store at {}: {err}; backing up before defaulting",
                    path.display()
                ));
                let bak = path.with_extension("json.bak");
                let _ = std::fs::copy(path, &bak);
                Self::default()
            }
        }
    }

    /// Atomically saves paired client records to `path`.
    pub fn save(&self, path: &Path) -> Result<(), WinError> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| WinError::Io {
            op: "serde_json::to_vec_pretty",
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
        })?;
        atomic_write_bytes(path, &bytes)
    }

    /// Inserts or updates a paired client record.
    pub fn upsert(&mut self, record: PairedClientRecord) {
        if let Some(existing) = self
            .clients
            .iter_mut()
            .find(|c| c.client_uuid == record.client_uuid)
        {
            *existing = record;
        } else {
            self.clients.push(record);
        }
    }

    /// Checks whether `client_uuid` has already completed pairing.
    #[must_use]
    pub fn contains_uuid(&self, client_uuid: &str) -> bool {
        self.clients.iter().any(|c| c.client_uuid == client_uuid)
    }

    /// Revokes a paired client by UUID (`true` if removed).
    pub fn revoke(&mut self, client_uuid: &str) -> bool {
        let before = self.clients.len();
        self.clients.retain(|c| c.client_uuid != client_uuid);
        self.clients.len() != before
    }
}

/// Result of polling a TLS framed stream with a short read timeout.
pub enum PolledFrame {
    Frame(Vec<u8>),
    Idle,
    Eof,
}

/// Stateful buffered reader/writer for length-prefixed JSON control or pairing frames over TLS 1.3.
pub struct FramedJsonStream<S> {
    inner: S,
    read_buf: Vec<u8>,
    partial_started_at: Option<std::time::Instant>,
}

const MAX_PARTIAL_FRAME_IDLE: std::time::Duration = std::time::Duration::from_secs(15);

impl<S: Read + Write> FramedJsonStream<S> {
    /// Wraps a connected TLS/TCP stream.
    #[must_use]
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            read_buf: Vec::with_capacity(4096),
            partial_started_at: None,
        }
    }

    /// Sends a serialized [`ControlMessage`] over the framed stream.
    pub fn write_control(&mut self, msg: &ControlMessage) -> Result<(), String> {
        let frame = encode_control_frame(msg).map_err(|e| format!("encode_control_frame: {e}"))?;
        self.inner
            .write_all(&frame)
            .map_err(|e| format!("control stream write: {e}"))?;
        self.inner
            .flush()
            .map_err(|e| format!("control stream flush: {e}"))
    }

    /// Sends any JSON-serializable control/pairing payload with a `[u32 BE len]` frame prefix.
    pub fn write_json<T: Serialize>(&mut self, value: &T) -> Result<(), String> {
        let payload = serde_json::to_vec(value).map_err(|e| format!("serialize frame: {e}"))?;
        if payload.len() > warp_proto::MAX_CONTROL_FRAME_BYTES {
            return Err(format!("control frame too large: {}", payload.len()));
        }
        let len = u32::try_from(payload.len())
            .map_err(|_| format!("frame too large: {}", payload.len()))?;
        self.inner
            .write_all(&len.to_be_bytes())
            .and_then(|()| self.inner.write_all(&payload))
            .and_then(|()| self.inner.flush())
            .map_err(|e| format!("write_json: {e}"))
    }

    /// Reads the next complete raw JSON payload bytes (`Ok(None)` on clean EOF).
    #[cfg(test)]
    pub fn read_raw_payload(&mut self) -> Result<Option<Vec<u8>>, String> {
        loop {
            match self.try_read_raw_payload()? {
                PolledFrame::Frame(bytes) => return Ok(Some(bytes)),
                PolledFrame::Eof => return Ok(None),
                PolledFrame::Idle => continue,
            }
        }
    }

    /// Non-forever poll of one framed payload; returns [`PolledFrame::Idle`] on socket read timeout.
    pub fn try_read_raw_payload(&mut self) -> Result<PolledFrame, String> {
        let mut temp = [0u8; 4096];
        loop {
            if self.read_buf.len() >= 4 {
                let len = u32::from_be_bytes([
                    self.read_buf[0],
                    self.read_buf[1],
                    self.read_buf[2],
                    self.read_buf[3],
                ]) as usize;
                if len > warp_proto::MAX_CONTROL_FRAME_BYTES {
                    return Err(format!("control frame too large: {len}"));
                }
                let total = 4 + len;
                if self.read_buf.len() >= total {
                    let payload = self.read_buf[4..total].to_vec();
                    self.read_buf.drain(..total);
                    self.partial_started_at = if self.read_buf.is_empty() {
                        None
                    } else {
                        Some(std::time::Instant::now())
                    };
                    if self.read_buf.is_empty() && self.read_buf.capacity() > 64 * 1024 {
                        self.read_buf.shrink_to(4096);
                    }
                    return Ok(PolledFrame::Frame(payload));
                }
            }
            match self.inner.read(&mut temp) {
                Ok(0) => {
                    return if self.read_buf.is_empty() {
                        Ok(PolledFrame::Eof)
                    } else {
                        Err("unexpected EOF mid control frame".into())
                    };
                }
                Ok(n) => {
                    if self.read_buf.is_empty() {
                        self.partial_started_at = Some(std::time::Instant::now());
                    }
                    self.read_buf.extend_from_slice(&temp[..n]);
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    if let Some(started) = self.partial_started_at
                        && started.elapsed() >= MAX_PARTIAL_FRAME_IDLE
                    {
                        return Err("partial control frame timed out".into());
                    }
                    return Ok(PolledFrame::Idle);
                }
                Err(e) => return Err(format!("control stream read: {e}")),
            }
        }
    }

    /// Reads and decodes a typed [`ControlMessage`].
    #[cfg(test)]
    pub fn read_control(&mut self) -> Result<Option<ControlMessage>, String> {
        let mut temp = [0u8; 4096];
        loop {
            match decode_control_frame(&self.read_buf) {
                Ok((msg, consumed)) => {
                    self.read_buf.drain(..consumed);
                    return Ok(Some(msg));
                }
                Err(ProtoError::IncompleteFrame { .. }) => {}
                Err(e) => return Err(format!("decode_control_frame: {e}")),
            }
            let n = self
                .inner
                .read(&mut temp)
                .map_err(|e| format!("control stream read: {e}"))?;
            if n == 0 {
                return if self.read_buf.is_empty() {
                    Ok(None)
                } else {
                    Err("unexpected EOF mid control frame".into())
                };
            }
            self.read_buf.extend_from_slice(&temp[..n]);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::ServerName;
    use rustls::{
        ClientConfig, ClientConnection, DigitallySignedStruct, Error as TlsError, SignatureScheme,
        StreamOwned,
    };

    use super::*;

    #[derive(Debug)]
    struct FingerprintPinnedVerifier {
        expected_sha256: String,
    }

    impl ServerCertVerifier for FingerprintPinnedVerifier {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: rustls::pki_types::UnixTime,
        ) -> Result<ServerCertVerified, TlsError> {
            let fp = encode_hex_lower(&CertFingerprint::from_der(end_entity.as_ref()).0);
            if fp.eq_ignore_ascii_case(&self.expected_sha256) {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(TlsError::General(format!(
                    "cert fingerprint mismatch: {fp}"
                )))
            }
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, TlsError> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, TlsError> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![
                SignatureScheme::ECDSA_NISTP256_SHA256,
                SignatureScheme::ED25519,
                SignatureScheme::RSA_PSS_SHA256,
                SignatureScheme::RSA_PKCS1_SHA256,
            ]
        }
    }

    #[test]
    fn host_tls_identity_persists_and_exchanges_control_frames_over_tls13() {
        let root = std::env::temp_dir().join(format!("warp_tls_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let certs_dir = root.join("certs");

        let id1 = HostTlsIdentity::load_or_generate(&certs_dir, "TestHost").expect("gen TLS cert");
        let id2 =
            HostTlsIdentity::load_or_generate(&certs_dir, "TestHost").expect("reload TLS cert");
        assert_eq!(id1.cert_fingerprint_sha256, id2.cert_fingerprint_sha256);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server_cfg = id1.server_config.clone();

        let server_thread = std::thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let conn = rustls::ServerConnection::new(server_cfg).unwrap();
            let mut stream = FramedJsonStream::new(StreamOwned::new(conn, tcp));
            let hello = stream.read_control().unwrap().unwrap();
            stream
                .write_control(&ControlMessage::HeartbeatAck { timestamp_us: 77 })
                .unwrap();
            hello
        });

        let provider = ring_crypto_provider();
        let client_cfg = Arc::new(
            ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(FingerprintPinnedVerifier {
                    expected_sha256: id1.cert_fingerprint_sha256.clone(),
                }))
                .with_no_client_auth(),
        );

        let tcp_client = std::net::TcpStream::connect(addr).unwrap();
        let server_name = ServerName::try_from("localhost").unwrap();
        let conn = ClientConnection::new(client_cfg, server_name).unwrap();
        let mut client = FramedJsonStream::new(StreamOwned::new(conn, tcp_client));
        client
            .write_control(&ControlMessage::Hello {
                protocol_version: 1,
                peer_name: "Pixel 9 Pro".into(),
                peer_uuid: "pixel-9".into(),
            })
            .unwrap();
        let pong = client.read_control().unwrap().unwrap();
        assert_eq!(pong, ControlMessage::HeartbeatAck { timestamp_us: 77 });
        assert!(matches!(
            server_thread.join().unwrap(),
            ControlMessage::Hello { .. }
        ));

        let _ = std::fs::remove_dir_all(&root);
    }
}
