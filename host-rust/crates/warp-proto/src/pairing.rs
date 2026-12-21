//! QR-only pairing tokens, HMAC-SHA256 challenge-response verification, and mTLS certificate fingerprints.

use hmac::{Hmac, Mac};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::{ProtoError, decode_hex, encode_hex_lower};

type HmacSha256 = Hmac<Sha256>;

/// Number of numeric digits in a WarpStation fallback pairing PIN.
pub const PIN_DIGITS: usize = 6;

/// Validity duration in seconds for a freshly generated pairing PIN.
pub const PIN_TTL_SECS: u64 = 60;

/// Validity duration in seconds for an ephemeral QR pairing token.
pub const QR_TOKEN_TTL_SECS: u64 = 120;

/// URI scheme prefix for WarpStation instant QR pairing.
pub const QR_PAIRING_SCHEME_PREFIX: &str = "warpstation://pair/v1";

/// SHA-256 fingerprint of a DER-encoded X.509 certificate for mTLS pinning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CertFingerprint(pub [u8; 32]);

impl CertFingerprint {
    /// Computes the SHA-256 fingerprint of raw DER certificate bytes.
    #[must_use]
    pub fn from_der(der_bytes: &[u8]) -> Self {
        use sha2::Digest;
        let digest = Sha256::digest(der_bytes);
        let mut out = [0u8; 32];
        out.copy_from_slice(&digest);
        Self(out)
    }

    /// Formats the fingerprint as uppercase colon-separated hex (`AA:BB:...`).
    #[must_use]
    pub fn to_colon_hex(&self) -> String {
        self.0
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":")
    }

    /// Parses a 64-hex-character fingerprint (with or without `:` separators).
    pub fn from_hex_str(s: &str) -> Result<Self, ProtoError> {
        let cleaned: String = s.chars().filter(|&c| c != ':' && c != ' ').collect();
        let bytes = decode_hex(&cleaned)?;
        if bytes.len() != 32 {
            return Err(ProtoError::InvalidArgument(format!(
                "expected 32-byte SHA-256 fingerprint, got {} bytes",
                bytes.len()
            )));
        }
        let mut out = [0u8; 32];
        out.copy_from_slice(&bytes);
        Ok(Self(out))
    }
}

/// Generates a 128-bit URL-safe alphanumeric QR pairing token using `OsRng`.
#[must_use]
pub fn generate_qr_token() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    encode_hex_lower(&bytes)
}

fn has_pin_digits(pin: &str) -> bool {
    pin.len() == PIN_DIGITS && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Validates a pairing secret (either a 6-digit PIN or a high-entropy QR token).
#[must_use]
pub fn is_valid_pairing_secret(secret: &str) -> bool {
    secret.len() >= PIN_DIGITS && secret.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Computes a deterministic HMAC-SHA256 pairing proof binding a pairing secret (PIN or QR token),
/// nonces, and both TLS cert fingerprints.
///
/// Transcript layout:
/// `"warpstation-pair-v1" || client_nonce(16) || host_nonce(16) || client_fp(32) || host_fp(32)`
pub fn compute_pairing_proof(
    secret: &str,
    client_nonce: &[u8; 16],
    host_nonce: &[u8; 16],
    client_cert_fp: &CertFingerprint,
    host_cert_fp: &CertFingerprint,
) -> Result<[u8; 32], ProtoError> {
    if !is_valid_pairing_secret(secret) {
        return Err(ProtoError::InvalidArgument(
            "pairing secret must be at least 6 ASCII alphanumeric characters".to_string(),
        ));
    }
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).map_err(|_| ProtoError::AeadFailed)?;
    mac.update(b"warpstation-pair-v1");
    mac.update(client_nonce);
    mac.update(host_nonce);
    mac.update(&client_cert_fp.0);
    mac.update(&host_cert_fp.0);
    let result = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&result);
    Ok(out)
}

/// Computes a deterministic HMAC-SHA256 pairing proof binding a 6-digit PIN, nonces, and fingerprints.
pub fn compute_pin_proof(
    pin: &str,
    client_nonce: &[u8; 16],
    host_nonce: &[u8; 16],
    client_cert_fp: &CertFingerprint,
    host_cert_fp: &CertFingerprint,
) -> Result<[u8; 32], ProtoError> {
    if !has_pin_digits(pin) {
        return Err(ProtoError::InvalidArgument(
            "pairing PIN must be 6 ASCII digits".to_string(),
        ));
    }
    compute_pairing_proof(pin, client_nonce, host_nonce, client_cert_fp, host_cert_fp)
}

/// Verifies a pairing proof in constant time for either a 6-digit PIN or QR token.
pub fn verify_pairing_proof(
    secret: &str,
    client_nonce: &[u8; 16],
    host_nonce: &[u8; 16],
    client_cert_fp: &CertFingerprint,
    host_cert_fp: &CertFingerprint,
    presented_proof: &[u8; 32],
) -> Result<bool, ProtoError> {
    let expected = compute_pairing_proof(
        secret,
        client_nonce,
        host_nonce,
        client_cert_fp,
        host_cert_fp,
    )?;
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= expected[i] ^ presented_proof[i];
    }
    Ok(diff == 0)
}

/// Verifies a legacy 6-digit PIN proof in constant time (kept for wire compatibility).
pub fn verify_pin_proof(
    pin: &str,
    client_nonce: &[u8; 16],
    host_nonce: &[u8; 16],
    client_cert_fp: &CertFingerprint,
    host_cert_fp: &CertFingerprint,
    presented_proof: &[u8; 32],
) -> Result<bool, ProtoError> {
    if !has_pin_digits(pin) {
        return Err(ProtoError::InvalidArgument(
            "pairing PIN must be 6 ASCII digits".to_string(),
        ));
    }
    verify_pairing_proof(
        pin,
        client_nonce,
        host_nonce,
        client_cert_fp,
        host_cert_fp,
        presented_proof,
    )
}

