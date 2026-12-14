//! Control channel (TCP + TLS 1.3) length-prefixed JSON framing and typed session/display messages.

use std::io::{Read, Write};

use serde::{Deserialize, Serialize};

use crate::{MAX_CONTROL_FRAME_BYTES, ProtoError};

/// Header length in bytes (`u32` big-endian payload length prefix).
pub const CONTROL_FRAME_HEADER_LEN: usize = 4;

/// Video codec negotiated for the streaming session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    H264,
    Hevc,
    Av1,
}

/// Color depth / HDR transfer mode negotiated for the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HdrMode {
    Sdr8Bit,
    Sdr10Bit,
    Hdr10,
}

/// Host & encoder latency/quality preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerfPreset {
    LowLatency,
    Balanced,
    Quality,
}

/// Controller injection backend mode requested by the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControllerMode {
    EmbeddedXInputShim,
    SendInputKbMouse,
    OptionalViGEm,
}

/// Client resolution scaling preset for FOCUS Mode virtual display matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderScalePreset {
    Native,
    Balanced75,
    Aspect1080p,
}

/// Physical screen orientation reported by the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayOrientation {
    Landscape,
    Portrait,
}

/// Android / client display HDR capabilities reported via `Display.Mode`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdrCapabilities {
    pub hdr10: bool,
    pub max_luminance_nits: u32,
    pub sdr_10bit: bool,
}

/// Display cutout / camera notch safe insets (handled client-side without shrinking Virtual Display).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SafeInsets {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// Client display capabilities sent before launching a stream (`PLAN.md §2.2`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientDisplayProfile {
    pub client_uuid: String,
    pub native_width: u32,
    pub native_height: u32,
    pub render_scale_preset: RenderScalePreset,
    pub supported_refresh_rates: Vec<f32>,
    pub preferred_fps: u32,
    pub hdr_capabilities: HdrCapabilities,
    pub orientation: DisplayOrientation,
    pub safe_insets: SafeInsets,
}

/// FOCUS Mode configuration (virtual display + physical monitor isolation + audio isolation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusModeConfig {
    pub enabled: bool,
    pub disable_physical_monitors: bool,
    pub audio_first_isolation: bool,
    pub fps_tier: u32,
}

/// Controller/shim compatibility indicator displayed in the game library UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameCompatibilityBadge {
    ZeroDriverXInputReady,
    KbMouseOrDirectInput,
    AntiCheatOrUwpWarning,
}

/// Game library item metadata synchronized between Windows Host and Android Client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameEntry {
    pub game_id: String,
    pub name: String,
    pub long_app_id: u64,
    pub compatibility: GameCompatibilityBadge,
    pub art_sha256: Option<String>,
}

/// Artwork asset variants cached in `./data/cache/art/` and sent to Android.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtworkKind {
    Poster,
    Grid,
    Hero,
    Logo,
    Icon,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloAckMeta {
    pub host_version: String,
}

/// Update phase reported by the Windows Host during remote/self-update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePhase {
    Idle,
    Checking,
    Downloading,
    Verifying,
    Applying,
    Restarting,
    UpToDate,
    Failed,
}

