//! Low-latency client-to-host input packets (gamepad, KB/M, gyro aim) and 200ms `TelemetryFeedback` for AIMD ABR.

use crate::ProtoError;

/// Standard XInput button bitmasks (including hidden ordinal `XInputGetStateEx` Guide bit `0x0400`).
pub mod xinput_buttons {
    pub const DPAD_UP: u16 = 0x0001;
    pub const DPAD_DOWN: u16 = 0x0002;
    pub const DPAD_LEFT: u16 = 0x0004;
    pub const DPAD_RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const LEFT_THUMB: u16 = 0x0040;
    pub const RIGHT_THUMB: u16 = 0x0080;
    pub const LEFT_SHOULDER: u16 = 0x0100;
    pub const RIGHT_SHOULDER: u16 = 0x0200;
    pub const GUIDE: u16 = 0x0400;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
}

/// Snapshot of an Android gamepad mapped directly to XInput-compatible fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GamepadState {
    pub controller_index: u8,
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

/// Discriminated low-latency input event sent over the UDP AEAD channel (`Client -> Host`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEventKind {
    Gamepad(GamepadState),
    MouseMove {
        dx: i16,
        dy: i16,
        abs_x: u16,
        abs_y: u16,
        is_absolute: bool,
    },
    MouseButton {
        button: u8,
        pressed: bool,
    },
    MouseWheel {
        delta_x: i16,
        delta_y: i16,
    },
    KeyboardKey {
        scan_code: u16,
        extended: bool,
        pressed: bool,
    },
    GyroAim {
        delta_yaw_mdeg: i32,
        delta_pitch_mdeg: i32,
        ads_active: bool,
    },
}

/// Sequenced client input packet (`12B header + event payload`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputPacket {
    pub input_seq: u32,
    pub timestamp_us: u64,
    pub event: InputEventKind,
}

impl InputPacket {
    /// Serializes the input packet into compact big-endian binary wire format.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(28);
        out.extend_from_slice(&self.input_seq.to_be_bytes());
        out.extend_from_slice(&self.timestamp_us.to_be_bytes());
        match self.event {
            InputEventKind::Gamepad(gp) => {
                out.push(1);
                out.push(gp.controller_index);
                out.extend_from_slice(&gp.buttons.to_be_bytes());
                out.push(gp.left_trigger);
                out.push(gp.right_trigger);
                out.extend_from_slice(&gp.thumb_lx.to_be_bytes());
                out.extend_from_slice(&gp.thumb_ly.to_be_bytes());
                out.extend_from_slice(&gp.thumb_rx.to_be_bytes());
                out.extend_from_slice(&gp.thumb_ry.to_be_bytes());
            }
            InputEventKind::MouseMove {
                dx,
                dy,
                abs_x,
                abs_y,
                is_absolute,
            } => {
                out.push(2);
                out.extend_from_slice(&dx.to_be_bytes());
                out.extend_from_slice(&dy.to_be_bytes());
                out.extend_from_slice(&abs_x.to_be_bytes());
                out.extend_from_slice(&abs_y.to_be_bytes());
                out.push(u8::from(is_absolute));
            }
            InputEventKind::MouseButton { button, pressed } => {
                out.push(3);
                out.push(button);
                out.push(u8::from(pressed));
            }
            InputEventKind::MouseWheel { delta_x, delta_y } => {
                out.push(4);
                out.extend_from_slice(&delta_x.to_be_bytes());
                out.extend_from_slice(&delta_y.to_be_bytes());
            }
            InputEventKind::KeyboardKey {
                scan_code,
                extended,
                pressed,
            } => {
                out.push(5);
                out.extend_from_slice(&scan_code.to_be_bytes());
                out.push(u8::from(extended));
                out.push(u8::from(pressed));
            }
            InputEventKind::GyroAim {
                delta_yaw_mdeg,
                delta_pitch_mdeg,
                ads_active,
            } => {
                out.push(6);
                out.extend_from_slice(&delta_yaw_mdeg.to_be_bytes());
                out.extend_from_slice(&delta_pitch_mdeg.to_be_bytes());
                out.push(u8::from(ads_active));
            }
        }
        out
    }

    /// Decodes an [`InputPacket`] from decrypted UDP payload bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        if bytes.len() < 13 {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "short input packet: {} bytes",
                bytes.len()
            )));
        }
        let input_seq = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let timestamp_us = u64::from_be_bytes([
            bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9], bytes[10], bytes[11],
        ]);
        let kind = bytes[12];
        let body = &bytes[13..];
        let event = match kind {
            1 => {
                if body.len() != 13 {
                    return Err(ProtoError::InvalidPacketHeader(
                        "invalid gamepad input length".into(),
                    ));
                }
                InputEventKind::Gamepad(GamepadState {
                    controller_index: body[0],
                    buttons: u16::from_be_bytes([body[1], body[2]]),
                    left_trigger: body[3],
                    right_trigger: body[4],
                    thumb_lx: i16::from_be_bytes([body[5], body[6]]),
                    thumb_ly: i16::from_be_bytes([body[7], body[8]]),
                    thumb_rx: i16::from_be_bytes([body[9], body[10]]),
                    thumb_ry: i16::from_be_bytes([body[11], body[12]]),
                })
            }
            2 => {
                if body.len() != 9 {
                    return Err(ProtoError::InvalidPacketHeader(
                        "invalid mouse move length".into(),
                    ));
                }
                InputEventKind::MouseMove {
                    dx: i16::from_be_bytes([body[0], body[1]]),
                    dy: i16::from_be_bytes([body[2], body[3]]),
                    abs_x: u16::from_be_bytes([body[4], body[5]]),
                    abs_y: u16::from_be_bytes([body[6], body[7]]),
                    is_absolute: body[8] != 0,
                }
            }
            3 => {
                if body.len() != 2 {
                    return Err(ProtoError::InvalidPacketHeader(
                        "invalid mouse button length".into(),
                    ));
                }
                InputEventKind::MouseButton {
                    button: body[0],
                    pressed: body[1] != 0,
                }
            }
            4 => {
                if body.len() != 4 {
                    return Err(ProtoError::InvalidPacketHeader(
                        "invalid mouse wheel length".into(),
                    ));
                }
                InputEventKind::MouseWheel {
                    delta_x: i16::from_be_bytes([body[0], body[1]]),
                    delta_y: i16::from_be_bytes([body[2], body[3]]),
                }
            }
            5 => {
                if body.len() != 4 {
                    return Err(ProtoError::InvalidPacketHeader(
                        "invalid keyboard key length".into(),
                    ));
                }
                InputEventKind::KeyboardKey {
                    scan_code: u16::from_be_bytes([body[0], body[1]]),
                    extended: body[2] != 0,
                    pressed: body[3] != 0,
                }
            }
            6 => {
                if body.len() != 9 {
                    return Err(ProtoError::InvalidPacketHeader(
                        "invalid gyro aim length".into(),
                    ));
                }
                InputEventKind::GyroAim {
                    delta_yaw_mdeg: i32::from_be_bytes([body[0], body[1], body[2], body[3]]),
                    delta_pitch_mdeg: i32::from_be_bytes([body[4], body[5], body[6], body[7]]),
                    ads_active: body[8] != 0,
                }
            }
            other => {
                return Err(ProtoError::InvalidPacketHeader(format!(
                    "unknown input event kind {other}"
                )));
            }
        };

        Ok(Self {
            input_seq,
            timestamp_us,
            event,
        })
    }
}

