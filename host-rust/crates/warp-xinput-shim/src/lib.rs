//! `warp-xinput-shim`: Zero-driver user-mode XInput proxy DLL (`xinput1_4.dll` / `xinput1_3.dll` / `xinput9_1_0.dll`).
//!
//! Compiled for both `x64` and `x86` and embedded into `warp-station.exe`.
//! Reads virtual gamepad state from Named Shared Memory (`Local\WarpStationPad_<slot>`),
//! forwards vibration motor values back to the host, and delegates unused slots/APIs
//! to `%SystemRoot%\System32\xinput*.dll` via absolute path lookup (never relative `LoadLibrary`).

#![allow(non_snake_case)]

pub mod abi;
pub mod shm;

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{BOOL, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetTickCount64};

use crate::abi::{
    BATTERY_LEVEL_FULL, BATTERY_TYPE_WIRED, ERROR_BAD_ARGUMENTS, ERROR_DEVICE_NOT_CONNECTED,
    ERROR_EMPTY, ERROR_SUCCESS, WinGuid, XINPUT_CAPS_FFB_SUPPORTED, XINPUT_DEVSUBTYPE_GAMEPAD,
    XINPUT_DEVTYPE_GAMEPAD, XINPUT_GAMEPAD_GUIDE, XinputBatteryInformation, XinputCapabilities,
    XinputGamepad, XinputKeystroke, XinputState, XinputVibration,
};
use crate::shm::{MAX_XINPUT_SLOTS, SharedPadClient};

type FnXInputEnable = unsafe extern "system" fn(enable: BOOL);
type FnXInputGetState =
    unsafe extern "system" fn(dw_user_index: u32, p_state: *mut XinputState) -> u32;
type FnXInputSetState =
    unsafe extern "system" fn(dw_user_index: u32, p_vibration: *mut XinputVibration) -> u32;
type FnXInputGetCapabilities = unsafe extern "system" fn(
    dw_user_index: u32,
    dw_flags: u32,
    p_capabilities: *mut XinputCapabilities,
) -> u32;
type FnXInputGetBatteryInfo = unsafe extern "system" fn(
    dw_user_index: u32,
    dev_type: u8,
    p_battery: *mut XinputBatteryInformation,
) -> u32;
type FnXInputGetKeystroke = unsafe extern "system" fn(
    dw_user_index: u32,
    dw_reserved: u32,
    p_keystroke: *mut XinputKeystroke,
) -> u32;
type FnXInputGetDSoundGuids = unsafe extern "system" fn(
    dw_user_index: u32,
    p_render_guid: *mut WinGuid,
    p_capture_guid: *mut WinGuid,
) -> u32;
type FnXInputGetAudioIds = unsafe extern "system" fn(
    dw_user_index: u32,
    p_render_id: *mut u16,
    p_render_count: *mut u32,
    p_capture_id: *mut u16,
    p_capture_count: *mut u32,
) -> u32;
type FnXInputWaitGuide =
    unsafe extern "system" fn(dw_user_index: u32, dw_flags: u32, p_un: *mut c_void) -> u32;
type FnXInputCancelGuide = unsafe extern "system" fn(dw_user_index: u32) -> u32;
type FnXInputPowerOff = unsafe extern "system" fn(dw_user_index: u32) -> u32;

struct RealXInput {
    enable: Option<FnXInputEnable>,
    get_state: Option<FnXInputGetState>,
    get_state_ex: Option<FnXInputGetState>,
    set_state: Option<FnXInputSetState>,
    get_capabilities: Option<FnXInputGetCapabilities>,
    get_battery_info: Option<FnXInputGetBatteryInfo>,
    get_keystroke: Option<FnXInputGetKeystroke>,
    get_dsound_guids: Option<FnXInputGetDSoundGuids>,
    get_audio_ids: Option<FnXInputGetAudioIds>,
    wait_guide: Option<FnXInputWaitGuide>,
    cancel_guide: Option<FnXInputCancelGuide>,
    power_off: Option<FnXInputPowerOff>,
}

// SAFETY: Function pointers loaded from immutable System32 DLL exports are thread-safe.
unsafe impl Send for RealXInput {}
unsafe impl Sync for RealXInput {}

const RECONNECT_COOLDOWN_MS: u64 = 300;

struct SlotEntry {
    client: Option<SharedPadClient>,
    last_open_ms: Option<u64>,
}

