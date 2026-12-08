//! Native GPU-accelerated `eframe`/`egui` GUI + System Tray (`tray-icon`).

pub mod library_view;
pub mod settings_view;
pub mod theme;
pub mod tray;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, ViewportCommand};
use warp_steam::artwork::ensure_game_artwork;
use warp_steam::backup::{BackupSummary, list_backups, restore_backup_snapshot};
use warp_steam::scanner::{DirectoryWatcher, scan_game_directories};
use warp_steam::sync::{
    DesiredSyncGame, StateManifest, SteamUserPaths, SyncDiffPreview, SyncOutcome,
    compute_sync_diff, execute_safe_sync,
};
use warp_steam::vdf::{compute_shortcut_appid, parse_shortcuts_vdf, quote_vdf_path};
use warp_win::process::{is_start_with_windows_enabled, set_start_with_windows};

use crate::cli::{DoctorReport, collect_doctor_report};
use crate::config::{HostConfig, PortablePaths};
use crate::gui::library_view::{
    LibraryAction, LibraryGameItem, LibraryRenderCtx, render_library_view,
};
use crate::gui::settings_view::{SettingsAction, render_doctor_view, render_settings_view};
use crate::gui::theme::{
    ACCENT_OK, ACCENT_PRIMARY, ACCENT_WARN, TEXT_MUTED, configure_theme, ui_strings,
};
use crate::gui::tray::{HostTray, TrayAction};
use crate::server::WarpHostServer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Library,
    Settings,
    Doctor,
}

enum WorkerEvent {
    ScanAndSyncFinished {
        items: Vec<LibraryGameItem>,
        sync_status: Option<String>,
        backups: Vec<BackupSummary>,
    },
    DiffReady(Result<SyncDiffPreview, String>),
    ActionStatus {
        message: String,
        backups: Vec<BackupSummary>,
    },
}

/// Native GPU-accelerated host window + tray state.
pub struct WarpHostApp {
    paths: PortablePaths,
    config: HostConfig,
    doctor: DoctorReport,
    games: Vec<LibraryGameItem>,
    textures: BTreeMap<u32, egui::TextureHandle>,
    backups: Vec<BackupSummary>,
    start_with_windows: bool,
    active_tab: ActiveTab,
    show_hidden: bool,
    diff_preview: Option<SyncDiffPreview>,
    status_banner: String,
    is_busy: bool,
    window_visible: bool,
    allow_exit: bool,
    tray: Option<HostTray>,
    watcher: Option<DirectoryWatcher>,
    last_watch_poll: Instant,
    worker_rx: Option<Receiver<WorkerEvent>>,
    host_server: Option<WarpHostServer>,
    active_pin: Option<(String, Instant)>,
}

impl WarpHostApp {
    fn new(cc: &eframe::CreationContext<'_>, paths: PortablePaths, start_minimized: bool) -> Self {
        configure_theme(&cc.egui_ctx);
        let config = HostConfig::load_or_default(&paths.config_toml);
        let doctor = collect_doctor_report();
        let backups = list_backups(&paths.backups_dir);
        let start_with_windows = is_start_with_windows_enabled();
        let tray = HostTray::new(&cc.egui_ctx).ok();
        let watcher = DirectoryWatcher::watch(&config.scan_folders).ok();
        let host_server =
            WarpHostServer::start(paths.clone(), config.clone(), config.control_port).ok();

        if start_minimized {
            cc.egui_ctx
                .send_viewport_cmd(ViewportCommand::Visible(false));
        }

        let mut app = Self {
            paths,
            config,
            doctor,
            games: Vec::new(),
            textures: BTreeMap::new(),
            backups,
            start_with_windows,
            active_tab: ActiveTab::Library,
            show_hidden: false,
            diff_preview: None,
            status_banner: "Ready".to_string(),
            is_busy: false,
            window_visible: !start_minimized,
            allow_exit: false,
            tray,
            watcher,
            last_watch_poll: Instant::now(),
            worker_rx: None,
            host_server,
            active_pin: None,
        };

        let auto_sync = app.config.auto_sync_on_startup;
        app.spawn_scan_and_optional_sync(&cc.egui_ctx, auto_sync);
        app
    }

    fn resolve_steam_user_paths(&self) -> Option<SteamUserPaths> {
        let steam_root = self.doctor.steam_registry.steam_path.as_ref()?;
        let steam_id3 = self.config.selected_steam_id3.or_else(|| {
            self.doctor
                .steam_users
                .iter()
                .find(|u| u.most_recent)
                .or_else(|| self.doctor.steam_users.first())
                .map(|u| u.steam_id3)
        })?;
        Some(SteamUserPaths::from_steam_root(steam_root, steam_id3))
    }

