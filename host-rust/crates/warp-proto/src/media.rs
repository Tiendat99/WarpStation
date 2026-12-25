//! UDP media channel packetizer, ChaCha20-Poly1305 AEAD envelope, Reed-Solomon FEC,
//! Opus `N-1` audio redundancy, and hardware pointer packets.

use std::collections::BTreeMap;

pub use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::Nonce;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use reed_solomon_erasure::galois_8::ReedSolomon;

use crate::{PROTOCOL_VERSION, ProtoError};

/// Magic byte `'W'` (`0x57`) identifying WarpStation UDP media/input datagrams.
pub const UDP_MAGIC: u8 = 0x57;

/// Fixed 16-byte unencrypted UDP header (also used as ChaCha20-Poly1305 AAD).
pub const UDP_HEADER_LEN: usize = 16;

/// ChaCha20-Poly1305 symmetric key length in bytes.
pub const AEAD_KEY_LEN: usize = 32;

/// ChaCha20-Poly1305 nonce length in bytes.
pub const AEAD_NONCE_LEN: usize = 12;

/// Poly1305 authentication tag length in bytes.
pub const AEAD_TAG_LEN: usize = 16;

/// Fixed 24-byte header inside a `VideoShard` AEAD plaintext payload.
pub const VIDEO_SHARD_HEADER_LEN: usize = 24;

/// Traffic direction prefix embedded in the AEAD nonce to prevent cross-direction nonce reuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum PacketDirection {
    HostToClient = 1,
    ClientToHost = 2,
}

/// UDP packet payload type identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketType {
    VideoShard = 1,
    AudioFrame = 2,
    PointerUpdate = 3,
    InputEvent = 4,
    TelemetryFeedback = 5,
}

impl PacketType {
    pub fn from_u8(v: u8) -> Result<Self, ProtoError> {
        match v {
            1 => Ok(Self::VideoShard),
            2 => Ok(Self::AudioFrame),
            3 => Ok(Self::PointerUpdate),
            4 => Ok(Self::InputEvent),
            5 => Ok(Self::TelemetryFeedback),
            _ => Err(ProtoError::InvalidPacketHeader(format!(
                "unknown packet type {v}"
            ))),
        }
    }
}

/// Bitfield flags stored in `UdpHeader::flags`.
pub mod packet_flags {
    pub const KEYFRAME: u8 = 0x01;
    pub const PARITY: u8 = 0x02;
    pub const HAS_PREV_AUDIO: u8 = 0x04;
    pub const ACK_REQUESTED: u8 = 0x08;
}

/// 16-byte network-byte-order header at the start of every WarpStation UDP datagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UdpHeader {
    pub magic: u8,
    pub version: u8,
    pub packet_type: PacketType,
    pub flags: u8,
    pub session_id: u32,
    pub packet_seq: u64,
}

impl UdpHeader {
    /// Creates a new header for the current protocol version.
    #[must_use]
    pub const fn new(packet_type: PacketType, flags: u8, session_id: u32, packet_seq: u64) -> Self {
        Self {
            magic: UDP_MAGIC,
            version: PROTOCOL_VERSION,
            packet_type,
            flags,
            session_id,
            packet_seq,
        }
    }

    /// Serializes the 16-byte header in big-endian order.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; UDP_HEADER_LEN] {
        let mut out = [0u8; UDP_HEADER_LEN];
        out[0] = self.magic;
        out[1] = self.version;
        out[2] = self.packet_type as u8;
        out[3] = self.flags;
        out[4..8].copy_from_slice(&self.session_id.to_be_bytes());
        out[8..16].copy_from_slice(&self.packet_seq.to_be_bytes());
        out
    }

    /// Parses and validates a 16-byte UDP header.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        if bytes.len() < UDP_HEADER_LEN {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "short header: {} bytes",
                bytes.len()
            )));
        }
        if bytes[0] != UDP_MAGIC {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "bad magic {:#04x}",
                bytes[0]
            )));
        }
        if bytes[1] != PROTOCOL_VERSION {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "unsupported protocol version {}",
                bytes[1]
            )));
        }
        let packet_type = PacketType::from_u8(bytes[2])?;
        let flags = bytes[3];
        let session_id = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let packet_seq = u64::from_be_bytes([
            bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
        ]);
        Ok(Self {
            magic: bytes[0],
            version: bytes[1],
            packet_type,
            flags,
            session_id,
            packet_seq,
        })
    }
}

