//! Host settings, Steam account selector, 1-Click Backup Restore, Start-with-Windows, and System Doctor view.

use std::path::PathBuf;
use std::time::Instant;

use eframe::egui::{self, CornerRadius, RichText};
use warp_steam::backup::BackupSummary;
use warp_steam::vdf::SteamUserInfo;

use crate::cli::DoctorReport;
use crate::config::{HostConfig, UiLanguage};
use crate::gui::theme::{ACCENT_OK, ACCENT_PRIMARY, ACCENT_WARN, BG_CARD, TEXT_MUTED, UiStrings};
use crate::server::tls::PairedClientRecord;

/// Actions emitted by `settings_view` or `doctor_view`.
#[derive(Debug)]
pub enum SettingsAction {
    ConfigChanged,
    ToggleStartWithWindows(bool),
    GeneratePairingPin,
    RevokePairedClient(String),
    GenerateVddSettings,
    InstallLocalVddPackage,
    RestoreBackup(PathBuf),
    RefreshBackups,
    RefreshDoctor,
}

/// Renders the Settings, Android Pairing, FOCUS VDD, and 1-Click Backup Restore tab.
#[allow(clippy::too_many_arguments)]
pub fn render_settings_view(
    ui: &mut egui::Ui,
    strings: &UiStrings,
    config: &mut HostConfig,
    steam_users: &[SteamUserInfo],
    start_with_windows: bool,
    backups: &[BackupSummary],
    host_fingerprint: Option<&str>,
    active_pin: Option<&(String, Instant)>,
    paired_clients: &[PairedClientRecord],
    vdd_summary: &str,
    gpu_topology_summary: &str,
    is_busy: bool,
) -> Vec<SettingsAction> {
    let mut actions = Vec::new();

    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Frame::new()
            .fill(BG_CARD)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(strings.language_label).strong());
                    if ui
                        .selectable_label(config.language == UiLanguage::Vi, "Tiếng Việt")
                        .clicked()
                    {
                        config.language = UiLanguage::Vi;
                        actions.push(SettingsAction::ConfigChanged);
                    }
                    if ui
                        .selectable_label(config.language == UiLanguage::En, "English")
                        .clicked()
                    {
                        config.language = UiLanguage::En;
                        actions.push(SettingsAction::ConfigChanged);
                    }
                });

                ui.add_space(6.0);
                if ui
                    .checkbox(&mut config.auto_sync_on_startup, strings.auto_sync_startup)
                    .changed()
                {
                    actions.push(SettingsAction::ConfigChanged);
                }
                if ui
                    .checkbox(&mut config.minimize_to_tray_on_close, strings.minimize_to_tray)
                    .changed()
                {
                    actions.push(SettingsAction::ConfigChanged);
                }

                let mut sww = start_with_windows;
                if ui.checkbox(&mut sww, strings.start_with_windows).changed() {
                    actions.push(SettingsAction::ToggleStartWithWindows(sww));
                }

                ui.add_space(8.0);
                ui.label(RichText::new(strings.steam_account).strong());
                if steam_users.is_empty() {
                    ui.label(RichText::new("No Steam users found in loginusers.vdf").color(TEXT_MUTED));
                } else {
                    for user in steam_users {
                        let selected = config.selected_steam_id3 == Some(user.steam_id3)
                            || (config.selected_steam_id3.is_none() && user.most_recent);
                        let label = format!(
                            "{} ({}) — SteamID3={}",
                            user.persona_name, user.account_name, user.steam_id3
                        );
                        if ui.radio(selected, label).clicked() {
                            config.selected_steam_id3 = Some(user.steam_id3);
                            actions.push(SettingsAction::ConfigChanged);
                        }
                    }
                }
            });

        ui.add_space(10.0);

        // Android Pairing & Devices panel (`PLAN.md §4.2`)
        egui::Frame::new()
            .fill(BG_CARD)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.label(RichText::new("Android Pairing & TLS 1.3 Identity").strong());
                if let Some(fp) = host_fingerprint {
                    ui.label(
                        RichText::new(format!("Host TLS SHA-256: {fp}"))
                            .monospace()
                            .small()
                            .color(TEXT_MUTED),
                    );
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Generate 6-Digit PIN (60s)").clicked() {
                        actions.push(SettingsAction::GeneratePairingPin);
                    }
                    if let Some((pin, expires_at)) = active_pin {
                        let secs_left = expires_at
                            .saturating_duration_since(Instant::now())
                            .as_secs();
                        if secs_left > 0 {
                            ui.label(
                                RichText::new(format!("PIN: {pin}  ({secs_left}s)"))
                                    .size(18.0)
                                    .strong()
                                    .color(ACCENT_PRIMARY),
                            );
                        }
                    }
                });
                ui.add_space(6.0);
                if paired_clients.is_empty() {
                    ui.label(RichText::new("No paired Android devices.").color(TEXT_MUTED));
                } else {
                    for client in paired_clients {
                        ui.horizontal(|ui| {
                            ui.label(format!("{} ({})", client.device_name, client.client_uuid));
                            if ui.small_button("Revoke").clicked() {
                                actions.push(SettingsAction::RevokePairedClient(
                                    client.client_uuid.clone(),
                                ));
                            }
                        });
                    }
                }
            });

        ui.add_space(10.0);

        // FOCUS Mode Virtual Display Driver (`IddCx` VDD & GPU Affinity) panel (`PLAN.md §7 Phase 6`)
        egui::Frame::new()
            .fill(BG_CARD)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.label(RichText::new("FOCUS Mode Virtual Display (IddCx VDD & GPU Affinity)").strong());
                ui.label(RichText::new(vdd_summary).color(ACCENT_PRIMARY).small());
                ui.label(RichText::new(gpu_topology_summary).color(TEXT_MUTED).small());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Generate vdd_settings.xml (GPU Affinity)").clicked() {
                        actions.push(SettingsAction::GenerateVddSettings);
                    }
                    if ui.button("Install Local VDD (.inf / .zip)").clicked() {
                        actions.push(SettingsAction::InstallLocalVddPackage);
                    }
                });
            });

        ui.add_space(10.0);

        // 1-Click Backup Restore panel
        egui::Frame::new()
            .fill(BG_CARD)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(strings.backups_title).strong());
                    if ui.small_button("↻").clicked() {
                        actions.push(SettingsAction::RefreshBackups);
                    }
                });
                ui.add_space(6.0);

                if backups.is_empty() {
                    ui.label(
                        RichText::new("No backup snapshots yet (created automatically before each Steam write).")
                            .color(TEXT_MUTED),
                    );
                } else {
                    for snap in backups {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&snap.manifest.timestamp_label).monospace());
                            let file_names: Vec<&str> = snap
                                .manifest
                                .files
                                .iter()
                                .map(|f| f.backup_filename.as_str())
                                .collect();
                            ui.label(
                                RichText::new(format!(
                                    "[{}]",
                                    if file_names.is_empty() {
                                        "empty".to_string()
                                    } else {
                                        file_names.join(", ")
                                    }
                                ))
                                .color(TEXT_MUTED)
                                .small(),
                            );
                            if ui
                                .add_enabled(!is_busy, egui::Button::new(strings.restore_btn))
                                .clicked()
                            {
                                actions.push(SettingsAction::RestoreBackup(
                                    snap.snapshot_dir.clone(),
                                ));
                            }
                        });
                    }
                }
            });
    });

    actions
}

