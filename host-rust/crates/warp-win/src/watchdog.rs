//! Write-Ahead Shim Journal (`active_shims.json` + SHA-256 cleanup),
//! Write-Ahead Focus Snapshot (`active_focus_snapshot.json`), Audio Endpoint restoration,
//! Panic Hotkey (`Ctrl+Alt+Shift+R`), and Out-of-Process `--guardian`.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_PATH_INFO, DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ALL_PATHS, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
    SDC_ALLOW_CHANGES, SDC_APPLY, SDC_USE_SUPPLIED_DISPLAY_CONFIG, SetDisplayConfig,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, LUID, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    IMMDeviceEnumerator, MMDeviceEnumerator, eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Power::PowerSetActiveScheme;
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, OpenEventW, OpenProcess, PROCESS_SYNCHRONIZE, ResetEvent,
    SYNCHRONIZATION_ACCESS_RIGHTS, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WM_HOTKEY};
use windows::core::{GUID, HRESULT, Interface, PCWSTR, PWSTR};

use crate::power::set_wlan_background_scan_for;
use crate::process::is_pid_alive;
use crate::{WinError, atomic_write_bytes, command_no_window, sha256_file, to_wide};

// ============================================================================
// Write-Ahead Shim Journal (`./data/active_shims.json`)
// ============================================================================

/// Single Write-Ahead Shim Journal entry (`docs/PLAN.md §8.4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveShimEntry {
    pub target_dll_path: PathBuf,
    pub shim_sha256: String,
    pub backup_original_path: Option<PathBuf>,
    pub original_sha256: Option<String>,
    pub game_pid: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActiveShimsJournal {
    pub entries: Vec<ActiveShimEntry>,
}

