//! Read-only Windows OS, graphics tuning, service, elevation, WLAN, power scheme, and driver inspector.

use std::ffi::c_void;
use std::path::Path;

use serde::Serialize;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_PRESENT, GUID_DEVCLASS_DISPLAY, HDEVINFO, SP_DEVINFO_DATA, SPDRP_DEVICEDESC,
    SPDRP_FRIENDLYNAME, SPDRP_HARDWAREID, SPDRP_MFG, SPDRP_SERVICE, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceRegistryPropertyW,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, ERROR_SERVICE_DOES_NOT_EXIST,
    HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
};
use windows::Win32::NetworkManagement::WiFi::{
    WLAN_INTERFACE_INFO_LIST, WLAN_INTERFACE_STATE, WlanCloseHandle, WlanEnumInterfaces,
    WlanFreeMemory, WlanOpenHandle, WlanQueryInterface, wlan_intf_opcode_background_scan_enabled,
};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
use windows::Win32::System::Power::{PowerGetActiveScheme, PowerReadFriendlyName};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW,
    QueryServiceStatusEx, SC_HANDLE, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO,
    SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_STATUS_PROCESS,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{GUID, PCWSTR};

use crate::registry::{open_key_read, read_reg_dword, read_reg_string};
use crate::{from_wide_multi_sz, from_wide_nul, to_wide};

/// Complete read-only Windows OS inspection report produced by `warp-win`.
#[derive(Debug, Clone, Serialize)]
pub struct OsInspectionReport {
    pub is_elevated: bool,
    pub hags: HagsStatus,
    pub mpo: MpoStatus,
    pub qwave_service: ServiceReport,
    pub active_power_scheme: Option<PowerSchemeReport>,
    pub power_scheme_note: String,
    pub wlan: WlanReport,
    pub vigembus: DriverPresenceReport,
    pub vdd_drivers: Vec<VddDriverReport>,
    pub display_devices: Vec<PnpDisplayDevice>,
}

/// Hardware-Accelerated GPU Scheduling (`HwSchMode`) registry status.
#[derive(Debug, Clone, Serialize)]
pub struct HagsStatus {
    pub raw_hw_sch_mode: Option<u32>,
    pub status: String,
}

/// Multi-Plane Overlay (`OverlayTestMode`) DWM registry status.
#[derive(Debug, Clone, Serialize)]
pub struct MpoStatus {
    pub raw_overlay_test_mode: Option<u32>,
    pub status: String,
}

/// Windows Service runtime & startup configuration report.
#[derive(Debug, Clone, Serialize)]
pub struct ServiceReport {
    pub name: String,
    pub installed: bool,
    pub state: String,
    pub start_type: Option<String>,
}

/// Active Windows Power Scheme identifier and friendly name.
#[derive(Debug, Clone, Serialize)]
pub struct PowerSchemeReport {
    pub guid: String,
    pub name: String,
}

/// Read-only WLAN inspection report.
#[derive(Debug, Clone, Serialize)]
pub struct WlanReport {
    pub service_available: bool,
    pub interfaces: Vec<WlanInterfaceReport>,
    pub note: String,
}

/// Single WLAN adapter inspection report.
#[derive(Debug, Clone, Serialize)]
pub struct WlanInterfaceReport {
    pub description: String,
    pub guid: String,
    pub state: String,
    pub background_scan_enabled: Option<bool>,
}

/// Presence summary for an optional kernel/controller driver such as `ViGEmBus`.
#[derive(Debug, Clone, Serialize)]
pub struct DriverPresenceReport {
    pub name: String,
    pub installed: bool,
    pub service: Option<ServiceReport>,
    pub sys_file_exists: bool,
    pub details: String,
}

/// Presence summary for a Virtual Display Driver (`IddCx`).
#[derive(Debug, Clone, Serialize)]
pub struct VddDriverReport {
    pub kind: String,
    pub installed: bool,
    pub active_device_count: usize,
    pub details: String,
}

