//! Native GPU-accelerated `eframe`/`egui` Orbital Station Desktop UI + System Tray (`tray-icon`).

pub mod library_view;
pub mod settings_view;
pub mod station_view;
pub mod theme;
pub mod tray;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Stroke, Vec2, ViewportCommand};
use warp_proto::control::{GameCompatibilityBadge, GameEntry};
use warp_proto::pairing::{PIN_TTL_SECS, QR_TOKEN_TTL_SECS, QrPairingPayload};
use warp_steam::artwork::{
    ArtworkFetchOptions, apply_artwork_bytes_for_slot, ensure_game_artwork_with_options,
};
use warp_steam::backup::{BackupSummary, list_backups, restore_backup_snapshot};
use warp_steam::scanner::{DirectoryWatcher, scan_game_directories};
use warp_steam::steamgriddb::{SgdbArtworkCandidate, SgdbGameSummary, SteamGridDbClient};
use warp_steam::sync::{
    DesiredSyncGame, StateManifest, SteamUserPaths, SyncDiffPreview, SyncOutcome,
    compute_sync_diff, execute_safe_sync,
};
use warp_steam::vdf::{
    compute_long_appid, compute_shortcut_appid, parse_shortcuts_vdf, quote_vdf_path,
};
use warp_win::process::{is_start_with_windows_enabled, set_start_with_windows};

use crate::cli::{DoctorReport, collect_doctor_report};
use crate::config::{HostConfig, PortablePaths};
use crate::gui::library_view::{
    LibraryAction, LibraryGameItem, LibraryRenderCtx, SgdbPickerState, render_library_view,
};
use crate::gui::settings_view::{
    SettingsAction, SettingsRenderCtx, render_doctor_view, render_settings_view,
};
use crate::gui::station_view::{StationAction, render_link_qr_view, render_station_home};
use crate::gui::theme::{
    ACCENT_OK, ACCENT_PRIMARY, ACCENT_WARN, BG_CARD, BG_PANEL, IconAtlas, TEXT_MUTED,
    configure_theme, load_window_icon_data, pill_badge, ui_strings,
};
use crate::gui::tray::{HostTray, TrayAction};
use crate::server::{ServerGameAssetMeta, WarpHostServer};
use crate::updater::{
    ReleaseCheckInfo, StagedHostUpdate, check_latest_release, download_and_stage_update,
    spawn_staged_apply_and_exit,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Station,
    Library,
    LinkQr,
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
    SgdbSearchFinished {
        game_id: String,
        result: Result<Vec<SgdbGameSummary>, String>,
    },
    SgdbCandidatesFinished {
        sgdb_game_id: u64,
        slot: String,
        candidates: Vec<SgdbArtworkCandidate>,
        thumbs: Vec<(String, Vec<u8>)>,
    },
    SgdbApplied {
        message: String,
    },
    UpdateCheckFinished(Result<ReleaseCheckInfo, String>),
    UpdateReadyToSwap(Result<StagedHostUpdate, String>),
}

/// Native GPU-accelerated host window + tray state.
pub struct WarpHostApp {
    paths: PortablePaths,
    config: HostConfig,
    doctor: DoctorReport,
    icons: IconAtlas,
    games: Vec<LibraryGameItem>,
    textures: BTreeMap<u32, egui::TextureHandle>,
    hero_textures: BTreeMap<String, egui::TextureHandle>,
    thumb_textures: BTreeMap<String, egui::TextureHandle>,
    backups: Vec<BackupSummary>,
    start_with_windows: bool,
    active_tab: ActiveTab,
    search_query: String,
    show_hidden: bool,
    selected_game_id: Option<String>,
    sgdb_picker: SgdbPickerState,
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
    qr_payload: Option<QrPairingPayload>,
    qr_expires_at: Option<Instant>,
    qr_texture: Option<(String, egui::TextureHandle)>,
    release_info: Option<ReleaseCheckInfo>,
    update_status: String,
    pending_update_swap: Option<StagedHostUpdate>,
}

