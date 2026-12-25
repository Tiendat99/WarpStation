#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! `warp-station.exe` entrypoint (GUI + System Tray + Streaming Host + `doctor` / `guardian` / `apply-update`).

mod cli;
mod config;
mod gui;
mod logger;
mod server;
mod updater;

use std::sync::Arc;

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

#[cfg(target_os = "windows")]
fn show_fatal_error_dialog(message: &str) {
    let title: Vec<u16> = "WarpStation\0".encode_utf16().collect();
    let body: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: Shows a simple modal error message when the GUI subsystem cannot display a window.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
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
            logger::init_logging(&paths.logs_dir);
            let code = run_guardian_loop(
                parent_pid,
                &paths.active_focus_snapshot_json,
                &paths.active_shims_json,
                Some(&warp_stream::display::teardown_vdd_by_kind_name),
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
            let Some(instance_guard) = acquire_single_instance_or_focus() else {
                return;
            };
            let paths = PortablePaths::resolve(args.data_dir.as_deref());
            if let Err(err) = paths.ensure_dirs() {
                let msg = format!("Failed to initialize portable ./data directory: {err}");
                eprintln!("{msg}");
                #[cfg(target_os = "windows")]
                show_fatal_error_dialog(&msg);
                std::process::exit(1);
            }
            logger::init_logging(&paths.logs_dir);
            logger::log_info(&format!(
                "WarpStation v{} starting (minimized={})",
                env!("CARGO_PKG_VERSION"),
                args.minimized
            ));
            cleanup_old_update_artifacts(&paths.updates_dir);
            // Seed default `config.toml` immediately so the portable `./data/` layout is always complete.
            if !paths.config_toml.is_file() {
                let _ = crate::config::HostConfig::default().save(&paths.config_toml);
            }
            // Recover any orphaned Focus Display snapshots or XInput shims from an abrupt power loss.
            if let Err(err) = rollback_focus_and_shims(
                &paths.active_focus_snapshot_json,
                &paths.active_shims_json,
                Some(&warp_stream::display::teardown_vdd_by_kind_name),
            ) {
                logger::log_warn(&format!(
                    "Startup orphaned Focus/shim rollback warning: {err}"
                ));
            }
            let instance_arc = Arc::new(instance_guard);
            if let Err(err) = gui::run_gui(paths, args.minimized, instance_arc) {
                let msg = format!("WarpStation GUI exited with error: {err}");
                logger::log_error(&msg);
                eprintln!("{msg}");
                #[cfg(target_os = "windows")]
                show_fatal_error_dialog(&msg);
                std::process::exit(1);
            }
        }
    }
}