/// PnP display adapter / virtual display driver entry from `GUID_DEVCLASS_DISPLAY`.
#[derive(Debug, Clone, Serialize)]
pub struct PnpDisplayDevice {
    pub description: String,
    pub friendly_name: Option<String>,
    pub manufacturer: Option<String>,
    pub service: Option<String>,
    pub hardware_ids: Vec<String>,
}

/// Collects all read-only Windows OS, service, permission, power, WLAN, and driver diagnostics.
pub fn inspect_os_environment() -> OsInspectionReport {
    let is_elevated = query_process_elevation().unwrap_or(false);
    let hags = inspect_hags();
    let mpo = inspect_mpo();
    let qwave_service = inspect_service("QWAVE");
    let active_power_scheme = query_active_power_scheme();
    let power_scheme_note = if is_elevated {
        "Process is elevated: Power Scheme switching and WLAN background scan control are available."
            .to_string()
    } else {
        "Process is non-elevated (Standard): Power Scheme changes may depend on local policy; WLAN_WRITE_ACCESS requires elevation."
            .to_string()
    };
    let wlan = inspect_wlan(is_elevated);
    let vigembus = inspect_vigembus();
    let display_devices = enumerate_pnp_display_devices();
    let vdd_drivers = inspect_vdd_drivers(&display_devices);

    OsInspectionReport {
        is_elevated,
        hags,
        mpo,
        qwave_service,
        active_power_scheme,
        power_scheme_note,
        wlan,
        vigembus,
        vdd_drivers,
        display_devices,
    }
}

fn query_process_elevation() -> Option<bool> {
    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `self.0` is an open token handle owned by this guard.
                let _ = unsafe { CloseHandle(self.0) };
            }
        }
    }

    let mut token = HANDLE::default();
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle; `token` receives the process token.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
    let _guard = HandleGuard(token);

    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned_len = 0u32;
    // SAFETY: `elevation` is properly sized for `TokenElevation`.
    unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast::<c_void>()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned_len,
        )
    }
    .ok()?;
    Some(elevation.TokenIsElevated != 0)
}

fn inspect_hags() -> HagsStatus {
    let raw = read_reg_dword(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers",
        "HwSchMode",
    )
    .ok()
    .flatten();

    let status = match raw {
        Some(2) => "Enabled (HwSchMode = 2)".to_string(),
        Some(1) => "Disabled (HwSchMode = 1)".to_string(),
        Some(other) => format!("Custom/Unknown (HwSchMode = {other})"),
        None => "Not configured / Unsupported (HwSchMode missing)".to_string(),
    };

    HagsStatus {
        raw_hw_sch_mode: raw,
        status,
    }
}

fn inspect_mpo() -> MpoStatus {
    let raw = read_reg_dword(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\DWM",
        "OverlayTestMode",
    )
    .ok()
    .flatten();

    let status = match raw {
        Some(5) => "Disabled (OverlayTestMode = 5)".to_string(),
        Some(other) => format!("Custom (OverlayTestMode = {other})"),
        None => "Enabled / Default (OverlayTestMode missing)".to_string(),
    };

    MpoStatus {
        raw_overlay_test_mode: raw,
        status,
    }
}

struct ScHandleGuard(SC_HANDLE);
impl Drop for ScHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is a valid service control manager or service handle.
            let _ = unsafe { CloseServiceHandle(self.0) };
        }
    }
}

