//! Optional `ViGEmBus` backend (`OFF` by default; `docs/PLAN.md §4.6`).
//!
//! `Standard Mode` requires ZERO external driver installation (`EmbeddedXInputShim` + `SendInput`).
//! Users with Anti-Cheat / UWP titles can explicitly opt in to a system-installed `ViGEmBus`.

use std::ffi::c_void;

use warp_proto::input::GamepadState;
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{s, w};

use crate::StreamError;
use crate::input::gamepad::{GamepadBackend, GamepadRumble};

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct VigemXusbReport {
    w_buttons: u16,
    b_left_trigger: u8,
    b_right_trigger: u8,
    s_thumb_lx: i16,
    s_thumb_ly: i16,
    s_thumb_rx: i16,
    s_thumb_ry: i16,
}

type FnVigemAlloc = unsafe extern "C" fn() -> *mut c_void;
type FnVigemFree = unsafe extern "C" fn(*mut c_void);
type FnVigemConnect = unsafe extern "C" fn(*mut c_void) -> u32;
type FnVigemDisconnect = unsafe extern "C" fn(*mut c_void);
type FnVigemTargetX360Alloc = unsafe extern "C" fn() -> *mut c_void;
type FnVigemTargetFree = unsafe extern "C" fn(*mut c_void);
type FnVigemTargetAdd = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32;
type FnVigemTargetRemove = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32;
type FnVigemTargetX360Update =
    unsafe extern "C" fn(*mut c_void, *mut c_void, VigemXusbReport) -> u32;

const VIGEM_ERROR_NONE: u32 = 0x2000_0000;

struct VigemModuleGuard(HMODULE);
impl Drop for VigemModuleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Releases module handle loaded by `LoadLibraryExW`.
            let _ = unsafe { FreeLibrary(self.0) };
        }
    }
}

/// Optional opt-in adapter dynamically loading `ViGEmClient.dll` from System32 when installed.
pub struct OptionalViGemAdapter {
    _module: VigemModuleGuard,
    client: *mut c_void,
    targets: [*mut c_void; 4],
    fn_free: FnVigemFree,
    fn_disconnect: FnVigemDisconnect,
    fn_target_alloc: FnVigemTargetX360Alloc,
    fn_target_free: FnVigemTargetFree,
    fn_target_add: FnVigemTargetAdd,
    fn_target_remove: FnVigemTargetRemove,
    fn_target_x360_update: FnVigemTargetX360Update,
}

// SAFETY: `ViGEmClient` handles are guarded behind `Mutex<Option<Box<dyn GamepadBackend>>>`.
unsafe impl Send for OptionalViGemAdapter {}

