//! Gamepad backend abstraction shared by Embedded XInput Shim, SendInput fallback, and optional ViGEm.

use warp_proto::input::GamepadState;

use crate::StreamError;

/// Haptic rumble motor command (`0..=65535`) emitted by a running game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GamepadRumble {
    pub slot: u8,
    pub left_motor: u16,
    pub right_motor: u16,
}

/// Abstract virtual controller sink driven by client `GamepadState` packets (`docs/PLAN.md §4.6`).
pub trait GamepadBackend: Send {
    /// Human-readable backend identifier.
    fn backend_name(&self) -> &'static str;

    /// Pushes updated analog sticks, triggers, and button state for `state.controller_index`.
    fn set_state(&mut self, state: &GamepadState) -> Result<(), StreamError>;

    /// Polls any pending rumble commands produced by the game (`Host -> Client`).
    fn poll_rumble(&mut self) -> Vec<GamepadRumble>;

    /// Marks a controller slot disconnected.
    fn disconnect_slot(&mut self, slot: u8) -> Result<(), StreamError>;
}
