//! `warp-win`: Isolated Windows OS interaction layer.
//!
//! Handles Steam Registry discovery, OS/driver read-only inspection (`doctor`),
//! PE header / IAT / icon inspection, native process lifecycle tracking,
//! atomic file replacement, and zero-data-loss session watchdog recovery.

pub mod inspector;
pub mod lnk;
pub mod network;
pub mod pe;
pub mod power;
pub mod process;
pub mod registry;
pub mod watchdog;

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};
use thiserror::Error;
use windows::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows::core::PCWSTR;

/// Errors returned by Windows OS boundary operations in `warp-win`.
#[derive(Debug, Error)]
pub enum WinError {
    #[error("Win32 API call `{op}` failed with code {code:#010x}: {message}")]
    Win32 {
        op: &'static str,
        code: u32,
        message: String,
    },

    #[error("I/O error during `{op}`: {source}")]
    Io {
        op: &'static str,
        #[source]
        source: std::io::Error,
    },

    #[error("PE parse error: {0}")]
    Pe(String),
}

impl WinError {
    pub(crate) fn from_win32_code(op: &'static str, code: u32) -> Self {
        let io_err = std::io::Error::from_raw_os_error(code as i32);
        Self::Win32 {
            op,
            code,
            message: io_err.to_string(),
        }
    }

    pub(crate) fn from_windows_err(op: &'static str, err: windows::core::Error) -> Self {
        Self::Win32 {
            op,
            code: err.code().0 as u32,
            message: err.message(),
        }
    }
}

/// Creates a `std::process::Command` configured with `CREATE_NO_WINDOW` (`0x0800_0000`)
/// so child processes spawned by a GUI/Tray host never flash a console/terminal window.
#[must_use]
pub fn command_no_window(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = std::process::Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Computes lowercase hex SHA-256 of an in-memory byte slice.
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Computes lowercase hex SHA-256 of a file on disk using streaming reads.
pub fn sha256_file(path: &Path) -> Result<String, WinError> {
    let mut file = std::fs::File::open(path).map_err(|source| WinError::Io {
        op: "sha256_file(open)",
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|source| WinError::Io {
            op: "sha256_file(read)",
            source,
        })?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Writes `data` to a unique temp sibling, flushes via `sync_all()`, and atomically replaces `target`
/// using `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`.
pub fn atomic_write_bytes(target: &Path, data: &[u8]) -> Result<(), WinError> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|source| WinError::Io {
            op: "atomic_write_bytes(create_dir_all)",
            source,
        })?;
    }

    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path =
        target.with_file_name(format!("{file_name}.{}.{seq}.warp.tmp", std::process::id()));

    let write_res = (|| -> Result<(), WinError> {
        let mut f = std::fs::File::create(&tmp_path).map_err(|source| WinError::Io {
            op: "atomic_write_bytes(create_tmp)",
            source,
        })?;
        f.write_all(data).map_err(|source| WinError::Io {
            op: "atomic_write_bytes(write_tmp)",
            source,
        })?;
        f.sync_all().map_err(|source| WinError::Io {
            op: "atomic_write_bytes(sync_all)",
            source,
        })?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    let tmp_w = to_wide(&tmp_path.to_string_lossy());
    let dst_w = to_wide(&target.to_string_lossy());
    // SAFETY: `tmp_w` and `dst_w` are NUL-terminated UTF-16 paths; `MoveFileExW` atomically replaces `dst_w`.
    if let Err(e) = unsafe {
        MoveFileExW(
            PCWSTR(tmp_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(WinError::from_windows_err("MoveFileExW", e));
    }

    Ok(())
}

pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn from_wide_nul(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub(crate) fn from_wide_multi_sz(buf: &[u16]) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < buf.len() {
        let rel_end = buf[start..]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(buf.len() - start);
        if rel_end == 0 {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[start..start + rel_end]));
        start += rel_end + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_and_sha256_roundtrip() {
        let dir = std::env::temp_dir().join(format!("warp_win_atomic_test_{}", std::process::id()));
        let target = dir.join("test.bin");
        let payload = b"WarpStation atomic write payload";
        atomic_write_bytes(&target, payload).expect("atomic write");
        assert_eq!(std::fs::read(&target).unwrap(), payload);
        assert_eq!(sha256_file(&target).unwrap(), sha256_hex(payload));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
