//! Host Settings (SteamGridDB, Self-Update, Steam Account, FOCUS VDD, Backups) & Hardware Doctor.

use std::path::PathBuf;

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use warp_steam::backup::BackupSummary;
use warp_steam::vdf::SteamUserInfo;

use crate::cli::DoctorReport;
use crate::config::{HostConfig, UiLanguage};
use crate::gui::theme::{
    ACCENT_OK, ACCENT_PRIMARY, ACCENT_WARN, BG_CARD, BORDER_HAIRLINE, IconAtlas, TEXT_MUTED,
    UiStrings, pill_badge,
};
use crate::updater::ReleaseCheckInfo;

/// Actions emitted by `settings_view` or `doctor_view`.
#[derive(Debug)]
pub enum SettingsAction {
    ConfigChanged,
    ToggleStartWithWindows(bool),
    CheckForUpdates,
    InstallUpdateNow(ReleaseCheckInfo),
    GenerateVddSettings,
    InstallLocalVddPackage,
    RestoreBackup(PathBuf),
    RefreshBackups,
    RefreshDoctor,
}

/// Shared mutable view state passed to [`render_settings_view`].
pub struct SettingsRenderCtx<'a> {
    pub strings: &'a UiStrings,
    pub icons: &'a IconAtlas,
    pub config: &'a mut HostConfig,
    pub steam_users: &'a [SteamUserInfo],
    pub start_with_windows: bool,
    pub backups: &'a [BackupSummary],
    pub vdd_summary: &'a str,
    pub gpu_topology_summary: &'a str,
    pub host_version: &'a str,
    pub release_info: Option<&'a ReleaseCheckInfo>,
    pub update_status: &'a str,
    pub is_busy: bool,
}

