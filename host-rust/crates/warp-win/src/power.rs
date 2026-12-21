//! UAC / Secure Desktop detection, Sleep / Lock power actions, and Win11 OS Performance Tuner.

use std::ffi::c_void;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::NetworkManagement::WiFi::{
    WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle,
    WlanSetInterface, wlan_intf_opcode_background_scan_enabled,
};
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, PowerGetActiveScheme,
    PowerSetActiveScheme, SetSuspendState, SetThreadExecutionState,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, GetUserObjectInformationW, HDESK,
    OpenInputDesktop, UOI_NAME,
};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, GetCurrentProcess,
    GetPriorityClass, GetProcessInformation, HIGH_PRIORITY_CLASS, PROCESS_CREATION_FLAGS,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
    ProcessPowerThrottling, SetPriorityClass, SetProcessInformation, SetWaitableTimer,
    TIMER_ALL_ACCESS, WaitForSingleObject,
};
use windows::core::{GUID, PCWSTR};

use crate::{WinError, from_wide_nul, to_wide};

/// Windows "High performance" built-in Power Scheme GUID (`8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C`).
const GUID_HIGH_PERFORMANCE: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

/// Checks if the current Windows input desktop is a Secure Desktop (`Winlogon` / UAC prompt / Lock screen).
#[must_use]
pub fn is_secure_desktop_active() -> bool {
    struct DeskGuard(HDESK);
    impl Drop for DeskGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `self.0` was opened by `OpenInputDesktop`.
                let _ = unsafe { CloseDesktop(self.0) };
            }
        }
    }

    // `DESKTOP_READOBJECTS` = 0x0001
    // SAFETY: Non-mutating query of current input desktop.
    let desk = match unsafe {
        OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(0x0001),
        )
    } {
        Ok(d) => d,
        Err(err) => {
            // `OpenInputDesktop` fails specifically with `ERROR_ACCESS_DENIED` when Secure Desktop (`Winlogon`) is active.
            return err.code() == ERROR_ACCESS_DENIED.to_hresult();
        }
    };
    let _guard = DeskGuard(desk);

    let mut buf = [0u16; 128];
    let mut needed = 0u32;
    // SAFETY: Querying desktop name (`"Default"` vs `"Winlogon"`).
    let ok = unsafe {
        GetUserObjectInformationW(
            HANDLE(desk.0),
            UOI_NAME,
            Some(buf.as_mut_ptr().cast::<c_void>()),
            (buf.len() * 2) as u32,
            Some(&mut needed),
        )
    };
    if ok.is_err() {
        return false;
    }
    let name = from_wide_nul(&buf);
    !name.eq_ignore_ascii_case("Default")
}

/// Prevents Windows display/system sleep during an active streaming session (`SetThreadExecutionState`).
pub fn keep_system_awake(enable: bool) {
    let flags = if enable {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: Process-level execution state hint.
    let _ = unsafe { SetThreadExecutionState(flags) };
}

/// Locks the Windows workstation immediately.
pub fn lock_workstation() -> Result<(), WinError> {
    // SAFETY: Standard Win32 LockWorkStation call.
    unsafe { LockWorkStation() }.map_err(|e| WinError::from_windows_err("LockWorkStation", e))
}

/// Puts the Windows PC into Sleep (`S3` / Modern Standby).
pub fn sleep_pc() -> Result<(), WinError> {
    // SAFETY: Requests standard system sleep (hibernate=false, force=false, wake_events_disabled=false).
    let ok = unsafe { SetSuspendState(false, false, false) };
    if ok.as_bool() {
        Ok(())
    } else {
        Err(WinError::Win32 {
            op: "SetSuspendState",
            code: 0,
            message: "SetSuspendState failed or sleep is disabled by system policy".to_string(),
        })
    }
}

/// RAII guard pinning a thread to Windows MMCSS (`"Games"` or `"Pro Audio"`) for jitter-free scheduling.
pub struct MmcssThreadGuard {
    handle: HANDLE,
}

impl MmcssThreadGuard {
    /// Registers the calling thread with Windows MMCSS (`"Games"` or `"Pro Audio"`).
    #[must_use]
    pub fn enter(task_name: &str) -> Option<Self> {
        let name_w = to_wide(task_name);
        let mut task_index = 0u32;
        // SAFETY: Registers current thread with MMCSS (`avrt.dll`).
        let handle =
            unsafe { AvSetMmThreadCharacteristicsW(PCWSTR(name_w.as_ptr()), &mut task_index) }
                .ok()?;
        Some(Self { handle })
    }
}

impl Drop for MmcssThreadGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: Paired with `AvSetMmThreadCharacteristicsW`.
            let _ = unsafe { AvRevertMmThreadCharacteristics(self.handle) };
        }
    }
}

