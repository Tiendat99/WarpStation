//! Windows `.lnk` Shell Link resolver using `IShellLinkW` + `IPersistFile`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
use windows::core::{Interface, PCWSTR};

use crate::{from_wide_nul, to_wide};

/// Target metadata extracted from a Windows `.lnk` shortcut file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedShortcut {
    pub target_path: PathBuf,
    pub working_dir: Option<PathBuf>,
    pub arguments: String,
    pub description: String,
}

struct ComAptGuard(bool);
impl Drop for ComAptGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Paired with successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Resolves a Windows `.lnk` file into its executable target, working directory, and arguments.
#[must_use]
pub fn resolve_windows_shortcut_lnk(lnk_path: &Path) -> Option<ResolvedShortcut> {
    if !lnk_path.is_file() {
        return None;
    }
    let ext_ok = lnk_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    if !ext_ok {
        return None;
    }

    // SAFETY: Initialize COM on calling thread (tolerating existing apartment mode).
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let _com = if hr.is_ok() {
        ComAptGuard(true)
    } else if hr == RPC_E_CHANGED_MODE {
        ComAptGuard(false)
    } else {
        return None;
    };

    // SAFETY: Standard ShellLink COM object creation & read-only load.
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    let wide_lnk = to_wide(&lnk_path.to_string_lossy());
    unsafe { persist.Load(PCWSTR(wide_lnk.as_ptr()), STGM_READ) }.ok()?;

    let mut path_buf = vec![0u16; 1024];
    let mut args_buf = vec![0u16; 1024];
    let mut dir_buf = vec![0u16; 1024];
    let mut desc_buf = vec![0u16; 512];

    unsafe {
        link.GetPath(&mut path_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
        let _ = link.GetArguments(&mut args_buf);
        let _ = link.GetWorkingDirectory(&mut dir_buf);
        let _ = link.GetDescription(&mut desc_buf);
    }

    let target_raw = from_wide_nul(&path_buf);
    let target_str = expand_env_vars(&target_raw);
    if target_str.trim().is_empty() {
        return None;
    }
    let target_path = PathBuf::from(target_str);
    let working_dir_raw = from_wide_nul(&dir_buf);
    let working_dir_str = expand_env_vars(&working_dir_raw);
    let working_dir = if working_dir_str.trim().is_empty() {
        target_path.parent().map(Path::to_path_buf)
    } else {
        Some(PathBuf::from(working_dir_str))
    };

    Some(ResolvedShortcut {
        target_path,
        working_dir,
        arguments: from_wide_nul(&args_buf),
        description: from_wide_nul(&desc_buf),
    })
}

fn expand_env_vars(input: &str) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let wide = to_wide(input);
    // SAFETY: First call queries required output buffer length in UTF-16 code units.
    let needed = unsafe { ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), None) };
    if needed == 0 {
        return input.to_string();
    }
    let mut out = vec![0u16; needed as usize];
    // SAFETY: `out` is sized to `needed` UTF-16 code units.
    let written = unsafe { ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), Some(&mut out)) };
    if written == 0 || written as usize > out.len() {
        return input.to_string();
    }
    from_wide_nul(&out)
}