/// Constructs a reusable `ChaCha20Poly1305` cipher from a 32-byte session key.
#[must_use]
pub fn new_aead_cipher(key: &[u8; AEAD_KEY_LEN]) -> ChaCha20Poly1305 {
    ChaCha20Poly1305::new(key.into())
}

/// Builds the deterministic 12-byte ChaCha20-Poly1305 nonce:
/// `[direction_u32_be (4B) || packet_seq_u64_be (8B)]`.
#[must_use]
pub fn build_aead_nonce(direction: PacketDirection, packet_seq: u64) -> [u8; AEAD_NONCE_LEN] {
    let mut nonce = [0u8; AEAD_NONCE_LEN];
    nonce[0..4].copy_from_slice(&(direction as u32).to_be_bytes());
    nonce[4..12].copy_from_slice(&packet_seq.to_be_bytes());
    nonce
}

/// Encrypts `plaintext` with a reusable `ChaCha20Poly1305` cipher using the 16-byte `UdpHeader` as AAD.
pub fn seal_with_cipher(
    cipher: &ChaCha20Poly1305,
    direction: PacketDirection,
    header: &UdpHeader,
    plaintext: &[u8],
) -> Result<Vec<u8>, ProtoError> {
    let hdr_bytes = header.to_bytes();
    let nonce_bytes = build_aead_nonce(direction, header.packet_seq);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad: &hdr_bytes,
            },
        )
        .map_err(|_| ProtoError::AeadFailed)?;

    let mut out = Vec::with_capacity(UDP_HEADER_LEN + ciphertext.len());
    out.extend_from_slice(&hdr_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Encrypts `plaintext` with ChaCha20-Poly1305 using the 16-byte `UdpHeader` as AAD.
pub fn seal_udp_packet(
    key: &[u8; AEAD_KEY_LEN],
    direction: PacketDirection,
    header: &UdpHeader,
    plaintext: &[u8],
) -> Result<Vec<u8>, ProtoError> {
    let cipher = ChaCha20Poly1305::new(key.into());
    seal_with_cipher(&cipher, direction, header, plaintext)
}

/// Decrypts and authenticates a full WarpStation UDP datagram using a reusable `ChaCha20Poly1305` cipher.
pub fn open_with_cipher(
    cipher: &ChaCha20Poly1305,
    direction: PacketDirection,
    datagram: &[u8],
) -> Result<(UdpHeader, Vec<u8>), ProtoError> {
    if datagram.len() < UDP_HEADER_LEN + AEAD_TAG_LEN {
        return Err(ProtoError::InvalidPacketHeader(format!(
            "datagram too short: {} bytes",
            datagram.len()
        )));
    }
    let header = UdpHeader::from_bytes(&datagram[..UDP_HEADER_LEN])?;
    let nonce_bytes = build_aead_nonce(direction, header.packet_seq);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let plaintext = cipher
        .decrypt(
            nonce,
            Payload {
                msg: &datagram[UDP_HEADER_LEN..],
                aad: &datagram[..UDP_HEADER_LEN],
            },
        )
        .map_err(|_| ProtoError::AeadFailed)?;

    Ok((header, plaintext))
}

/// Decrypts and authenticates a full WarpStation UDP datagram.
pub fn open_udp_packet(
    key: &[u8; AEAD_KEY_LEN],
    direction: PacketDirection,
    datagram: &[u8],
) -> Result<(UdpHeader, Vec<u8>), ProtoError> {
    let cipher = ChaCha20Poly1305::new(key.into());
    open_with_cipher(&cipher, direction, datagram)
}

/// 64-packet sliding-window anti-replay filter for AEAD UDP sequence numbers.
#[derive(Debug, Default, Clone)]
pub struct ReplayWindow {
    highest_seq: Option<u64>,
    bitmap: u64,
}

impl ReplayWindow {
    /// Checks and records `seq`, returning `Err(ProtoError::ReplayDetected(seq))` on duplicates or stale packets.
    pub fn check_and_record(&mut self, seq: u64) -> Result<(), ProtoError> {
        let Some(high) = self.highest_seq else {
            self.highest_seq = Some(seq);
            self.bitmap = 1;
            return Ok(());
        };

        if seq > high {
            let shift = seq - high;
            self.bitmap = if shift >= 64 {
                1
            } else {
                (self.bitmap << shift) | 1
            };
            self.highest_seq = Some(seq);
            return Ok(());
        }

        let age = high - seq;
        if age >= 64 {
            return Err(ProtoError::ReplayDetected(seq));
        }
        let bit = 1u64 << age;
        if (self.bitmap & bit) != 0 {
            return Err(ProtoError::ReplayDetected(seq));
        }
        self.bitmap |= bit;
        Ok(())
    }
}

/// 24-byte header inside each decrypted `PacketType::VideoShard` payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoShardHeader {
    pub frame_id: u32,
    pub shard_index: u16,
    pub data_shards: u16,
    pub parity_shards: u16,
    pub shard_payload_len: u16,
    pub frame_byte_len: u32,
    pub capture_timestamp_us: u64,
}

