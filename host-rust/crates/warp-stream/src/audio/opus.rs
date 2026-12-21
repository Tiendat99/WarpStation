//! Static `libopus` encoder wrapper tuned for 48 kHz stereo 10 ms game audio with In-Band FEC and `N-1` packet redundancy.

use std::ffi::c_int;

use opus_static_sys::{
    OPUS_APPLICATION_RESTRICTED_LOWDELAY, OPUS_OK, OPUS_SET_BITRATE_REQUEST,
    OPUS_SET_INBAND_FEC_REQUEST, OPUS_SET_PACKET_LOSS_PERC_REQUEST, OPUS_SET_SIGNAL_REQUEST,
    OPUS_SIGNAL_MUSIC, OpusEncoder, opus_encode, opus_encode_float, opus_encoder_create,
    opus_encoder_ctl, opus_encoder_destroy,
};

use crate::StreamError;

/// Standard streaming audio sample rate (48 kHz).
pub const OPUS_SAMPLE_RATE: u32 = 48_000;
/// Stereo channels.
pub const OPUS_CHANNELS: usize = 2;
/// Low-latency 10 ms Opus frame duration (`480` samples per channel at 48 kHz).
pub const OPUS_FRAME_SAMPLES_PER_CHANNEL: usize = 480;
/// Interleaved stereo sample count per 10 ms frame.
pub const OPUS_FRAME_INTERLEAVED_SAMPLES: usize = OPUS_FRAME_SAMPLES_PER_CHANNEL * OPUS_CHANNELS;
/// Maximum encoded payload buffer per 10 ms Opus frame.
pub const OPUS_MAX_PACKET_BYTES: usize = 1275;

/// RAII wrapper around `libopus` `OpusEncoder` configured for 10 ms low-latency game audio.
pub struct OpusEncoderWrapper {
    ptr: *mut OpusEncoder,
    channels: usize,
    bitrate_bps: i32,
}

// SAFETY: `OpusEncoder` owns isolated state with no thread-local affinity; callers hold `&mut self`.
unsafe impl Send for OpusEncoderWrapper {}

impl OpusEncoderWrapper {
    /// Creates a new 48 kHz stereo low-delay Opus encoder with In-Band FEC enabled.
    pub fn new(bitrate_bps: i32, expected_loss_perc: i32) -> Result<Self, StreamError> {
        let mut err: c_int = 0;
        let ptr = unsafe {
            opus_encoder_create(
                OPUS_SAMPLE_RATE as i32,
                OPUS_CHANNELS as c_int,
                OPUS_APPLICATION_RESTRICTED_LOWDELAY as c_int,
                &mut err,
            )
        };
        if ptr.is_null() || err != OPUS_OK as c_int {
            return Err(StreamError::Opus(format!(
                "opus_encoder_create failed (code {err})"
            )));
        }

        let mut enc = Self {
            ptr,
            channels: OPUS_CHANNELS,
            bitrate_bps: bitrate_bps.clamp(24_000, 510_000),
        };
        enc.ctl_i32(OPUS_SET_BITRATE_REQUEST as c_int, enc.bitrate_bps)?;
        enc.ctl_i32(OPUS_SET_SIGNAL_REQUEST as c_int, OPUS_SIGNAL_MUSIC as c_int)?;
        enc.ctl_i32(OPUS_SET_INBAND_FEC_REQUEST as c_int, 1)?;
        enc.set_packet_loss_perc(expected_loss_perc)?;
        Ok(enc)
    }

    fn ctl_i32(&mut self, request: c_int, value: c_int) -> Result<(), StreamError> {
        let rc = unsafe { opus_encoder_ctl(self.ptr, request, value) };
        if rc != OPUS_OK as c_int {
            return Err(StreamError::Opus(format!(
                "opus_encoder_ctl({request}) failed with {rc}"
            )));
        }
        Ok(())
    }

    /// Updates target Opus bitrate (bits per second).
    pub fn set_bitrate(&mut self, bitrate_bps: i32) -> Result<(), StreamError> {
        let clamped = bitrate_bps.clamp(24_000, 510_000);
        self.ctl_i32(OPUS_SET_BITRATE_REQUEST as c_int, clamped)?;
        self.bitrate_bps = clamped;
        Ok(())
    }

    /// Updates expected packet loss percentage (`0..=100`) to drive In-Band FEC allocation.
    pub fn set_packet_loss_perc(&mut self, expected_loss_perc: i32) -> Result<(), StreamError> {
        self.ctl_i32(
            OPUS_SET_PACKET_LOSS_PERC_REQUEST as c_int,
            expected_loss_perc.clamp(0, 100),
        )
    }

    /// Returns the configured bitrate in bps.
    #[must_use]
    pub const fn bitrate_bps(&self) -> i32 {
        self.bitrate_bps
    }

