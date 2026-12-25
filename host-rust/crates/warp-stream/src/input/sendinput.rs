//! Low-latency Windows `SendInput` keyboard/mouse/gyro injector & cursor state tracker (`docs/PLAN.md §4.6`).

use std::time::Instant;

use warp_proto::input::{GamepadState, InputEventKind, xinput_buttons};
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL,
    MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, GetClipCursor, GetCursorInfo, GetSystemMetrics, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::StreamError;
use crate::input::gamepad::{GamepadBackend, GamepadRumble};

/// Host OS cursor state snapshot pushed only on change when client cursor rendering is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostCursorSnapshot {
    pub visible: bool,
    pub x: i32,
    pub y: i32,
    pub clipped: bool,
}

/// Injects hardware scan-code keyboard events, relative/absolute mouse events, and gyro-to-mouse mickeys.
#[derive(Debug)]
pub struct SendInputInjector {
    gyro_yaw_remainder: f32,
    gyro_pitch_remainder: f32,
    /// Pixels per degree at default sensitivity (`~12.0 px/deg`).
    pub gyro_px_per_deg: f32,
}

impl Default for SendInputInjector {
    fn default() -> Self {
        Self {
            gyro_yaw_remainder: 0.0,
            gyro_pitch_remainder: 0.0,
            gyro_px_per_deg: 12.0,
        }
    }
}