impl OptionalViGemAdapter {
    /// Checks whether `ViGEmClient.dll` is installed in System32 (returns `false` by default).
    #[must_use]
    pub fn is_vigem_installed() -> bool {
        if let Ok(m) =
            unsafe { LoadLibraryExW(w!("ViGEmClient.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        {
            let _guard = VigemModuleGuard(m);
            true
        } else {
            false
        }
    }

    /// Creates and connects a virtual X360 adapter via `ViGEmClient.dll` when `opt_in == true`.
    pub fn try_enable(opt_in: bool) -> Result<Self, StreamError> {
        if !opt_in {
            return Err(StreamError::Input(
                "Optional ViGEmBus is disabled by default (enable opt_in_vigem in config)".into(),
            ));
        }
        let module =
            unsafe { LoadLibraryExW(w!("ViGEmClient.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
                .map_err(|_| {
                    StreamError::Input(
                "ViGEmClient.dll not found in System32; Standard Mode uses Embedded XInput Shim"
                    .into(),
            )
                })?;
        let module_guard = VigemModuleGuard(module);

        macro_rules! load_sym {
            ($name:expr, $ty:ty) => {{
                let ptr = unsafe { GetProcAddress(module_guard.0, $name) };
                match ptr {
                    Some(f) => unsafe { std::mem::transmute_copy::<_, $ty>(&f) },
                    None => {
                        return Err(StreamError::Input(format!(
                            "ViGEmClient.dll missing export {:?}",
                            $name
                        )));
                    }
                }
            }};
        }

        let fn_alloc = load_sym!(s!("vigem_alloc"), FnVigemAlloc);
        let fn_free = load_sym!(s!("vigem_free"), FnVigemFree);
        let fn_connect = load_sym!(s!("vigem_connect"), FnVigemConnect);
        let fn_disconnect = load_sym!(s!("vigem_disconnect"), FnVigemDisconnect);
        let fn_target_alloc = load_sym!(s!("vigem_target_x360_alloc"), FnVigemTargetX360Alloc);
        let fn_target_free = load_sym!(s!("vigem_target_free"), FnVigemTargetFree);
        let fn_target_add = load_sym!(s!("vigem_target_add"), FnVigemTargetAdd);
        let fn_target_remove = load_sym!(s!("vigem_target_remove"), FnVigemTargetRemove);
        let fn_target_x360_update =
            load_sym!(s!("vigem_target_x360_update"), FnVigemTargetX360Update);

        let client = unsafe { fn_alloc() };
        if client.is_null() {
            return Err(StreamError::Input("vigem_alloc returned null".into()));
        }
        struct ClientGuard {
            ptr: *mut c_void,
            connected: bool,
            fn_disconnect: FnVigemDisconnect,
            fn_free: FnVigemFree,
        }
        impl Drop for ClientGuard {
            fn drop(&mut self) {
                if !self.ptr.is_null() {
                    if self.connected {
                        unsafe { (self.fn_disconnect)(self.ptr) };
                    }
                    unsafe { (self.fn_free)(self.ptr) };
                }
            }
        }
        let mut client_guard = ClientGuard {
            ptr: client,
            connected: false,
            fn_disconnect,
            fn_free,
        };

        let conn_rc = unsafe { fn_connect(client_guard.ptr) };
        if conn_rc != VIGEM_ERROR_NONE {
            return Err(StreamError::Input(format!(
                "vigem_connect failed with 0x{conn_rc:08x}"
            )));
        }
        client_guard.connected = true;

        let target0 = unsafe { fn_target_alloc() };
        if target0.is_null() {
            return Err(StreamError::Input(
                "vigem_target_x360_alloc returned null".into(),
            ));
        }
        let add_rc = unsafe { fn_target_add(client_guard.ptr, target0) };
        if add_rc != VIGEM_ERROR_NONE {
            unsafe { fn_target_free(target0) };
            return Err(StreamError::Input(format!(
                "vigem_target_add failed with 0x{add_rc:08x}"
            )));
        }

        let owned_client = client_guard.ptr;
        client_guard.ptr = std::ptr::null_mut();

        Ok(Self {
            _module: module_guard,
            client: owned_client,
            targets: [
                target0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ],
            fn_free,
            fn_disconnect,
            fn_target_alloc,
            fn_target_free,
            fn_target_add,
            fn_target_remove,
            fn_target_x360_update,
        })
    }
}

impl Drop for OptionalViGemAdapter {
    fn drop(&mut self) {
        unsafe {
            for target in &mut self.targets {
                if !target.is_null() {
                    let _ = (self.fn_target_remove)(self.client, *target);
                    (self.fn_target_free)(*target);
                    *target = std::ptr::null_mut();
                }
            }
            if !self.client.is_null() {
                (self.fn_disconnect)(self.client);
                (self.fn_free)(self.client);
                self.client = std::ptr::null_mut();
            }
        }
    }
}

impl GamepadBackend for OptionalViGemAdapter {
    fn backend_name(&self) -> &'static str {
        "optional-vigem"
    }

    fn set_state(&mut self, state: &GamepadState) -> Result<(), StreamError> {
        let slot = state.controller_index as usize;
        if slot >= self.targets.len() {
            return Err(StreamError::Input(format!("invalid ViGEm slot {slot}")));
        }
        if self.targets[slot].is_null() {
            let target = unsafe { (self.fn_target_alloc)() };
            if target.is_null() {
                return Err(StreamError::Input(
                    "vigem_target_x360_alloc returned null".into(),
                ));
            }
            let add_rc = unsafe { (self.fn_target_add)(self.client, target) };
            if add_rc != VIGEM_ERROR_NONE {
                unsafe { (self.fn_target_free)(target) };
                return Err(StreamError::Input(format!(
                    "vigem_target_add({slot}) failed with 0x{add_rc:08x}"
                )));
            }
            self.targets[slot] = target;
        }
        let report = VigemXusbReport {
            w_buttons: state.buttons,
            b_left_trigger: state.left_trigger,
            b_right_trigger: state.right_trigger,
            s_thumb_lx: state.thumb_lx,
            s_thumb_ly: state.thumb_ly,
            s_thumb_rx: state.thumb_rx,
            s_thumb_ry: state.thumb_ry,
        };
        let rc = unsafe { (self.fn_target_x360_update)(self.client, self.targets[slot], report) };
        if rc != VIGEM_ERROR_NONE {
            return Err(StreamError::Input(format!(
                "vigem_target_x360_update failed: 0x{rc:08x}"
            )));
        }
        Ok(())
    }

    fn poll_rumble(&mut self) -> Vec<GamepadRumble> {
        Vec::new()
    }

    fn disconnect_slot(&mut self, slot: u8) -> Result<(), StreamError> {
        let idx = slot as usize;
        if idx < self.targets.len() && !self.targets[idx].is_null() {
            let target = self.targets[idx];
            self.targets[idx] = std::ptr::null_mut();
            unsafe {
                let _ = (self.fn_target_remove)(self.client, target);
                (self.fn_target_free)(target);
            }
        }
        Ok(())
    }
}
