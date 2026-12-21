//! `warp-steam`: Steam ecosystem integration & Zero-API-Key artwork engine.
//!
//! Replaces SGDBoop / BoilR with safe diff-based background sync,
//! binary/text VDF round-trip verification, timestamped backups, and
//! procedural poster/hero/logo generation from extracted PE icons.

pub mod artwork;
pub mod backup;
pub mod scanner;
pub mod steamgriddb;
pub mod storefronts;
pub mod sync;
pub mod vdf;

use thiserror::Error;

/// Errors produced by Steam VDF parsing, scanning, artwork, backup, or sync operations.
#[derive(Debug, Error)]
pub enum SteamError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Windows OS error: {0}")]
    Win(#[from] warp_win::WinError),

    #[error("Text VDF parse error: {0}")]
    VdfParse(String),

    #[error("Binary VDF parse error: {0}")]
    BinaryVdf(String),

    #[error("Image/artwork error: {0}")]
    Image(#[from] image::ImageError),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Backup verification failed: {0}")]
    BackupIntegrity(String),

    #[error("Sync error: {0}")]
    Sync(String),
}