impl VideoShardHeader {
    /// Encodes the 24-byte header in big-endian byte order.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; VIDEO_SHARD_HEADER_LEN] {
        let mut out = [0u8; VIDEO_SHARD_HEADER_LEN];
        out[0..4].copy_from_slice(&self.frame_id.to_be_bytes());
        out[4..6].copy_from_slice(&self.shard_index.to_be_bytes());
        out[6..8].copy_from_slice(&self.data_shards.to_be_bytes());
        out[8..10].copy_from_slice(&self.parity_shards.to_be_bytes());
        out[10..12].copy_from_slice(&self.shard_payload_len.to_be_bytes());
        out[12..16].copy_from_slice(&self.frame_byte_len.to_be_bytes());
        out[16..24].copy_from_slice(&self.capture_timestamp_us.to_be_bytes());
        out
    }

    /// Parses a 24-byte `VideoShardHeader`.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        if bytes.len() < VIDEO_SHARD_HEADER_LEN {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "short video shard header: {} bytes",
                bytes.len()
            )));
        }
        let data_shards = u16::from_be_bytes([bytes[6], bytes[7]]);
        let parity_shards = u16::from_be_bytes([bytes[8], bytes[9]]);
        let total_shards = usize::from(data_shards) + usize::from(parity_shards);
        if total_shards > 255 {
            return Err(ProtoError::Fec(format!(
                "total shards ({total_shards}) exceeds GF(2^8) limit 255"
            )));
        }
        Ok(Self {
            frame_id: u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            shard_index: u16::from_be_bytes([bytes[4], bytes[5]]),
            data_shards,
            parity_shards,
            shard_payload_len: u16::from_be_bytes([bytes[10], bytes[11]]),
            frame_byte_len: u32::from_be_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
            capture_timestamp_us: u64::from_be_bytes([
                bytes[16], bytes[17], bytes[18], bytes[19], bytes[20], bytes[21], bytes[22],
                bytes[23],
            ]),
        })
    }
}

/// One encoded video shard ready to wrap in AEAD and transmit over UDP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedVideoShard {
    pub header: VideoShardHeader,
    pub is_parity: bool,
    pub shard_bytes: Vec<u8>,
}

