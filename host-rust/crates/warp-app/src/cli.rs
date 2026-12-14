//! CLI subcommands (`doctor` read-only hardware/Steam inspector, GUI startup flags).

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use serde::Serialize;
use warp_steam::vdf::{SteamUserInfo, inspect_loginusers};
use warp_stream::probe::{StreamProbeReport, inspect_streaming_capabilities};
use warp_win::inspector::{OsInspectionReport, inspect_os_environment};
use warp_win::registry::{SteamRegistryInfo, inspect_steam_registry};

/// WarpStation portable Windows host CLI.
#[derive(Debug, Parser)]
#[command(
    name = "warp-station",
    version,
    about = "WarpStation portable Windows host (GUI + System Tray + `doctor` inspector)."
)]
pub struct Cli {
    /// Start hidden in the System Tray instead of opening the main window immediately.
    #[arg(long)]
    pub minimized: bool,

    /// Optional custom `./data/` directory path (defaults to `<exe_dir>/data`).
    #[arg(long)]
    pub data_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Inspect Steam, GPU/DXGI, Media Foundation HW encoders, OS tuning, and drivers (strictly read-only).
    Doctor {
        /// Output full diagnostic report as pretty JSON.
        #[arg(long)]
        json: bool,
    },
    /// Internal out-of-process crash recovery watchdog (`PLAN.md §4.5.3`).
    Guardian {
        /// Parent `warp-station.exe` process ID to monitor.
        #[arg(long)]
        parent_pid: u32,
    },
    /// Internal silent self-updater worker (`PLAN.md §9.7`).
    #[command(hide = true)]
    ApplyUpdate {
        #[arg(long)]
        target_dir: PathBuf,
        #[arg(long)]
        parent_pid: u32,
    },
}

/// Aggregated read-only system report emitted by `warp-station doctor`.
#[derive(Debug, Serialize)]
pub struct DoctorReport {
    pub steam_registry: SteamRegistryInfo,
    pub steam_users: Vec<SteamUserInfo>,
    pub steam_users_error: Option<String>,
    pub os: OsInspectionReport,
    pub streaming: StreamProbeReport,
}

/// Runs the read-only `doctor` diagnostic suite without modifying any file or system setting.
pub fn collect_doctor_report() -> DoctorReport {
    let steam_registry = inspect_steam_registry();
    let (steam_users, steam_users_error) = match &steam_registry.steam_path {
        Some(path) => match inspect_loginusers(path) {
            Ok(users) => (users, None),
            Err(err) => (Vec::new(), Some(err.to_string())),
        },
        None => (Vec::new(), None),
    };

    let os = inspect_os_environment();
    let streaming = inspect_streaming_capabilities();

    DoctorReport {
        steam_registry,
        steam_users,
        steam_users_error,
        os,
        streaming,
    }
}

/// Executes `warp-station doctor` on stdout and returns an exit code.
pub fn run_doctor(json: bool) -> i32 {
    let report = collect_doctor_report();

    if json {
        match serde_json::to_string_pretty(&report) {
            Ok(text) => println!("{text}"),
            Err(err) => {
                eprintln!("Failed to serialize doctor report: {err}");
                return 1;
            }
        }
    } else {
        print_human_report(&report);
    }

    0
}