impl WarpHostApp {
    fn new(cc: &eframe::CreationContext<'_>, paths: PortablePaths, start_minimized: bool) -> Self {
        configure_theme(&cc.egui_ctx);
        let icons = IconAtlas::load(&cc.egui_ctx).expect("load embedded UI icons");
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
            icons,
            games: Vec::new(),
            textures: BTreeMap::new(),
            hero_textures: BTreeMap::new(),
            thumb_textures: BTreeMap::new(),
            backups,
            start_with_windows,
            active_tab: ActiveTab::Station,
            search_query: String::new(),
            show_hidden: false,
            selected_game_id: None,
            sgdb_picker: SgdbPickerState::default(),
            diff_preview: None,
            status_banner: "Orbital Station Ready".to_string(),
            is_busy: false,
            window_visible: !start_minimized,
            allow_exit: false,
            tray,
            watcher,
            last_watch_poll: Instant::now(),
            worker_rx: None,
            host_server,
            active_pin: None,
            qr_payload: None,
            qr_expires_at: None,
            qr_texture: None,
            release_info: None,
            update_status: String::new(),
            pending_update_swap: None,
        };

        app.refresh_qr_payload();
        let auto_sync = app.config.auto_sync_on_startup;
        app.spawn_scan_and_optional_sync(&cc.egui_ctx, auto_sync, false);
        app
    }

    fn refresh_qr_payload(&mut self) {
        if let Some(srv) = &self.host_server {
            self.qr_payload = Some(srv.begin_qr_pairing());
            self.qr_expires_at = Some(Instant::now() + Duration::from_secs(QR_TOKEN_TTL_SECS));
            self.qr_texture = None;
        }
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

    fn spawn_scan_and_optional_sync(
        &mut self,
        ctx: &egui::Context,
        run_auto_sync: bool,
        force_art_refresh: bool,
    ) {
        if self.is_busy {
            return;
        }
        self.is_busy = true;
        self.status_banner = if force_art_refresh {
            "Scanning games & fetching SteamGridDB artwork...".to_string()
        } else if run_auto_sync {
            "Scanning games & syncing Steam...".to_string()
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

                let art_opts = ArtworkFetchOptions {
                    steamgriddb_api_key: config.steamgriddb_api_key.as_deref(),
                    auto_fetch_online: config.auto_fetch_artwork && !ov.custom_art_locked,
                    force_refresh: force_art_refresh && !ov.custom_art_locked,
                    preferred_sgdb_game_id: ov.sgdb_game_id,
                };
                let art_set = ensure_game_artwork_with_options(
                    appid_u32,
                    &effective_name,
                    &sc.exe_path,
                    ov.custom_cover.as_deref(),
                    &sc.local_art,
                    &paths.cache_art_dir,
                    &art_opts,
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
                            Some("Steam up-to-date (no changes)".to_string())
                        }
                        Ok(SyncOutcome::DeferredGameRunning(reasons)) => Some(format!(
                            "Sync deferred while game running: {}",
                            reasons.join("; ")
                        )),
                        Ok(SyncOutcome::DeferredMutexBusy) => {
                            Some("Sync deferred (mutex busy)".to_string())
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

    fn sync_server_catalog(&self) {
        let Some(srv) = &self.host_server else {
            return;
        };
        let mut catalog = Vec::new();
        let mut assets = BTreeMap::new();
        for g in &self.games {
            if g.hidden {
                continue;
            }
            let ov = self.config.game_overrides.get(&g.scanned.game_id);
            let display_name = ov
                .and_then(|o| o.custom_name.clone())
                .unwrap_or_else(|| g.scanned.name.clone());
            let long_app_id = compute_long_appid(g.appid_u32);
            catalog.push(GameEntry {
                game_id: g.scanned.game_id.clone(),
                name: display_name,
                long_app_id,
                compatibility: match g.scanned.pe.compatibility {
                    warp_win::pe::CompatibilityClass::ZeroDriverXInputReady => {
                        GameCompatibilityBadge::ZeroDriverXInputReady
                    }
                    warp_win::pe::CompatibilityClass::KbMouseOrDirectInput => {
                        GameCompatibilityBadge::KbMouseOrDirectInput
                    }
                    warp_win::pe::CompatibilityClass::AntiCheatOrUwpWarning => {
                        GameCompatibilityBadge::AntiCheatOrUwpWarning
                    }
                },
                art_sha256: g.art_set.as_ref().map(|a| a.art_sha256.clone()),
            });
            assets.insert(
                g.scanned.game_id.clone(),
                ServerGameAssetMeta {
                    long_app_id,
                    exe_path: g.scanned.exe_path.clone(),
                    art_set: g.art_set.clone(),
                },
            );
        }
        srv.set_game_catalog(catalog, assets);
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

    fn spawn_sgdb_search(&mut self, ctx: &egui::Context, game_id: String, query: String) {
        self.sgdb_picker.is_loading = true;
        self.sgdb_picker.error = None;
        let api_key = self.config.steamgriddb_api_key.clone();
        let ctx_clone = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);

        std::thread::spawn(move || {
            let client = SteamGridDbClient::new(api_key);
            let result = client.search_games(&query).map_err(|e| e.to_string());
            let _ = tx.send(WorkerEvent::SgdbSearchFinished { game_id, result });
            ctx_clone.request_repaint();
        });
    }

    fn spawn_sgdb_candidates(&mut self, ctx: &egui::Context, sgdb_game_id: u64, slot: String) {
        self.sgdb_picker.is_loading = true;
        self.sgdb_picker.selected_sgdb_id = Some(sgdb_game_id);
        self.sgdb_picker.active_slot = slot.clone();
        self.sgdb_picker.error = None;
        let api_key = self.config.steamgriddb_api_key.clone();
        let ctx_clone = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);

        std::thread::spawn(move || {
            let client = SteamGridDbClient::new(api_key);
            let (endpoint, query) = match slot.as_str() {
                "poster" => ("grids", "dimensions=600x900&types=static&nsfw=false"),
                "grid" => (
                    "grids",
                    "dimensions=920x430,460x215&types=static&nsfw=false",
                ),
                "hero" => ("heroes", "types=static&nsfw=false"),
                "logo" => ("logos", "types=static&nsfw=false"),
                _ => ("icons", "types=static&nsfw=false"),
            };
            let candidates = client
                .list_candidates(sgdb_game_id, endpoint, query)
                .unwrap_or_default();
            let mut thumbs = Vec::new();
            for c in candidates.iter().take(6) {
                if let Ok(bytes) = client.download_image_bytes(&c.thumb) {
                    thumbs.push((c.thumb.clone(), bytes));
                }
            }
            let _ = tx.send(WorkerEvent::SgdbCandidatesFinished {
                sgdb_game_id,
                slot,
                candidates,
                thumbs,
            });
            ctx_clone.request_repaint();
        });
    }

    fn spawn_apply_sgdb_candidate(
        &mut self,
        ctx: &egui::Context,
        appid_u32: u32,
        slot: String,
        url: String,
    ) {
        self.sgdb_picker.is_loading = true;
        let api_key = self.config.steamgriddb_api_key.clone();
        let cache_dir = self.paths.cache_art_dir.clone();
        let ctx_clone = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);

        std::thread::spawn(move || {
            let client = SteamGridDbClient::new(api_key);
            let msg = match client.download_image_bytes(&url) {
                Ok(bytes) => {
                    match apply_artwork_bytes_for_slot(appid_u32, &slot, &bytes, &cache_dir) {
                        Ok(_) => format!("Applied SteamGridDB {slot} artwork"),
                        Err(e) => format!("Failed to apply artwork: {e}"),
                    }
                }
                Err(e) => format!("Download failed: {e}"),
            };
            let _ = tx.send(WorkerEvent::SgdbApplied { message: msg });
            ctx_clone.request_repaint();
        });
    }

    fn spawn_check_updates(&mut self, ctx: &egui::Context) {
        if self.is_busy {
            return;
        }
        self.is_busy = true;
        self.update_status = "Checking GitHub Releases...".to_string();
        let repo = self.config.update_repo.clone();
        let current = env!("CARGO_PKG_VERSION").to_string();
        let ctx_clone = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);

        std::thread::spawn(move || {
            let res = check_latest_release(&repo, &current);
            let _ = tx.send(WorkerEvent::UpdateCheckFinished(res));
            ctx_clone.request_repaint();
        });
    }

    fn spawn_download_and_apply_update(&mut self, ctx: &egui::Context, info: ReleaseCheckInfo) {
        if self.is_busy {
            return;
        }
        self.is_busy = true;
        self.update_status = format!("Downloading {} & verifying SHA-256...", info.latest_version);
        let updates_dir = self.paths.updates_dir.clone();
        let ctx_clone = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);

        std::thread::spawn(move || {
            let res = download_and_stage_update(&info, &updates_dir, |_phase, _pct| {});
            let _ = tx.send(WorkerEvent::UpdateReadyToSwap(res));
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
        if let Some(srv) = &self.host_server {
            srv.update_config(self.config.clone());
        }
    }

    fn execute_staged_update_and_exit(&mut self, staged: StagedHostUpdate, ctx: &egui::Context) {
        if let Ok(cur_exe) = std::env::current_exe()
            && let Some(target_dir) = cur_exe.parent()
            && spawn_staged_apply_and_exit(&staged, target_dir, !self.window_visible).is_ok()
        {
            self.allow_exit = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for WarpHostApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested())
            && self.config.minimize_to_tray_on_close
            && !self.allow_exit
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.window_visible = false;
        }

        // Handle remote-triggered update restart from Android
        if let Some(staged) = self
            .host_server
            .as_ref()
            .and_then(WarpHostServer::take_pending_update_restart)
            .or_else(|| self.pending_update_swap.take())
        {
            self.execute_staged_update_and_exit(staged, ctx);
            return;
        }

        let is_streaming = self
            .host_server
            .as_ref()
            .is_some_and(WarpHostServer::is_streaming);

        if let Some(tray) = &mut self.tray {
            tray.set_streaming(is_streaming);
            for action in tray.poll_actions() {
                match action {
                    TrayAction::ShowWindow => {
                        self.window_visible = true;
                        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                    }
                    TrayAction::ShowQrLink => {
                        self.active_tab = ActiveTab::LinkQr;
                        self.refresh_qr_payload();
                        self.window_visible = true;
                        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                    }
                    TrayAction::SyncNow => {
                        self.spawn_scan_and_optional_sync(ctx, true, false);
                    }
                    TrayAction::Quit => {
                        self.allow_exit = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            }
        }

        if let Some(rx) = &self.worker_rx
            && let Ok(ev) = rx.try_recv()
        {
            self.is_busy = false;
            self.sgdb_picker.is_loading = false;
            self.worker_rx = None;
            match ev {
                WorkerEvent::ScanAndSyncFinished {
                    items,
                    sync_status,
                    backups,
                } => {
                    self.textures.clear();
                    self.hero_textures.clear();
                    self.games = items;
                    self.backups = backups;
                    self.diff_preview = None;
                    self.sync_server_catalog();
                    self.status_banner = sync_status
                        .unwrap_or_else(|| format!("Discovered {} game(s)", self.games.len()));
                }
                WorkerEvent::DiffReady(res) => match res {
                    Ok(preview) => self.diff_preview = Some(preview),
                    Err(e) => self.status_banner = format!("Diff preview failed: {e}"),
                },
                WorkerEvent::ActionStatus { message, backups } => {
                    self.status_banner = message;
                    self.backups = backups;
                }
                WorkerEvent::SgdbSearchFinished { game_id, result } => {
                    if self.sgdb_picker.game_id == game_id {
                        match result {
                            Ok(matches) => {
                                let first_id = matches.first().map(|m| m.id);
                                self.sgdb_picker.matches = matches;
                                if let Some(id) = first_id {
                                    let slot = self.sgdb_picker.active_slot.clone();
                                    self.spawn_sgdb_candidates(ctx, id, slot);
                                } else {
                                    self.sgdb_picker.error =
                                        Some("No SteamGridDB matches found".into());
                                }
                            }
                            Err(e) => self.sgdb_picker.error = Some(e),
                        }
                    }
                }
                WorkerEvent::SgdbCandidatesFinished {
                    sgdb_game_id,
                    slot,
                    candidates,
                    thumbs,
                } => {
                    self.sgdb_picker.selected_sgdb_id = Some(sgdb_game_id);
                    self.sgdb_picker.active_slot = slot;
                    self.sgdb_picker.candidates = candidates;
                    for (url, bytes) in thumbs {
                        if let Ok(img) = image::load_from_memory(&bytes) {
                            let rgba = img.to_rgba8();
                            let color_img = egui::ColorImage::from_rgba_unmultiplied(
                                [rgba.width() as usize, rgba.height() as usize],
                                rgba.as_raw(),
                            );
                            let tex = ctx.load_texture(
                                format!("thumb_{url}"),
                                color_img,
                                egui::TextureOptions::LINEAR,
                            );
                            self.thumb_textures.insert(url, tex);
                        }
                    }
                }
                WorkerEvent::SgdbApplied { message } => {
                    self.status_banner = message;
                    self.spawn_scan_and_optional_sync(ctx, false, false);
                }
                WorkerEvent::UpdateCheckFinished(res) => match res {
                    Ok(info) => {
                        self.update_status = if info.update_available {
                            format!("Update {} available!", info.latest_version)
                        } else {
                            format!("Already on latest {}", info.latest_version)
                        };
                        self.release_info = Some(info);
                    }
                    Err(e) => self.update_status = e,
                },
                WorkerEvent::UpdateReadyToSwap(res) => match res {
                    Ok(staged) => self.pending_update_swap = Some(staged),
                    Err(e) => self.update_status = e,
                },
            }
        }

        // Auto-rotate expired QR token while viewing Link QR tab
        if self.active_tab == ActiveTab::LinkQr
            && self.qr_expires_at.is_some_and(|exp| Instant::now() >= exp)
        {
            self.refresh_qr_payload();
        }

        if self.last_watch_poll.elapsed() >= Duration::from_secs(2) {
            self.last_watch_poll = Instant::now();
            if let Some(watcher) = &self.watcher
                && watcher.poll_changed()
                && !self.is_busy
            {
                self.spawn_scan_and_optional_sync(ctx, self.config.auto_sync_on_startup, false);
            }
        }

        if !self.window_visible {
            ctx.request_repaint_after(Duration::from_secs(2));
            return;
        }

        let strings = ui_strings(self.config.language);
        let paired = self
            .host_server
            .as_ref()
            .map(WarpHostServer::paired_clients)
            .unwrap_or_default();
        let vdd_info = warp_stream::display::detect_vdd_backend();
        let vdd_ready = vdd_info.kind != warp_stream::display::VddBackendKind::SoftFocusFallback;
        let host_version = env!("CARGO_PKG_VERSION");

        // Left Orbital Navigation Rail
        egui::SidePanel::left("orbital_nav_rail")
            .resizable(false)
            .exact_width(184.0)
            .show(ctx, |ui| {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.image((self.icons.logo.id(), Vec2::splat(34.0)));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("WARPSTATION")
                                .size(14.5)
                                .strong()
                                .color(ACCENT_PRIMARY),
                        );
                        ui.label(RichText::new("ORBITAL HOST").size(10.0).color(TEXT_MUTED));
                    });
                });
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(6.0);

                let nav_items = [
                    (
                        ActiveTab::Station,
                        self.icons.station.id(),
                        strings.tab_station,
                    ),
                    (
                        ActiveTab::Library,
                        self.icons.library.id(),
                        strings.tab_library,
                    ),
                    (ActiveTab::LinkQr, self.icons.qr.id(), strings.tab_link),
                    (
                        ActiveTab::Settings,
                        self.icons.settings.id(),
                        strings.tab_settings,
                    ),
                    (
                        ActiveTab::Doctor,
                        self.icons.doctor.id(),
                        strings.tab_doctor,
                    ),
                ];

                for (tab, icon_id, label) in nav_items {
                    let active = self.active_tab == tab;
                    let fill = if active {
                        BG_CARD
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if active {
                        Stroke::new(1.0_f32, ACCENT_PRIMARY)
                    } else {
                        Stroke::NONE
                    };
                    let btn = egui::Button::image_and_text(
                        (icon_id, Vec2::splat(18.0)),
                        RichText::new(label)
                            .color(if active { ACCENT_PRIMARY } else { TEXT_MUTED })
                            .strong(),
                    )
                    .fill(fill)
                    .stroke(stroke)
                    .min_size(Vec2::new(ui.available_width(), 38.0));
                    if ui.add(btn).clicked() {
                        if tab == ActiveTab::LinkQr && self.qr_payload.is_none() {
                            self.refresh_qr_payload();
                        }
                        self.active_tab = tab;
                        ctx.request_repaint();
                    }
                    ui.add_space(4.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(8.0);
                    pill_badge(
                        ui,
                        if is_streaming {
                            "LIVE STREAM"
                        } else if paired.is_empty() {
                            "READY TO PAIR"
                        } else {
                            "DOCK READY"
                        },
                        if is_streaming {
                            ACCENT_PRIMARY
                        } else {
                            ACCENT_OK
                        },
                    );
                    ui.add_space(4.0);
                    let steam_ok = self.doctor.steam_registry.steam_path.is_some();
                    pill_badge(
                        ui,
                        if steam_ok {
                            "STEAM LINKED"
                        } else {
                            "STEAM MISSING"
                        },
                        if steam_ok { ACCENT_OK } else { ACCENT_WARN },
                    );
                });
            });

        egui::TopBottomPanel::bottom("warp_status_bar")
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(12, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.is_busy {
                        ui.spinner();
                    }
                    ui.label(RichText::new(&self.status_banner).color(TEXT_MUTED).small());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("v{host_version} • Portable ./data/"))
                                .color(TEXT_MUTED)
                                .small(),
                        );
                    });
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            ActiveTab::Station => {
                let actions = render_station_home(
                    ui,
                    ctx,
                    &strings,
                    &self.icons,
                    &self.games,
                    &mut self.hero_textures,
                    &paired,
                    is_streaming,
                    self.doctor.steam_registry.steam_path.is_some(),
                    vdd_ready,
                    host_version,
                    self.is_busy,
                );
                for act in actions {
                    match act {
                        StationAction::OpenQrLinkTab => {
                            self.refresh_qr_payload();
                            self.active_tab = ActiveTab::LinkQr;
                        }
                        StationAction::OpenLibraryTab => self.active_tab = ActiveTab::Library,
                        StationAction::SyncSteamNow => {
                            self.spawn_scan_and_optional_sync(ctx, true, false);
                        }
                        StationAction::FetchAllArtwork => {
                            self.spawn_scan_and_optional_sync(ctx, false, true);
                        }
                        _ => {}
                    }
                }
            }
            ActiveTab::Library => {
                let lib_actions = render_library_view(
                    ui,
                    ctx,
                    LibraryRenderCtx {
                        strings: &strings,
                        icons: &self.icons,
                        config: &mut self.config,
                        games: &self.games,
                        textures: &mut self.textures,
                        hero_textures: &mut self.hero_textures,
                        thumb_textures: &mut self.thumb_textures,
                        search_query: &mut self.search_query,
                        show_hidden: &mut self.show_hidden,
                        selected_game_id: &mut self.selected_game_id,
                        sgdb_picker: &mut self.sgdb_picker,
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
                                self.spawn_scan_and_optional_sync(ctx, false, false);
                            }
                        }
                        LibraryAction::RemoveFolder(idx) => {
                            if idx < self.config.scan_folders.len() {
                                self.config.scan_folders.remove(idx);
                                self.save_config();
                                self.rebuild_watcher();
                                self.spawn_scan_and_optional_sync(ctx, false, false);
                            }
                        }
                        LibraryAction::RescanNow => {
                            self.spawn_scan_and_optional_sync(ctx, false, false);
                        }
                        LibraryAction::FetchAllArtwork => {
                            self.spawn_scan_and_optional_sync(ctx, false, true);
                        }
                        LibraryAction::PreviewDiff => self.spawn_preview_diff(ctx),
                        LibraryAction::ApplySync => {
                            self.diff_preview = None;
                            self.spawn_scan_and_optional_sync(ctx, true, false);
                        }
                        LibraryAction::ConfigChanged => {
                            self.save_config();
                            self.sync_server_catalog();
                        }
                        LibraryAction::SetCustomCover { game_id, path } => {
                            let ov = self.config.game_overrides.entry(game_id).or_default();
                            ov.custom_cover = Some(path);
                            ov.custom_art_locked = true;
                            self.save_config();
                            self.spawn_scan_and_optional_sync(ctx, false, false);
                        }
                        LibraryAction::SearchSteamGridDb { game_id, query } => {
                            self.spawn_sgdb_search(ctx, game_id, query);
                        }
                        LibraryAction::LoadSgdbCandidates { sgdb_game_id, slot } => {
                            self.spawn_sgdb_candidates(ctx, sgdb_game_id, slot);
                        }
                        LibraryAction::ApplySgdbCandidate {
                            game_id,
                            appid_u32,
                            slot,
                            url,
                            sgdb_game_id,
                        } => {
                            let ov = self.config.game_overrides.entry(game_id).or_default();
                            ov.sgdb_game_id = Some(sgdb_game_id);
                            ov.custom_art_locked = true;
                            self.save_config();
                            self.spawn_apply_sgdb_candidate(ctx, appid_u32, slot, url);
                        }
                        LibraryAction::CloseDiffPreview => self.diff_preview = None,
                    }
                }
            }
            ActiveTab::LinkQr => {
                ctx.request_repaint_after(Duration::from_secs(1));
                let actions = render_link_qr_view(
                    ui,
                    ctx,
                    &self.icons,
                    self.qr_payload.as_ref(),
                    self.qr_expires_at,
                    &mut self.qr_texture,
                    self.active_pin.as_ref(),
                    &paired,
                );
                for act in actions {
                    match act {
                        StationAction::RefreshQrToken => self.refresh_qr_payload(),
                        StationAction::GenerateFallbackPin => {
                            if let Some(srv) = &self.host_server {
                                let pin = srv.begin_pin_pairing();
                                self.active_pin = Some((
                                    pin.clone(),
                                    Instant::now() + Duration::from_secs(PIN_TTL_SECS),
                                ));
                                self.status_banner = format!("Fallback PIN active (60s): {pin}");
                            }
                        }
                        StationAction::RevokeClient(uuid) => {
                            if let Some(srv) = &self.host_server
                                && srv.revoke_paired_client(&uuid)
                            {
                                self.status_banner = format!("Revoked paired device {uuid}");
                            }
                        }
                        _ => {}
                    }
                }
            }
            ActiveTab::Settings => {
                let vdd_summary = format!(
                    "VDD Backend: {:?} — {}",
                    vdd_info.kind, vdd_info.description
                );
                let gpu_summary = self.doctor.streaming.hybrid_topology.summary.clone();
                let actions = render_settings_view(
                    ui,
                    SettingsRenderCtx {
                        strings: &strings,
                        icons: &self.icons,
                        config: &mut self.config,
                        steam_users: &self.doctor.steam_users,
                        start_with_windows: self.start_with_windows,
                        backups: &self.backups,
                        vdd_summary: &vdd_summary,
                        gpu_topology_summary: &gpu_summary,
                        host_version,
                        release_info: self.release_info.as_ref(),
                        update_status: &self.update_status,
                        is_busy: self.is_busy,
                    },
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
                        SettingsAction::CheckForUpdates => self.spawn_check_updates(ctx),
                        SettingsAction::InstallUpdateNow(info) => {
                            self.spawn_download_and_apply_update(ctx, info);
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
                                Ok(out) => self.status_banner = out.message,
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
                                    Err(e) => self.status_banner = format!("VDD install note: {e}"),
                                }
                            }
                        }
                        SettingsAction::RestoreBackup(dir) => self.spawn_restore_backup(ctx, dir),
                        SettingsAction::RefreshBackups => {
                            self.backups = list_backups(&self.paths.backups_dir);
                        }
                        SettingsAction::RefreshDoctor => self.doctor = collect_doctor_report(),
                    }
                }
            }
            ActiveTab::Doctor => {
                for act in render_doctor_view(ui, &strings, &self.icons, &self.doctor) {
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
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([880.0, 580.0])
        .with_visible(!start_minimized);
    if let Some(icon) = load_window_icon_data() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "WarpStation",
        options,
        Box::new(move |cc| Ok(Box::new(WarpHostApp::new(cc, paths, start_minimized)))),
    )
}
