//! Zero-driver Embedded XInput Shim backend (`PLAN.md §4.6`, §7):
//! deploys matching `x64`/`x86` `xinput*.dll` via Write-Ahead `active_shims.json` + Shared Memory IPC.

use std::path::{Path, PathBuf};

use warp_proto::input::GamepadState;
use warp_win::pe::{CompatibilityClass, PeArch, XInputDllTarget, inspect_pe_executable};
use warp_win::watchdog::{ActiveShimEntry, cleanup_shims, record_active_shim};
use warp_win::{atomic_write_bytes, sha256_hex};
use warp_xinput_shim::shm::{MAX_XINPUT_SLOTS, SharedPadHost, SharedPadInput};

use crate::StreamError;
use crate::input::gamepad::{GamepadBackend, GamepadRumble};

/// Embedded `warp_xinput_shim.dll` payloads (`x64` and `x86`) compiled into `warp-app`.
#[derive(Debug, Clone, Copy)]
pub struct EmbeddedShimImages<'a> {
    pub x64_dll: &'a [u8],
    pub x86_dll: &'a [u8],
}

/// Manages local `Local\WarpStationPad_<slot>` shared memory and optional write-ahead DLL placement.
pub struct EmbeddedXInputShimBackend {
    slots: [Option<SharedPadHost>; MAX_XINPUT_SLOTS as usize],
    journal_path: Option<PathBuf>,
    deployed_shims: bool,
    compatibility: CompatibilityClass,
}

impl EmbeddedXInputShimBackend {
    /// Creates an IPC-only Shared Memory backend (`Local\WarpStationPad_0..3`) without touching disk.
    pub fn new_ipc_only() -> Result<Self, StreamError> {
        let mut slots: [Option<SharedPadHost>; MAX_XINPUT_SLOTS as usize] =
            [None, None, None, None];
        slots[0] = Some(
            SharedPadHost::create(0)
                .map_err(|e| StreamError::Input(format!("SharedPadHost(0): {e}")))?,
        );
        Ok(Self {
            slots,
            journal_path: None,
            deployed_shims: false,
            compatibility: CompatibilityClass::ZeroDriverXInputReady,
        })
    }

    /// Inspects `game_exe`, logs Write-Ahead `active_shims.json`, deploys matching `x64`/`x86` shim(s),
    /// and opens Shared Memory slot `0`.
    pub fn deploy_for_game(
        game_exe: &Path,
        journal_path: &Path,
        images: EmbeddedShimImages<'_>,
    ) -> Result<Self, StreamError> {
        let info = inspect_pe_executable(game_exe)?;
        if info.compatibility == CompatibilityClass::AntiCheatOrUwpWarning {
            return Err(StreamError::Input(format!(
                "refusing XInput DLL placement on AntiCheat/UWP target {}",
                game_exe.display()
            )));
        }

        let dll_bytes = match info.arch {
            PeArch::X64 => images.x64_dll,
            PeArch::X86 => images.x86_dll,
        };
        if dll_bytes.is_empty() {
            return Err(StreamError::Input(
                "embedded warp_xinput_shim.dll is empty".into(),
            ));
        }

        let exe_dir = game_exe
            .parent()
            .ok_or_else(|| StreamError::Input("game_exe has no parent directory".into()))?;
        let targets = if info.xinput_target == XInputDllTarget::None {
            vec![XInputDllTarget::XInput1_3, XInputDllTarget::XInput1_4]
        } else {
            vec![info.xinput_target]
        };

        let expected_sha = sha256_hex(dll_bytes);

        for target in targets {
            let Some(dll_name) = xinput_target_filename(target) else {
                continue;
            };
            let dest = exe_dir.join(dll_name);
            let mut backup_path: Option<PathBuf> = None;
            let mut original_sha256: Option<String> = None;

            if dest.exists() {
                let existing = std::fs::read(&dest)?;
                let existing_sha = sha256_hex(&existing);
                if existing_sha != expected_sha {
                    let bak = exe_dir.join(format!("{dll_name}.warp.bak"));
                    if !bak.exists() {
                        std::fs::rename(&dest, &bak)?;
                    }
                    backup_path = Some(bak);
                    original_sha256 = Some(existing_sha);
                }
            }

            // Write-ahead journal BEFORE writing shim binary to disk.
            record_active_shim(
                journal_path,
                ActiveShimEntry {
                    target_dll_path: dest.clone(),
                    shim_sha256: expected_sha.clone(),
                    backup_original_path: backup_path,
                    original_sha256,
                    game_pid: std::process::id(),
                },
            )?;
            atomic_write_bytes(&dest, dll_bytes)?;
        }

        let mut backend = Self::new_ipc_only()?;
        backend.journal_path = Some(journal_path.to_path_buf());
        backend.deployed_shims = true;
        backend.compatibility = info.compatibility;
        Ok(backend)
    }

    /// Returns detected game compatibility class.
    #[must_use]
    pub const fn compatibility(&self) -> CompatibilityClass {
        self.compatibility
    }

    fn ensure_slot(&mut self, slot: usize) -> Result<&mut SharedPadHost, StreamError> {
        if slot >= MAX_XINPUT_SLOTS as usize {
            return Err(StreamError::Input(format!("invalid XInput slot {slot}")));
        }
        if self.slots[slot].is_none() {
            let host = SharedPadHost::create(slot as u32)
                .map_err(|e| StreamError::Input(format!("SharedPadHost({slot}): {e}")))?;
            self.slots[slot] = Some(host);
        }
        Ok(self.slots[slot].as_mut().expect("slot initialized"))
    }

