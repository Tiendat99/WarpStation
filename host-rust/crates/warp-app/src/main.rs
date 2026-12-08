//! `warp-station.exe` entrypoint (GUI + System Tray + Streaming Host + `doctor` / `guardian` CLI).

mod cli;
mod config;
mod gui;
mod server;

use clap::Parser;
use warp_win::watchdog::{rollback_focus_and_shims, run_guardian_loop};

use crate::cli::{Cli, Commands, run_doctor};
use crate::config::PortablePaths;

fn main() {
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
        None => {
            let paths = PortablePaths::resolve(args.data_dir.as_deref());
            if let Err(err) = paths.ensure_dirs() {
                eprintln!("Failed to initialize portable ./data directory: {err}");
                std::process::exit(1);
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