static REAL_XINPUT: OnceLock<RealXInput> = OnceLock::new();
static SHM_SLOTS: OnceLock<[Mutex<SlotEntry>; 4]> = OnceLock::new();

fn slots() -> &'static [Mutex<SlotEntry>; 4] {
    SHM_SLOTS.get_or_init(|| {
        std::array::from_fn(|_| {
            Mutex::new(SlotEntry {
                client: None,
                last_open_ms: None,
            })
        })
    })
}

fn with_slot<T>(user_index: u32, f: impl FnOnce(&SharedPadClient) -> Option<T>) -> Option<T> {
    if user_index >= MAX_XINPUT_SLOTS {
        return None;
    }
    let mut entry = slots()[user_index as usize].lock().ok()?;
    let needs_open = entry.client.as_ref().is_none_or(|c| !c.is_connected());
    if needs_open {
        // SAFETY: `GetTickCount64` is a lock-free monotonic millisecond clock.
        let now = unsafe { GetTickCount64() };
        let due = entry
            .last_open_ms
            .is_none_or(|last| now.wrapping_sub(last) >= RECONNECT_COOLDOWN_MS);
        if due {
            entry.last_open_ms = Some(now);
            if let Some(fresh) = SharedPadClient::open(user_index)
                && (entry.client.is_none() || fresh.is_connected())
            {
                entry.client = Some(fresh);
            }
        }
    }
    let client = entry.client.as_ref()?;
    if !client.is_connected() {
        return None;
    }
    f(client)
}

fn real_xinput() -> &'static RealXInput {
    REAL_XINPUT.get_or_init(load_system32_xinput)
}

fn load_system32_xinput() -> RealXInput {
    let mut sys_buf = [0u16; 260];
    // SAFETY: Queries Windows System32 directory (`C:\Windows\System32`) to prevent self-recursion.
    let len = unsafe { GetSystemDirectoryW(sys_buf.as_mut_ptr(), sys_buf.len() as u32) } as usize;
    let sys_dir = if len > 0 && len < sys_buf.len() {
        String::from_utf16_lossy(&sys_buf[..len])
    } else {
        r"C:\Windows\System32".to_string()
    };

    let mut module: HMODULE = std::ptr::null_mut();
    for dll in ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"] {
        let full = format!("{sys_dir}\\{dll}");
        let wide: Vec<u16> = full.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: Absolute path inside System32 guarantees we never reload our own shim DLL.
        let h = unsafe { LoadLibraryW(wide.as_ptr()) };
        if !h.is_null() {
            module = h;
            break;
        }
    }

    if module.is_null() {
        return RealXInput {
            enable: None,
            get_state: None,
            get_state_ex: None,
            set_state: None,
            get_capabilities: None,
            get_battery_info: None,
            get_keystroke: None,
            get_dsound_guids: None,
            get_audio_ids: None,
            wait_guide: None,
            cancel_guide: None,
            power_off: None,
        };
    }

    unsafe fn proc_by_name<F: Copy>(h: HMODULE, name: &[u8]) -> Option<F> {
        let p = unsafe { GetProcAddress(h, name.as_ptr()) }?;
        Some(unsafe { std::mem::transmute_copy(&p) })
    }

    unsafe fn proc_by_ordinal<F: Copy>(h: HMODULE, ord: usize) -> Option<F> {
        let p = unsafe { GetProcAddress(h, ord as *const u8) }?;
        Some(unsafe { std::mem::transmute_copy(&p) })
    }

    // SAFETY: `module` is a valid System32 XInput module handle.
    unsafe {
        RealXInput {
            enable: proc_by_name(module, b"XInputEnable\0"),
            get_state: proc_by_name(module, b"XInputGetState\0"),
            get_state_ex: proc_by_ordinal(module, 100),
            set_state: proc_by_name(module, b"XInputSetState\0"),
            get_capabilities: proc_by_name(module, b"XInputGetCapabilities\0"),
            get_battery_info: proc_by_name(module, b"XInputGetBatteryInformation\0"),
            get_keystroke: proc_by_name(module, b"XInputGetKeystroke\0"),
            get_dsound_guids: proc_by_name(module, b"XInputGetDSoundAudioDeviceGuids\0"),
            get_audio_ids: proc_by_name(module, b"XInputGetAudioDeviceIds\0"),
            wait_guide: proc_by_ordinal(module, 101),
            cancel_guide: proc_by_ordinal(module, 102),
            power_off: proc_by_ordinal(module, 103),
        }
    }
}