impl SendInputInjector {
    /// Injects a single KB/M/Gyro `InputEventKind` via Win32 `SendInput`.
    pub fn inject(&mut self, event: &InputEventKind) -> Result<(), StreamError> {
        let input = match *event {
            InputEventKind::Gamepad(_) => return Ok(()),
            InputEventKind::MouseMove {
                dx,
                dy,
                abs_x,
                abs_y,
                is_absolute,
            } => {
                if is_absolute {
                    // Omit `MOUSEEVENTF_VIRTUALDESK` so normalized 0..65535 maps accurately to the
                    // streamed primary / isolated FOCUS virtual display instead of spanning extra monitors.
                    mouse_input(
                        abs_x as i32,
                        abs_y as i32,
                        0,
                        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
                    )
                } else {
                    mouse_input(dx as i32, dy as i32, 0, MOUSEEVENTF_MOVE)
                }
            }
            InputEventKind::MouseButton { button, pressed } => {
                let (flags, data) = match (button, pressed) {
                    (0 | 1, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                    (0 | 1, false) => (MOUSEEVENTF_LEFTUP, 0),
                    (2, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                    (2, false) => (MOUSEEVENTF_RIGHTUP, 0),
                    (3, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                    (3, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                    (4, true) => (MOUSEEVENTF_XDOWN, 1),
                    (4, false) => (MOUSEEVENTF_XUP, 1),
                    (5, true) => (MOUSEEVENTF_XDOWN, 2),
                    (5, false) => (MOUSEEVENTF_XUP, 2),
                    _ => return Ok(()),
                };
                mouse_input(0, 0, data, flags)
            }
            InputEventKind::MouseWheel { delta_x, delta_y } => {
                if delta_y != 0 {
                    dispatch_inputs(&[mouse_input(0, 0, delta_y as i32, MOUSEEVENTF_WHEEL)])?;
                }
                if delta_x != 0 {
                    dispatch_inputs(&[mouse_input(0, 0, delta_x as i32, MOUSEEVENTF_HWHEEL)])?;
                }
                return Ok(());
            }
            InputEventKind::KeyboardKey {
                scan_code,
                extended,
                pressed,
            } => {
                let mut flags = KEYEVENTF_SCANCODE;
                if extended {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                if !pressed {
                    flags |= KEYEVENTF_KEYUP;
                }
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: Default::default(),
                            wScan: scan_code,
                            dwFlags: flags,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                }
            }
            InputEventKind::GyroAim {
                delta_yaw_mdeg,
                delta_pitch_mdeg,
                ads_active,
            } => {
                let scale = if ads_active { 1.0_f32 } else { 0.85_f32 } * self.gyro_px_per_deg;
                self.gyro_yaw_remainder += ((delta_yaw_mdeg as f32) / 1000.0) * scale;
                self.gyro_pitch_remainder += ((delta_pitch_mdeg as f32) / 1000.0) * scale;
                let dx = self.gyro_yaw_remainder.trunc() as i32;
                let dy = self.gyro_pitch_remainder.trunc() as i32;
                self.gyro_yaw_remainder -= dx as f32;
                self.gyro_pitch_remainder -= dy as f32;
                if dx == 0 && dy == 0 {
                    return Ok(());
                }
                mouse_input(dx, dy, 0, MOUSEEVENTF_MOVE)
            }
        };

        dispatch_inputs(&[input])
    }
}

fn mouse_input(
    dx: i32,
    dy: i32,
    mouse_data: i32,
    dw_flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: mouse_data as u32,
                dwFlags: dw_flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn dispatch_inputs(inputs: &[INPUT]) -> Result<(), StreamError> {
    if inputs.is_empty() {
        return Ok(());
    }
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent == 0 {
        // Note: On Windows desktop lock / UAC / headless session, `SendInput` returns 0 (UIPI/access).
        let err = std::io::Error::last_os_error();
        return Err(StreamError::Input(format!(
            "SendInput dispatched 0 events: {err}"
        )));
    }
    Ok(())
}

/// Queries live Windows cursor visibility, screen position, and `ClipCursor` confinement status.
#[must_use]
pub fn query_host_cursor_snapshot() -> Option<HostCursorSnapshot> {
    unsafe {
        let mut info = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        GetCursorInfo(&mut info).ok()?;

        let mut clip = RECT::default();
        let vs_left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vs_top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vs_right = vs_left + GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vs_bottom = vs_top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
        let clipped = GetClipCursor(&mut clip).is_ok()
            && (clip.right - clip.left) > 0
            && (clip.bottom - clip.top) > 0
            && (clip.left > vs_left
                || clip.top > vs_top
                || clip.right < vs_right
                || clip.bottom < vs_bottom);

        Some(HostCursorSnapshot {
            visible: (info.flags.0 & CURSOR_SHOWING.0) != 0,
            x: info.ptScreenPos.x,
            y: info.ptScreenPos.y,
            clipped,
        })
    }
}

/// Zero-driver `GamepadBackend` translating Android `GamepadState` into `SendInput` WASD + Mouse
/// for keyboard-only PC games and Steam Big Picture navigation (`docs/PLAN.md §4.2`).
#[derive(Debug, Default)]
pub struct GamepadToKbMouseMapper {
    injector: SendInputInjector,
    held_keys: [bool; 12],
    held_lmb: bool,
    held_rmb: bool,
    rx_rem: [f32; 4],
    ry_rem: [f32; 4],
    last_look_instant: [Option<Instant>; 4],
}

impl GamepadToKbMouseMapper {
    const KEY_MAP: [(u16, bool); 12] = [
        (0x11, false),
        (0x1F, false),
        (0x1E, false),
        (0x20, false),
        (0x39, false),
        (0x01, false),
        (0x13, false),
        (0x12, false),
        (0x2A, false),
        (0x1D, false),
        (0x0F, false),
        (0x1C, false),
    ];

    /// Computes edge-triggered keyboard/mouse `InputEventKind` transitions without dispatching.
    pub fn compute_delta_events(&mut self, state: &GamepadState) -> Vec<InputEventKind> {
        let mut out = Vec::new();
        let desired_keys = [
            state.thumb_ly > 11_000 || (state.buttons & xinput_buttons::DPAD_UP) != 0,
            state.thumb_ly < -11_000 || (state.buttons & xinput_buttons::DPAD_DOWN) != 0,
            state.thumb_lx < -11_000 || (state.buttons & xinput_buttons::DPAD_LEFT) != 0,
            state.thumb_lx > 11_000 || (state.buttons & xinput_buttons::DPAD_RIGHT) != 0,
            (state.buttons & xinput_buttons::A) != 0,
            (state.buttons & (xinput_buttons::B | xinput_buttons::START)) != 0,
            (state.buttons & xinput_buttons::X) != 0,
            (state.buttons & xinput_buttons::Y) != 0,
            (state.buttons & xinput_buttons::LEFT_SHOULDER) != 0,
            (state.buttons & xinput_buttons::RIGHT_SHOULDER) != 0,
            (state.buttons & xinput_buttons::BACK) != 0,
            (state.buttons & xinput_buttons::RIGHT_THUMB) != 0,
        ];

        for (idx, &want) in desired_keys.iter().enumerate() {
            if self.held_keys[idx] != want {
                self.held_keys[idx] = want;
                let (scan_code, extended) = Self::KEY_MAP[idx];
                out.push(InputEventKind::KeyboardKey {
                    scan_code,
                    extended,
                    pressed: want,
                });
            }
        }

        let want_lmb = state.right_trigger >= 96;
        if self.held_lmb != want_lmb {
            self.held_lmb = want_lmb;
            out.push(InputEventKind::MouseButton {
                button: 1,
                pressed: want_lmb,
            });
        }
        let want_rmb = state.left_trigger >= 96;
        if self.held_rmb != want_rmb {
            self.held_rmb = want_rmb;
            out.push(InputEventKind::MouseButton {
                button: 2,
                pressed: want_rmb,
            });
        }

        let slot = (state.controller_index as usize).min(3);
        let now = Instant::now();
        let dt_scale = self.last_look_instant[slot]
            .replace(now)
            .map_or(1.0_f32, |prev| {
                let dt_s = now.duration_since(prev).as_secs_f32().clamp(0.001, 0.1);
                dt_s / (1.0 / 60.0)
            });

        let rx = if state.thumb_rx.abs() > 4_000 {
            f32::from(state.thumb_rx) / 32767.0 * 14.0 * dt_scale
        } else {
            0.0
        };
        let ry = if state.thumb_ry.abs() > 4_000 {
            -f32::from(state.thumb_ry) / 32767.0 * 14.0 * dt_scale
        } else {
            0.0
        };
        self.rx_rem[slot] += rx;
        self.ry_rem[slot] += ry;
        let dx = self.rx_rem[slot].trunc() as i16;
        let dy = self.ry_rem[slot].trunc() as i16;
        self.rx_rem[slot] -= f32::from(dx);
        self.ry_rem[slot] -= f32::from(dy);
        if dx != 0 || dy != 0 {
            out.push(InputEventKind::MouseMove {
                dx,
                dy,
                abs_x: 0,
                abs_y: 0,
                is_absolute: false,
            });
        }
        out
    }
}

impl GamepadBackend for GamepadToKbMouseMapper {
    fn backend_name(&self) -> &'static str {
        "sendinput-kbm-mapper"
    }

    fn set_state(&mut self, state: &GamepadState) -> Result<(), StreamError> {
        let mut first_err: Option<StreamError> = None;
        for ev in self.compute_delta_events(state) {
            if let Err(err) = self.injector.inject(&ev) {
                eprintln!("warp-stream: SendInput error (possible UIPI block): {err}");
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
        if let Some(err) = first_err {
            return Err(err);
        }
        Ok(())
    }

    fn poll_rumble(&mut self) -> Vec<GamepadRumble> {
        Vec::new()
    }

    fn disconnect_slot(&mut self, _slot: u8) -> Result<(), StreamError> {
        let zero = GamepadState::default();
        self.set_state(&zero)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gyro_accumulator_preserves_fractional_mickeys() {
        let mut inj = SendInputInjector::default();
        // 50 mdeg = 0.05 deg * 12 = 0.6 px * 0.85 = 0.51 px -> 0 on first call, 1 on second.
        let ev = InputEventKind::GyroAim {
            delta_yaw_mdeg: 50,
            delta_pitch_mdeg: 0,
            ads_active: false,
        };
        let _ = inj.inject(&ev);
        assert!(inj.gyro_yaw_remainder > 0.4 && inj.gyro_yaw_remainder < 0.6);
    }

    #[test]
    fn query_cursor_returns_valid_struct_or_none_headlessly() {
        let _ = query_host_cursor_snapshot();
    }

    #[test]
    fn gamepad_to_kbm_mapper_tracks_state_transitions_and_deadzone() {
        let mut mapper = GamepadToKbMouseMapper::default();
        let gp = GamepadState {
            controller_index: 0,
            buttons: xinput_buttons::A,
            left_trigger: 0,
            right_trigger: 200,
            thumb_lx: 0,
            thumb_ly: 28_000,
            thumb_rx: 18_000,
            thumb_ry: 0,
        };
        let events = mapper.compute_delta_events(&gp);
        assert!(events.iter().any(|e| matches!(
            e,
            InputEventKind::KeyboardKey {
                scan_code: 0x11,
                pressed: true,
                ..
            }
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            InputEventKind::MouseButton {
                button: 1,
                pressed: true
            }
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            InputEventKind::MouseMove { dx, .. } if *dx > 0
        )));
    }
}
