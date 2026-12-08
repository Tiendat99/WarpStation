//! `warp-stream`: Core Windows capture, hardware encoding, audio loopback, and input injection engine.
//!
//! Replaces Sunshine / Apollo with a pure-Rust zero-driver-first pipeline.

pub mod audio;
pub mod capture;
pub mod display;
pub mod encode;
pub mod input;
pub mod probe;

use thiserror::Error;

/// Unified error type for `warp-stream` capture, encode, audio, display, and input pipelines.
#[derive(Debug, Error)]
pub enum StreamError {
    #[error("Windows OS error: {0}")]
    Win(#[from] warp_win::WinError),

    #[error("Protocol error: {0}")]
    Proto(#[from] warp_proto::ProtoError),

    #[error("Win32 COM/API error: {0}")]
    Windows(#[from] windows::core::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Capture error: {0}")]
    Capture(String),

    #[error("Encoder error: {0}")]
    Encoder(String),

    #[error("Audio error: {0}")]
    Audio(String),

    #[error("Opus codec error: {0}")]
    Opus(String),

    #[error("WASAPI audio error: {0}")]
    Wasapi(String),

    #[error("Display error: {0}")]
    Display(String),

    #[error("Input error: {0}")]
    Input(String),
}