impl ActiveShimsJournal {
    pub fn load(path: &Path) -> Result<Self, WinError> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let raw = std::fs::read(path).map_err(|source| WinError::Io {
            op: "ActiveShimsJournal::load",
            source,
        })?;
        serde_json::from_slice(&raw).map_err(|e| WinError::Io {
            op: "ActiveShimsJournal::parse",
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), WinError> {
        let json = serde_json::to_vec_pretty(self).map_err(|e| WinError::Io {
            op: "ActiveShimsJournal::serialize",
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
        })?;
        atomic_write_bytes(path, &json)
    }
}

/// Appends an entry to `./data/active_shims.json` (`sync_all()`ed before placing DLL).
pub fn record_active_shim(journal_path: &Path, entry: ActiveShimEntry) -> Result<(), WinError> {
    let mut journal = ActiveShimsJournal::load(journal_path)?;
    journal
        .entries
        .retain(|e| e.target_dll_path != entry.target_dll_path);
    journal.entries.push(entry);
    journal.save(journal_path)
}

/// Cleans up temporary shim DLLs whose `game_pid` has exited (or unconditionally if `force_all`),
/// verifying the file on disk still matches `shim_sha256` before deleting (`docs/PLAN.md §8.4`).
pub fn cleanup_shims(journal_path: &Path, force_all: bool) -> Result<usize, WinError> {
    let mut journal = ActiveShimsJournal::load(journal_path)?;
    if journal.entries.is_empty() {
        return Ok(0);
    }

    let mut remaining = Vec::new();
    let mut cleaned = 0usize;

    for entry in journal.entries {
        if !force_all && entry.game_pid != 0 && is_pid_alive(entry.game_pid) {
            remaining.push(entry);
            continue;
        }

        if entry.target_dll_path.is_file() {
            let Ok(actual_hash) = sha256_file(&entry.target_dll_path) else {
                remaining.push(entry);
                continue;
            };
            if actual_hash != entry.shim_sha256 {
                remaining.push(entry);
                continue;
            }
            if std::fs::remove_file(&entry.target_dll_path).is_err() {
                remaining.push(entry);
                continue;
            }
            if let Some(backup_path) = &entry.backup_original_path
                && backup_path.is_file()
            {
                let backup_ok = entry
                    .original_sha256
                    .as_ref()
                    .is_none_or(|exp| sha256_file(backup_path).ok().as_ref() == Some(exp));
                if backup_ok {
                    match std::fs::read(backup_path) {
                        Ok(orig_bytes) => {
                            if atomic_write_bytes(&entry.target_dll_path, &orig_bytes).is_ok() {
                                let _ = std::fs::remove_file(backup_path);
                            } else {
                                remaining.push(entry);
                                continue;
                            }
                        }
                        Err(_) => {
                            remaining.push(entry);
                            continue;
                        }
                    }
                }
            }
            cleaned += 1;
        } else {
            cleaned += 1;
        }
    }

    journal.entries = remaining;
    journal.save(journal_path)?;
    Ok(cleaned)
}

// ============================================================================
// COM PolicyConfigClient Default Audio Endpoint Get/Set
// ============================================================================

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

#[repr(C)]
struct IPolicyConfigVtbl {
    base: windows::core::IUnknown_Vtbl,
    get_mix_format: *const c_void,
    get_device_format: *const c_void,
    reset_device_format: *const c_void,
    set_device_format: *const c_void,
    get_processing_period: *const c_void,
    set_processing_period: *const c_void,
    get_share_mode: *const c_void,
    set_share_mode: *const c_void,
    get_property_value: *const c_void,
    set_property_value: *const c_void,
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT,
    set_endpoint_visibility: *const c_void,
}

#[repr(transparent)]
#[derive(Clone)]
struct IPolicyConfig(windows::core::IUnknown);

// SAFETY: `IID_IPOLICY_CONFIG` and `IPolicyConfigVtbl` match Windows' undocumented `IPolicyConfig` COM layout.
unsafe impl Interface for IPolicyConfig {
    type Vtable = IPolicyConfigVtbl;
    const IID: GUID = IID_IPOLICY_CONFIG;
}

impl IPolicyConfig {
    fn set_default_endpoint(&self, device_id: &str, role: i32) -> windows::core::Result<()> {
        let wide = to_wide(device_id);
        // SAFETY: `self.vtable().set_default_endpoint` is vtable slot 13 on `IPolicyConfig`.
        unsafe { (self.vtable().set_default_endpoint)(self.as_raw(), PCWSTR(wide.as_ptr()), role) }
            .ok()
    }
}

struct ComMtaGuard(bool);
impl ComMtaGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}
impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Queries the current Windows default audio render endpoint ID (`eConsole`).
#[must_use]
pub fn get_default_audio_endpoint_id() -> Option<String> {
    let _com = ComMtaGuard::enter();
    // SAFETY: Creating `MMDeviceEnumerator` COM object.
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()?;
    let id_pwstr: PWSTR = unsafe { device.GetId() }.ok()?;
    let id = unsafe { id_pwstr.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(id_pwstr.0.cast::<c_void>())) };
    id
}

/// Switches the Windows default audio render endpoint across all 3 roles (`eConsole`, `eMultimedia`, `eCommunications`).
pub fn set_default_audio_endpoint_by_id(device_id: &str) -> Result<(), WinError> {
    let _com = ComMtaGuard::enter();
    // SAFETY: Creating `CPolicyConfigClient` COM object for default audio endpoint switching.
    let policy: IPolicyConfig =
        unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }
            .map_err(|e| WinError::from_windows_err("CoCreateInstance(PolicyConfigClient)", e))?;
    for role in [eConsole.0, eMultimedia.0, eCommunications.0] {
        policy
            .set_default_endpoint(device_id, role)
            .map_err(|e| WinError::from_windows_err("IPolicyConfig::SetDefaultEndpoint", e))?;
    }
    Ok(())
}

// ============================================================================
// Write-Ahead Focus Snapshot (`./data/active_focus_snapshot.json`)
// ============================================================================

/// Serialized display topology + audio + power + WLAN + per-monitor DPI snapshot written BEFORE activating Focus Mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusSnapshot {
    pub host_pid: u32,
    pub path_bytes: Vec<u8>,
    pub mode_bytes: Vec<u8>,
    pub default_audio_endpoint_id: Option<String>,
    pub previous_power_scheme_guid: Option<String>,
    pub wlan_disabled_guids: Vec<String>,
    pub vdd_backend_kind: String,
    #[serde(default)]
    pub previous_dpi_scale_rel: Option<i32>,
    #[serde(default)]
    pub previous_dpi_adapter_luid: Option<(u32, i32)>,
    #[serde(default)]
    pub previous_dpi_source_id: Option<u32>,
}