fn print_human_report(report: &DoctorReport) {
    println!("============================================================");
    println!(" WarpStation Doctor (Read-Only System & Capability Inspector)");
    println!("============================================================");

    println!("\n[1] Process & Permissions");
    println!(
        "  Elevated (Admin)  : {}",
        if report.os.is_elevated {
            "YES"
        } else {
            "NO (Standard User)"
        }
    );
    println!("  Power/WLAN Note   : {}", report.os.power_scheme_note);
    if let Some(scheme) = &report.os.active_power_scheme {
        println!("  Active Power Plan : {} ({})", scheme.name, scheme.guid);
    } else {
        println!("  Active Power Plan : <unavailable>");
    }

    println!("\n[2] Steam Installation");
    match &report.steam_registry.steam_path {
        Some(path) => println!(
            "  Steam Path        : {} (from {})",
            path.display(),
            report
                .steam_registry
                .steam_path_source
                .as_deref()
                .unwrap_or("Registry")
        ),
        None => println!("  Steam Path        : NOT FOUND"),
    }
    println!(
        "  Active Steam PID  : {}",
        report
            .steam_registry
            .active_process_pid
            .map_or_else(|| "None".to_string(), |p| p.to_string())
    );
    println!(
        "  RunningAppID (Reg): {}",
        report
            .steam_registry
            .running_app_id
            .map_or_else(|| "0 / None".to_string(), |id| id.to_string())
    );
    if !report.steam_registry.running_apps_from_registry.is_empty() {
        println!(
            "  Apps/*/Running=1  : {:?}",
            report.steam_registry.running_apps_from_registry
        );
    }
    if let Some(err) = &report.steam_users_error {
        println!("  loginusers.vdf    : Error reading ({err})");
    } else if report.steam_users.is_empty() {
        println!("  SteamID3 Users    : None found");
    } else {
        println!("  SteamID3 Users    :");
        for u in &report.steam_users {
            println!(
                "    - SteamID3={} (SteamID64={}) account=\"{}\" persona=\"{}\"{}",
                u.steam_id3,
                u.steam_id64,
                u.account_name,
                u.persona_name,
                if u.most_recent { " [MostRecent]" } else { "" }
            );
        }
    }

    println!("\n[3] GPU Adapters & DXGI DuplicateOutput1");
    println!(
        "  Topology          : {}",
        report.streaming.hybrid_topology.summary
    );
    for adapter in &report.streaming.adapters {
        println!(
            "  Adapter [{}]       : {} (Vendor={} {:#06x}, Dev={:#06x}, LUID={}, VRAM={} MB, Shared={} MB{})",
            adapter.index,
            adapter.description,
            adapter.vendor_name,
            adapter.vendor_id,
            adapter.device_id,
            adapter.luid,
            adapter.dedicated_vram_mb,
            adapter.shared_system_mb,
            if adapter.is_software {
                ", SOFTWARE"
            } else {
                ""
            }
        );
        for out in &adapter.outputs {
            println!(
                "    Output {} (attached={}, rect={:?}) -> DuplicateOutput1: {} [{}]",
                out.device_name,
                out.attached_to_desktop,
                out.desktop_rect,
                if out.duplicate_output1_supported {
                    "OK"
                } else {
                    "UNAVAILABLE"
                },
                out.duplicate_output1_status
            );
        }
    }

    println!("\n[4] Media Foundation Hardware Encoders (MFT_ENUM_FLAG_HARDWARE)");
    if let Some(note) = &report.streaming.encoders.note {
        println!("  Note              : {note}");
    }
    println!(
        "  H.264 HW MFT      : {}",
        format_list_or_none(&report.streaming.encoders.h264_hw)
    );
    println!(
        "  HEVC  HW MFT      : {}",
        format_list_or_none(&report.streaming.encoders.hevc_hw)
    );
    println!(
        "  AV1   HW MFT      : {}",
        format_list_or_none(&report.streaming.encoders.av1_hw)
    );

    println!("\n[5] OS Graphics, QoS & WLAN State");
    println!("  HAGS (HwSchMode)  : {}", report.os.hags.status);
    println!("  MPO (OverlayTest) : {}", report.os.mpo.status);
    println!(
        "  QWAVE Service     : installed={}, state={}, start={}",
        report.os.qwave_service.installed,
        report.os.qwave_service.state,
        report
            .os
            .qwave_service
            .start_type
            .as_deref()
            .unwrap_or("N/A")
    );
    println!("  WLAN Note         : {}", report.os.wlan.note);
    for iface in &report.os.wlan.interfaces {
        println!(
            "    - {} ({}) state={}, bg_scan={}",
            iface.description,
            iface.guid,
            iface.state,
            iface
                .background_scan_enabled
                .map_or_else(|| "unknown".to_string(), |b| b.to_string())
        );
    }

    println!("\n[6] Audio Render Endpoints (Audio-First Focus Readiness)");
    if let Some(err) = &report.streaming.audio.error {
        println!("  Audio Probe Error : {err}");
    }
    println!(
        "  Default Render    : {}",
        report
            .streaming
            .audio
            .default_render_device
            .as_deref()
            .unwrap_or("<none>")
    );
    println!(
        "  Steam Speakers    : {}",
        if report.streaming.audio.steam_streaming_speakers_present {
            "PRESENT (ready for Audio-First Focus isolation)"
        } else {
            "Absent (will use Process Loopback / active render fallback)"
        }
    );

    println!("\n[7] Virtual Display (IddCx) & Controller Drivers");
    println!(
        "  ViGEmBus          : installed={} ({})",
        report.os.vigembus.installed, report.os.vigembus.details
    );
    for vdd in &report.os.vdd_drivers {
        println!(
            "  {:<18}: installed={} ({})",
            vdd.kind, vdd.installed, vdd.details
        );
    }
    println!("  PnP Display Class :");
    for dev in &report.os.display_devices {
        println!(
            "    - {} [service={}, mfg={}]",
            dev.description,
            dev.service.as_deref().unwrap_or("?"),
            dev.manufacturer.as_deref().unwrap_or("?")
        );
    }
}

fn format_list_or_none(items: &[String]) -> String {
    if items.is_empty() {
        "None detected".to_string()
    } else {
        items.join(" | ")
    }
}