impl EncodedVideoShard {
    /// Serializes `[VideoShardHeader (24B) || shard_bytes]`.
    #[must_use]
    pub fn to_plaintext_payload(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(VIDEO_SHARD_HEADER_LEN + self.shard_bytes.len());
        out.extend_from_slice(&self.header.to_bytes());
        out.extend_from_slice(&self.shard_bytes);
        out
    }

    /// Decodes `[VideoShardHeader (24B) || shard_bytes]` from decrypted AEAD plaintext.
    pub fn from_plaintext_payload(payload: &[u8]) -> Result<Self, ProtoError> {
        let header = VideoShardHeader::from_bytes(payload)?;
        let expected_len = VIDEO_SHARD_HEADER_LEN + header.shard_payload_len as usize;
        if payload.len() != expected_len {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "video shard payload length mismatch: expected {expected_len}, got {}",
                payload.len()
            )));
        }
        let is_parity = header.shard_index >= header.data_shards;
        Ok(Self {
            header,
            is_parity,
            shard_bytes: payload[VIDEO_SHARD_HEADER_LEN..].to_vec(),
        })
    }
}

/// Computes recommended Reed-Solomon parity shard count for a frame given `data_shards` and FEC ratio (%).
#[must_use]
pub fn compute_parity_shards(data_shards: usize, fec_percent: u16) -> usize {
    if data_shards == 0 {
        return 0;
    }
    let raw = data_shards
        .saturating_mul(fec_percent as usize)
        .div_ceil(100);
    let max_parity = 255usize.saturating_sub(data_shards).max(1);
    raw.max(1).min(max_parity)
}

/// Splits an encoded video frame into `data_shards + parity_shards` Reed-Solomon GF(2^8) shards.
pub fn packetize_video_frame(
    frame_id: u32,
    capture_timestamp_us: u64,
    frame_bytes: &[u8],
    max_shard_bytes: usize,
    parity_shards: usize,
) -> Result<Vec<EncodedVideoShard>, ProtoError> {
    if frame_bytes.is_empty() {
        return Err(ProtoError::InvalidArgument(
            "video frame bytes cannot be empty".into(),
        ));
    }
    if max_shard_bytes == 0 || max_shard_bytes > u16::MAX as usize {
        return Err(ProtoError::InvalidArgument(format!(
            "invalid max_shard_bytes: {max_shard_bytes}"
        )));
    }
    if parity_shards == 0 {
        return Err(ProtoError::InvalidArgument(
            "parity_shards must be >= 1".into(),
        ));
    }

    let data_shards = frame_bytes.len().div_ceil(max_shard_bytes);
    if data_shards + parity_shards > 255 {
        return Err(ProtoError::Fec(format!(
            "total shards ({}) exceeds GF(2^8) limit 255",
            data_shards + parity_shards
        )));
    }

    let shard_len = frame_bytes.len().div_ceil(data_shards);
    let total_shards = data_shards + parity_shards;
    let mut matrix_shards = vec![vec![0u8; shard_len]; total_shards];

    for (idx, chunk) in frame_bytes.chunks(shard_len).enumerate() {
        matrix_shards[idx][..chunk.len()].copy_from_slice(chunk);
    }

    let rs = ReedSolomon::new(data_shards, parity_shards)
        .map_err(|e| ProtoError::Fec(format!("{e:?}")))?;
    rs.encode(&mut matrix_shards)
        .map_err(|e| ProtoError::Fec(format!("{e:?}")))?;

    let frame_byte_len = u32::try_from(frame_bytes.len())
        .map_err(|_| ProtoError::InvalidArgument("video frame exceeds 4 GiB".into()))?;
    let shard_payload_len = u16::try_from(shard_len)
        .map_err(|_| ProtoError::InvalidArgument("shard size exceeds u16::MAX".into()))?;

    let mut out = Vec::with_capacity(total_shards);
    for (idx, shard_data) in matrix_shards.into_iter().enumerate() {
        let header = VideoShardHeader {
            frame_id,
            shard_index: idx as u16,
            data_shards: data_shards as u16,
            parity_shards: parity_shards as u16,
            shard_payload_len,
            frame_byte_len,
            capture_timestamp_us,
        };
        out.push(EncodedVideoShard {
            header,
            is_parity: idx >= data_shards,
            shard_bytes: shard_data,
        });
    }
    Ok(out)
}