    fn spawn_scan_and_optional_sync(&mut self, ctx: &egui::Context, run_auto_sync: bool) {
        if self.is_busy {
            return;
        }
        self.is_busy = true;
        self.status_banner = if run_auto_sync {
            "Scanning games & checking Steam diff...".to_string()
        } else {
            "Scanning game folders...".to_string()
        };

        let config = self.config.clone();
        let paths = self.paths.clone();
        let steam_paths = self.resolve_steam_user_paths();
        let ctx_clone = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);

        std::thread::spawn(move || {
            let scanned_list = scan_game_directories(&config.scan_folders);
            let prev_state = StateManifest::load(&paths.state_json).unwrap_or_default();
            let mut items = Vec::with_capacity(scanned_list.len());
            let mut desired = Vec::with_capacity(scanned_list.len());

            for sc in scanned_list {
                let ov = config
                    .game_overrides
                    .get(&sc.game_id)
                    .cloned()
                    .unwrap_or_default();
                let effective_name = ov.custom_name.clone().unwrap_or_else(|| sc.name.clone());
                let exe_key = sc.exe_path.to_string_lossy().to_ascii_lowercase();
                let quoted_exe = quote_vdf_path(&sc.exe_path);
                let appid_u32 = prev_state
                    .managed_games
                    .iter()
                    .find(|r| r.exe_path.to_string_lossy().to_ascii_lowercase() == exe_key)
                    .map(|r| r.appid_u32)
                    .unwrap_or_else(|| compute_shortcut_appid(&quoted_exe, &effective_name));

                let art_set = ensure_game_artwork(
                    appid_u32,
                    &effective_name,
                    &sc.exe_path,
                    ov.custom_cover.as_deref(),
                    &sc.local_art,
                    &paths.cache_art_dir,
                )
                .ok();

                desired.push(DesiredSyncGame {
                    game_id: sc.game_id.clone(),
                    name: effective_name.clone(),
                    exe_path: sc.exe_path.clone(),
                    start_dir: sc.start_dir.clone(),
                    launch_options: ov.launch_options.clone(),
                    compatibility: sc.pe.compatibility,
                    disable_steam_input: ov.disable_steam_input,
                    hidden: ov.hidden,
                    custom_cover: ov.custom_cover.clone(),
                    art_set: art_set.clone(),
                });

                items.push(LibraryGameItem {
                    scanned: sc,
                    appid_u32,
                    hidden: ov.hidden,
                    art_set,
                });
            }

            let sync_status = if run_auto_sync {
                if let Some(sp) = steam_paths {
                    match execute_safe_sync(
                        &sp,
                        &paths.state_json,
                        &paths.backups_dir,
                        &desired,
                        true,
                    ) {
                        Ok(SyncOutcome::NoChanges) => {
                            Some("Steam up-to-date (no changes; Steam untouched)".to_string())
                        }
                        Ok(SyncOutcome::DeferredGameRunning(reasons)) => Some(format!(
                            "Sync deferred while game running: {}",
                            reasons.join("; ")
                        )),
                        Ok(SyncOutcome::DeferredMutexBusy) => {
                            Some("Sync deferred (another sync in progress)".to_string())
                        }
                        Ok(SyncOutcome::Applied { added, updated, .. }) => Some(format!(
                            "Steam sync complete: +{added} added, ~{updated} updated"
                        )),
                        Err(e) => Some(format!("Steam sync error: {e}")),
                    }
                } else {
                    Some("Steam userdata/SteamID3 not detected".to_string())
                }
            } else {
                None
            };

            let backups = list_backups(&paths.backups_dir);
            let _ = tx.send(WorkerEvent::ScanAndSyncFinished {
                items,
                sync_status,
                backups,
            });
            ctx_clone.request_repaint();
        });
    }

    fn spawn_preview_diff(&mut self, ctx: &egui::Context) {
        if self.is_busy {
            return;
        }
        let Some(steam_paths) = self.resolve_steam_user_paths() else {
            self.status_banner = "Steam path or SteamID3 not detected".to_string();
            return;
        };
        let desired = self.build_desired_sync_games();
        let state_path = self.paths.state_json.clone();
        let ctx_clone = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);
        self.is_busy = true;

        std::thread::spawn(move || {
            let res = (|| -> Result<SyncDiffPreview, String> {
                let prev_state = StateManifest::load(&state_path).map_err(|e| e.to_string())?;
                let existing = if steam_paths.shortcuts_vdf.is_file() {
                    let bytes =
                        std::fs::read(&steam_paths.shortcuts_vdf).map_err(|e| e.to_string())?;
                    parse_shortcuts_vdf(&bytes).map_err(|e| e.to_string())?
                } else {
                    Vec::new()
                };
                let lc_text = if steam_paths.localconfig_vdf.is_file() {
                    Some(
                        std::fs::read_to_string(&steam_paths.localconfig_vdf)
                            .map_err(|e| e.to_string())?,
                    )
                } else {
                    None
                };
                Ok(compute_sync_diff(
                    &desired,
                    &prev_state,
                    &existing,
                    lc_text.as_deref(),
                    &steam_paths.grid_dir,
                ))
            })();
            let _ = tx.send(WorkerEvent::DiffReady(res));
            ctx_clone.request_repaint();
        });
    }

    fn spawn_restore_backup(&mut self, ctx: &egui::Context, snapshot_dir: PathBuf) {
        if self.is_busy {
            return;
        }
        self.is_busy = true;
        self.diff_preview = None;
        let backups_dir = self.paths.backups_dir.clone();
        let ctx_clone = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);

        std::thread::spawn(move || {
            let message = match restore_backup_snapshot(&snapshot_dir) {
                Ok(restored) => format!(
                    "Restored {} file(s) with SHA-256 verification",
                    restored.len()
                ),
                Err(e) => format!("Backup restore failed: {e}"),
            };
            let backups = list_backups(&backups_dir);
            let _ = tx.send(WorkerEvent::ActionStatus { message, backups });
            ctx_clone.request_repaint();
        });
    }

    fn build_desired_sync_games(&self) -> Vec<DesiredSyncGame> {
        self.games
            .iter()
            .map(|item| {
                let ov = self
                    .config
                    .game_overrides
                    .get(&item.scanned.game_id)
                    .cloned()
                    .unwrap_or_default();
                DesiredSyncGame {
                    game_id: item.scanned.game_id.clone(),
                    name: ov.custom_name.unwrap_or_else(|| item.scanned.name.clone()),
                    exe_path: item.scanned.exe_path.clone(),
                    start_dir: item.scanned.start_dir.clone(),
                    launch_options: ov.launch_options,
                    compatibility: item.scanned.pe.compatibility,
                    disable_steam_input: ov.disable_steam_input,
                    hidden: ov.hidden,
                    custom_cover: ov.custom_cover,
                    art_set: item.art_set.clone(),
                }
            })
            .collect()
    }

    fn rebuild_watcher(&mut self) {
        self.watcher = DirectoryWatcher::watch(&self.config.scan_folders).ok();
    }

    fn save_config(&mut self) {
        if let Err(err) = self.config.save(&self.paths.config_toml) {
            self.status_banner = format!("Failed to save config.toml: {err}");
        }
    }
}