    /// Encodes one interleaved `i16` 10 ms stereo PCM frame (`960` samples).
    pub fn encode_i16(&mut self, pcm_interleaved: &[i16]) -> Result<Vec<u8>, StreamError> {
        let expected = OPUS_FRAME_SAMPLES_PER_CHANNEL * self.channels;
        if pcm_interleaved.len() != expected {
            return Err(StreamError::Opus(format!(
                "expected {expected} interleaved i16 samples, got {}",
                pcm_interleaved.len()
            )));
        }
        let mut out = vec![0u8; OPUS_MAX_PACKET_BYTES];
        let written = unsafe {
            opus_encode(
                self.ptr,
                pcm_interleaved.as_ptr(),
                OPUS_FRAME_SAMPLES_PER_CHANNEL as c_int,
                out.as_mut_ptr(),
                out.len() as i32,
            )
        };
        if written < 0 {
            return Err(StreamError::Opus(format!("opus_encode failed ({written})")));
        }
        out.truncate(written as usize);
        Ok(out)
    }

    /// Encodes one interleaved `f32` 10 ms stereo PCM frame (`960` samples).
    pub fn encode_f32(&mut self, pcm_interleaved: &[f32]) -> Result<Vec<u8>, StreamError> {
        let expected = OPUS_FRAME_SAMPLES_PER_CHANNEL * self.channels;
        if pcm_interleaved.len() != expected {
            return Err(StreamError::Opus(format!(
                "expected {expected} interleaved f32 samples, got {}",
                pcm_interleaved.len()
            )));
        }
        let sanitized: Vec<f32> = pcm_interleaved
            .iter()
            .map(|&s| {
                if s.is_finite() {
                    s.clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            })
            .collect();
        let mut out = vec![0u8; OPUS_MAX_PACKET_BYTES];
        let written = unsafe {
            opus_encode_float(
                self.ptr,
                sanitized.as_ptr(),
                OPUS_FRAME_SAMPLES_PER_CHANNEL as c_int,
                out.as_mut_ptr(),
                out.len() as i32,
            )
        };
        if written < 0 {
            return Err(StreamError::Opus(format!(
                "opus_encode_float failed ({written})"
            )));
        }
        out.truncate(written as usize);
        Ok(out)
    }
}

impl Drop for OpusEncoderWrapper {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                opus_encoder_destroy(self.ptr);
            }
            self.ptr = std::ptr::null_mut();
        }
    }
}

/// Maintains the previous Opus frame so every outgoing audio datagram embeds `N` + optional `N-1`.
#[derive(Debug, Default)]
pub struct AudioRedundancyRing {
    prev_frame: Option<Vec<u8>>,
}

impl AudioRedundancyRing {
    /// Records `current` and returns `(current, prev_copy)` for `warp_proto::media::AudioPacket`.
    pub fn push(&mut self, current: Vec<u8>) -> (Vec<u8>, Option<Vec<u8>>) {
        let prev = self.prev_frame.replace(current.clone());
        (current, prev)
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::c_int;

    use opus_static_sys::{OPUS_OK, opus_decode, opus_decoder_create, opus_decoder_destroy};

    use super::*;

    #[test]
    fn encodes_and_decodes_10ms_stereo_48khz_sine_with_redundancy() {
        let mut enc = OpusEncoderWrapper::new(128_000, 5).expect("create Opus encoder");
        let mut pcm = vec![0i16; OPUS_FRAME_INTERLEAVED_SAMPLES];
        for i in 0..OPUS_FRAME_SAMPLES_PER_CHANNEL {
            let phase = (i as f32) * 2.0 * std::f32::consts::PI * 440.0 / 48_000.0;
            let sample = (phase.sin() * 12_000.0) as i16;
            pcm[i * 2] = sample;
            pcm[i * 2 + 1] = sample;
        }

        let mut ring = AudioRedundancyRing::default();
        let pkt1 = enc.encode_i16(&pcm).expect("encode frame 1");
        assert!(!pkt1.is_empty() && pkt1.len() < 512);
        let (c1, p1) = ring.push(pkt1);
        assert!(p1.is_none());

        let pkt2 = enc.encode_i16(&pcm).expect("encode frame 2");
        let (c2, p2) = ring.push(pkt2);
        assert_eq!(p2.as_deref(), Some(c1.as_slice()));

        let mut dec_err: c_int = 0;
        let dec = unsafe { opus_decoder_create(48_000, 2, &mut dec_err) };
        assert!(!dec.is_null() && dec_err == OPUS_OK as c_int);
        let mut decoded = vec![0i16; OPUS_FRAME_INTERLEAVED_SAMPLES];
        let samples = unsafe {
            opus_decode(
                dec,
                c2.as_ptr(),
                c2.len() as i32,
                decoded.as_mut_ptr(),
                OPUS_FRAME_SAMPLES_PER_CHANNEL as c_int,
                0,
            )
        };
        unsafe { opus_decoder_destroy(dec) };
        assert_eq!(samples, OPUS_FRAME_SAMPLES_PER_CHANNEL as c_int);
    }
}