/// Output produced when a video frame completes (directly or via Reed-Solomon FEC recovery).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReassembledVideoFrame {
    pub frame_id: u32,
    pub capture_timestamp_us: u64,
    pub frame_bytes: Vec<u8>,
    pub fec_recovered_shards: usize,
}

#[derive(Debug)]
struct FrameAssemblyState {
    data_shards: usize,
    parity_shards: usize,
    shard_len: usize,
    frame_byte_len: usize,
    capture_timestamp_us: u64,
    shards: Vec<Option<Vec<u8>>>,
    received_count: usize,
    completed: bool,
}

/// Stateful per-session video frame reassembler & Reed-Solomon GF(2^8) FEC decoder.
#[derive(Debug, Default)]
pub struct VideoFrameReassembler {
    in_flight: BTreeMap<u32, FrameAssemblyState>,
    max_in_flight_frames: usize,
    last_frame_id: Option<u32>,
}

impl VideoFrameReassembler {
    /// Creates a reassembler keeping up to `max_in_flight_frames` incomplete frames in memory.
    #[must_use]
    pub fn new(max_in_flight_frames: usize) -> Self {
        Self {
            in_flight: BTreeMap::new(),
            max_in_flight_frames: max_in_flight_frames.max(2),
            last_frame_id: None,
        }
    }

    /// Inserts an arriving [`EncodedVideoShard`] and returns the complete frame if `>= data_shards` are present.
    pub fn push_shard(
        &mut self,
        shard: EncodedVideoShard,
    ) -> Result<Option<ReassembledVideoFrame>, ProtoError> {
        let h = shard.header;
        let data_shards = h.data_shards as usize;
        let parity_shards = h.parity_shards as usize;
        let total_shards = data_shards + parity_shards;
        let shard_idx = h.shard_index as usize;
        if data_shards == 0 || parity_shards == 0 || total_shards > 255 || shard_idx >= total_shards
        {
            return Err(ProtoError::Fec("invalid shard geometry".into()));
        }

        let ref_id = match self.last_frame_id {
            Some(prev) if (h.frame_id.wrapping_sub(prev) as i32) > 0 => {
                self.last_frame_id = Some(h.frame_id);
                h.frame_id
            }
            Some(prev) => prev,
            None => {
                self.last_frame_id = Some(h.frame_id);
                h.frame_id
            }
        };

        while self.in_flight.len() >= self.max_in_flight_frames
            && !self.in_flight.contains_key(&h.frame_id)
        {
            if let Some(&oldest_id) = self
                .in_flight
                .keys()
                .min_by_key(|&&id| id.wrapping_sub(ref_id) as i32)
            {
                self.in_flight.remove(&oldest_id);
            } else {
                break;
            }
        }

        let state = self
            .in_flight
            .entry(h.frame_id)
            .or_insert_with(|| FrameAssemblyState {
                data_shards,
                parity_shards,
                shard_len: h.shard_payload_len as usize,
                frame_byte_len: h.frame_byte_len as usize,
                capture_timestamp_us: h.capture_timestamp_us,
                shards: vec![None; total_shards],
                received_count: 0,
                completed: false,
            });

        if state.completed {
            return Ok(None);
        }
        if state.data_shards != data_shards
            || state.parity_shards != parity_shards
            || state.shard_len != h.shard_payload_len as usize
        {
            return Err(ProtoError::Fec(
                "inconsistent shard metadata within frame".into(),
            ));
        }

        if state.shards[shard_idx].is_none() {
            state.shards[shard_idx] = Some(shard.shard_bytes);
            state.received_count += 1;
        }

        if state.received_count < state.data_shards {
            return Ok(None);
        }

        let missing_data_shards = state.shards[..state.data_shards]
            .iter()
            .filter(|s| s.is_none())
            .count();

        if missing_data_shards > 0 {
            let rs = ReedSolomon::new(state.data_shards, state.parity_shards)
                .map_err(|e| ProtoError::Fec(format!("{e:?}")))?;
            rs.reconstruct_data(&mut state.shards)
                .map_err(|e| ProtoError::Fec(format!("{e:?}")))?;
        }

        let mut frame_bytes = Vec::with_capacity(state.data_shards * state.shard_len);
        for slot in &state.shards[..state.data_shards] {
            let bytes = slot
                .as_ref()
                .ok_or_else(|| ProtoError::Fec("missing data shard after reconstruction".into()))?;
            frame_bytes.extend_from_slice(bytes);
        }
        if frame_bytes.len() < state.frame_byte_len {
            return Err(ProtoError::Fec(
                "reconstructed frame shorter than declared frame_byte_len".into(),
            ));
        }
        frame_bytes.truncate(state.frame_byte_len);
        state.completed = true;
        let capture_timestamp_us = state.capture_timestamp_us;

        self.in_flight.remove(&h.frame_id);

        Ok(Some(ReassembledVideoFrame {
            frame_id: h.frame_id,
            capture_timestamp_us,
            frame_bytes,
            fec_recovered_shards: missing_data_shards,
        }))
    }
}