fn read_shm_state(dw_user_index: u32, include_guide: bool) -> Option<XinputState> {
    with_slot(dw_user_index, |client| {
        let (pkt_num, pad) = client.read_state()?;
        let mut gamepad: XinputGamepad = pad.into();
        if !include_guide {
            gamepad.w_buttons &= !XINPUT_GAMEPAD_GUIDE;
        }
        Some(XinputState {
            dw_packet_number: pkt_num,
            gamepad,
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn XInputEnable(enable: BOOL) {
    if let Some(f) = real_xinput().enable {
        // SAFETY: Forwarding call to System32 XInput DLL.
        unsafe { f(enable) };
    }
}

/// # Safety
/// `p_state` must be null or point to a valid writable `XinputState`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetState(dw_user_index: u32, p_state: *mut XinputState) -> u32 {
    if p_state.is_null() {
        return ERROR_BAD_ARGUMENTS; // ERROR_BAD_ARGUMENTS
    }
    if let Some(state) = read_shm_state(dw_user_index, false) {
        // SAFETY: Caller guarantees `p_state` is writable.
        unsafe { *p_state = state };
        return ERROR_SUCCESS;
    }
    if let Some(f) = real_xinput().get_state {
        // SAFETY: Delegating unconnected slot to System32 XInput.
        return unsafe { f(dw_user_index, p_state) };
    }
    ERROR_DEVICE_NOT_CONNECTED
}

/// # Safety
/// `p_state` must be null or point to a valid writable `XinputState`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetStateEx(
    dw_user_index: u32,
    p_state: *mut XinputState,
) -> u32 {
    if p_state.is_null() {
        return ERROR_BAD_ARGUMENTS;
    }
    if let Some(state) = read_shm_state(dw_user_index, true) {
        // SAFETY: Caller guarantees `p_state` is writable.
        unsafe { *p_state = state };
        return ERROR_SUCCESS;
    }
    if let Some(f) = real_xinput().get_state_ex.or(real_xinput().get_state) {
        // SAFETY: Delegating unconnected slot to System32 XInput ordinal 100.
        return unsafe { f(dw_user_index, p_state) };
    }
    ERROR_DEVICE_NOT_CONNECTED
}

/// # Safety
/// `p_vibration` must be null or point to a valid readable `XinputVibration`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputSetState(
    dw_user_index: u32,
    p_vibration: *mut XinputVibration,
) -> u32 {
    if p_vibration.is_null() {
        return ERROR_BAD_ARGUMENTS;
    }
    let handled = with_slot(dw_user_index, |client| {
        // SAFETY: Caller guarantees `p_vibration` is readable.
        let vib = unsafe { *p_vibration };
        client.write_rumble(vib.w_left_motor_speed, vib.w_right_motor_speed);
        Some(ERROR_SUCCESS)
    });
    if let Some(code) = handled {
        return code;
    }
    if let Some(f) = real_xinput().set_state {
        // SAFETY: Delegating unconnected slot to System32 XInput.
        return unsafe { f(dw_user_index, p_vibration) };
    }
    ERROR_DEVICE_NOT_CONNECTED
}

/// # Safety
/// `p_capabilities` must be null or point to a valid writable `XinputCapabilities`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetCapabilities(
    dw_user_index: u32,
    dw_flags: u32,
    p_capabilities: *mut XinputCapabilities,
) -> u32 {
    if p_capabilities.is_null() {
        return ERROR_BAD_ARGUMENTS;
    }
    if let Some(caps) = with_slot(dw_user_index, |_| {
        Some(XinputCapabilities {
            ty: XINPUT_DEVTYPE_GAMEPAD,
            sub_type: XINPUT_DEVSUBTYPE_GAMEPAD,
            flags: XINPUT_CAPS_FFB_SUPPORTED,
            gamepad: XinputGamepad {
                w_buttons: 0xFFFF,
                b_left_trigger: 0xFF,
                b_right_trigger: 0xFF,
                s_thumb_lx: i16::MAX,
                s_thumb_ly: i16::MAX,
                s_thumb_rx: i16::MAX,
                s_thumb_ry: i16::MAX,
            },
            vibration: XinputVibration {
                w_left_motor_speed: u16::MAX,
                w_right_motor_speed: u16::MAX,
            },
        })
    }) {
        // SAFETY: Caller guarantees `p_capabilities` is writable.
        unsafe { *p_capabilities = caps };
        return ERROR_SUCCESS;
    }
    if let Some(f) = real_xinput().get_capabilities {
        // SAFETY: Delegating unconnected slot to System32 XInput.
        return unsafe { f(dw_user_index, dw_flags, p_capabilities) };
    }
    ERROR_DEVICE_NOT_CONNECTED
}

/// # Safety
/// `p_battery` must be null or point to a valid writable `XinputBatteryInformation`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetBatteryInformation(
    dw_user_index: u32,
    dev_type: u8,
    p_battery: *mut XinputBatteryInformation,
) -> u32 {
    if p_battery.is_null() {
        return ERROR_BAD_ARGUMENTS;
    }
    if let Some(batt) = with_slot(dw_user_index, |_| {
        Some(XinputBatteryInformation {
            battery_type: BATTERY_TYPE_WIRED,
            battery_level: BATTERY_LEVEL_FULL,
        })
    }) {
        // SAFETY: Caller guarantees `p_battery` is writable.
        unsafe { *p_battery = batt };
        return ERROR_SUCCESS;
    }
    if let Some(f) = real_xinput().get_battery_info {
        // SAFETY: Delegating unconnected slot to System32 XInput.
        return unsafe { f(dw_user_index, dev_type, p_battery) };
    }
    ERROR_DEVICE_NOT_CONNECTED
}

