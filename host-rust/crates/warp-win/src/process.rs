//! Native Process Lifecycle Tracker (steam://rungameid child tracking, graceful `steam.exe -shutdown` / `-silent`, sync mutex, startup).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::Serialize;
use windows::Win32::Foundation::{
    BOOL, CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, STILL_ACTIVE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetExitCodeProcess, OpenEventW, OpenProcess,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    ReleaseMutex, SetEvent, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, SW_RESTORE, SetForegroundWindow,
    ShowWindow,
};
use windows::core::{PCWSTR, PWSTR};

use crate::registry::{inspect_steam_registry, read_reg_string};
use crate::{WinError, command_no_window, from_wide_nul, to_wide};

const STARTUP_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_VALUE_NAME: &str = "WarpStation";
const SYNC_MUTEX_NAME: &str = r"Local\WarpStationSyncMutex";
const SHOW_WINDOW_EVENT_NAME: &str = r"Local\WarpStationShowWindowEvent";

/// Summary of a currently running Windows process.
#[derive(Debug, Clone, Serialize)]
pub struct RunningProcessInfo {
    pub pid: u32,
    pub exe_name: String,
    pub exe_path: Option<PathBuf>,
}

/// Multi-layer Steam & game activity snapshot (`docs/PLAN.md §4.1 & §8.4`).
#[derive(Debug, Clone, Serialize)]
pub struct SteamRuntimeState {
    pub steam_running: bool,
    pub steam_pid: Option<u32>,
    pub game_running: bool,
    pub reasons: Vec<String>,
}

struct HandleGuard(HANDLE);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned Win32 kernel handle.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// RAII guard for `Local\WarpStationSyncMutex` preventing concurrent Steam sync operations.
pub struct SyncMutexGuard {
    handle: HANDLE,
}

impl Drop for SyncMutexGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: `self.handle` was created and acquired by `acquire_sync_mutex`.
            let _ = unsafe { ReleaseMutex(self.handle) };
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }
}

/// Holds the single-instance Windows mutex and wake event for the GUI host process.
pub struct SingleInstanceGuard {
    mutex: HANDLE,
    show_event: Option<HANDLE>,
}

// SAFETY: Win32 mutex/event handles may be polled from the UI loop thread; `CloseHandle` only runs on drop.
unsafe impl Send for SingleInstanceGuard {}
unsafe impl Sync for SingleInstanceGuard {}

impl SingleInstanceGuard {
    /// Returns `true` if a second instance requested the hidden/minimized host window to show.
    #[must_use]
    pub fn poll_show_requested(&self) -> bool {
        let Some(ev) = self.show_event else {
            return false;
        };
        // SAFETY: Zero-timeout poll on an owned auto-reset Win32 event handle.
        unsafe { WaitForSingleObject(ev, 0).0 == 0 }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if let Some(ev) = self.show_event.take()
            && !ev.is_invalid()
        {
            // SAFETY: `ev` is an owned Win32 event handle.
            let _ = unsafe { CloseHandle(ev) };
        }
        if !self.mutex.is_invalid() {
            // SAFETY: Release owned mutex before closing its handle.
            let _ = unsafe { ReleaseMutex(self.mutex) };
            let _ = unsafe { CloseHandle(self.mutex) };
        }
    }
}

