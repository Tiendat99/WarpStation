//! Video capture subsystem (`DXGI` Desktop Duplication primary + `WGC` fallback).

pub mod dxgi;
pub mod wgc;

pub use dxgi::DxgiDesktopCapturer;
pub use wgc::WgcCapturer;

use warp_proto::media::PointerUpdate;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use crate::StreamError;

/// Captured GPU texture + optional separate hardware cursor update.
pub struct CapturedFrame {
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
    pub format: DXGI_FORMAT,
    pub capture_timestamp_us: u64,
    pub pointer: Option<PointerUpdate>,
}

/// Result of polling the active desktop capturer for the next frame.
pub enum CaptureStatus {
    Frame(CapturedFrame),
    /// Cursor position/shape changed even though no new desktop pixels accumulated (`AccumulatedFrames == 0`).
    PointerOnly(PointerUpdate),
    Timeout,
    SecureDesktopActive,
    AccessLost,
}

/// Abstraction over `DxgiDesktopCapturer` (primary) and `WgcCapturer` (fallback).
pub trait DesktopCapturer {
    fn acquire_next_frame(&mut self, timeout_ms: u32) -> Result<CaptureStatus, StreamError>;
    fn output_dimensions(&self) -> (u32, u32);
}