const DISPLAYCONFIG_DEVICE_INFO_GET_DPI_SCALE: i32 = -3;
const DISPLAYCONFIG_DEVICE_INFO_SET_DPI_SCALE: i32 = -4;
const DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO: i32 = 9;
const DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME: i32 = 1;

#[repr(C)]
struct DisplayConfigSourceDeviceName {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    view_gdi_device_name: [u16; 32],
}

#[repr(C)]
struct DisplayConfigGetAdvancedColorInfo {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    /// Bit 0: `advancedColorSupported`, Bit 1: `advancedColorEnabled`,
    /// Bit 2: `wideColorEnforced`, Bit 3: `advancedColorForceDisabled`.
    value: u32,
    color_encoding: u32,
    bits_per_color_channel: u32,
}

/// Returns `true` only when the target active display (or primary display when `gdi_device_name` is `None`)
/// genuinely has Windows HDR (`advancedColorEnabled && !wideColorEnforced && !advancedColorForceDisabled`) active.
/// Fail-safe: returns `false` on any API error or headless environment so SDR PCs never emit bogus HDR10 PQ streams.
#[must_use]
pub fn is_output_hdr_active(gdi_device_name: Option<&str>) -> bool {
    let mut num_paths = 0u32;
    let mut num_modes = 0u32;
    // SAFETY: Queries buffer sizes for active display topology.
    if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes) }
        != ERROR_SUCCESS
        || num_paths == 0
    {
        return false;
    }

    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes as usize];
    // SAFETY: Buffers match sizes returned by `GetDisplayConfigBufferSizes`.
    if unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            None,
        )
    } != ERROR_SUCCESS
    {
        return false;
    }
    paths.truncate(num_paths as usize);

    for path in &paths {
        if let Some(target_name) = gdi_device_name {
            let mut src_name = DisplayConfigSourceDeviceName {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(
                        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    ),
                    size: std::mem::size_of::<DisplayConfigSourceDeviceName>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                view_gdi_device_name: [0u16; 32],
            };
            // SAFETY: Valid `#[repr(C)]` Win32 `DISPLAYCONFIG_SOURCE_DEVICE_NAME`.
            if unsafe { DisplayConfigGetDeviceInfo(&mut src_name.header) } != 0 {
                continue;
            }
            let name = crate::from_wide_nul(&src_name.view_gdi_device_name);
            if !name.eq_ignore_ascii_case(target_name) {
                continue;
            }
        }

        let mut color = DisplayConfigGetAdvancedColorInfo {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(
                    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                ),
                size: std::mem::size_of::<DisplayConfigGetAdvancedColorInfo>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            value: 0,
            color_encoding: 0,
            bits_per_color_channel: 0,
        };
        // SAFETY: Valid `#[repr(C)]` Win32 `DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO`.
        if unsafe { DisplayConfigGetDeviceInfo(&mut color.header) } != 0 {
            continue;
        }
        let advanced_enabled = (color.value & 0x2) != 0;
        let wide_color_enforced = (color.value & 0x4) != 0;
        let force_disabled = (color.value & 0x8) != 0;
        if advanced_enabled && !wide_color_enforced && !force_disabled {
            return true;
        }
        if gdi_device_name.is_some() {
            return false;
        }
    }
    false
}

#[repr(C)]
struct DisplayConfigSourceDpiScaleGet {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    min_scale_rel: i32,
    cur_scale_rel: i32,
    max_scale_rel: i32,
}

#[repr(C)]
struct DisplayConfigSourceDpiScaleSet {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    scale_rel: i32,
}