/// Queries the status and start type of a Windows service in read-only mode.
pub fn inspect_service(service_name: &str) -> ServiceReport {
    // SAFETY: Opening local SCM with `SC_MANAGER_CONNECT` is read-only.
    let Ok(scm) = (unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT) }) else {
        return ServiceReport {
            name: service_name.to_string(),
            installed: false,
            state: "SCM inaccessible".to_string(),
            start_type: None,
        };
    };
    let scm_guard = ScHandleGuard(scm);

    let name_w = to_wide(service_name);
    // SAFETY: `scm_guard.0` is valid and `name_w` is NUL-terminated.
    let svc = match unsafe {
        OpenServiceW(
            scm_guard.0,
            PCWSTR(name_w.as_ptr()),
            SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG,
        )
    } {
        Ok(h) => h,
        Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => {
            return ServiceReport {
                name: service_name.to_string(),
                installed: false,
                state: "Not installed".to_string(),
                start_type: None,
            };
        }
        Err(e) => {
            return ServiceReport {
                name: service_name.to_string(),
                installed: false,
                state: format!("Query error ({})", e.code().0),
                start_type: None,
            };
        }
    };
    let svc_guard = ScHandleGuard(svc);

    let mut status_proc = SERVICE_STATUS_PROCESS::default();
    let mut needed = 0u32;
    let status_slice = std::slice::from_mut(&mut status_proc);
    // SAFETY: `status_slice` is recast to `&mut [u8]` matching `size_of::<SERVICE_STATUS_PROCESS>()`.
    let state = unsafe {
        let bytes = std::slice::from_raw_parts_mut(
            status_slice.as_mut_ptr().cast::<u8>(),
            size_of::<SERVICE_STATUS_PROCESS>(),
        );
        QueryServiceStatusEx(
            svc_guard.0,
            SC_STATUS_PROCESS_INFO,
            Some(bytes),
            &mut needed,
        )
    }
    .map(|()| match status_proc.dwCurrentState.0 {
        1 => "Stopped".to_string(),
        2 => "StartPending".to_string(),
        3 => "StopPending".to_string(),
        4 => "Running".to_string(),
        5 => "ContinuePending".to_string(),
        6 => "PausePending".to_string(),
        7 => "Paused".to_string(),
        other => format!("Unknown({other})"),
    })
    .unwrap_or_else(|_| "Status unreadable".to_string());

    let mut cfg_needed = 0u32;
    // SAFETY: Probing required buffer size for `QueryServiceConfigW`.
    let _ = unsafe { QueryServiceConfigW(svc_guard.0, None, 0, &mut cfg_needed) };
    let start_type = if cfg_needed >= size_of::<QUERY_SERVICE_CONFIGW>() as u32 {
        let mut buf = vec![0u64; (cfg_needed as usize).div_ceil(size_of::<u64>())];
        let buf_bytes = (buf.len() * size_of::<u64>()) as u32;
        let cfg_ptr = buf.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        // SAFETY: `buf` is 8-byte aligned and at least `cfg_needed` bytes as requested by `QueryServiceConfigW`.
        unsafe { QueryServiceConfigW(svc_guard.0, Some(cfg_ptr), buf_bytes, &mut cfg_needed) }
            .ok()
            .map(|()| {
                // SAFETY: `QueryServiceConfigW` succeeded and populated `cfg_ptr`.
                let cfg = unsafe { &*cfg_ptr };
                match cfg.dwStartType.0 {
                    0 => "Boot".to_string(),
                    1 => "System".to_string(),
                    2 => "Auto".to_string(),
                    3 => "Manual".to_string(),
                    4 => "Disabled".to_string(),
                    other => format!("Unknown({other})"),
                }
            })
    } else {
        None
    };

    ServiceReport {
        name: service_name.to_string(),
        installed: true,
        state,
        start_type,
    }
}