/// Wire layout for a 10ms Opus audio packet with optional `N-1` piggyback redundancy & In-Band FEC flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioFramePacket {
    pub frame_seq: u32,
    pub timestamp_ms: u32,
    pub inband_fec_enabled: bool,
    pub channels: u8,
    pub sample_rate_hz: u32,
    pub current_opus: Vec<u8>,
    pub prev_opus: Option<Vec<u8>>,
}

impl AudioFramePacket {
    /// Serializes the audio packet into its deterministic big-endian binary payload.
    pub fn encode(&self) -> Result<Vec<u8>, ProtoError> {
        let cur_len = u16::try_from(self.current_opus.len())
            .map_err(|_| ProtoError::InvalidArgument("current Opus frame exceeds u16".into()))?;
        let prev_slice = self.prev_opus.as_deref().unwrap_or(&[]);
        let prev_len = u16::try_from(prev_slice.len())
            .map_err(|_| ProtoError::InvalidArgument("previous Opus frame exceeds u16".into()))?;
        if self.sample_rate_hz == 0 || self.sample_rate_hz % 100 != 0 {
            return Err(ProtoError::InvalidArgument(format!(
                "invalid sample rate: {}",
                self.sample_rate_hz
            )));
        }
        let sr_div100 = u16::try_from(self.sample_rate_hz / 100)
            .map_err(|_| ProtoError::InvalidArgument("invalid sample rate".into()))?;

        let mut out = Vec::with_capacity(16 + self.current_opus.len() + prev_slice.len());
        out.extend_from_slice(&self.frame_seq.to_be_bytes());
        out.extend_from_slice(&self.timestamp_ms.to_be_bytes());
        out.extend_from_slice(&cur_len.to_be_bytes());
        out.extend_from_slice(&prev_len.to_be_bytes());
        out.push(u8::from(self.inband_fec_enabled));
        out.push(self.channels);
        out.extend_from_slice(&sr_div100.to_be_bytes());
        out.extend_from_slice(&self.current_opus);
        out.extend_from_slice(prev_slice);
        Ok(out)
    }

