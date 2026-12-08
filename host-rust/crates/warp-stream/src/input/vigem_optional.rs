//! Optional `ViGEmBus` backend (`OFF` by default; `PLAN.md §4.6`).
//!
//! `Standard Mode` requires ZERO external driver installation (`EmbeddedXInputShim` + `SendInput`).
//! Users with Anti-Cheat / UWP titles can explicitly opt in to a system-installed `ViGEmBus`.

use warp_proto::input::GamepadState;
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::core::w;

use crate::StreamError;
use crate::input::gamepad::{GamepadBackend, GamepadRumble};

/// Optional opt-in adapter probing for a user-installed `ViGEmClient.dll` runtime.
#[derive(Debug, Default)]
pub struct OptionalViGemAdapter {
    enabled: bool,
}

impl OptionalViGemAdapter {
    /// Checks whether `ViGEmClient.dll` is installed on the system (returns `false` by default).
    #[must_use]
    pub fn is_vigem_installed() -> bool {
        unsafe { LoadLibraryW(w!("ViGEmClient.dll")).is_ok() }
    }

    /// Creates an optional adapter only if `opt_in == true` and `ViGEmClient.dll` exists.
    pub fn try_enable(opt_in: bool) -> Result<Self, StreamError> {
        if !opt_in {
            return Err(StreamError::Input(
                "Optional ViGEmBus is disabled by default (enable opt_in_vigem in config)".into(),
            ));
        }
        if !Self::is_vigem_installed() {
            return Err(StreamError::Input(
                "ViGEmClient.dll not found; Standard Mode uses Embedded XInput Shim".into(),
            ));
        }
        Ok(Self { enabled: true })
    }
}

impl GamepadBackend for OptionalViGemAdapter {
    fn backend_name(&self) -> &'static str {
        "optional-vigem"
    }

    fn set_state(&mut self, _state: &GamepadState) -> Result<(), StreamError> {
        if !self.enabled {
            return Err(StreamError::Input("ViGEm adapter not enabled".into()));
        }
        Ok(())
    }

    fn poll_rumble(&mut self) -> Vec<GamepadRumble> {
        Vec::new()
    }

    fn disconnect_slot(&mut self, _slot: u8) -> Result<(), StreamError> {
        Ok(())
    }
}