fn query_active_power_scheme() -> Option<PowerSchemeReport> {
    struct LocalGuidGuard(*mut GUID);
    impl Drop for LocalGuidGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was allocated by `PowerGetActiveScheme` via `LocalAlloc`.
                let _ = unsafe { LocalFree(HLOCAL(self.0.cast::<c_void>())) };
            }
        }
    }

    let mut guid_ptr: *mut GUID = std::ptr::null_mut();
    // SAFETY: `guid_ptr` receives a newly allocated active scheme GUID.
    let err = unsafe { PowerGetActiveScheme(None, &mut guid_ptr) };
    if err.is_err() || guid_ptr.is_null() {
        return None;
    }
    let _guard = LocalGuidGuard(guid_ptr);
    // SAFETY: `PowerGetActiveScheme` succeeded and `guid_ptr` is non-null.
    let guid = unsafe { *guid_ptr };
    let guid_str = format_guid(&guid);

    let mut byte_len = 0u32;
    // SAFETY: Query buffer size for friendly power scheme name.
    let _ = unsafe { PowerReadFriendlyName(None, Some(&guid), None, None, None, &mut byte_len) };
    let name = if byte_len > 0 {
        let mut buf = vec![0u8; byte_len as usize];
        // SAFETY: `buf` has `byte_len` bytes for UTF-16 friendly name.
        let err = unsafe {
            PowerReadFriendlyName(
                None,
                Some(&guid),
                None,
                None,
                Some(buf.as_mut_ptr()),
                &mut byte_len,
            )
        };
        if err.is_ok() {
            let valid_len = (byte_len as usize).min(buf.len());
            let words: Vec<u16> = buf[..valid_len]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            from_wide_nul(&words)
        } else {
            "Unknown".to_string()
        }
    } else {
        "Unknown".to_string()
    };

    Some(PowerSchemeReport {
        guid: guid_str,
        name,
    })
}

fn inspect_wlan(is_elevated: bool) -> WlanReport {
    struct WlanHandleGuard(HANDLE);
    impl Drop for WlanHandleGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `self.0` is an open WLAN client handle.
                let _ = unsafe { WlanCloseHandle(self.0, None) };
            }
        }
    }

    let mut negotiated = 0u32;
    let mut handle = HANDLE::default();
    // SAFETY: Read-only WLAN API handle acquisition.
    let err = unsafe { WlanOpenHandle(2, None, &mut negotiated, &mut handle) };
    if err != 0 {
        let note = match err {
            5 => "WLAN AutoConfig access denied (ERROR_ACCESS_DENIED)".to_string(),
            1062 => "WLAN AutoConfig service (WlanSvc) is not running".to_string(),
            _ => format!("WlanOpenHandle failed (code {err})"),
        };
        return WlanReport {
            service_available: err == 5,
            interfaces: Vec::new(),
            note,
        };
    }
    let handle_guard = WlanHandleGuard(handle);

    let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    // SAFETY: `handle_guard.0` is valid and `list_ptr` receives an allocated interface list.
    let err = unsafe { WlanEnumInterfaces(handle_guard.0, None, &mut list_ptr) };
    if err != 0 || list_ptr.is_null() {
        return WlanReport {
            service_available: true,
            interfaces: Vec::new(),
            note: format!("WlanEnumInterfaces failed (code {err})"),
        };
    }

    struct WlanMemGuard(*mut c_void);
    impl Drop for WlanMemGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was allocated by a `Wlan*` API.
                unsafe { WlanFreeMemory(self.0) };
            }
        }
    }
    let _list_guard = WlanMemGuard(list_ptr.cast::<c_void>());

    // SAFETY: `list_ptr` points to a valid `WLAN_INTERFACE_INFO_LIST` header followed by `dwNumberOfItems`.
    let list_ref = unsafe { &*list_ptr };
    // SAFETY: `InterfaceInfo` is a flexible trailing array of `dwNumberOfItems` entries.
    let infos = unsafe {
        std::slice::from_raw_parts(
            list_ref.InterfaceInfo.as_ptr(),
            list_ref.dwNumberOfItems as usize,
        )
    };

    let mut interfaces = Vec::with_capacity(infos.len());
    for info in infos {
        let description = from_wide_nul(&info.strInterfaceDescription);
        let guid = format_guid(&info.InterfaceGuid);
        let state = format_wlan_state(info.isState);

        let mut data_size = 0u32;
        let mut data_ptr: *mut c_void = std::ptr::null_mut();
        // SAFETY: Read-only query of `wlan_intf_opcode_background_scan_enabled`.
        let q_err = unsafe {
            WlanQueryInterface(
                handle_guard.0,
                &info.InterfaceGuid,
                wlan_intf_opcode_background_scan_enabled,
                None,
                &mut data_size,
                &mut data_ptr,
                None,
            )
        };
        let background_scan_enabled = if q_err == 0 && !data_ptr.is_null() {
            let _data_guard = WlanMemGuard(data_ptr);
            if data_size as usize >= size_of::<i32>() {
                // SAFETY: `wlan_intf_opcode_background_scan_enabled` returns a Win32 `BOOL` (`i32`).
                Some(unsafe { *data_ptr.cast::<i32>() } != 0)
            } else {
                None
            }
        } else {
            None
        };

        interfaces.push(WlanInterfaceReport {
            description,
            guid,
            state,
            background_scan_enabled,
        });
    }

    let note = if is_elevated {
        "Elevated: WLAN_WRITE_ACCESS available to pause background scan during Focus Mode."
            .to_string()
    } else {
        "Non-elevated: Read-only WLAN inspection OK; disabling background scan requires Administrator (WLAN_WRITE_ACCESS)."
            .to_string()
    };

    WlanReport {
        service_available: true,
        interfaces,
        note,
    }
}

