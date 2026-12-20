//! Optional `ViGEmBus` backend (`OFF` by default; `PLAN.md §4.6`).
//!
//! `Standard Mode` requires ZERO external driver installation (`EmbeddedXInputShim` + `SendInput`).
//! Users with Anti-Cheat / UWP titles can explicitly opt in to a system-installed `ViGEmBus`.

use std::ffi::c_void;

use warp_proto::input::GamepadState;
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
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

/// Optional opt-in adapter dynamically loading `ViGEmClient.dll` runtime when installed.
pub struct OptionalViGemAdapter {
    module: HMODULE,
    client: *mut c_void,
    target: *mut c_void,
    fn_free: FnVigemFree,
    fn_disconnect: FnVigemDisconnect,
    fn_target_free: FnVigemTargetFree,
    fn_target_remove: FnVigemTargetRemove,
    fn_target_x360_update: FnVigemTargetX360Update,
}

// SAFETY: `ViGEmClient` handles are guarded behind `Mutex<Option<Box<dyn GamepadBackend>>>`.
unsafe impl Send for OptionalViGemAdapter {}

impl OptionalViGemAdapter {
    /// Checks whether `ViGEmClient.dll` is installed on the system (returns `false` by default).
    #[must_use]
    pub fn is_vigem_installed() -> bool {
        if let Ok(m) = unsafe { LoadLibraryW(w!("ViGEmClient.dll")) } {
            unsafe {
                let _ = FreeLibrary(m);
            }
            true
        } else {
            false
        }
    }

    /// Creates and connects a virtual X360 target via `ViGEmClient.dll` when `opt_in == true`.
    pub fn try_enable(opt_in: bool) -> Result<Self, StreamError> {
        if !opt_in {
            return Err(StreamError::Input(
                "Optional ViGEmBus is disabled by default (enable opt_in_vigem in config)".into(),
            ));
        }
        let module = unsafe { LoadLibraryW(w!("ViGEmClient.dll")) }.map_err(|_| {
            StreamError::Input(
                "ViGEmClient.dll not found; Standard Mode uses Embedded XInput Shim".into(),
            )
        })?;

        macro_rules! load_sym {
            ($name:expr, $ty:ty) => {{
                let ptr = unsafe { GetProcAddress(module, $name) };
                match ptr {
                    Some(f) => unsafe { std::mem::transmute_copy::<_, $ty>(&f) },
                    None => {
                        unsafe {
                            let _ = FreeLibrary(module);
                        }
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
            unsafe {
                let _ = FreeLibrary(module);
            }
            return Err(StreamError::Input("vigem_alloc returned null".into()));
        }
        let conn_rc = unsafe { fn_connect(client) };
        if conn_rc != VIGEM_ERROR_NONE {
            unsafe {
                fn_free(client);
                let _ = FreeLibrary(module);
            }
            return Err(StreamError::Input(format!(
                "vigem_connect failed with 0x{conn_rc:08x}"
            )));
        }
        let target = unsafe { fn_target_alloc() };
        if target.is_null() {
            unsafe {
                fn_disconnect(client);
                fn_free(client);
                let _ = FreeLibrary(module);
            }
            return Err(StreamError::Input(
                "vigem_target_x360_alloc returned null".into(),
            ));
        }
        let add_rc = unsafe { fn_target_add(client, target) };
        if add_rc != VIGEM_ERROR_NONE {
            unsafe {
                fn_target_free(target);
                fn_disconnect(client);
                fn_free(client);
                let _ = FreeLibrary(module);
            }
            return Err(StreamError::Input(format!(
                "vigem_target_add failed with 0x{add_rc:08x}"
            )));
        }

        Ok(Self {
            module,
            client,
            target,
            fn_free,
            fn_disconnect,
            fn_target_free,
            fn_target_remove,
            fn_target_x360_update,
        })
    }
}

impl Drop for OptionalViGemAdapter {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.fn_target_remove)(self.client, self.target);
            (self.fn_target_free)(self.target);
            (self.fn_disconnect)(self.client);
            (self.fn_free)(self.client);
            let _ = FreeLibrary(self.module);
        }
    }
}

impl GamepadBackend for OptionalViGemAdapter {
    fn backend_name(&self) -> &'static str {
        "optional-vigem"
    }

    fn set_state(&mut self, state: &GamepadState) -> Result<(), StreamError> {
        let report = VigemXusbReport {
            w_buttons: state.buttons,
            b_left_trigger: state.left_trigger,
            b_right_trigger: state.right_trigger,
            s_thumb_lx: state.thumb_lx,
            s_thumb_ly: state.thumb_ly,
            s_thumb_rx: state.thumb_rx,
            s_thumb_ry: state.thumb_ry,
        };
        let rc = unsafe { (self.fn_target_x360_update)(self.client, self.target, report) };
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

    fn disconnect_slot(&mut self, _slot: u8) -> Result<(), StreamError> {
        self.set_state(&GamepadState::default())
    }
}