/// Structured payload serialized into the Windows Host QR code (`warpstation://pair/v1?...`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrPairingPayload {
    pub host_uuid: String,
    pub host_name: String,
    pub addresses: Vec<String>,
    pub control_port: u16,
    pub host_fingerprint_hex: String,
    pub mac_address: String,
    pub pairing_token: String,
    pub ttl_secs: u64,
}

impl QrPairingPayload {
    /// Encodes this pairing payload as a compact `warpstation://pair/v1?...` URI for QR rendering.
    #[must_use]
    pub fn to_uri(&self) -> String {
        let addrs_joined = self.addresses.join(",");
        format!(
            "{QR_PAIRING_SCHEME_PREFIX}?id={}&name={}&addrs={}&port={}&fp={}&mac={}&tok={}&ttl={}",
            pct_encode(&self.host_uuid),
            pct_encode(&self.host_name),
            pct_encode(&addrs_joined),
            self.control_port,
            pct_encode(&self.host_fingerprint_hex),
            pct_encode(&self.mac_address),
            pct_encode(&self.pairing_token),
            self.ttl_secs,
        )
    }

    /// Parses a scanned `warpstation://pair/v1?...` QR URI back into a validated payload.
    pub fn from_uri(uri: &str) -> Result<Self, ProtoError> {
        let trimmed = uri.trim();
        let Some((prefix, query)) = trimmed.split_once('?') else {
            return Err(ProtoError::InvalidArgument(
                "missing query in WarpStation QR URI".into(),
            ));
        };
        if prefix != QR_PAIRING_SCHEME_PREFIX {
            return Err(ProtoError::InvalidArgument(format!(
                "unsupported QR scheme: {prefix}"
            )));
        }

        let mut host_uuid = String::new();
        let mut host_name = String::new();
        let mut addresses = Vec::new();
        let mut control_port = crate::DEFAULT_CONTROL_PORT;
        let mut host_fingerprint_hex = String::new();
        let mut mac_address = String::new();
        let mut pairing_token = String::new();
        let mut ttl_secs = QR_TOKEN_TTL_SECS;

        for pair in query.split('&') {
            let Some((k, v)) = pair.split_once('=') else {
                continue;
            };
            let decoded = pct_decode(v)?;
            match k {
                "id" => host_uuid = decoded.trim().to_string(),
                "name" => host_name = decoded,
                "addrs" => {
                    addresses = decoded
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                }
                "port" => {
                    control_port = decoded.parse::<u16>().map_err(|_| {
                        ProtoError::InvalidArgument(format!("invalid QR port: {decoded}"))
                    })?;
                }
                "fp" => {
                    host_fingerprint_hex = decoded
                        .chars()
                        .filter(|&c| c != ':' && c != ' ')
                        .collect::<String>()
                        .to_ascii_lowercase();
                }
                "mac" => mac_address = decoded.trim().to_string(),
                "tok" => pairing_token = decoded.trim().to_string(),
                "ttl" => {
                    ttl_secs = decoded.parse::<u64>().unwrap_or(QR_TOKEN_TTL_SECS);
                }
                _ => {}
            }
        }

        if host_uuid.is_empty()
            || addresses.is_empty()
            || control_port == 0
            || ttl_secs == 0
            || !is_valid_pairing_secret(&pairing_token)
            || CertFingerprint::from_hex_str(&host_fingerprint_hex).is_err()
        {
            return Err(ProtoError::InvalidArgument(
                "incomplete or invalid QR pairing payload".into(),
            ));
        }

        Ok(Self {
            host_uuid,
            host_name: if host_name.is_empty() {
                "WarpStation PC".to_string()
            } else {
                host_name
            },
            addresses,
            control_port,
            host_fingerprint_hex,
            mac_address,
            pairing_token,
            ttl_secs,
        })
    }
}

fn pct_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn pct_decode(input: &str) -> Result<String, ProtoError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(ProtoError::InvalidArgument(
                    "truncated percent escape in QR URI".into(),
                ));
            }
            let hex_slice = std::str::from_utf8(&bytes[i + 1..i + 3])
                .map_err(|_| ProtoError::InvalidArgument("invalid UTF-8 escape".into()))?;
            let val = u8::from_str_radix(hex_slice, 16)
                .map_err(|_| ProtoError::InvalidArgument("invalid hex escape".into()))?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out)
        .map_err(|_| ProtoError::InvalidArgument("invalid UTF-8 in QR URI".into()))
}

/// Pairing handshake messages exchanged over the TLS 1.3 control channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum PairingMessage {
    Request {
        client_uuid: String,
        device_name: String,
        client_nonce_hex: String,
        client_cert_fingerprint: String,
    },
    Challenge {
        host_uuid: String,
        host_name: String,
        host_nonce_hex: String,
        host_cert_fingerprint: String,
        pin_ttl_secs: u64,
    },
    Verify {
        client_uuid: String,
        proof_hex: String,
    },
    Result {
        paired: bool,
        reason: Option<String>,
    },
}

impl PairingMessage {
    /// Helper for creating a `Verify` message from a 32-byte proof.
    #[must_use]
    pub fn verify_from_bytes(client_uuid: impl Into<String>, proof: &[u8; 32]) -> Self {
        Self::Verify {
            client_uuid: client_uuid.into(),
            proof_hex: encode_hex_lower(proof),
        }
    }
}