/// Acquires `Local\WarpStationInstanceMutex`. If another instance is already running
/// (possibly minimized/hidden in the System Tray), signals `Local\WarpStationShowWindowEvent`
/// and tries to restore its window before returning `None`.
#[must_use]
pub fn acquire_single_instance_or_focus() -> Option<SingleInstanceGuard> {
    let name_w = to_wide(r"Local\WarpStationInstanceMutex");
    // SAFETY: Creating or opening a user-session named mutex for single-instance enforcement.
    let Ok(handle) = (unsafe { CreateMutexW(None, true, PCWSTR(name_w.as_ptr())) }) else {
        return None;
    };
    // SAFETY: Immediate `GetLastError` check after `CreateMutexW`.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let _ = unsafe { CloseHandle(handle) };
        let ev_w = to_wide(SHOW_WINDOW_EVENT_NAME);
        // SAFETY: Signals the already-running primary instance (even if its window was hidden/destroyed in Tray).
        if let Ok(ev) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(ev_w.as_ptr())) }
            && !ev.is_invalid()
        {
            unsafe {
                let _ = SetEvent(ev);
                let _ = CloseHandle(ev);
            }
        }
        if let Some(hwnd) = find_existing_warp_window() {
            // SAFETY: Restoring top-level window verified to belong to another WarpStation process.
            unsafe {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
        return None;
    }

    let ev_w = to_wide(SHOW_WINDOW_EVENT_NAME);
    // SAFETY: Auto-reset event used to wake the primary instance from System Tray.
    let show_event = unsafe { CreateEventW(None, false, false, PCWSTR(ev_w.as_ptr())) }.ok();
    Some(SingleInstanceGuard {
        mutex: handle,
        show_event,
    })
}

fn find_existing_warp_window() -> Option<HWND> {
    struct SearchCtx {
        self_pid: u32,
        self_exe_name: Option<String>,
        found: Option<HWND>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut SearchCtx) };
        let mut title = [0u16; 64];
        let len = unsafe { GetWindowTextW(hwnd, &mut title) };
        if len <= 0 || from_wide_nul(&title[..len as usize]) != "WarpStation" {
            return BOOL(1);
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 || pid == ctx.self_pid {
            return BOOL(1);
        }
        let exe_matches = match (&ctx.self_exe_name, query_process_image_path(pid)) {
            (Some(want), Some(got)) => got
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(want)),
            _ => false,
        };
        if exe_matches {
            ctx.found = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }

    let self_exe_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    let mut ctx = SearchCtx {
        self_pid: std::process::id(),
        self_exe_name,
        found: None,
    };
    // SAFETY: `ctx` outlives synchronous `EnumWindows` callback invocation.
    let _ = unsafe { EnumWindows(Some(enum_proc), LPARAM((&raw mut ctx) as isize)) };
    ctx.found
}

/// Attempts non-blocking acquisition of `Local\WarpStationSyncMutex`.
pub fn try_acquire_sync_mutex() -> Result<Option<SyncMutexGuard>, WinError> {
    let name_w = to_wide(SYNC_MUTEX_NAME);
    // SAFETY: Creates or opens named mutex `Local\WarpStationSyncMutex` with initial owner `true`.
    let handle = unsafe { CreateMutexW(None, true, PCWSTR(name_w.as_ptr())) }
        .map_err(|e| WinError::from_windows_err("CreateMutexW", e))?;
    // SAFETY: Checking `GetLastError()` immediately after `CreateMutexW`.
    let last_err = unsafe { GetLastError() };
    if last_err == ERROR_ALREADY_EXISTS {
        // SAFETY: Mutex is already owned by another thread/process; close our handle without releasing.
        let _ = unsafe { CloseHandle(handle) };
        return Ok(None);
    }
    Ok(Some(SyncMutexGuard { handle }))
}

/// Returns `true` if `pid` corresponds to a live Windows process (`STILL_ACTIVE`).
#[must_use]
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // SAFETY: Opening process with minimal query permission.
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    let _guard = HandleGuard(handle);
    let mut exit_code: u32 = 0;
    // SAFETY: `exit_code` receives process exit status.
    if unsafe { GetExitCodeProcess(handle, &mut exit_code) }.is_err() {
        return false;
    }
    exit_code == STILL_ACTIVE.0 as u32
}

/// Enumerates all visible running processes and resolves full executable paths where permitted.
#[must_use]
pub fn list_running_processes() -> Vec<RunningProcessInfo> {
    // SAFETY: Creating a point-in-time process snapshot.
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };
    let _snap_guard = HandleGuard(snap);

    let mut out = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    // SAFETY: `entry.dwSize` is initialized before calling `Process32FirstW`.
    if unsafe { Process32FirstW(snap, &mut entry) }.is_err() {
        return out;
    }

    loop {
        let exe_name = from_wide_nul(&entry.szExeFile);
        let exe_path = query_process_image_path(entry.th32ProcessID);
        out.push(RunningProcessInfo {
            pid: entry.th32ProcessID,
            exe_name,
            exe_path,
        });
        // SAFETY: Advancing snapshot cursor.
        if unsafe { Process32NextW(snap, &mut entry) }.is_err() {
            break;
        }
    }

    out
}