impl eframe::App for WarpHostApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Handle close button -> minimize to tray when enabled
        if ctx.input(|i| i.viewport().close_requested())
            && self.config.minimize_to_tray_on_close
            && !self.allow_exit
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.window_visible = false;
        }

        // Poll System Tray clicks & menu actions
        if let Some(tray) = &self.tray {
            for action in tray.poll_actions() {
                match action {
                    TrayAction::ShowWindow => {
                        self.window_visible = true;
                        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                    }
                    TrayAction::SyncNow => {
                        self.spawn_scan_and_optional_sync(ctx, true);
                    }
                    TrayAction::Quit => {
                        self.allow_exit = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            }
        }

        // Poll background worker events
        if let Some(rx) = &self.worker_rx
            && let Ok(ev) = rx.try_recv()
        {
            self.is_busy = false;
            self.worker_rx = None;
            match ev {
                WorkerEvent::ScanAndSyncFinished {
                    items,
                    sync_status,
                    backups,
                } => {
                    self.textures.clear();
                    if let Some(srv) = &self.host_server {
                        let catalog = items
                            .iter()
                            .filter(|g| !g.hidden)
                            .map(|g| warp_proto::control::GameEntry {
                                game_id: g.scanned.game_id.clone(),
                                name: g.scanned.name.clone(),
                                long_app_id: warp_steam::vdf::compute_long_appid(g.appid_u32),
                                compatibility: match g.scanned.pe.compatibility {
                                    warp_win::pe::CompatibilityClass::ZeroDriverXInputReady => {
                                        warp_proto::control::GameCompatibilityBadge::ZeroDriverXInputReady
                                    }
                                    warp_win::pe::CompatibilityClass::KbMouseOrDirectInput => {
                                        warp_proto::control::GameCompatibilityBadge::KbMouseOrDirectInput
                                    }
                                    warp_win::pe::CompatibilityClass::AntiCheatOrUwpWarning => {
                                        warp_proto::control::GameCompatibilityBadge::AntiCheatOrUwpWarning
                                    }
                                },
                                art_sha256: None,
                            })
                            .collect();
                        srv.set_game_catalog(catalog);
                    }
                    self.games = items;
                    self.backups = backups;
                    self.diff_preview = None;
                    self.status_banner = sync_status
                        .unwrap_or_else(|| format!("Found {} game(s)", self.games.len()));
                }
                WorkerEvent::DiffReady(res) => match res {
                    Ok(preview) => self.diff_preview = Some(preview),
                    Err(e) => self.status_banner = format!("Diff preview failed: {e}"),
                },
                WorkerEvent::ActionStatus { message, backups } => {
                    self.status_banner = message;
                    self.backups = backups;
                }
            }
        }

        // Background directory watcher polling every 2s
        if self.last_watch_poll.elapsed() >= Duration::from_secs(2) {
            self.last_watch_poll = Instant::now();
            if let Some(watcher) = &self.watcher
                && watcher.poll_changed()
                && !self.is_busy
            {
                self.spawn_scan_and_optional_sync(ctx, self.config.auto_sync_on_startup);
            }
        }

        // Freeze GUI layout & painting when hidden in tray (0% unnecessary GPU/CPU usage)
        if !self.window_visible {
            ctx.request_repaint_after(Duration::from_secs(2));
            return;
        }

        let strings = ui_strings(self.config.language);

        egui::TopBottomPanel::top("warp_top_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("WarpStation")
                        .size(19.0)
                        .strong()
                        .color(ACCENT_PRIMARY),
                );
                ui.separator();
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Library,
                    strings.tab_library,
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Settings,
                    strings.tab_settings,
                );
                ui.selectable_value(&mut self.active_tab, ActiveTab::Doctor, strings.tab_doctor);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let steam_color = if self.doctor.steam_registry.steam_path.is_some() {
                        ACCENT_OK
                    } else {
                        ACCENT_WARN
                    };
                    let steam_label = if self.doctor.steam_registry.steam_path.is_some() {
                        format!("{}: OK", strings.steam_status)
                    } else {
                        format!("{}: Missing", strings.steam_status)
                    };
                    ui.label(RichText::new(steam_label).color(steam_color).small());
                });
            });
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::bottom("warp_status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if self.is_busy {
                    ui.spinner();
                }
                ui.label(RichText::new(&self.status_banner).color(TEXT_MUTED).small());
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            ActiveTab::Library => {
                let lib_actions = render_library_view(
                    ui,
                    ctx,
                    LibraryRenderCtx {
                        strings: &strings,
                        config: &mut self.config,
                        games: &self.games,
                        textures: &mut self.textures,
                        show_hidden: &mut self.show_hidden,
                        diff_preview: self.diff_preview.as_ref(),
                        is_busy: self.is_busy,
                    },
                );
                for act in lib_actions {
                    match act {
                        LibraryAction::AddFolder(folder) => {
                            if !self.config.scan_folders.contains(&folder) {
                                self.config.scan_folders.push(folder);
                                self.save_config();
                                self.rebuild_watcher();
                                self.spawn_scan_and_optional_sync(ctx, false);
                            }
                        }
                        LibraryAction::RemoveFolder(idx) => {
                            if idx < self.config.scan_folders.len() {
                                self.config.scan_folders.remove(idx);
                                self.save_config();
                                self.rebuild_watcher();
                                self.spawn_scan_and_optional_sync(ctx, false);
                            }
                        }
                        LibraryAction::RescanNow => {
                            self.spawn_scan_and_optional_sync(ctx, false);
                        }
                        LibraryAction::PreviewDiff => {
                            self.spawn_preview_diff(ctx);
                        }
                        LibraryAction::ApplySync => {
                            self.diff_preview = None;
                            self.spawn_scan_and_optional_sync(ctx, true);
                        }
                        LibraryAction::ConfigChanged => {
                            self.save_config();
                        }
                        LibraryAction::SetCustomCover { game_id, path } => {
                            let ov = self.config.game_overrides.entry(game_id).or_default();
                            ov.custom_cover = Some(path);
                            self.save_config();
                            self.spawn_scan_and_optional_sync(ctx, false);
                        }
                        LibraryAction::CloseDiffPreview => {
                            self.diff_preview = None;
                        }
                    }
                }
            }
            ActiveTab::Settings => {
                let host_fp = self
                    .host_server
                    .as_ref()
                    .map(WarpHostServer::cert_fingerprint_hex);
                let paired = self
                    .host_server
                    .as_ref()
                    .map(WarpHostServer::paired_clients)
                    .unwrap_or_default();
                let vdd_info = warp_stream::display::detect_vdd_backend();
                let vdd_summary = format!(
                    "VDD Backend: {:?} — {}",
                    vdd_info.kind, vdd_info.description
                );
                let gpu_summary = self.doctor.streaming.hybrid_topology.summary.clone();
                let actions = render_settings_view(
                    ui,
                    &strings,
                    &mut self.config,
                    &self.doctor.steam_users,
                    self.start_with_windows,
                    &self.backups,
                    host_fp,
                    self.active_pin.as_ref(),
                    &paired,
                    &vdd_summary,
                    &gpu_summary,
                    self.is_busy,
                );
                for act in actions {
                    match act {
                        SettingsAction::ConfigChanged => self.save_config(),
                        SettingsAction::ToggleStartWithWindows(enabled) => {
                            if let Ok(exe) = std::env::current_exe() {
                                match set_start_with_windows(enabled, &exe) {
                                    Ok(()) => self.start_with_windows = enabled,
                                    Err(e) => {
                                        self.status_banner =
                                            format!("Start-with-Windows update failed: {e}");
                                    }
                                }
                            }
                        }
                        SettingsAction::GeneratePairingPin => {
                            if let Some(srv) = &self.host_server {
                                let pin = srv.begin_pin_pairing();
                                self.active_pin =
                                    Some((pin.clone(), Instant::now() + Duration::from_secs(60)));
                                self.status_banner = format!("Pairing PIN active (60s): {pin}");
                            }
                        }
                        SettingsAction::RevokePairedClient(uuid) => {
                            if let Some(srv) = &self.host_server {
                                if srv.revoke_paired_client(&uuid) {
                                    self.status_banner = format!("Revoked paired client {uuid}");
                                }
                            }
                        }
                        SettingsAction::GenerateVddSettings => {
                            let gpu_name = self
                                .doctor
                                .streaming
                                .adapters
                                .iter()
                                .find(|a| !a.is_software)
                                .map(|a| a.description.as_str());
                            match warp_stream::display::write_vdd_settings_xml(
                                &self.paths.drivers_dir,
                                gpu_name,
                                &[],
                            ) {
                                Ok(out) => {
                                    self.status_banner = out.message;
                                }
                                Err(e) => {
                                    self.status_banner =
                                        format!("Failed to write vdd_settings.xml: {e}");
                                }
                            }
                        }
                        SettingsAction::InstallLocalVddPackage => {
                            if let Some(pkg) = rfd::FileDialog::new()
                                .add_filter("Virtual Display Driver", &["inf", "zip"])
                                .pick_file()
                            {
                                let extract_dir = self.paths.drivers_dir.join("extracted_vdd");
                                match warp_stream::display::install_vdd_driver_package(
                                    &pkg,
                                    None,
                                    &extract_dir,
                                ) {
                                    Ok(msg) => {
                                        self.status_banner = msg;
                                        self.doctor = collect_doctor_report();
                                    }
                                    Err(e) => {
                                        self.status_banner = format!("VDD install note: {e}");
                                    }
                                }
                            }
                        }
                        SettingsAction::RestoreBackup(dir) => {
                            self.spawn_restore_backup(ctx, dir);
                        }
                        SettingsAction::RefreshBackups => {
                            self.backups = list_backups(&self.paths.backups_dir);
                        }
                        SettingsAction::RefreshDoctor => {
                            self.doctor = collect_doctor_report();
                        }
                    }
                }
            }
            ActiveTab::Doctor => {
                for act in render_doctor_view(ui, &strings, &self.doctor) {
                    if matches!(act, SettingsAction::RefreshDoctor) {
                        self.doctor = collect_doctor_report();
                    }
                }
            }
        });
    }
}

/// Launches the GPU-accelerated `eframe` / `egui` window and Windows System Tray.
pub fn run_gui(paths: PortablePaths, start_minimized: bool) -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([840.0, 560.0])
            .with_visible(!start_minimized),
        ..Default::default()
    };

    eframe::run_native(
        "WarpStation",
        options,
        Box::new(move |cc| Ok(Box::new(WarpHostApp::new(cc, paths, start_minimized)))),
    )
}