/// Queries `(min_rel, cur_rel, max_rel)` DPI scale indices for a display source via Win32 `DisplayConfigGetDeviceInfo`.
pub fn get_display_dpi_scale_rel(adapter_luid: LUID, source_id: u32) -> Option<(i32, i32, i32)> {
    let mut req = DisplayConfigSourceDpiScaleGet {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(DISPLAYCONFIG_DEVICE_INFO_GET_DPI_SCALE),
            size: std::mem::size_of::<DisplayConfigSourceDpiScaleGet>() as u32,
            adapterId: adapter_luid,
            id: source_id,
        },
        min_scale_rel: 0,
        cur_scale_rel: 0,
        max_scale_rel: 0,
    };
    // SAFETY: Valid `#[repr(C)]` packet matching Win32 `DISPLAYCONFIG_SOURCE_DPI_SCALE_GET` layout.
    let rc = unsafe { DisplayConfigGetDeviceInfo(&mut req.header) };
    if rc != 0 {
        return None;
    }
    Some((req.min_scale_rel, req.cur_scale_rel, req.max_scale_rel))
}

/// Sets relative DPI scale index for a display source via Win32 `DisplayConfigSetDeviceInfo`.
pub fn set_display_dpi_scale_rel(
    adapter_luid: LUID,
    source_id: u32,
    scale_rel: i32,
) -> Result<(), WinError> {
    let req = DisplayConfigSourceDpiScaleSet {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(DISPLAYCONFIG_DEVICE_INFO_SET_DPI_SCALE),
            size: std::mem::size_of::<DisplayConfigSourceDpiScaleSet>() as u32,
            adapterId: adapter_luid,
            id: source_id,
        },
        scale_rel,
    };
    // SAFETY: Valid `#[repr(C)]` packet matching Win32 `DISPLAYCONFIG_SOURCE_DPI_SCALE_SET` layout.
    let rc = unsafe { DisplayConfigSetDeviceInfo(&req.header) };
    if rc != 0 {
        return Err(WinError::from_win32_code(
            "DisplayConfigSetDeviceInfo(DPI)",
            rc as u32,
        ));
    }
    Ok(())
}

/// Captures full Win32 `QueryDisplayConfig(QDC_ALL_PATHS)` topology into raw aligned bytes.
pub fn capture_display_config_bytes() -> Result<(Vec<u8>, Vec<u8>), WinError> {
    let mut num_paths = 0u32;
    let mut num_modes = 0u32;
    // SAFETY: Queries required buffer counts for `QDC_ALL_PATHS`.
    let err = unsafe { GetDisplayConfigBufferSizes(QDC_ALL_PATHS, &mut num_paths, &mut num_modes) };
    if err != ERROR_SUCCESS {
        return Err(WinError::from_win32_code(
            "GetDisplayConfigBufferSizes",
            err.0,
        ));
    }

    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes as usize];
    // SAFETY: `paths` and `modes` have capacities matching `num_paths` and `num_modes`.
    let err = unsafe {
        QueryDisplayConfig(
            QDC_ALL_PATHS,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            None,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(WinError::from_win32_code("QueryDisplayConfig", err.0));
    }
    paths.truncate(num_paths as usize);
    modes.truncate(num_modes as usize);

    let path_bytes = structs_to_bytes(&paths);
    let mode_bytes = structs_to_bytes(&modes);
    Ok((path_bytes, mode_bytes))
}

/// Applies a saved display topology using `SetDisplayConfig` WITHOUT `SDC_SAVE_TO_DATABASE` (`docs/PLAN.md §4.5.3`).
pub fn apply_display_config_bytes(path_bytes: &[u8], mode_bytes: &[u8]) -> Result<(), WinError> {
    let paths: Vec<DISPLAYCONFIG_PATH_INFO> = bytes_to_structs(path_bytes)?;
    let modes: Vec<DISPLAYCONFIG_MODE_INFO> = bytes_to_structs(mode_bytes)?;

    if paths.is_empty() {
        return Err(WinError::Win32 {
            op: "SetDisplayConfig",
            code: 87,
            message: "Refusing to apply empty display path list".to_string(),
        });
    }

    // SAFETY: `paths` and `modes` are valid `DISPLAYCONFIG_*` arrays; `SDC_SAVE_TO_DATABASE` is intentionally omitted.
    let rc = unsafe {
        SetDisplayConfig(
            Some(&paths),
            Some(&modes),
            SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES,
        )
    };
    if rc != 0 {
        return Err(WinError::from_win32_code("SetDisplayConfig", rc as u32));
    }
    Ok(())
}