fn format_wlan_state(state: WLAN_INTERFACE_STATE) -> String {
    match state.0 {
        0 => "NotReady".to_string(),
        1 => "Connected".to_string(),
        2 => "AdHocNetworkFormed".to_string(),
        3 => "Disconnecting".to_string(),
        4 => "Disconnected".to_string(),
        5 => "Associating".to_string(),
        6 => "Discovering".to_string(),
        7 => "Authenticating".to_string(),
        other => format!("Unknown({other})"),
    }
}

fn inspect_vigembus() -> DriverPresenceReport {
    let service = inspect_service("ViGEmBus");
    let sys_path = std::env::var_os("SystemRoot")
        .map(|root| Path::new(&root).join(r"System32\drivers\ViGEmBus.sys"))
        .unwrap_or_else(|| Path::new(r"C:\Windows\System32\drivers\ViGEmBus.sys").to_path_buf());
    let sys_file_exists = sys_path.exists();
    let installed = service.installed || sys_file_exists;

    let details = if installed {
        format!(
            "Optional ViGEmBus detected (service: {}, driver file: {})",
            service.state,
            if sys_file_exists {
                "present"
            } else {
                "missing"
            }
        )
    } else {
        "Not installed (expected for Zero-Driver Standard Mode; only needed optionally for Anti-Cheat/UWP games)."
            .to_string()
    };

    DriverPresenceReport {
        name: "ViGEmBus".to_string(),
        installed,
        service: Some(service),
        sys_file_exists,
        details,
    }
}

fn enumerate_pnp_display_devices() -> Vec<PnpDisplayDevice> {
    struct DevInfoGuard(HDEVINFO);
    impl Drop for DevInfoGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `self.0` was returned by `SetupDiGetClassDevsW`.
                let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
            }
        }
    }

    // SAFETY: Read-only enumeration of present Display class devices (`GUID_DEVCLASS_DISPLAY`).
    let Ok(dev_info) =
        (unsafe { SetupDiGetClassDevsW(Some(&GUID_DEVCLASS_DISPLAY), None, None, DIGCF_PRESENT) })
    else {
        return Vec::new();
    };
    let _guard = DevInfoGuard(dev_info);

    let mut devices = Vec::new();
    let mut index = 0u32;
    loop {
        let mut dev_data = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        // SAFETY: `dev_data.cbSize` is initialized as required by SetupAPI.
        if let Err(err) = unsafe { SetupDiEnumDeviceInfo(dev_info, index, &mut dev_data) } {
            if err.code() == ERROR_NO_MORE_ITEMS.to_hresult() {
                break;
            }
            break;
        }
        index += 1;

        let description = get_dev_reg_string(dev_info, &dev_data, SPDRP_DEVICEDESC)
            .unwrap_or_else(|| "<Unknown Display Device>".to_string());
        let friendly_name = get_dev_reg_string(dev_info, &dev_data, SPDRP_FRIENDLYNAME);
        let manufacturer = get_dev_reg_string(dev_info, &dev_data, SPDRP_MFG);
        let service = get_dev_reg_string(dev_info, &dev_data, SPDRP_SERVICE);
        let hardware_ids = get_dev_reg_multi_sz(dev_info, &dev_data, SPDRP_HARDWAREID);

        devices.push(PnpDisplayDevice {
            description,
            friendly_name,
            manufacturer,
            service,
            hardware_ids,
        });
    }

    devices
}