/// Sub-millisecond waitable timer (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`) avoiding CPU spin-loops (`docs/PLAN.md §4.6`).
pub struct HighResTimer {
    handle: HANDLE,
}

impl HighResTimer {
    pub fn new() -> Result<Self, WinError> {
        // SAFETY: Creates anonymous high-resolution waitable timer (~0.5ms resolution on Win10 1803+).
        let handle = unsafe {
            CreateWaitableTimerExW(
                None,
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
        }
        .map_err(|e| WinError::from_windows_err("CreateWaitableTimerExW", e))?;
        Ok(Self { handle })
    }

    /// Sleeps for `duration` using kernel high-resolution waitable timer.
    pub fn sleep(&self, duration: Duration) {
        if duration.is_zero() {
            return;
        }
        // Negative relative time in 100-nanosecond intervals.
        let ticks_100ns = -((duration.as_nanos() / 100).max(1) as i64);
        // SAFETY: `ticks_100ns` is a valid relative `LARGE_INTEGER` due time.
        if unsafe { SetWaitableTimer(self.handle, &ticks_100ns, 0, None, None, false) }.is_ok() {
            let timeout_ms =
                u32::try_from(duration.as_millis().saturating_add(500)).unwrap_or(u32::MAX - 1);
            // SAFETY: Waiting on valid timer handle owned by `self`.
            let _ = unsafe { WaitForSingleObject(self.handle, timeout_ms) };
        } else {
            std::thread::sleep(duration);
        }
    }
}

impl Drop for HighResTimer {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: `self.handle` was created by `CreateWaitableTimerExW`.
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }
}

/// RAII guard for Windows 11 OS & Network Performance Tuning (`docs/PLAN.md §4.6`).
///
/// Disables `PROCESS_POWER_THROTTLING_EXECUTION_SPEED` (`0x1`) & `IGNORE_TIMER_RESOLUTION` (`0x4`),
/// elevates process priority to `HIGH_PRIORITY_CLASS`, enables `timeBeginPeriod(1)`, prevents sleep,
/// and optionally switches Power Scheme / pauses WLAN background scan when permitted.
pub struct OsPerfTunerGuard {
    prev_priority_class: u32,
    prev_power_throttling: Option<PROCESS_POWER_THROTTLING_STATE>,
    timer_period_active: bool,
    prev_power_scheme: Option<GUID>,
    wlan_scan_disabled_ifaces: Vec<GUID>,
}

impl OsPerfTunerGuard {
    /// Applies end-to-end Win11 scheduler, timer, execution state, and optional power/WLAN tuning.
    #[must_use]
    pub fn activate(try_power_and_wlan: bool) -> Self {
        let proc = unsafe { GetCurrentProcess() };
        let prev_priority_class = unsafe { GetPriorityClass(proc) };
        let _ = unsafe { SetPriorityClass(proc, HIGH_PRIORITY_CLASS) };

        let mut prev_state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: 0,
            StateMask: 0,
        };
        // SAFETY: Best-effort query of previous throttling state before modifying it.
        let prev_power_throttling = unsafe {
            GetProcessInformation(
                proc,
                ProcessPowerThrottling,
                (&raw mut prev_state).cast::<c_void>(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            )
        }
        .ok()
        .map(|()| prev_state);

        // Disable both Win11 EcoQoS E-core throttling AND tray/screen-off 15.6ms timer throttling.
        let throttle = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
            StateMask: 0,
        };
        // SAFETY: `throttle` matches `PROCESS_POWER_THROTTLING_STATE` layout.
        let _ = unsafe {
            SetProcessInformation(
                proc,
                ProcessPowerThrottling,
                (&raw const throttle).cast::<c_void>(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            )
        };

        let timer_period_active = unsafe { timeBeginPeriod(1) } == 0;
        keep_system_awake(true);

        let mut prev_power_scheme = None;
        let mut wlan_scan_disabled_ifaces = Vec::new();
        if try_power_and_wlan {
            prev_power_scheme = switch_to_high_performance_power_scheme();
            wlan_scan_disabled_ifaces = set_wlan_background_scan_all(false);
        }

        Self {
            prev_priority_class,
            prev_power_throttling,
            timer_period_active,
            prev_power_scheme,
            wlan_scan_disabled_ifaces,
        }
    }

    #[must_use]
    pub fn wlan_disabled_interfaces(&self) -> &[GUID] {
        &self.wlan_scan_disabled_ifaces
    }

    #[must_use]
    pub fn previous_power_scheme(&self) -> Option<GUID> {
        self.prev_power_scheme
    }
}