fn structs_to_bytes<T: Copy>(items: &[T]) -> Vec<u8> {
    let byte_len = std::mem::size_of_val(items);
    let mut out = vec![0u8; byte_len];
    // SAFETY: `T` is `Copy` plain-old-data Win32 struct.
    unsafe {
        std::ptr::copy_nonoverlapping(items.as_ptr().cast::<u8>(), out.as_mut_ptr(), byte_len);
    }
    out
}

fn bytes_to_structs<T: Copy + Default>(bytes: &[u8]) -> Result<Vec<T>, WinError> {
    let elem_size = size_of::<T>();
    if elem_size == 0 || bytes.len() % elem_size != 0 {
        return Err(WinError::Io {
            op: "bytes_to_structs",
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "corrupted display snapshot buffer size",
            ),
        });
    }
    let count = bytes.len() / elem_size;
    let mut out = Vec::with_capacity(count);
    for chunk in bytes.chunks_exact(elem_size) {
        // SAFETY: `chunk.len() == size_of::<T>()` and `read_unaligned` handles arbitrary alignment.
        let val = unsafe { std::ptr::read_unaligned(chunk.as_ptr().cast::<T>()) };
        out.push(val);
    }
    Ok(out)
}

/// Saves [`FocusSnapshot`] atomically (`sync_all()`) to `./data/active_focus_snapshot.json`.
pub fn save_focus_snapshot(path: &Path, snapshot: &FocusSnapshot) -> Result<(), WinError> {
    let bytes = serde_json::to_vec_pretty(snapshot).map_err(|e| WinError::Io {
        op: "save_focus_snapshot",
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
    })?;
    atomic_write_bytes(path, &bytes)
}

/// Loads [`FocusSnapshot`] from disk if present.
pub fn load_focus_snapshot(path: &Path) -> Result<Option<FocusSnapshot>, WinError> {
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = std::fs::read(path).map_err(|source| WinError::Io {
        op: "load_focus_snapshot",
        source,
    })?;
    let snap = serde_json::from_slice(&bytes).map_err(|e| WinError::Io {
        op: "load_focus_snapshot(parse)",
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
    })?;
    Ok(Some(snap))
}

/// Executes full ordered rollback from `./data/active_focus_snapshot.json` and `./data/active_shims.json`:
/// Display Topology -> Virtual Display Teardown hook -> Audio Endpoint -> Power Scheme -> WLAN -> Shims.
pub fn rollback_focus_and_shims(
    focus_snapshot_path: &Path,
    shim_journal_path: &Path,
    teardown_vdd_fn: Option<&dyn Fn(&str)>,
) -> Result<(), WinError> {
    if let Some(snap) = load_focus_snapshot(focus_snapshot_path)? {
        if let (Some(rel), Some((low, high)), Some(src_id)) = (
            snap.previous_dpi_scale_rel,
            snap.previous_dpi_adapter_luid,
            snap.previous_dpi_source_id,
        ) {
            let luid = LUID {
                LowPart: low,
                HighPart: high,
            };
            let _ = set_display_dpi_scale_rel(luid, src_id, rel);
        }
        let display_res = apply_display_config_bytes(&snap.path_bytes, &snap.mode_bytes);
        if let Some(teardown) = teardown_vdd_fn {
            teardown(&snap.vdd_backend_kind);
        }
        if let Some(audio_id) = &snap.default_audio_endpoint_id {
            let _ = set_default_audio_endpoint_by_id(audio_id);
        }
        if let Some(guid_str) = &snap.previous_power_scheme_guid
            && let Some(guid) = parse_guid_str(guid_str)
        {
            let _ = unsafe { PowerSetActiveScheme(None, Some(&guid)) };
        }
        if !snap.wlan_disabled_guids.is_empty() {
            let guids: Vec<GUID> = snap
                .wlan_disabled_guids
                .iter()
                .filter_map(|s| parse_guid_str(s))
                .collect();
            let _ = set_wlan_background_scan_for(&guids, true);
        }
        if display_res.is_ok() {
            let _ = std::fs::remove_file(focus_snapshot_path);
        }
        display_res?;
    }

    let _ = cleanup_shims(shim_journal_path, true);
    Ok(())
}

