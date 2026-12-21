//! XInput C ABI types and ordinal definitions (including hidden ordinals 100-103).

/// Standard XInput success code.
pub const ERROR_SUCCESS: u32 = 0;
/// Returned when a caller passes an invalid or null output pointer (`ERROR_BAD_ARGUMENTS`).
pub const ERROR_BAD_ARGUMENTS: u32 = 160;
/// Standard XInput disconnected controller code (`ERROR_DEVICE_NOT_CONNECTED`).
pub const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;
/// Returned when an optional query buffer is uninitialized.
pub const ERROR_EMPTY: u32 = 4306;

/// Guide button bitmask returned by hidden ordinal `@100` (`XInputGetStateEx`).
pub const XINPUT_GAMEPAD_GUIDE: u16 = 0x0400;

pub const XINPUT_DEVTYPE_GAMEPAD: u8 = 0x01;
pub const XINPUT_DEVSUBTYPE_GAMEPAD: u8 = 0x01;
pub const XINPUT_CAPS_FFB_SUPPORTED: u16 = 0x0001;
pub const BATTERY_TYPE_WIRED: u8 = 0x01;
pub const BATTERY_LEVEL_FULL: u8 = 0x03;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XinputGamepad {
    pub w_buttons: u16,
    pub b_left_trigger: u8,
    pub b_right_trigger: u8,
    pub s_thumb_lx: i16,
    pub s_thumb_ly: i16,
    pub s_thumb_rx: i16,
    pub s_thumb_ry: i16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XinputState {
    pub dw_packet_number: u32,
    pub gamepad: XinputGamepad,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XinputVibration {
    pub w_left_motor_speed: u16,
    pub w_right_motor_speed: u16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XinputCapabilities {
    pub ty: u8,
    pub sub_type: u8,
    pub flags: u16,
    pub gamepad: XinputGamepad,
    pub vibration: XinputVibration,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XinputBatteryInformation {
    pub battery_type: u8,
    pub battery_level: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XinputKeystroke {
    pub virtual_key: u16,
    pub unicode: u16,
    pub flags: u16,
    pub user_index: u8,
    pub hid_code: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WinGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}