/// Renders the Settings, SteamGridDB, GitHub Self-Update, FOCUS VDD, and 1-Click Backup Restore tab.
pub fn render_settings_view(ui: &mut egui::Ui, view: SettingsRenderCtx<'_>) -> Vec<SettingsAction> {
    let SettingsRenderCtx {
        strings,
        icons,
        config,
        steam_users,
        start_with_windows,
        backups,
        vdd_summary,
        gpu_topology_summary,
        host_version,
        release_info,
        update_status,
        is_busy,
    } = view;
    let mut actions = Vec::new();

    egui::ScrollArea::vertical().show(ui, |ui| {
        // 1. SteamGridDB (`sdgboob`) & Auto-Artwork
        section_card(ui, icons.art.id(), "STEAMGRIDDB & AUTO-ARTWORK", |ui| {
            let has_key = config
                .steamgriddb_api_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty());
            ui.horizontal(|ui| {
                pill_badge(
                    ui,
                    if has_key {
                        "STEAMGRIDDB API ACTIVE"
                    } else {
                        "KEYLESS STEAM STORE FALLBACK"
                    },
                    if has_key { ACCENT_OK } else { ACCENT_PRIMARY },
                );
            });
            ui.add_space(6.0);
            if ui
                .checkbox(
                    &mut config.auto_fetch_artwork,
                    "Automatically search SteamGridDB / Steam Store after scanning games",
                )
                .changed()
            {
                actions.push(SettingsAction::ConfigChanged);
            }

            let mut key_buf = config.steamgriddb_api_key.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(RichText::new("API Key (Free):").color(TEXT_MUTED).small());
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut key_buf)
                            .password(true)
                            .hint_text("Paste SteamGridDB Bearer API Key")
                            .desired_width(280.0),
                    )
                    .changed()
                {
                    let trimmed = key_buf.trim().to_string();
                    config.steamgriddb_api_key = if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed)
                    };
                    actions.push(SettingsAction::ConfigChanged);
                }
                ui.hyperlink_to(
                    "Get Free Key",
                    "https://www.steamgriddb.com/profile/preferences/api",
                );
            });
        });

        ui.add_space(10.0);

        // 2. GitHub Releases Self-Update
        section_card(
            ui,
            icons.update.id(),
            "STATION UPDATES (GITHUB RELEASES)",
            |ui| {
                ui.horizontal(|ui| {
                    pill_badge(ui, &format!("CURRENT v{host_version}"), ACCENT_PRIMARY);
                    if let Some(info) = release_info {
                        if info.update_available {
                            pill_badge(ui, &format!("NEW {}", info.latest_version), ACCENT_OK);
                        } else {
                            pill_badge(ui, "UP TO DATE", ACCENT_OK);
                        }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Repo:").color(TEXT_MUTED).small());
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut config.update_repo)
                                .desired_width(220.0),
                        )
                        .changed()
                    {
                        actions.push(SettingsAction::ConfigChanged);
                    }
                    if ui
                        .add_enabled(!is_busy, egui::Button::new("Check for Updates"))
                        .clicked()
                    {
                        actions.push(SettingsAction::CheckForUpdates);
                    }
                    if let Some(info) = release_info
                        && info.update_available
                    {
                        let btn = egui::Button::new(
                            RichText::new(format!("Update to {} & Restart", info.latest_version))
                                .color(Color32::from_rgb(3, 21, 34))
                                .strong(),
                        )
                        .fill(ACCENT_OK);
                        if ui.add_enabled(!is_busy, btn).clicked() {
                            actions.push(SettingsAction::InstallUpdateNow(info.clone()));
                        }
                    }
                });
                if !update_status.is_empty() {
                    ui.label(RichText::new(update_status).color(TEXT_MUTED).small());
                }
                if let Some(info) = release_info
                    && !info.changelog.trim().is_empty()
                {
                    ui.label(
                        RichText::new(
                            info.changelog
                                .lines()
                                .take(4)
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                        .color(TEXT_MUTED)
                        .small(),
                    );
                }
            },
        );

        ui.add_space(10.0);

        // 3. General, Startup & Steam Account
        section_card(ui, icons.settings.id(), "GENERAL & STEAM SYNC", |ui| {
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
                .checkbox(
                    &mut config.minimize_to_tray_on_close,
                    strings.minimize_to_tray,
                )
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

        // 4. FOCUS Mode Virtual Display
        section_card(
            ui,
            icons.focus.id(),
            "FOCUS VIRTUAL DISPLAY (IDDCX)",
            |ui| {
                ui.label(RichText::new(vdd_summary).color(ACCENT_PRIMARY).small());
                ui.label(
                    RichText::new(gpu_topology_summary)
                        .color(TEXT_MUTED)
                        .small(),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .button("Generate vdd_settings.xml (GPU Affinity)")
                        .clicked()
                    {
                        actions.push(SettingsAction::GenerateVddSettings);
                    }
                    if ui.button("Install Local VDD (.inf / .zip)").clicked() {
                        actions.push(SettingsAction::InstallLocalVddPackage);
                    }
                });
            },
        );

        ui.add_space(10.0);

        // 5. 1-Click Steam Backups
        section_card(ui, icons.steam.id(), strings.backups_title, |ui| {
            ui.horizontal(|ui| {
                if ui.small_button("Refresh Snapshots").clicked() {
                    actions.push(SettingsAction::RefreshBackups);
                }
            });
            ui.add_space(4.0);
            if backups.is_empty() {
                ui.label(
                    RichText::new("No backup snapshots yet (created before each Steam sync).")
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
                            actions.push(SettingsAction::RestoreBackup(snap.snapshot_dir.clone()));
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
    icons: &IconAtlas,
    report: &DoctorReport,
) -> Vec<SettingsAction> {
    let mut actions = Vec::new();
    if ui.button(strings.refresh_doctor).clicked() {
        actions.push(SettingsAction::RefreshDoctor);
    }
    ui.add_space(8.0);

    egui::ScrollArea::vertical().show(ui, |ui| {
        section_card(ui, icons.doctor.id(), "STEAM & OS TELEMETRY", |ui| {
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
                    "Standard Audio Fallback"
                }
            ));
        });

        ui.add_space(8.0);
        section_card(ui, icons.focus.id(), "GPU & HARDWARE ENCODERS", |ui| {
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
        section_card(
            ui,
            icons.gamepad.id(),
            "DRIVERS (ZERO-DRIVER STANDARD VS FOCUS VDD)",
            |ui| {
                let vigem_color = if report.os.vigembus.installed {
                    ACCENT_OK
                } else {
                    TEXT_MUTED
                };
                ui.label(
                    RichText::new(format!(
                        "ViGEmBus (Optional): {}",
                        report.os.vigembus.details
                    ))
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
            },
        );
    });

    actions
}

fn section_card(
    ui: &mut egui::Ui,
    icon_id: egui::TextureId,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.image((icon_id, Vec2::splat(16.0)));
                ui.label(RichText::new(title).strong().color(ACCENT_PRIMARY));
            });
            ui.add_space(6.0);
            body(ui);
        });
}