/// Control messages transmitted as `[u32 BE len][UTF-8 JSON]` frames over TLS 1.3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlMessage {
    Hello {
        protocol_version: u8,
        peer_name: String,
        peer_uuid: String,
    },
    HelloAck {
        protocol_version: u8,
        host_name: String,
        host_uuid: String,
        focus_vdd_available: bool,
        #[serde(default)]
        host_version: String,
    },
    ListGames,
    GameLibrary {
        games: Vec<GameEntry>,
    },
    GetArtwork {
        game_id: String,
        kind: ArtworkKind,
    },
    ArtworkData {
        game_id: String,
        kind: ArtworkKind,
        mime_type: String,
        data_base64: String,
    },
    StartSession {
        game_id: String,
        display_profile: ClientDisplayProfile,
        focus_mode: FocusModeConfig,
        bitrate_kbps: u32,
        codec: VideoCodec,
        hdr_mode: HdrMode,
        perf_preset: PerfPreset,
        controller_mode: ControllerMode,
    },
    StartSessionAck {
        session_id: u32,
        udp_port: u16,
        aead_session_key_hex: String,
        negotiated_width: u32,
        negotiated_height: u32,
        negotiated_fps: u32,
        codec: VideoCodec,
        hdr_mode: HdrMode,
        focus_active: bool,
    },
    StopSession {
        session_id: u32,
        reason: String,
    },
    RequestIdr {
        session_id: u32,
        reason: String,
    },
    Heartbeat {
        timestamp_us: u64,
    },
    HeartbeatAck {
        timestamp_us: u64,
    },
    ClipboardSync {
        text: String,
        sequence: u64,
    },
    HostTelemetry {
        session_id: u32,
        encode_time_us: u32,
        capture_fps_x100: u32,
        bitrate_kbps: u32,
        uac_secure_desktop: bool,
        focus_active: bool,
    },
    RumbleEvent {
        controller_index: u8,
        low_freq_motor: u16,
        high_freq_motor: u16,
    },
    SessionResumeCheck {
        client_uuid: String,
    },
    SessionResumeAvailable {
        session_id: u32,
        game_id: String,
        udp_port: u16,
    },
    CheckHostUpdate,
    TriggerHostUpdate {
        target_version: Option<String>,
    },
    HostUpdateStatus {
        current_version: String,
        latest_version: Option<String>,
        update_available: bool,
        phase: UpdatePhase,
        progress_pct: u8,
        changelog: Option<String>,
        error: Option<String>,
    },
    Error {
        code: String,
        message: String,
    },
}

/// Encodes a [`ControlMessage`] into `[u32 BE length][UTF-8 JSON]`.
pub fn encode_control_frame(msg: &ControlMessage) -> Result<Vec<u8>, ProtoError> {
    let payload = serde_json::to_vec(msg)?;
    if payload.len() > MAX_CONTROL_FRAME_BYTES {
        return Err(ProtoError::ControlFrameTooLarge(payload.len()));
    }
    let len_u32 = u32::try_from(payload.len())
        .map_err(|_| ProtoError::ControlFrameTooLarge(payload.len()))?;
    let mut out = Vec::with_capacity(CONTROL_FRAME_HEADER_LEN + payload.len());
    out.extend_from_slice(&len_u32.to_be_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Decodes a single `[u32 BE length][UTF-8 JSON]` frame from a byte slice, returning `(message, bytes_consumed)`.
pub fn decode_control_frame(buf: &[u8]) -> Result<(ControlMessage, usize), ProtoError> {
    if buf.len() < CONTROL_FRAME_HEADER_LEN {
        return Err(ProtoError::IncompleteFrame {
            needed: CONTROL_FRAME_HEADER_LEN,
            available: buf.len(),
        });
    }
    let len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    if len > MAX_CONTROL_FRAME_BYTES {
        return Err(ProtoError::ControlFrameTooLarge(len));
    }
    let total = CONTROL_FRAME_HEADER_LEN + len;
    if buf.len() < total {
        return Err(ProtoError::IncompleteFrame {
            needed: total,
            available: buf.len(),
        });
    }
    let msg = serde_json::from_slice::<ControlMessage>(&buf[CONTROL_FRAME_HEADER_LEN..total])?;
    Ok((msg, total))
}

/// Writes one length-prefixed control frame to a synchronous stream (`TcpStream` / `TlsStream`).
pub fn write_control_frame<W: Write>(
    writer: &mut W,
    msg: &ControlMessage,
) -> Result<(), ProtoError> {
    let frame = encode_control_frame(msg)?;
    writer.write_all(&frame)?;
    writer.flush()?;
    Ok(())
}

/// Reads one length-prefixed control frame from a synchronous stream.
pub fn read_control_frame<R: Read>(reader: &mut R) -> Result<ControlMessage, ProtoError> {
    let mut len_buf = [0u8; CONTROL_FRAME_HEADER_LEN];
    reader.read_exact(&mut len_buf)?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_CONTROL_FRAME_BYTES {
        return Err(ProtoError::ControlFrameTooLarge(len));
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    Ok(serde_json::from_slice(&payload)?)
}
