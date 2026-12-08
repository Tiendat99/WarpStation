//! Low-latency Windows `SendInput` keyboard/mouse/gyro injector & cursor state tracker (`PLAN.md §4.6`).

use warp_proto::input::InputEventKind;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL,
    MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, GetClipCursor, GetCursorInfo,
};

use crate::StreamError;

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
        let clipped = GetClipCursor(&mut clip).is_ok()
            && (clip.right - clip.left) > 0
            && (clip.bottom - clip.top) > 0
            && (clip.right - clip.left) < 16_384;

        Some(HostCursorSnapshot {
            visible: (info.flags.0 & CURSOR_SHOWING.0) != 0,
            x: info.ptScreenPos.x,
            y: info.ptScreenPos.y,
            clipped,
        })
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
}