    /// Decodes an [`AudioFramePacket`] from a decrypted UDP payload.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        if bytes.len() < 16 {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "short audio packet: {} bytes",
                bytes.len()
            )));
        }
        let frame_seq = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let timestamp_ms = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let cur_len = u16::from_be_bytes([bytes[8], bytes[9]]) as usize;
        let prev_len = u16::from_be_bytes([bytes[10], bytes[11]]) as usize;
        let inband_fec_enabled = bytes[12] != 0;
        let channels = bytes[13];
        let sample_rate_hz = u32::from(u16::from_be_bytes([bytes[14], bytes[15]])) * 100;
        if channels == 0 || sample_rate_hz == 0 {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "invalid audio parameters: channels={channels}, sample_rate_hz={sample_rate_hz}"
            )));
        }

        let expected = 16 + cur_len + prev_len;
        if bytes.len() != expected {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "audio packet length mismatch: expected {expected}, got {}",
                bytes.len()
            )));
        }

        let current_opus = bytes[16..16 + cur_len].to_vec();
        let prev_opus = if prev_len > 0 {
            Some(bytes[16 + cur_len..expected].to_vec())
        } else {
            None
        };

        Ok(Self {
            frame_seq,
            timestamp_ms,
            inband_fec_enabled,
            channels,
            sample_rate_hz,
            current_opus,
            prev_opus,
        })
    }
}

/// Stateful sender helper that automatically piggybacks Opus frame `N-1` inside packet `N`.
#[derive(Debug, Default)]
pub struct AudioRedundancyEncoder {
    next_seq: u32,
    prev_opus: Option<Vec<u8>>,
}

impl AudioRedundancyEncoder {
    /// Wraps the next 10ms Opus frame (`48kHz`, `2ch`, `inband_fec=true`) with `N-1` piggyback bytes.
    #[must_use]
    pub fn wrap_next_frame(&mut self, timestamp_ms: u32, opus_bytes: Vec<u8>) -> AudioFramePacket {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let prev = self.prev_opus.replace(opus_bytes.clone());
        AudioFramePacket {
            frame_seq: seq,
            timestamp_ms,
            inband_fec_enabled: true,
            channels: 2,
            sample_rate_hz: 48_000,
            current_opus: opus_bytes,
            prev_opus: prev,
        }
    }
}

/// Audio frame emitted by [`AudioRedundancyReceiver`], indicating normal arrival vs recovery mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmittedAudioFrame {
    pub frame_seq: u32,
    pub opus_bytes: Vec<u8>,
    pub recovered_via_piggyback: bool,
    pub missing_prior_for_inband_fec: bool,
}

/// Zero-delay receiver that recovers isolated single-packet UDP drops from the `N-1` piggyback.
#[derive(Debug, Default)]
pub struct AudioRedundancyReceiver {
    last_emitted_seq: Option<u32>,
}

impl AudioRedundancyReceiver {
    /// Processes an arriving [`AudioFramePacket`] and returns 0, 1, or 2 ordered frames (recovered `N-1`, then `N`).
    #[must_use]
    pub fn push_packet(&mut self, pkt: AudioFramePacket) -> Vec<EmittedAudioFrame> {
        let mut out = Vec::with_capacity(2);

        if let Some(last) = self.last_emitted_seq {
            let diff = pkt.frame_seq.wrapping_sub(last) as i32;
            if diff <= 0 {
                return out;
            }
            let gap = diff as u32;
            if gap == 2
                && let Some(prev_bytes) = pkt.prev_opus
            {
                out.push(EmittedAudioFrame {
                    frame_seq: pkt.frame_seq.wrapping_sub(1),
                    opus_bytes: prev_bytes,
                    recovered_via_piggyback: true,
                    missing_prior_for_inband_fec: false,
                });
            } else if gap > 1 {
                if let Some(prev_bytes) = pkt.prev_opus {
                    out.push(EmittedAudioFrame {
                        frame_seq: pkt.frame_seq.wrapping_sub(1),
                        opus_bytes: prev_bytes,
                        recovered_via_piggyback: true,
                        missing_prior_for_inband_fec: pkt.inband_fec_enabled,
                    });
                } else {
                    out.push(EmittedAudioFrame {
                        frame_seq: pkt.frame_seq,
                        opus_bytes: pkt.current_opus,
                        recovered_via_piggyback: false,
                        missing_prior_for_inband_fec: pkt.inband_fec_enabled,
                    });
                    self.last_emitted_seq = Some(pkt.frame_seq);
                    return out;
                }
            }
        }

        out.push(EmittedAudioFrame {
            frame_seq: pkt.frame_seq,
            opus_bytes: pkt.current_opus,
            recovered_via_piggyback: false,
            missing_prior_for_inband_fec: false,
        });
        self.last_emitted_seq = Some(pkt.frame_seq);
        out
    }
}

