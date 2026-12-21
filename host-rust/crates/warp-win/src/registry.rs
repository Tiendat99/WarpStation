//! Windows Registry queries (`SteamPath`, `InstallPath`, `ActiveProcess/pid`, `Apps/*/Running`).

use std::path::PathBuf;

use serde::Serialize;
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_EXPAND_SZ, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::{WinError, from_wide_nul, to_wide};

/// RAII wrapper for an open Windows Registry key handle.
pub struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an open registry key handle owned by this guard.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

/// Opens a registry key with `KEY_READ` access. Returns `Ok(None)` if the key does not exist.
pub fn open_key_read(root: HKEY, subkey: &str) -> Result<Option<RegKeyGuard>, WinError> {
    let subkey_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: `subkey_w` is NUL-terminated UTF-16 and `hkey` receives the opened handle.
    let err = unsafe { RegOpenKeyExW(root, PCWSTR(subkey_w.as_ptr()), 0, KEY_READ, &mut hkey) };
    if err == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if err.is_err() {
        return Err(WinError::from_win32_code("RegOpenKeyExW", err.0));
    }
    Ok(Some(RegKeyGuard(hkey)))
}

/// Reads a string (`REG_SZ` / `REG_EXPAND_SZ`) value from the Windows Registry.
pub fn read_reg_string(
    root: HKEY,
    subkey: &str,
    value_name: &str,
) -> Result<Option<String>, WinError> {
    let Some(guard) = open_key_read(root, subkey)? else {
        return Ok(None);
    };
    let value_w = to_wide(value_name);
    let mut reg_type = REG_VALUE_TYPE::default();
    let mut byte_len: u32 = 0;

    // SAFETY: Querying size first with `None` data pointer is standard Win32 Registry usage.
    let err = unsafe {
        RegQueryValueExW(
            guard.0,
            PCWSTR(value_w.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut byte_len),
        )
    };
    if err == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if err.is_err() {
        return Err(WinError::from_win32_code("RegQueryValueExW(size)", err.0));
    }
    if reg_type != REG_SZ && reg_type != REG_EXPAND_SZ {
        return Ok(None);
    }
    if byte_len == 0 {
        return Ok(Some(String::new()));
    }

    let word_len = (byte_len as usize).div_ceil(2);
    let mut buf = vec![0u16; word_len];
    let mut actual_bytes = (buf.len() * 2) as u32;
    // SAFETY: `buf` has `actual_bytes` capacity for the UTF-16 registry string.
    let err = unsafe {
        RegQueryValueExW(
            guard.0,
            PCWSTR(value_w.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut actual_bytes),
        )
    };
    if err.is_err() {
        return Err(WinError::from_win32_code("RegQueryValueExW(data)", err.0));
    }
    let valid_words = (actual_bytes as usize) / 2;
    Ok(Some(from_wide_nul(&buf[..valid_words.min(buf.len())])))
}

/// Reads a `REG_DWORD` (`u32`) value from the Windows Registry.
pub fn read_reg_dword(root: HKEY, subkey: &str, value_name: &str) -> Result<Option<u32>, WinError> {
    let Some(guard) = open_key_read(root, subkey)? else {
        return Ok(None);
    };
    let value_w = to_wide(value_name);
    let mut reg_type = REG_VALUE_TYPE::default();
    let mut data: u32 = 0;
    let mut byte_len: u32 = size_of::<u32>() as u32;

    // SAFETY: `data` points to a stack `u32` of size `byte_len`.
    let err = unsafe {
        RegQueryValueExW(
            guard.0,
            PCWSTR(value_w.as_ptr()),
            None,
            Some(&mut reg_type),
            Some((&raw mut data).cast::<u8>()),
            Some(&mut byte_len),
        )
    };
    if err == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if err.is_err() {
        return Err(WinError::from_win32_code("RegQueryValueExW(dword)", err.0));
    }
    if reg_type != REG_DWORD {
        return Ok(None);
    }
    Ok(Some(data))
}

/// Convenience helper reading a string value from `HKEY_LOCAL_MACHINE` (keeps higher crates free of `windows` deps).
pub fn read_hklm_string(subkey: &str, value_name: &str) -> Result<Option<String>, WinError> {
    read_reg_string(HKEY_LOCAL_MACHINE, subkey, value_name)
}

