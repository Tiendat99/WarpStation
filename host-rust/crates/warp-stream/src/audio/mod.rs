//! Audio pipeline: 3-tier WASAPI loopback capture + low-delay `Opus` encoding (`N-1` + In-Band FEC).

pub mod opus;
pub mod wasapi;

pub use opus::{
    AudioRedundancyRing, OPUS_CHANNELS, OPUS_FRAME_INTERLEAVED_SAMPLES,
    OPUS_FRAME_SAMPLES_PER_CHANNEL, OPUS_SAMPLE_RATE, OpusEncoderWrapper,
};
pub use wasapi::{
    AudioCaptureTier, AudioEndpointInfo, AudioIsolationGuard, WasapiCaptureRequest,
    WasapiLoopbackCapturer, find_steam_streaming_speakers_id, list_active_render_endpoints,
};