/// Separate zero-lag hardware cursor position/shape update packet (`Host -> Client`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerUpdate {
    pub visible: bool,
    pub x: i32,
    pub y: i32,
    pub hotspot_x: u16,
    pub hotspot_y: u16,
    pub shape_id: u32,
    pub width: u16,
    pub height: u16,
    pub bgra_pixels: Vec<u8>,
}

impl PointerUpdate {
    /// Serializes the pointer update into compact big-endian binary format.
    pub fn encode(&self) -> Result<Vec<u8>, ProtoError> {
        let expected_pixels = usize::from(self.width)
            .checked_mul(usize::from(self.height))
            .and_then(|v| v.checked_mul(4))
            .ok_or_else(|| ProtoError::InvalidArgument("pointer dimensions overflow".into()))?;
        if !self.bgra_pixels.is_empty() && self.bgra_pixels.len() != expected_pixels {
            return Err(ProtoError::InvalidArgument(format!(
                "pointer pixel buffer mismatch: expected {expected_pixels}, got {}",
                self.bgra_pixels.len()
            )));
        }
        let mut out = Vec::with_capacity(21 + self.bgra_pixels.len());
        out.push(u8::from(self.visible));
        out.extend_from_slice(&self.x.to_be_bytes());
        out.extend_from_slice(&self.y.to_be_bytes());
        out.extend_from_slice(&self.hotspot_x.to_be_bytes());
        out.extend_from_slice(&self.hotspot_y.to_be_bytes());
        out.extend_from_slice(&self.shape_id.to_be_bytes());
        out.extend_from_slice(&self.width.to_be_bytes());
        out.extend_from_slice(&self.height.to_be_bytes());
        out.extend_from_slice(&self.bgra_pixels);
        Ok(out)
    }

    /// Decodes a [`PointerUpdate`] from decrypted UDP payload bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        if bytes.len() < 21 {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "short pointer packet: {} bytes",
                bytes.len()
            )));
        }
        let visible = bytes[0] != 0;
        let x = i32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
        let y = i32::from_be_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]);
        let hotspot_x = u16::from_be_bytes([bytes[9], bytes[10]]);
        let hotspot_y = u16::from_be_bytes([bytes[11], bytes[12]]);
        let shape_id = u32::from_be_bytes([bytes[13], bytes[14], bytes[15], bytes[16]]);
        let width = u16::from_be_bytes([bytes[17], bytes[18]]);
        let height = u16::from_be_bytes([bytes[19], bytes[20]]);
        let bgra_pixels = bytes[21..].to_vec();
        let expected_pixels = usize::from(width)
            .checked_mul(usize::from(height))
            .and_then(|v| v.checked_mul(4))
            .ok_or_else(|| ProtoError::InvalidPacketHeader("pointer dimensions overflow".into()))?;
        if !bgra_pixels.is_empty() && bgra_pixels.len() != expected_pixels {
            return Err(ProtoError::InvalidPacketHeader(
                "pointer pixel payload length mismatch".into(),
            ));
        }

        Ok(Self {
            visible,
            x,
            y,
            hotspot_x,
            hotspot_y,
            shape_id,
            width,
            height,
            bgra_pixels,
        })
    }
}