    /// Cleans up deployed shim DLLs immediately via `active_shims.json`.
    pub fn cleanup(&mut self) -> Result<(), StreamError> {
        if self.deployed_shims {
            if let Some(journal) = &self.journal_path {
                cleanup_shims(journal, true)?;
            }
            self.deployed_shims = false;
        }
        Ok(())
    }
}

impl GamepadBackend for EmbeddedXInputShimBackend {
    fn backend_name(&self) -> &'static str {
        "embedded-xinput-shim"
    }

    fn set_state(&mut self, state: &GamepadState) -> Result<(), StreamError> {
        let host = self.ensure_slot(state.controller_index as usize)?;
        host.set_connected(true);
        host.write_input(SharedPadInput {
            buttons: state.buttons,
            left_trigger: state.left_trigger,
            right_trigger: state.right_trigger,
            thumb_lx: state.thumb_lx,
            thumb_ly: state.thumb_ly,
            thumb_rx: state.thumb_rx,
            thumb_ry: state.thumb_ry,
        });
        Ok(())
    }

    fn poll_rumble(&mut self) -> Vec<GamepadRumble> {
        let mut out = Vec::new();
        for (idx, maybe_host) in self.slots.iter_mut().enumerate() {
            if let Some(host) = maybe_host {
                if let Some((left_motor, right_motor)) = host.poll_rumble() {
                    out.push(GamepadRumble {
                        slot: idx as u8,
                        left_motor,
                        right_motor,
                    });
                }
            }
        }
        out
    }

    fn disconnect_slot(&mut self, slot: u8) -> Result<(), StreamError> {
        if let Some(Some(host)) = self.slots.get_mut(slot as usize) {
            host.set_connected(false);
        }
        Ok(())
    }
}

impl Drop for EmbeddedXInputShimBackend {
    fn drop(&mut self) {
        for slot in 0..(MAX_XINPUT_SLOTS as usize) {
            let _ = self.disconnect_slot(slot as u8);
        }
        let _ = self.cleanup();
    }
}

const fn xinput_target_filename(target: XInputDllTarget) -> Option<&'static str> {
    match target {
        XInputDllTarget::XInput1_4 => Some("xinput1_4.dll"),
        XInputDllTarget::XInput1_3 => Some("xinput1_3.dll"),
        XInputDllTarget::XInput9_1_0 => Some("xinput9_1_0.dll"),
        XInputDllTarget::None => None,
    }
}

#[cfg(test)]
mod tests {
    use warp_proto::input::xinput_buttons;
    use warp_xinput_shim::shm::SharedPadClient;

    use super::*;

    #[test]
    fn ipc_backend_roundtrips_controller_state_and_rumble() {
        let mut backend = EmbeddedXInputShimBackend::new_ipc_only().expect("init shm slot 0");
        backend
            .set_state(&GamepadState {
                controller_index: 0,
                buttons: xinput_buttons::A | xinput_buttons::GUIDE,
                left_trigger: 200,
                right_trigger: 120,
                thumb_lx: 16_384,
                thumb_ly: -8_192,
                thumb_rx: -1_024,
                thumb_ry: 24_000,
            })
            .expect("write state");

        let client = SharedPadClient::open(0).expect("client open slot 0");
        let (pkt, gp) = client.read_state().expect("connected pad state");
        assert!(pkt >= 1);
        assert_eq!(gp.buttons, xinput_buttons::A | xinput_buttons::GUIDE);
        assert_eq!(gp.left_trigger, 200);
        assert_eq!(gp.thumb_lx, 16_384);

        client.write_rumble(30_000, 45_000);
        let rumbles = backend.poll_rumble();
        assert_eq!(
            rumbles,
            vec![GamepadRumble {
                slot: 0,
                left_motor: 30_000,
                right_motor: 45_000,
            }]
        );
    }

    #[test]
    fn deploys_and_cleans_xinput_shim_preserving_existing_dll_backup() {
        let tmp = std::env::temp_dir().join(format!("warp_shim_deploy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let fake_exe = tmp.join("test_game.exe");
        // Use a copy of `cmd.exe` as a genuine Windows x64 PE executable for header inspection.
        let system_cmd = PathBuf::from(r"C:\Windows\System32\cmd.exe");
        if !system_cmd.exists() {
            let _ = std::fs::remove_dir_all(&tmp);
            return;
        }
        std::fs::copy(&system_cmd, &fake_exe).unwrap();

        let orig_dll = tmp.join("xinput1_3.dll");
        std::fs::write(&orig_dll, b"original-third-party-xinput").unwrap();

        let journal = tmp.join("active_shims.json");
        let fake_x64 = b"WARP_SHIM_X64_TEST_BINARY";
        let fake_x86 = b"WARP_SHIM_X86_TEST_BINARY";

        let mut backend = EmbeddedXInputShimBackend::deploy_for_game(
            &fake_exe,
            &journal,
            EmbeddedShimImages {
                x64_dll: fake_x64,
                x86_dll: fake_x86,
            },
        )
        .expect("deploy shim");

        assert_eq!(std::fs::read(&orig_dll).unwrap(), fake_x64);
        assert!(tmp.join("xinput1_3.dll.warp.bak").exists());
        assert!(journal.exists());

        backend.cleanup().expect("cleanup shim");
        assert_eq!(
            std::fs::read(&orig_dll).unwrap(),
            b"original-third-party-xinput"
        );
        assert!(!tmp.join("xinput1_3.dll.warp.bak").exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