/// Formats a Win32 `GUID` as `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`.
#[must_use]
pub fn format_guid_braced(g: &GUID) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7],
    )
}

#[must_use]
pub fn parse_guid_str(s: &str) -> Option<GUID> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    let val = u128::from_str_radix(&hex, 16).ok()?;
    Some(GUID::from_u128(val))
}

// ============================================================================
// Out-of-Process `--guardian <parent_pid>` & Panic Hotkey (`Ctrl+Alt+Shift+R`)
// ============================================================================

/// Returns the named event used by the Host process to signal normal clean exit to `--guardian`.
#[must_use]
pub fn guardian_clean_exit_event_name(parent_pid: u32) -> String {
    format!("Local\\WarpStationGuardianCleanExit_{parent_pid}")
}

/// Host-side handle managing the spawned `--guardian` child process and its clean-exit event.
pub struct GuardianChildGuard {
    clean_event: HANDLE,
    child: Child,
}

// SAFETY: `clean_event` is an owned Win32 kernel Event handle and `SetEvent`/`CloseHandle` are thread-safe.
unsafe impl Send for GuardianChildGuard {}

impl GuardianChildGuard {
    /// Spawns `warp-station.exe --guardian <current_pid> --data-dir <data_dir>`.
    pub fn spawn(exe_path: &Path, data_dir: &Path) -> Result<Self, WinError> {
        let pid = std::process::id();
        let event_w = to_wide(&guardian_clean_exit_event_name(pid));
        // SAFETY: Creates manual-reset unsignaled named event before spawning `--guardian`.
        let clean_event = unsafe { CreateEventW(None, true, false, PCWSTR(event_w.as_ptr())) }
            .map_err(|e| WinError::from_windows_err("CreateEventW(guardian)", e))?;
        struct EventHandleGuard(HANDLE);
        impl Drop for EventHandleGuard {
            fn drop(&mut self) {
                if !self.0.is_invalid() {
                    // SAFETY: Closes event handle if `spawn()` fails before transferring ownership.
                    let _ = unsafe { CloseHandle(self.0) };
                }
            }
        }
        let mut event_guard = EventHandleGuard(clean_event);
        let _ = unsafe { ResetEvent(event_guard.0) };

        let child = command_no_window(exe_path)
            .arg("--data-dir")
            .arg(data_dir)
            .arg("guardian")
            .arg("--parent-pid")
            .arg(pid.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|source| WinError::Io {
                op: "spawn(--guardian)",
                source,
            })?;

        let owned_event = std::mem::take(&mut event_guard.0);
        Ok(Self {
            clean_event: owned_event,
            child,
        })
    }

    /// Signals `--guardian` that Focus Mode exited cleanly so it will NOT rollback, and waits briefly.
    pub fn signal_clean_exit_and_wait(mut self) {
        // SAFETY: Signals the clean-exit event before closing handle.
        let _ = unsafe { SetEvent(self.clean_event) };
        let _ = self.child.wait();
        if !self.clean_event.is_invalid() {
            let _ = unsafe { CloseHandle(self.clean_event) };
            self.clean_event = HANDLE::default();
        }
    }
}

impl Drop for GuardianChildGuard {
    fn drop(&mut self) {
        if !self.clean_event.is_invalid() {
            // If dropped normally without calling `signal_clean_exit_and_wait`, signal clean exit.
            let _ = unsafe { SetEvent(self.clean_event) };
            let _ = unsafe { CloseHandle(self.clean_event) };
        }
    }
}

