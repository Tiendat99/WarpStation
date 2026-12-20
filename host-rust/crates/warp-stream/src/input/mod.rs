//! Host input pipeline: Embedded XInput Shim, Win32 `SendInput` KB/M/Gyro, and optional ViGEmBus.

pub mod gamepad;
pub mod sendinput;
pub mod shim_backend;
pub mod vigem_optional;

pub use gamepad::{GamepadBackend, GamepadRumble};
pub use sendinput::{
    GamepadToKbMouseMapper, HostCursorSnapshot, SendInputInjector, query_host_cursor_snapshot,
};
pub use shim_backend::{EmbeddedShimImages, EmbeddedXInputShimBackend};
pub use vigem_optional::OptionalViGemAdapter;