/// Renders the read-only System Doctor summary tab inside the GUI.
pub fn render_doctor_view(
    ui: &mut egui::Ui,
    strings: &UiStrings,
    report: &DoctorReport,
) -> Vec<SettingsAction> {
    let mut actions = Vec::new();
    if ui.button(strings.refresh_doctor).clicked() {
        actions.push(SettingsAction::RefreshDoctor);
    }
    ui.add_space(6.0);

    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Frame::new()
            .fill(BG_CARD)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.label(RichText::new("Steam & OS").strong());
                ui.label(format!(
                    "Steam: {}",
                    report
                        .steam_registry
                        .steam_path
                        .as_ref()
                        .map_or_else(|| "Not found".to_string(), |p| p.display().to_string())
                ));
                ui.label(format!(
                    "Elevated: {} | HAGS: {} | MPO: {}",
                    report.os.is_elevated, report.os.hags.status, report.os.mpo.status
                ));
                ui.label(format!(
                    "QWAVE: {} ({:?}) | Audio: {}",
                    report.os.qwave_service.state,
                    report.os.qwave_service.start_type,
                    if report.streaming.audio.steam_streaming_speakers_present {
                        "Steam Streaming Speakers READY"
                    } else {
                        "No Steam Streaming Speakers"
                    }
                ));
            });

        ui.add_space(8.0);
        egui::Frame::new()
            .fill(BG_CARD)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.label(RichText::new("GPU & Media Foundation Encoders").strong());
                ui.label(&report.streaming.hybrid_topology.summary);
                ui.label(
                    RichText::new(format!(
                        "H.264 HW: {} | HEVC HW: {} | AV1 HW: {}",
                        report.streaming.encoders.h264_hw.join(", "),
                        report.streaming.encoders.hevc_hw.join(", "),
                        if report.streaming.encoders.av1_hw.is_empty() {
                            "None".to_string()
                        } else {
                            report.streaming.encoders.av1_hw.join(", ")
                        }
                    ))
                    .color(ACCENT_OK),
                );
            });

        ui.add_space(8.0);
        egui::Frame::new()
            .fill(BG_CARD)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Drivers (Zero-Driver Standard vs Optional Focus VDD)").strong(),
                );
                let vigem_color = if report.os.vigembus.installed {
                    ACCENT_OK
                } else {
                    TEXT_MUTED
                };
                ui.label(
                    RichText::new(format!("ViGEmBus: {}", report.os.vigembus.details))
                        .color(vigem_color),
                );
                for vdd in &report.os.vdd_drivers {
                    let c = if vdd.installed {
                        ACCENT_PRIMARY
                    } else {
                        ACCENT_WARN
                    };
                    ui.label(
                        RichText::new(format!(
                            "{}: {} ({})",
                            vdd.kind,
                            if vdd.installed {
                                "INSTALLED"
                            } else {
                                "not installed"
                            },
                            vdd.details
                        ))
                        .color(c),
                    );
                }
            });
    });

    actions
}
