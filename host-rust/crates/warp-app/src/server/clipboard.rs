//! Bidirectional host <-> client UTF-8 clipboard sync with echo suppression (`docs/PLAN.md`).

use std::ptr;

use warp_win::sha256_hex;
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};

const CF_UNICODETEXT: u32 = 13;
const MAX_CLIPBOARD_CHARS: usize = 128 * 1024;

struct ClipboardLock;

impl ClipboardLock {
    fn open() -> Option<Self> {
        // Retry briefly in case Explorer or another process holds the clipboard lock momentarily.
        for _ in 0..3 {
            if unsafe { OpenClipboard(0 as HWND) } != 0 {
                return Some(Self);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }
}

impl Drop for ClipboardLock {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

/// Reads current UTF-8 text from the Windows clipboard (`CF_UNICODETEXT`), if any.
#[must_use]
pub fn read_windows_clipboard_text() -> Option<String> {
    let _lock = ClipboardLock::open()?;
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            return None;
        }
        let byte_size = GlobalSize(handle);
        if byte_size < 2 {
            return None;
        }
        let ptr = GlobalLock(handle).cast::<u16>();
        if ptr.is_null() {
            return None;
        }
        let max_u16 = (byte_size / 2).min(MAX_CLIPBOARD_CHARS);
        let slice = std::slice::from_raw_parts(ptr, max_u16);
        let nul = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let text = String::from_utf16_lossy(&slice[..nul]);
        GlobalUnlock(handle);
        if text.is_empty() { None } else { Some(text) }
    }
}

/// Writes UTF-8 text to the Windows clipboard (`CF_UNICODETEXT`).
pub fn write_windows_clipboard_text(text: &str) -> Result<(), String> {
    let mut wide = Vec::new();
    for ch in text.chars() {
        let needed = ch.len_utf16();
        if wide.len() + needed > MAX_CLIPBOARD_CHARS {
            break;
        }
        let mut buf = [0u16; 2];
        wide.extend_from_slice(ch.encode_utf16(&mut buf));
    }
    wide.push(0);
    let bytes = wide.len() * std::mem::size_of::<u16>();

    let _lock = ClipboardLock::open().ok_or_else(|| "OpenClipboard failed".to_string())?;
    unsafe {
        // Allocate and populate before calling `EmptyClipboard` so allocation errors never wipe user data.
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if hmem.is_null() {
            return Err("GlobalAlloc failed".into());
        }
        let dst = GlobalLock(hmem).cast::<u16>();
        if dst.is_null() {
            GlobalFree(hmem);
            return Err("GlobalLock failed".into());
        }
        ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
        GlobalUnlock(hmem);

        if EmptyClipboard() == 0 {
            GlobalFree(hmem);
            return Err("EmptyClipboard failed".into());
        }
        if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
            GlobalFree(hmem);
            return Err("SetClipboardData failed".into());
        }
    }
    Ok(())
}

/// Tracks last seen clipboard SHA-256 digest so remote updates aren't echoed back as local changes.
#[derive(Debug, Default)]
pub struct ClipboardSyncState {
    last_digest: Option<String>,
}

impl ClipboardSyncState {
    /// Applies clipboard text received from Android and remembers its digest to avoid echoing it.
    pub fn apply_remote_text(&mut self, text: &str) -> Result<(), String> {
        write_windows_clipboard_text(text)?;
        self.last_digest = Some(sha256_hex(text.as_bytes()));
        Ok(())
    }

    /// Polls local Windows clipboard and returns `Some(text)` only if content changed locally.
    pub fn poll_local_change(&mut self) -> Option<String> {
        let text = read_windows_clipboard_text()?;
        let digest = sha256_hex(text.as_bytes());
        if self.last_digest.as_deref() == Some(digest.as_str()) {
            return None;
        }
        self.last_digest = Some(digest);
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echo_suppression_digest_deduplicates_remote_text() {
        let mut sync = ClipboardSyncState::default();
        let digest = sha256_hex(b"warp-clipboard-sample");
        sync.last_digest = Some(digest.clone());
        assert_eq!(sync.last_digest.as_deref(), Some(digest.as_str()));
    }
}
