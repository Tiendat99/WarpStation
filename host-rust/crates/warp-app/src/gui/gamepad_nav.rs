//! Edge-triggered XInput gamepad navigation for Steam Big Screen Mode inside PC GPUI.
//! Dynamically loads `xinput1_4.dll` / `xinput9_1_0.dll` to avoid symbol collision with `warp-xinput-shim`.

/// Normalized console navigation inputs shared between Keyboard and XInput Gamepad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleNavEvent {
    Up,
    Down,
    Left,
    Right,
    ConfirmA,
    BackB,
    DetailsX,
    QuickActionY,
    PrevTabLb,
    NextTabRb,
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Clone, Copy)]
struct RawXInputGamepad {
    w_buttons: u16,
    b_left_trigger: u8,
    b_right_trigger: u8,
    s_thumb_lx: i16,
    s_thumb_ly: i16,
    s_thumb_rx: i16,
    s_thumb_ry: i16,
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Clone, Copy)]
struct RawXInputState {
    dw_packet_number: u32,
    gamepad: RawXInputGamepad,
}

#[cfg(target_os = "windows")]
type FnXInputGetState = unsafe extern "system" fn(u32, *mut RawXInputState) -> u32;

/// Polls XInput slot 0..3 when the GPUI window is visible and focused (idle when streaming).
pub struct GamepadNavPoller {
    prev_buttons: [u16; 4],
    prev_stick_dir: [(i8, i8); 4],
    #[cfg(target_os = "windows")]
    fn_get_state: Option<FnXInputGetState>,
}

impl Default for GamepadNavPoller {
    fn default() -> Self {
        Self::new()
    }
}

impl GamepadNavPoller {
    #[must_use]
    pub fn new() -> Self {
        #[cfg(target_os = "windows")]
        let fn_get_state = load_xinput_get_state();
        Self {
            prev_buttons: [0; 4],
            prev_stick_dir: [(0, 0); 4],
            #[cfg(target_os = "windows")]
            fn_get_state,
        }
    }

    /// Clears latched button/stick state when the console window loses focus.
    pub fn reset(&mut self) {
        self.prev_buttons = [0; 4];
        self.prev_stick_dir = [(0, 0); 4];
    }

    #[must_use]
    pub fn poll(&mut self) -> Vec<ConsoleNavEvent> {
        let mut out = Vec::new();
        #[cfg(target_os = "windows")]
        if let Some(get_state) = self.fn_get_state {
            const BTN_DPAD_UP: u16 = 0x0001;
            const BTN_DPAD_DOWN: u16 = 0x0002;
            const BTN_DPAD_LEFT: u16 = 0x0004;
            const BTN_DPAD_RIGHT: u16 = 0x0008;
            const BTN_LB: u16 = 0x0100;
            const BTN_RB: u16 = 0x0200;
            const BTN_A: u16 = 0x1000;
            const BTN_B: u16 = 0x2000;
            const BTN_X: u16 = 0x4000;
            const BTN_Y: u16 = 0x8000;

            for slot in 0u32..4 {
                // SAFETY: `RawXInputState` is POD and zero-initialized before passing to `XInputGetState`.
                let mut state: RawXInputState = unsafe { std::mem::zeroed() };
                // SAFETY: `get_state` was resolved from `xinput1_4.dll` / `xinput9_1_0.dll`.
                let res = unsafe { get_state(slot, &mut state) };
                if res != 0 {
                    self.prev_buttons[slot as usize] = 0;
                    self.prev_stick_dir[slot as usize] = (0, 0);
                    continue;
                }

                let btn = state.gamepad.w_buttons;
                let prev = self.prev_buttons[slot as usize];
                let rising = btn & !prev;
                self.prev_buttons[slot as usize] = btn;

                let checks: &[(u16, ConsoleNavEvent)] = &[
                    (BTN_DPAD_UP, ConsoleNavEvent::Up),
                    (BTN_DPAD_DOWN, ConsoleNavEvent::Down),
                    (BTN_DPAD_LEFT, ConsoleNavEvent::Left),
                    (BTN_DPAD_RIGHT, ConsoleNavEvent::Right),
                    (BTN_A, ConsoleNavEvent::ConfirmA),
                    (BTN_B, ConsoleNavEvent::BackB),
                    (BTN_X, ConsoleNavEvent::DetailsX),
                    (BTN_Y, ConsoleNavEvent::QuickActionY),
                    (BTN_LB, ConsoleNavEvent::PrevTabLb),
                    (BTN_RB, ConsoleNavEvent::NextTabRb),
                ];
                for &(mask, ev) in checks {
                    if rising & mask != 0 {
                        out.push(ev);
                    }
                }

                let sx = if state.gamepad.s_thumb_lx > 16_000 {
                    1
                } else if state.gamepad.s_thumb_lx < -16_000 {
                    -1
                } else {
                    0
                };
                let sy = if state.gamepad.s_thumb_ly > 16_000 {
                    1
                } else if state.gamepad.s_thumb_ly < -16_000 {
                    -1
                } else {
                    0
                };
                let (px, py) = self.prev_stick_dir[slot as usize];
                if sx != 0 && sx != px {
                    out.push(if sx > 0 {
                        ConsoleNavEvent::Right
                    } else {
                        ConsoleNavEvent::Left
                    });
                }
                if sy != 0 && sy != py {
                    out.push(if sy > 0 {
                        ConsoleNavEvent::Up
                    } else {
                        ConsoleNavEvent::Down
                    });
                }
                self.prev_stick_dir[slot as usize] = (sx, sy);
            }
        }
        out
    }
}

#[cfg(target_os = "windows")]
fn load_xinput_get_state() -> Option<FnXInputGetState> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    for dll in ["xinput1_4.dll", "xinput9_1_0.dll"] {
        let wide: Vec<u16> = dll.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: Null-terminated UTF-16 DLL name.
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if !module.is_null() {
            // SAFETY: Null-terminated ASCII export name.
            if let Some(proc) = unsafe { GetProcAddress(module, c"XInputGetState".as_ptr().cast()) }
            {
                // SAFETY: `XInputGetState` has exact signature `extern "system" fn(u32, *mut RawXInputState) -> u32`.
                return Some(unsafe { std::mem::transmute_copy(&proc) });
            }
        }
    }
    None
}