/// Client telemetry sent every 200ms over UDP to drive Host AIMD Adaptive Bitrate (ABR).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TelemetryFeedback {
    pub interval_ms: u16,
    pub fec_recovered_shards: u32,
    pub unrecovered_frames: u32,
    pub decode_queue_depth: u16,
    pub avg_decode_time_us: u32,
    pub rtt_us: u32,
    pub rx_bitrate_kbps: u32,
}

impl TelemetryFeedback {
    /// Fixed binary payload size (`24` bytes).
    pub const WIRE_LEN: usize = 24;

    /// Encodes the telemetry feedback packet in big-endian byte order.
    #[must_use]
    pub fn encode(&self) -> [u8; Self::WIRE_LEN] {
        let mut out = [0u8; Self::WIRE_LEN];
        out[0..2].copy_from_slice(&self.interval_ms.to_be_bytes());
        out[2..6].copy_from_slice(&self.fec_recovered_shards.to_be_bytes());
        out[6..10].copy_from_slice(&self.unrecovered_frames.to_be_bytes());
        out[10..12].copy_from_slice(&self.decode_queue_depth.to_be_bytes());
        out[12..16].copy_from_slice(&self.avg_decode_time_us.to_be_bytes());
        out[16..20].copy_from_slice(&self.rtt_us.to_be_bytes());
        out[20..24].copy_from_slice(&self.rx_bitrate_kbps.to_be_bytes());
        out
    }

    /// Decodes a 24-byte [`TelemetryFeedback`] payload.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        if bytes.len() != Self::WIRE_LEN {
            return Err(ProtoError::InvalidPacketHeader(format!(
                "invalid telemetry feedback length: expected {}, got {}",
                Self::WIRE_LEN,
                bytes.len()
            )));
        }
        Ok(Self {
            interval_ms: u16::from_be_bytes([bytes[0], bytes[1]]),
            fec_recovered_shards: u32::from_be_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]),
            unrecovered_frames: u32::from_be_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]),
            decode_queue_depth: u16::from_be_bytes([bytes[10], bytes[11]]),
            avg_decode_time_us: u32::from_be_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
            rtt_us: u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
            rx_bitrate_kbps: u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
        })
    }
}