fn query_process_image_path(pid: u32) -> Option<PathBuf> {
    if pid == 0 {
        return None;
    }
    // SAFETY: Minimal query handle to read process executable path.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let _guard = HandleGuard(handle);
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` has `len` UTF-16 code units available.
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(
        &buf[..len as usize],
    )))
}

/// Multi-layer check combining Steam Registry (`ActiveProcess/pid`, `Apps/*/Running`) and running process paths
/// inside Steam library `steamapps/common` folders or `managed_game_dirs` (`docs/PLAN.md §8.4`).
#[must_use]
pub fn inspect_steam_runtime(
    steam_path: &Path,
    managed_game_dirs: &[PathBuf],
) -> SteamRuntimeState {
    let reg = inspect_steam_registry();
    let procs = list_running_processes();

    let reg_pid = reg.active_process_pid.filter(|&p| is_pid_alive(p));
    let proc_steam_pid = procs
        .iter()
        .find(|p| p.exe_name.eq_ignore_ascii_case("steam.exe"))
        .map(|p| p.pid);
    let steam_pid = reg_pid.or(proc_steam_pid);
    let steam_running = steam_pid.is_some();

    let mut reasons = Vec::new();
    for app_id in &reg.running_apps_from_registry {
        reasons.push(format!("Steam Registry Apps\\{app_id}\\Running == 1"));
    }

    let mut steam_commons = vec![normalize_dir_prefix(
        &steam_path.join("steamapps").join("common"),
    )];
    for lib_root in read_steam_library_roots(steam_path) {
        let common = normalize_dir_prefix(&lib_root.join("steamapps").join("common"));
        if !common.is_empty() && !steam_commons.contains(&common) {
            steam_commons.push(common);
        }
    }
    let managed_prefixes: Vec<String> = managed_game_dirs
        .iter()
        .map(|p| normalize_dir_prefix(p))
        .filter(|s| !s.is_empty())
        .collect();

    for proc in &procs {
        let Some(exe) = &proc.exe_path else {
            continue;
        };
        let norm_exe = normalize_path_prefix(exe);
        if steam_commons
            .iter()
            .any(|common| !common.is_empty() && norm_exe.starts_with(common))
        {
            reasons.push(format!("Running Steam game process: {}", exe.display()));
            continue;
        }
        if managed_prefixes
            .iter()
            .any(|prefix| norm_exe.starts_with(prefix))
        {
            reasons.push(format!("Running managed game process: {}", exe.display()));
        }
    }

    SteamRuntimeState {
        steam_running,
        steam_pid,
        game_running: !reasons.is_empty(),
        reasons,
    }
}

fn read_steam_library_roots(steam_path: &Path) -> Vec<PathBuf> {
    let vdf_path = steam_path.join("steamapps").join("libraryfolders.vdf");
    let Ok(text) = std::fs::read_to_string(vdf_path) else {
        return Vec::new();
    };
    let mut roots = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("\"path\"") else {
            continue;
        };
        let rest = rest.trim_start();
        if let Some(quoted) = rest.strip_prefix('"')
            && let Some((val, _)) = quoted.split_once('"')
        {
            let unescaped = val.replace("\\\\", "\\");
            if !unescaped.is_empty() {
                roots.push(PathBuf::from(unescaped));
            }
        }
    }
    roots
}

fn normalize_path_prefix(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn normalize_dir_prefix(path: &Path) -> String {
    let mut s = normalize_path_prefix(path);
    while s.ends_with('\\') {
        s.pop();
    }
    if !s.is_empty() {
        s.push('\\');
    }
    s
}

/// Gracefully shuts down Steam (`steam.exe -shutdown`) and waits up to `timeout` without force-killing.
pub fn shutdown_steam_gracefully(steam_path: &Path, timeout: Duration) -> Result<(), WinError> {
    let steam_exe = steam_path.join("steam.exe");
    if !steam_exe.exists() {
        return Err(WinError::Io {
            op: "shutdown_steam_gracefully(steam.exe missing)",
            source: std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("steam.exe not found at {}", steam_exe.display()),
            ),
        });
    }

    let status_check = inspect_steam_runtime(steam_path, &[]);
    if !status_check.steam_running {
        return Ok(());
    }

    let _ = command_no_window(&steam_exe)
        .arg("-shutdown")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| WinError::Io {
            op: "spawn(steam.exe -shutdown)",
            source,
        })?;

    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !inspect_steam_runtime(steam_path, &[]).steam_running {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    Err(WinError::Io {
        op: "shutdown_steam_gracefully(timeout)",
        source: std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "Steam did not exit within graceful shutdown timeout",
        ),
    })
}

/// Launches Steam silently into the system tray (`steam.exe -silent`).
pub fn launch_steam_silent(steam_path: &Path) -> Result<(), WinError> {
    let steam_exe = steam_path.join("steam.exe");
    command_no_window(&steam_exe)
        .arg("-silent")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| WinError::Io {
            op: "spawn(steam.exe -silent)",
            source,
        })?;
    Ok(())
}

/// Checks if `HKCU\...\Run\WarpStation` is registered for Start-with-Windows.
#[must_use]
pub fn is_start_with_windows_enabled() -> bool {
    read_reg_string(HKEY_CURRENT_USER, STARTUP_RUN_KEY, STARTUP_VALUE_NAME)
        .ok()
        .flatten()
        .is_some_and(|s| !s.trim().is_empty())
}

/// Enables or disables Start-with-Windows in user-scope Registry (`HKCU\...\Run\WarpStation`).
pub fn set_start_with_windows(enabled: bool, exe_path: &Path) -> Result<(), WinError> {
    let key_w = to_wide(STARTUP_RUN_KEY);
    let mut hkey = windows::Win32::System::Registry::HKEY::default();
    // SAFETY: Opening current user Run key with `KEY_SET_VALUE`.
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if err.is_err() {
        return Err(WinError::from_win32_code("RegOpenKeyExW(Run)", err.0));
    }

    struct KeyGuard(windows::Win32::System::Registry::HKEY);
    impl Drop for KeyGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `self.0` is an open registry handle.
                let _ = unsafe { RegCloseKey(self.0) };
            }
        }
    }
    let guard = KeyGuard(hkey);

    let val_w = to_wide(STARTUP_VALUE_NAME);
    if enabled {
        let cmd = format!("\"{}\" --minimized", exe_path.display());
        let cmd_w = to_wide(&cmd);
        let bytes: &[u8] =
            unsafe { std::slice::from_raw_parts(cmd_w.as_ptr().cast::<u8>(), cmd_w.len() * 2) };
        // SAFETY: `bytes` is a NUL-terminated UTF-16 `REG_SZ` value.
        let err =
            unsafe { RegSetValueExW(guard.0, PCWSTR(val_w.as_ptr()), 0, REG_SZ, Some(bytes)) };
        if err.is_err() {
            return Err(WinError::from_win32_code("RegSetValueExW(Run)", err.0));
        }
    } else {
        // SAFETY: Deletes `WarpStation` value if present (`ERROR_FILE_NOT_FOUND` is ok).
        let err = unsafe { RegDeleteValueW(guard.0, PCWSTR(val_w.as_ptr())) };
        if err.is_err() && err.0 != 2 {
            return Err(WinError::from_win32_code("RegDeleteValueW(Run)", err.0));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_pid_is_alive_and_sync_mutex_acquires() {
        assert!(is_pid_alive(std::process::id()));
        assert!(!is_pid_alive(0));
        let procs = list_running_processes();
        assert!(!procs.is_empty());

        let guard = try_acquire_sync_mutex().expect("mutex call");
        assert!(guard.is_some());
        drop(guard);
    }
}
