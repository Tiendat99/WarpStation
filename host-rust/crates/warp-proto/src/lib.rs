//! `warp-proto`: Pure-Rust wire protocol shared with Android `:core-proto`.
//!
//! Covers LAN discovery (mDNS / WoL), QR-only pairing & TLS 1.3 control messages,
//! UDP media/input packetization with ChaCha20-Poly1305 AEAD, Reed-Solomon FEC,
//! Opus `N-1` audio redundancy, adaptive UDP micro-pacing, and Windows qWave QoS.

pub mod control;
pub mod discovery;
pub mod input;
pub mod media;
pub mod pacing;
pub mod pairing;
pub mod qos;

use thiserror::Error;

/// Current wire protocol version shared by `warp-proto` and `:core-proto`.
pub const PROTOCOL_VERSION: u8 = 1;

/// Default TCP + TLS 1.3 control channel port.
pub const DEFAULT_CONTROL_PORT: u16 = 48100;

/// Default UDP AEAD media + input channel port.
pub const DEFAULT_MEDIA_PORT: u16 = 48101;

/// Default UDP LAN discovery probe/beacon port.
pub const DEFAULT_DISCOVERY_PORT: u16 = 48102;

/// Standard Wake-on-LAN magic packet UDP port.
pub const WOL_PORT: u16 = 9;

/// Maximum allowed control frame payload length (4 MiB).
pub const MAX_CONTROL_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// Default maximum video shard payload bytes (fits cleanly inside ~1200-byte MTU with AEAD + headers).
pub const DEFAULT_MAX_SHARD_BYTES: usize = 1152;

/// Errors produced by `warp-proto` framing, crypto, FEC, or validation logic.
#[derive(Debug, Error)]
pub enum ProtoError {
    #[error("control frame length {0} exceeds maximum {MAX_CONTROL_FRAME_BYTES}")]
    ControlFrameTooLarge(usize),

    #[error("incomplete frame: need {needed} bytes, have {available}")]
    IncompleteFrame { needed: usize, available: usize },

    #[error("invalid JSON control payload: {0}")]
    Json(#[from] serde_json::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid MAC address format: {0}")]
    InvalidMacAddress(String),

    #[error("invalid hex string: {0}")]
    InvalidHex(String),

    #[error("invalid UDP packet header: {0}")]
    InvalidPacketHeader(String),

    #[error("AEAD authentication/decryption failed")]
    AeadFailed,

    #[error("replay packet rejected (seq={0})")]
    ReplayDetected(u64),

    #[error("Reed-Solomon FEC error: {0}")]
    Fec(String),

    #[error("invalid parameter: {0}")]
    InvalidArgument(String),
}

/// Encodes bytes as lowercase hexadecimal.
#[must_use]
pub fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// Decodes a hexadecimal string (case-insensitive) into bytes.
pub fn decode_hex(hex: &str) -> Result<Vec<u8>, ProtoError> {
    let trimmed = hex.trim();
    if trimmed.len() % 2 != 0 {
        return Err(ProtoError::InvalidHex(format!(
            "odd hex length: {}",
            trimmed.len()
        )));
    }
    let mut out = Vec::with_capacity(trimmed.len() / 2);
    let bytes = trimmed.as_bytes();
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, ProtoError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(ProtoError::InvalidHex(format!(
            "invalid hex char {:?}",
            b as char
        ))),
    }
}