fn get_dev_reg_bytes(
    dev_info: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    property: windows::Win32::Devices::DeviceAndDriverInstallation::SETUP_DI_REGISTRY_PROPERTY,
) -> Option<Vec<u8>> {
    let mut req_size = 0u32;
    // SAFETY: Querying required property byte size first.
    let res = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            dev_info,
            dev_data,
            property,
            None,
            None,
            Some(&mut req_size),
        )
    };
    if let Err(err) = res
        && err.code() != ERROR_INSUFFICIENT_BUFFER.to_hresult()
    {
        return None;
    }
    if req_size == 0 {
        return None;
    }

    let mut buf = vec![0u8; req_size as usize];
    // SAFETY: `buf` is sized to `req_size` bytes.
    unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            dev_info,
            dev_data,
            property,
            None,
            Some(&mut buf),
            Some(&mut req_size),
        )
    }
    .ok()?;
    buf.truncate(req_size as usize);
    Some(buf)
}

fn get_dev_reg_string(
    dev_info: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    property: windows::Win32::Devices::DeviceAndDriverInstallation::SETUP_DI_REGISTRY_PROPERTY,
) -> Option<String> {
    let bytes = get_dev_reg_bytes(dev_info, dev_data, property)?;
    let words: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let s = from_wide_nul(&words);
    if s.is_empty() { None } else { Some(s) }
}

fn get_dev_reg_multi_sz(
    dev_info: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    property: windows::Win32::Devices::DeviceAndDriverInstallation::SETUP_DI_REGISTRY_PROPERTY,
) -> Vec<String> {
    let Some(bytes) = get_dev_reg_bytes(dev_info, dev_data, property) else {
        return Vec::new();
    };
    let words: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    from_wide_multi_sz(&words)
}

