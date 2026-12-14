#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! `warp-station.exe` entrypoint (GUI + System Tray + Streaming Host + `doctor` / `guardian` / `apply-update`).

mod cli;
mod config;
mod gui;
mod server;
mod updater;

use clap::Parser;
use warp_win::process::acquire_single_instance_or_focus;
use warp_win::watchdog::{rollback_focus_and_shims, run_guardian_loop};

use crate::cli::{Cli, Commands, run_doctor};
use crate::config::PortablePaths;
use crate::updater::{cleanup_old_update_artifacts, run_apply_update};

#[cfg(target_os = "windows")]
fn attach_parent_console_if_present() {
    // SAFETY: Attaches to an existing caller terminal (PowerShell/cmd) only for CLI subcommands
    // so GUI double-clicks never spawn a black console window.
    unsafe {
        let _ = windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

fn main() {
    #[cfg(target_os = "windows")]
    if std::env::args_os().skip(1).any(|a| {
        matches!(
            a.to_string_lossy().as_ref(),
            "doctor" | "-h" | "--help" | "-V" | "--version" | "help"
        )
    }) {
        attach_parent_console_if_present();
    }

    let args = Cli::parse();
    match args.command {
        Some(Commands::Doctor { json }) => {
            let code = run_doctor(json);
            std::process::exit(code);
        }
        Some(Commands::Guardian { parent_pid }) => {
            let paths = PortablePaths::resolve(args.data_dir.as_deref());
            let code = run_guardian_loop(
                parent_pid,
                &paths.active_focus_snapshot_json,
                &paths.active_shims_json,
                None,
            );
            std::process::exit(code);
        }
        Some(Commands::ApplyUpdate {
            target_dir,
            parent_pid,
        }) => {
            let code = run_apply_update(&target_dir, parent_pid, args.minimized);
            std::process::exit(code);
        }
        None => {
            let Some(_instance_guard) = acquire_single_instance_or_focus() else {
                return;
            };
            let paths = PortablePaths::resolve(args.data_dir.as_deref());
            if let Err(err) = paths.ensure_dirs() {
                eprintln!("Failed to initialize portable ./data directory: {err}");
                std::process::exit(1);
            }
            cleanup_old_update_artifacts(&paths.updates_dir);
            // Seed default `config.toml` immediately so the portable `./data/` layout is always complete.
            if !paths.config_toml.is_file() {
                let _ = crate::config::HostConfig::default().save(&paths.config_toml);
            }
            // Recover any orphaned Focus Display snapshots or XInput shims from an abrupt power loss.
            if let Err(err) = rollback_focus_and_shims(
                &paths.active_focus_snapshot_json,
                &paths.active_shims_json,
                None,
            ) {
                eprintln!("Startup orphaned Focus/shim rollback warning: {err}");
            }
            if let Err(err) = gui::run_gui(paths, args.minimized) {
                eprintln!("WarpStation GUI exited with error: {err}");
                std::process::exit(1);
            }
        }
    }
}
