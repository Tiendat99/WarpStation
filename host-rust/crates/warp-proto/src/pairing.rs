//! 6-digit PIN pairing, HMAC-SHA256 challenge-response verification, and mTLS certificate fingerprints.

use hmac::{Hmac, Mac};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::{ProtoError, decode_hex, encode_hex_lower};

type HmacSha256 = Hmac<Sha256>;

/// Number of numeric digits in a WarpStation pairing PIN.
pub const PIN_DIGITS: usize = 6;

/// Validity duration in seconds for a freshly generated pairing PIN.
pub const PIN_TTL_SECS: u64 = 60;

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

/// Generates a uniform random 6-digit PIN string (`000000`..`999999`) using `OsRng`.
#[must_use]
pub fn generate_pairing_pin() -> String {
    let n = OsRng.next_u32() % 1_000_000;
    format!("{n:06}")
}

/// Validates that a PIN string contains exactly 6 ASCII digits.
#[must_use]
pub fn is_valid_pin_format(pin: &str) -> bool {
    pin.len() == PIN_DIGITS && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Computes a deterministic HMAC-SHA256 pairing proof binding PIN, nonces, and both TLS cert fingerprints.
///
/// Transcript layout:
/// `"warpstation-pair-v1" || client_nonce(16) || host_nonce(16) || client_fp(32) || host_fp(32)`
pub fn compute_pin_proof(
    pin: &str,
    client_nonce: &[u8; 16],
    host_nonce: &[u8; 16],
    client_cert_fp: &CertFingerprint,
    host_cert_fp: &CertFingerprint,
) -> Result<[u8; 32], ProtoError> {
    if !is_valid_pin_format(pin) {
        return Err(ProtoError::InvalidArgument(
            "pairing PIN must be 6 ASCII digits".to_string(),
        ));
    }
    let mut mac = HmacSha256::new_from_slice(pin.as_bytes()).map_err(|_| ProtoError::AeadFailed)?;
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

/// Verifies a pairing proof in constant time.
pub fn verify_pin_proof(
    pin: &str,
    client_nonce: &[u8; 16],
    host_nonce: &[u8; 16],
    client_cert_fp: &CertFingerprint,
    host_cert_fp: &CertFingerprint,
    presented_proof: &[u8; 32],
) -> Result<bool, ProtoError> {
    let expected = compute_pin_proof(pin, client_nonce, host_nonce, client_cert_fp, host_cert_fp)?;
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= expected[i] ^ presented_proof[i];
    }
    Ok(diff == 0)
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