fn inspect_vdd_drivers(display_devices: &[PnpDisplayDevice]) -> Vec<VddDriverReport> {
    let mtt_matches = display_devices
        .iter()
        .filter(|dev| {
            let svc = dev.service.as_deref().unwrap_or("").to_ascii_lowercase();
            let desc = dev.description.to_ascii_lowercase();
            let mfg = dev
                .manufacturer
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase();
            let hw = dev.hardware_ids.join(" ").to_ascii_lowercase();
            svc == "mttvdd"
                || hw.contains("mttvdd")
                || mfg.contains("virtualdrivers")
                || desc == "virtual display driver"
                || desc.starts_with("virtual display driver (")
        })
        .count();
    let mtt_pipe = pipe_exists(r"\\.\pipe\MTTVirtualDisplayPipe");
    let mtt_reg = open_key_read(HKEY_LOCAL_MACHINE, r"SOFTWARE\MttVDD")
        .ok()
        .flatten()
        .is_some()
        || open_key_read(HKEY_LOCAL_MACHINE, r"SOFTWARE\VirtualDisplayDriver")
            .ok()
            .flatten()
            .is_some();
    let mtt_installed = mtt_matches > 0 || mtt_pipe || mtt_reg;

    let sudo_matches = count_matching_devices(display_devices, &["sudovda", "sudomaker"]);
    let sudo_service = inspect_service("SudoVDA");
    let sudo_installed = sudo_matches > 0 || sudo_service.installed;

    let parsec_matches = count_matching_devices(display_devices, &["parsec", "parsecvda"]);
    let parsec_reg = read_reg_string(HKEY_LOCAL_MACHINE, r"SOFTWARE\Parsec\vdd", "")
        .ok()
        .flatten()
        .is_some()
        || open_key_read(HKEY_LOCAL_MACHINE, r"SOFTWARE\Parsec\vdd")
            .ok()
            .flatten()
            .is_some();
    let parsec_service = inspect_service("ParsecVDA");
    let parsec_installed = parsec_matches > 0 || parsec_reg || parsec_service.installed;

    let generic_idd_matches = count_matching_devices(display_devices, &["iddsampledriver"]);

    vec![
        VddDriverReport {
            kind: "Virtual-Display-Driver (MTT IddCx)".to_string(),
            installed: mtt_installed,
            active_device_count: mtt_matches,
            details: format!(
                "devices={mtt_matches}, control_pipe={}, registry={mtt_reg}",
                if mtt_pipe { "present" } else { "absent" }
            ),
        },
        VddDriverReport {
            kind: "SudoVDA (IddCx)".to_string(),
            installed: sudo_installed,
            active_device_count: sudo_matches,
            details: format!("devices={sudo_matches}, service={}", sudo_service.state),
        },
        VddDriverReport {
            kind: "Parsec VDD (IddCx)".to_string(),
            installed: parsec_installed,
            active_device_count: parsec_matches,
            details: format!(
                "devices={parsec_matches}, service={}, registry={parsec_reg}",
                parsec_service.state
            ),
        },
        VddDriverReport {
            kind: "Generic IddSampleDriver".to_string(),
            installed: generic_idd_matches > 0,
            active_device_count: generic_idd_matches,
            details: format!("devices={generic_idd_matches}"),
        },
    ]
}

fn count_matching_devices(devices: &[PnpDisplayDevice], needles: &[&str]) -> usize {
    devices
        .iter()
        .filter(|dev| {
            let haystack = format!(
                "{} {} {} {} {}",
                dev.description,
                dev.friendly_name.as_deref().unwrap_or(""),
                dev.manufacturer.as_deref().unwrap_or(""),
                dev.service.as_deref().unwrap_or(""),
                dev.hardware_ids.join(" ")
            )
            .to_ascii_lowercase();
            needles.iter().any(|needle| haystack.contains(needle))
        })
        .count()
}

fn pipe_exists(pipe_path: &str) -> bool {
    let pipe_w = to_wide(pipe_path);
    let mut find_data = WIN32_FIND_DATAW::default();
    // SAFETY: `FindFirstFileW` checks pipe existence without opening/connecting a client pipe handle.
    let Ok(handle) = (unsafe { FindFirstFileW(PCWSTR(pipe_w.as_ptr()), &mut find_data) }) else {
        return false;
    };
    if handle != INVALID_HANDLE_VALUE {
        // SAFETY: `handle` was successfully returned by `FindFirstFileW`.
        let _ = unsafe { FindClose(handle) };
        true
    } else {
        false
    }
}

fn format_guid(g: &GUID) -> String {
    crate::watchdog::format_guid_braced(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_guid_matches_standard_braced_hex() {
        let g = GUID::from_u128(0x4d36e968_e325_11ce_bfc1_08002be10318);
        assert_eq!(format_guid(&g), "{4D36E968-E325-11CE-BFC1-08002BE10318}");
    }

    #[test]
    fn count_matching_devices_is_case_insensitive() {
        let devs = vec![PnpDisplayDevice {
            description: "Virtual Display Driver".to_string(),
            friendly_name: None,
            manufacturer: Some("VirtualDrivers".to_string()),
            service: Some("MttVDD".to_string()),
            hardware_ids: vec![r"Root\MttVDD".to_string()],
        }];
        assert_eq!(count_matching_devices(&devs, &["mttvdd"]), 1);
        assert_eq!(count_matching_devices(&devs, &["sudovda"]), 0);
    }
}