/// Convenience helper listing immediate subkey names under `HKEY_LOCAL_MACHINE\subkey`.
pub fn enum_hklm_subkeys(subkey: &str) -> Result<Vec<String>, WinError> {
    enum_subkeys(HKEY_LOCAL_MACHINE, subkey)
}

/// Convenience helper reading a string value from `HKEY_CURRENT_USER` (keeps higher crates free of `windows` deps).
pub fn read_hkcu_string(subkey: &str, value_name: &str) -> Result<Option<String>, WinError> {
    read_reg_string(HKEY_CURRENT_USER, subkey, value_name)
}

/// Convenience helper listing immediate subkey names under `HKEY_CURRENT_USER\subkey`.
pub fn enum_hkcu_subkeys(subkey: &str) -> Result<Vec<String>, WinError> {
    enum_subkeys(HKEY_CURRENT_USER, subkey)
}

/// Lists immediate subkey names under `root\subkey`.
pub fn enum_subkeys(root: HKEY, subkey: &str) -> Result<Vec<String>, WinError> {
    let Some(guard) = open_key_read(root, subkey)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut index: u32 = 0;

    loop {
        let mut name_buf = vec![0u16; 260];
        let mut name_len = name_buf.len() as u32;
        // SAFETY: `name_buf` is large enough for registry subkey names (`<= 255` chars + NUL).
        let err = unsafe {
            RegEnumKeyExW(
                guard.0,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if err == ERROR_NO_MORE_ITEMS {
            break;
        }
        if err == ERROR_MORE_DATA {
            index += 1;
            continue;
        }
        if err != WIN32_ERROR(0) {
            return Err(WinError::from_win32_code("RegEnumKeyExW", err.0));
        }
        out.push(String::from_utf16_lossy(&name_buf[..name_len as usize]));
        index += 1;
    }

    Ok(out)
}

/// Read-only Steam discovery snapshot from the Windows Registry.
#[derive(Debug, Clone, Serialize)]
pub struct SteamRegistryInfo {
    pub steam_path: Option<PathBuf>,
    pub steam_path_source: Option<String>,
    pub active_process_pid: Option<u32>,
    pub running_app_id: Option<u32>,
    pub running_apps_from_registry: Vec<u32>,
}

/// Reads Steam installation path and active process indicators from the Registry without modifying anything.
pub fn inspect_steam_registry() -> SteamRegistryInfo {
    let candidates = [
        (
            HKEY_CURRENT_USER,
            r"Software\Valve\Steam",
            "SteamPath",
            r"HKCU\Software\Valve\Steam\SteamPath",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
            r"HKLM\SOFTWARE\WOW6432Node\Valve\Steam\InstallPath",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Valve\Steam",
            "InstallPath",
            r"HKLM\SOFTWARE\Valve\Steam\InstallPath",
        ),
    ];

    let mut steam_path = None;
    let mut steam_path_source = None;
    for (root, key, val, label) in candidates {
        if let Ok(Some(raw)) = read_reg_string(root, key, val)
            && !raw.trim().is_empty()
        {
            steam_path = Some(PathBuf::from(raw));
            steam_path_source = Some(label.to_string());
            break;
        }
    }

    let active_process_pid = read_reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Valve\Steam\ActiveProcess",
        "pid",
    )
    .ok()
    .flatten()
    .filter(|&pid| pid != 0);

    let running_app_id = read_reg_dword(HKEY_CURRENT_USER, r"Software\Valve\Steam", "RunningAppID")
        .ok()
        .flatten()
        .filter(|&id| id != 0);

    let mut running_apps_from_registry = Vec::new();
    if let Ok(app_keys) = enum_subkeys(HKEY_CURRENT_USER, r"Software\Valve\Steam\Apps") {
        for app_key in app_keys {
            if let Ok(app_id) = app_key.parse::<u32>() {
                let full_subkey = format!(r"Software\Valve\Steam\Apps\{app_key}");
                if let Ok(Some(1)) = read_reg_dword(HKEY_CURRENT_USER, &full_subkey, "Running") {
                    running_apps_from_registry.push(app_id);
                }
            }
        }
    }

    SteamRegistryInfo {
        steam_path,
        steam_path_source,
        active_process_pid,
        running_app_id,
        running_apps_from_registry,
    }
}