/// # Safety
/// `p_keystroke` must be null or point to a valid writable `XinputKeystroke`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetKeystroke(
    dw_user_index: u32,
    dw_reserved: u32,
    p_keystroke: *mut XinputKeystroke,
) -> u32 {
    if p_keystroke.is_null() {
        return ERROR_BAD_ARGUMENTS;
    }
    if with_slot(dw_user_index, |_| Some(())).is_some() {
        return ERROR_EMPTY;
    }
    if let Some(f) = real_xinput().get_keystroke {
        // SAFETY: Delegating unconnected slot to System32 XInput.
        return unsafe { f(dw_user_index, dw_reserved, p_keystroke) };
    }
    ERROR_DEVICE_NOT_CONNECTED
}

/// # Safety
/// Pointer parameters are forwarded directly to System32 XInput and must satisfy Windows ABI invariants.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetDSoundAudioDeviceGuids(
    dw_user_index: u32,
    p_render_guid: *mut WinGuid,
    p_capture_guid: *mut WinGuid,
) -> u32 {
    if let Some(f) = real_xinput().get_dsound_guids {
        // SAFETY: Delegating to System32 XInput.
        return unsafe { f(dw_user_index, p_render_guid, p_capture_guid) };
    }
    ERROR_DEVICE_NOT_CONNECTED
}

/// # Safety
/// Pointer parameters are forwarded directly to System32 XInput and must satisfy Windows ABI invariants.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetAudioDeviceIds(
    dw_user_index: u32,
    p_render_id: *mut u16,
    p_render_count: *mut u32,
    p_capture_id: *mut u16,
    p_capture_count: *mut u32,
) -> u32 {
    if let Some(f) = real_xinput().get_audio_ids {
        // SAFETY: Delegating to System32 XInput.
        return unsafe {
            f(
                dw_user_index,
                p_render_id,
                p_render_count,
                p_capture_id,
                p_capture_count,
            )
        };
    }
    ERROR_DEVICE_NOT_CONNECTED
}

/// # Safety
/// `p_un` is forwarded to System32 XInput hidden ordinal 101.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputWaitForGuideButton(
    dw_user_index: u32,
    dw_flags: u32,
    p_un: *mut c_void,
) -> u32 {
    if let Some(f) = real_xinput().wait_guide {
        // SAFETY: Delegating hidden ordinal 101 to System32 XInput.
        return unsafe { f(dw_user_index, dw_flags, p_un) };
    }
    ERROR_DEVICE_NOT_CONNECTED
}

#[unsafe(no_mangle)]
pub extern "system" fn XInputCancelGuideButtonWait(dw_user_index: u32) -> u32 {
    if let Some(f) = real_xinput().cancel_guide {
        // SAFETY: Delegating hidden ordinal 102 to System32 XInput.
        return unsafe { f(dw_user_index) };
    }
    ERROR_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "system" fn XInputPowerOffController(dw_user_index: u32) -> u32 {
    if let Some(f) = real_xinput().power_off {
        // SAFETY: Delegating hidden ordinal 103 to System32 XInput.
        return unsafe { f(dw_user_index) };
    }
    ERROR_SUCCESS
}