/// Runs inside `warp-station.exe guardian --parent-pid <pid>`:
/// blocks on the parent process handle + clean-exit event via `WaitForMultipleObjects` (`<50ms` reaction),
/// and performs atomic rollback if the parent crashes or is killed (`TerminateProcess`).
pub fn run_guardian_loop(
    parent_pid: u32,
    focus_snapshot_path: &Path,
    shim_journal_path: &Path,
    teardown_vdd_fn: Option<&dyn Fn(&str)>,
) -> i32 {
    let event_w = to_wide(&guardian_clean_exit_event_name(parent_pid));
    // SYNCHRONIZE = 0x0010_0000
    let clean_event = unsafe {
        OpenEventW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
            false,
            PCWSTR(event_w.as_ptr()),
        )
    };

    let parent_handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid) };

    let crashed = match (parent_handle, clean_event) {
        (Ok(p_handle), Ok(e_handle)) => {
            let handles = [e_handle, p_handle];
            // SAFETY: Waits until either clean-exit event (index 0) or parent death (index 1).
            let res = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
            let was_crash = res != WAIT_OBJECT_0;
            let _ = unsafe { CloseHandle(p_handle) };
            let _ = unsafe { CloseHandle(e_handle) };
            was_crash
        }
        (Ok(p_handle), Err(_)) => {
            let _ = unsafe { WaitForSingleObject(p_handle, INFINITE) };
            let _ = unsafe { CloseHandle(p_handle) };
            focus_snapshot_path.is_file() || shim_journal_path.is_file()
        }
        (Err(_), Ok(e_handle)) => {
            // Parent already dead before guardian opened handle; check if clean exit wasn't signaled.
            let signaled = unsafe { WaitForSingleObject(e_handle, 0) == WAIT_OBJECT_0 };
            let _ = unsafe { CloseHandle(e_handle) };
            !signaled
        }
        (Err(_), Err(_)) => focus_snapshot_path.is_file() || shim_journal_path.is_file(),
    };

    if crashed {
        let _ = rollback_focus_and_shims(focus_snapshot_path, shim_journal_path, teardown_vdd_fn);
    }
    0
}

/// Background thread registering global emergency panic hotkey `Ctrl+Alt+Shift+R` (`docs/PLAN.md §4.5.3`).
pub struct PanicHotkeyGuard {
    stop_flag: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl PanicHotkeyGuard {
    /// Registers `Ctrl+Alt+Shift+R` and sets `triggered` to `true` immediately when pressed.
    #[must_use]
    pub fn start(triggered: Arc<AtomicBool>) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let handle = std::thread::spawn(move || {
            const HOTKEY_ID: i32 = 0x5752;
            let mods = HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0);
            // SAFETY: Registers emergency hotkey for this thread's message queue (`'R'` = 0x52).
            let registered = unsafe { RegisterHotKey(None, HOTKEY_ID, mods, 0x52) }.is_ok();
            let mut msg = MSG::default();
            while !stop_clone.load(Ordering::Relaxed) {
                if registered {
                    // SAFETY: Non-blocking message pump for `WM_HOTKEY`.
                    while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                        if msg.message == WM_HOTKEY && msg.wParam.0 == HOTKEY_ID as usize {
                            triggered.store(true, Ordering::Release);
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if registered {
                let _ = unsafe { UnregisterHotKey(None, HOTKEY_ID) };
            }
        });
        Self {
            stop_flag,
            handle: Some(handle),
        }
    }
}

impl Drop for PanicHotkeyGuard {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sha256_hex;

    #[test]
    fn active_shim_journal_verifies_sha256_and_restores_original_dll() {
        let dir = std::env::temp_dir().join(format!("warp_shim_journal_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target_dll = dir.join("xinput1_4.dll");
        let backup_dll = dir.join("xinput1_4.dll.warp.orig");
        let journal_path = dir.join("active_shims.json");

        let orig_bytes = b"ORIGINAL-DLL";
        let shim_bytes = b"WARP-SHIM-DLL";
        std::fs::write(&backup_dll, orig_bytes).unwrap();
        std::fs::write(&target_dll, shim_bytes).unwrap();

        record_active_shim(
            &journal_path,
            ActiveShimEntry {
                target_dll_path: target_dll.clone(),
                shim_sha256: sha256_hex(shim_bytes),
                backup_original_path: Some(backup_dll.clone()),
                original_sha256: Some(sha256_hex(orig_bytes)),
                game_pid: 0,
            },
        )
        .unwrap();

        let cleaned = cleanup_shims(&journal_path, true).unwrap();
        assert_eq!(cleaned, 1);
        assert_eq!(std::fs::read(&target_dll).unwrap(), orig_bytes);
        assert!(!backup_dll.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn capture_display_config_bytes_succeeds_read_only() {
        let (paths, modes) = capture_display_config_bytes().expect("query display config");
        assert!(!paths.is_empty());
        assert!(!modes.is_empty());
    }
}