impl Drop for OsPerfTunerGuard {
    fn drop(&mut self) {
        if !self.wlan_scan_disabled_ifaces.is_empty() {
            let _ = set_wlan_background_scan_for(&self.wlan_scan_disabled_ifaces, true);
        }
        if let Some(prev_guid) = self.prev_power_scheme {
            // SAFETY: Restoring previously captured active power scheme GUID.
            let _ = unsafe { PowerSetActiveScheme(None, Some(&prev_guid)) };
        }
        keep_system_awake(false);
        if self.timer_period_active {
            // SAFETY: Paired with `timeBeginPeriod(1)`.
            let _ = unsafe { timeEndPeriod(1) };
        }

        let proc = unsafe { GetCurrentProcess() };
        let restore_throttle =
            self.prev_power_throttling
                .unwrap_or(PROCESS_POWER_THROTTLING_STATE {
                    Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                    ControlMask: 0,
                    StateMask: 0,
                });
        // SAFETY: Restoring previously captured (or OS-default) power throttling state.
        let _ = unsafe {
            SetProcessInformation(
                proc,
                ProcessPowerThrottling,
                (&raw const restore_throttle).cast::<c_void>(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            )
        };
        if self.prev_priority_class != 0 {
            // SAFETY: Restoring original process priority class.
            let _ =
                unsafe { SetPriorityClass(proc, PROCESS_CREATION_FLAGS(self.prev_priority_class)) };
        }
    }
}

fn switch_to_high_performance_power_scheme() -> Option<GUID> {
    let mut guid_ptr: *mut GUID = std::ptr::null_mut();
    // SAFETY: Reading active scheme GUID before switching.
    if unsafe { PowerGetActiveScheme(None, &mut guid_ptr) }.is_err() || guid_ptr.is_null() {
        return None;
    }
    let prev = unsafe { *guid_ptr };
    let _ = unsafe {
        windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(
            guid_ptr.cast::<c_void>(),
        ))
    };
    if prev == GUID_HIGH_PERFORMANCE {
        return None;
    }
    if unsafe { PowerSetActiveScheme(None, Some(&GUID_HIGH_PERFORMANCE)) }.is_ok() {
        Some(prev)
    } else {
        None
    }
}

/// Attempts to disable or enable WLAN background scanning on all connected interfaces (requires `WLAN_WRITE_ACCESS` / Admin).
pub fn set_wlan_background_scan_all(enable: bool) -> Vec<GUID> {
    let mut negotiated = 0u32;
    let mut handle = HANDLE::default();
    if unsafe { WlanOpenHandle(2, None, &mut negotiated, &mut handle) } != 0 {
        return Vec::new();
    }
    struct WlanGuard(HANDLE);
    impl Drop for WlanGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                let _ = unsafe { WlanCloseHandle(self.0, None) };
            }
        }
    }
    let guard = WlanGuard(handle);

    let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    if unsafe { WlanEnumInterfaces(guard.0, None, &mut list_ptr) } != 0 || list_ptr.is_null() {
        return Vec::new();
    }
    let list_ref = unsafe { &*list_ptr };
    let infos = unsafe {
        std::slice::from_raw_parts(
            list_ref.InterfaceInfo.as_ptr(),
            list_ref.dwNumberOfItems as usize,
        )
    };
    let guids: Vec<GUID> = infos.iter().map(|i| i.InterfaceGuid).collect();
    unsafe { WlanFreeMemory(list_ptr.cast::<c_void>()) };

    set_wlan_background_scan_for(&guids, enable)
}

pub fn set_wlan_background_scan_for(guids: &[GUID], enable: bool) -> Vec<GUID> {
    let mut negotiated = 0u32;
    let mut handle = HANDLE::default();
    if unsafe { WlanOpenHandle(2, None, &mut negotiated, &mut handle) } != 0 {
        return Vec::new();
    }
    let val: i32 = i32::from(enable);
    let mut changed = Vec::new();
    for guid in guids {
        // SAFETY: `val` is a Win32 `BOOL` (`i32`) matching `wlan_intf_opcode_background_scan_enabled`.
        let err = unsafe {
            WlanSetInterface(
                handle,
                guid,
                wlan_intf_opcode_background_scan_enabled,
                size_of::<i32>() as u32,
                (&raw const val).cast::<c_void>(),
                None,
            )
        };
        if err == 0 {
            changed.push(*guid);
        }
    }
    let _ = unsafe { WlanCloseHandle(handle, None) };
    changed
}

/// Checks if a kernel waitable handle was signaled without blocking (`WaitForSingleObject(0)`).
#[must_use]
pub fn is_handle_signaled(handle: HANDLE) -> bool {
    // SAFETY: Non-blocking `0ms` wait on valid handle.
    unsafe { WaitForSingleObject(handle, 0) == WAIT_OBJECT_0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_res_timer_and_os_perf_tuner_activate_and_revert_cleanly() {
        let timer = HighResTimer::new().expect("create high-res timer");
        timer.sleep(Duration::from_millis(2));

        let mmcss = MmcssThreadGuard::enter("Games");
        drop(mmcss);

        let tuner = OsPerfTunerGuard::activate(false);
        drop(tuner);
    }
}
