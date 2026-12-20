//! Native DirectX 11 GPUI `WARP-BOY // ORBITAL CONSOLE` Host Window + System Tray (`tray-icon`).

pub mod components;
pub mod gamepad_nav;
pub mod library_view;
pub mod qr_view;
pub mod settings_view;
pub mod station_view;
pub mod sync_view;
pub mod theme;
pub mod tray;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, QuitMode, Render, RenderImage,
    Styled, TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, div, px, size,
};
use warp_proto::DEFAULT_DISCOVERY_PORT;
use warp_proto::control::{GameCompatibilityBadge, GameEntry};
use warp_proto::pairing::{QR_TOKEN_TTL_SECS, QrPairingPayload};
use warp_steam::artwork::{
    ArtworkFetchOptions, apply_artwork_bytes_for_slot, ensure_game_artwork_with_options,
};
use warp_steam::backup::{BackupSummary, list_backups, restore_backup_snapshot};
use warp_steam::scanner::{DirectoryWatcher, scan_game_directories};
use warp_steam::steamgriddb::{SgdbArtworkCandidate, SgdbGameSummary, SteamGridDbClient};
use warp_steam::sync::{
    DesiredSyncGame, StateManifest, SteamUserPaths, SyncDiffEntry, SyncOutcome, compute_sync_diff,
    execute_safe_sync,
};
use warp_steam::vdf::{
    compute_long_appid, compute_shortcut_appid, parse_shortcuts_vdf, quote_vdf_path,
};
use warp_win::network::{ensure_firewall_rules, is_firewall_allowed};
use warp_win::process::{is_start_with_windows_enabled, set_start_with_windows};

use crate::cli::{DoctorReport, collect_doctor_report};
use crate::config::{HostConfig, PortablePaths, UiLanguage, detect_recommended_game_folders};
use crate::gui::components::{ActiveTab, controller_hint_bar, orbital_nav_rail, orbital_titlebar};
use crate::gui::gamepad_nav::{ConsoleNavEvent, GamepadNavPoller};
use crate::gui::library_view::{
    FocusedTextInput, LibraryAction, LibraryGameItem, SgdbPickerState, render_library_view,
};
use crate::gui::qr_view::{QrAction, render_qr_view};
use crate::gui::settings_view::{SettingsAction, render_settings_view};
use crate::gui::station_view::{StationAction, render_station_home};
use crate::gui::sync_view::{SyncAction, render_sync_view};
use crate::gui::theme::{
    IconAtlas, c_void_canvas, decode_bytes_to_render_image, generate_qr_render_image,
    load_file_to_render_image, register_embedded_fonts, ui_strings,
};
use crate::gui::tray::{HostTray, TrayAction};
use crate::server::session::NativeProcessTracker;
use crate::server::{ServerGameAssetMeta, WarpHostServer};
use crate::updater::{
    OFFICIAL_UPDATE_REPO, ReleaseCheckInfo, StagedHostUpdate, check_latest_release,
    download_and_stage_update, spawn_staged_apply_and_exit,
};

enum WorkerEvent {
    ScanAndSyncFinished {
        items: Vec<LibraryGameItem>,
        diff_entries: Vec<SyncDiffEntry>,
        sync_status: Option<String>,
        backups: Vec<BackupSummary>,
    },
    ActionStatus {
        message: String,
        backups: Vec<BackupSummary>,
    },
    FirewallStatus {
        allowed: bool,
        message: Option<String>,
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
    VddProvisionFinished(Result<String, String>),
}

/// Persistent Host application state shared across tray minimize/restore cycles.
pub struct WarpHostState {
    paths: PortablePaths,
    config: HostConfig,
    doctor: DoctorReport,
    icons: IconAtlas,
    host_name: String,
    games: Vec<LibraryGameItem>,
    diff_entries: Vec<SyncDiffEntry>,
    poster_cache: BTreeMap<u32, Arc<RenderImage>>,
    hero_cache: BTreeMap<String, Arc<RenderImage>>,
    logo_cache: BTreeMap<String, Arc<RenderImage>>,
    thumb_cache: BTreeMap<String, Arc<RenderImage>>,
    backups: Vec<BackupSummary>,
    start_with_windows: bool,
    firewall_allowed: bool,
    active_tab: ActiveTab,
    home_focused_idx: usize,
    search_query: String,
    only_xinput_filter: bool,
    show_hidden: bool,
    selected_game_id: Option<String>,
    focused_input: FocusedTextInput,
    sgdb_picker: SgdbPickerState,
    status_banner: String,
    is_busy: bool,
    active_workers: usize,
    vdd_ready: bool,
    allow_exit: bool,
    tray: Option<HostTray>,
    tray_wake: Arc<AtomicBool>,
    watcher: Option<DirectoryWatcher>,
    last_watch_poll: Instant,
    gamepad_poller: GamepadNavPoller,
    worker_tx: Sender<WorkerEvent>,
    worker_rx: Receiver<WorkerEvent>,
    fw_rx: Option<Receiver<WorkerEvent>>,
    host_server: Option<WarpHostServer>,
    server_error: Option<String>,
    qr_payload: Option<QrPairingPayload>,
    qr_expires_at: Option<Instant>,
    qr_image: Option<Arc<RenderImage>>,
    release_info: Option<ReleaseCheckInfo>,
    update_status: String,
    pending_update_swap: Option<StagedHostUpdate>,
    window_handle: Option<WindowHandle<WarpConsoleView>>,
}

impl WarpHostState {
    fn new(paths: PortablePaths, _start_minimized: bool) -> Self {
        let icons = IconAtlas::load().expect("decode embedded UI icon atlas");
        let mut config = HostConfig::load_or_default(&paths.config_toml);
        let doctor = collect_doctor_report();
        let host_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "WarpStation".to_string());

        // Zero-friction open-and-play: auto-detect game folders on first launch.
        if config.scan_folders.is_empty() {
            let detected =
                detect_recommended_game_folders(doctor.steam_registry.steam_path.as_deref());
            if !detected.is_empty() {
                config.scan_folders = detected;
                let _ = config.save(&paths.config_toml);
            }
        }

        let backups = list_backups(&paths.backups_dir);
        let start_with_windows = is_start_with_windows_enabled();
        let tray_wake = Arc::new(AtomicBool::new(false));
        let tray = HostTray::new(Arc::clone(&tray_wake), config.language).ok();
        let watcher = DirectoryWatcher::watch(&config.scan_folders).ok();
        let (worker_tx, worker_rx) = mpsc::channel();
        let vdd_ready = !matches!(
            warp_stream::display::detect_vdd_backend().kind,
            warp_stream::display::VddBackendKind::SoftFocusFallback
        );
        let initial_banner = ui_strings(config.language).ready_banner.to_string();
        let (host_server, server_error) =
            match WarpHostServer::start(paths.clone(), config.clone(), config.control_port) {
                Ok(srv) => (Some(srv), None),
                Err(err) => (None, Some(err)),
            };

        let paired_empty = host_server
            .as_ref()
            .is_some_and(|s| s.paired_clients().is_empty());

        let mut st = Self {
            paths,
            config,
            doctor,
            icons,
            host_name,
            games: Vec::new(),
            diff_entries: Vec::new(),
            poster_cache: BTreeMap::new(),
            hero_cache: BTreeMap::new(),
            logo_cache: BTreeMap::new(),
            thumb_cache: BTreeMap::new(),
            backups,
            start_with_windows,
            firewall_allowed: true,
            active_tab: if paired_empty {
                ActiveTab::LinkQr
            } else {
                ActiveTab::Home
            },
            home_focused_idx: 0,
            search_query: String::new(),
            only_xinput_filter: false,
            show_hidden: false,
            selected_game_id: None,
            focused_input: FocusedTextInput::None,
            sgdb_picker: SgdbPickerState::default(),
            status_banner: initial_banner,
            is_busy: false,
            active_workers: 0,
            vdd_ready,
            allow_exit: false,
            tray,
            tray_wake,
            watcher,
            last_watch_poll: Instant::now(),
            gamepad_poller: GamepadNavPoller::new(),
            worker_tx,
            worker_rx,
            fw_rx: None,
            host_server,
            server_error,
            qr_payload: None,
            qr_expires_at: None,
            qr_image: None,
            release_info: None,
            update_status: String::new(),
            pending_update_swap: None,
            window_handle: None,
        };

        st.refresh_qr_payload();
        st.spawn_firewall_check();
        let auto_sync = st.config.auto_sync_on_startup;
        st.spawn_scan_and_optional_sync(auto_sync, false);
        st
    }

    fn refresh_qr_payload(&mut self) {
        if let Some(srv) = &self.host_server {
            let payload = srv.begin_qr_pairing();
            let uri = payload.to_uri();
            self.qr_image = generate_qr_render_image(&uri);
            self.qr_payload = Some(payload);
            self.qr_expires_at = Some(Instant::now() + Duration::from_secs(QR_TOKEN_TTL_SECS));
        }
    }

    fn spawn_firewall_check(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.fw_rx = Some(rx);
        std::thread::spawn(move || {
            let allowed = is_firewall_allowed();
            let _ = tx.send(WorkerEvent::FirewallStatus {
                allowed,
                message: None,
            });
        });
    }

    fn spawn_allow_firewall(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.fw_rx = Some(rx);
        let ctrl_port = self.config.control_port;
        let media_port = self.config.media_port;
        let lang = self.config.language;
        std::thread::spawn(move || {
            let res = ensure_firewall_rules(ctrl_port, media_port, DEFAULT_DISCOVERY_PORT);
            let allowed = is_firewall_allowed();
            let message = match (lang, res.is_ok()) {
                (UiLanguage::Vi, true) => "Mạng đã sẵn sàng để kết nối".to_string(),
                (UiLanguage::En, true) => "Network access allowed".to_string(),
                (UiLanguage::Vi, false) => "Chưa cho phép kết nối qua mạng".to_string(),
                (UiLanguage::En, false) => "Could not update firewall rule".to_string(),
            };
            let _ = tx.send(WorkerEvent::FirewallStatus {
                allowed,
                message: Some(message),
            });
        });
    }

    fn run_one_click_recommended_setup(&mut self) {
        let detected =
            detect_recommended_game_folders(self.doctor.steam_registry.steam_path.as_deref());
        let mut added = false;
        for dir in detected {
            if !self.config.scan_folders.contains(&dir) {
                self.config.scan_folders.push(dir);
                added = true;
            }
        }
        if added {
            self.save_config();
            self.rebuild_watcher();
        }
        if !self.firewall_allowed {
            self.spawn_allow_firewall();
        }
        let gpu_name = self
            .doctor
            .streaming
            .adapters
            .iter()
            .find(|a| !a.is_software)
            .map(|a| a.description.as_str());
        let _ =
            warp_stream::display::write_vdd_settings_xml(&self.paths.drivers_dir, gpu_name, &[]);
        self.spawn_scan_and_optional_sync(true, false);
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

    fn begin_worker(&mut self) -> Sender<WorkerEvent> {
        self.active_workers = self.active_workers.saturating_add(1);
        self.is_busy = true;
        self.worker_tx.clone()
    }

    fn spawn_scan_and_optional_sync(&mut self, run_auto_sync: bool, force_art_refresh: bool) {
        let lang = self.config.language;
        self.status_banner = match (lang, run_auto_sync) {
            (UiLanguage::Vi, true) => "Đang cập nhật game & Steam...".to_string(),
            (UiLanguage::Vi, false) => "Đang tìm game...".to_string(),
            (UiLanguage::En, true) => "Updating games & Steam...".to_string(),
            (UiLanguage::En, false) => "Scanning games...".to_string(),
        };

        let config = self.config.clone();
        let paths = self.paths.clone();
        let steam_paths = self.resolve_steam_user_paths();
        let tx = self.begin_worker();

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
                    name: effective_name,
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
                if let Some(sp) = &steam_paths {
                    match execute_safe_sync(
                        sp,
                        &paths.state_json,
                        &paths.backups_dir,
                        &desired,
                        true,
                    ) {
                        Ok(SyncOutcome::NoChanges) => None,
                        Ok(SyncOutcome::DeferredGameRunning(_)) => Some(match lang {
                            UiLanguage::Vi => "Hãy thoát game rồi thử đồng bộ lại".to_string(),
                            UiLanguage::En => {
                                "Close the running game to finish syncing".to_string()
                            }
                        }),
                        Ok(SyncOutcome::DeferredMutexBusy) => None,
                        Ok(SyncOutcome::Applied { added, updated, .. }) => Some(match lang {
                            UiLanguage::Vi => {
                                format!("Đã đồng bộ Steam (+{added} mới, {updated} cập nhật)")
                            }
                            UiLanguage::En => {
                                format!("Steam updated (+{added} new, {updated} updated)")
                            }
                        }),
                        Err(_) => Some(match lang {
                            UiLanguage::Vi => "Không thể đồng bộ Steam lúc này".to_string(),
                            UiLanguage::En => "Could not sync Steam right now".to_string(),
                        }),
                    }
                } else {
                    None
                }
            } else {
                None
            };

            let diff_entries = if let Some(sp) = &steam_paths {
                let latest_state = StateManifest::load(&paths.state_json).unwrap_or_default();
                let existing = std::fs::read(&sp.shortcuts_vdf)
                    .ok()
                    .and_then(|b| parse_shortcuts_vdf(&b).ok())
                    .unwrap_or_default();
                let lc_text = std::fs::read_to_string(&sp.localconfig_vdf).ok();
                compute_sync_diff(
                    &desired,
                    &latest_state,
                    &existing,
                    lc_text.as_deref(),
                    &sp.grid_dir,
                )
                .entries
            } else {
                Vec::new()
            };

            let backups = list_backups(&paths.backups_dir);
            let _ = tx.send(WorkerEvent::ScanAndSyncFinished {
                items,
                diff_entries,
                sync_status,
                backups,
            });
        });
    }

    fn rebuild_art_caches(&mut self) {
        self.poster_cache.clear();
        self.hero_cache.clear();
        self.logo_cache.clear();
        for item in &self.games {
            if let Some(art) = &item.art_set {
                if let Some(tex) = load_file_to_render_image(&art.poster_path) {
                    self.poster_cache.insert(item.appid_u32, tex);
                }
                if let Some(tex) = load_file_to_render_image(&art.hero_path) {
                    self.hero_cache.insert(item.scanned.game_id.clone(), tex);
                }
                if let Some(tex) = load_file_to_render_image(&art.logo_path) {
                    self.logo_cache.insert(item.scanned.game_id.clone(), tex);
                }
            }
        }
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
        // Always include Steam Big Picture entry so clients can jump into Steam console directly.
        if self.doctor.steam_registry.steam_path.is_some() {
            catalog.push(GameEntry {
                game_id: "steam_big_picture".to_string(),
                name: "Steam Big Picture".to_string(),
                long_app_id: 0,
                compatibility: GameCompatibilityBadge::ZeroDriverXInputReady,
                art_sha256: None,
            });
        }
        srv.set_game_catalog(catalog, assets);
    }

    fn effective_game_name(&self, item: &LibraryGameItem) -> String {
        self.config
            .game_overrides
            .get(&item.scanned.game_id)
            .and_then(|o| o.custom_name.clone())
            .unwrap_or_else(|| item.scanned.name.clone())
    }

    fn clamp_home_focus(&mut self) {
        let count = self.games.iter().filter(|g| !g.hidden).count();
        if count == 0 {
            self.home_focused_idx = 0;
        } else if self.home_focused_idx >= count {
            self.home_focused_idx = count - 1;
        }
    }

    fn launch_game_locally(&mut self, game_id: &str) {
        let Some(item) = self.games.iter().find(|g| g.scanned.game_id == game_id) else {
            return;
        };
        let display_name = self.effective_game_name(item);
        let exe_path = item.scanned.exe_path.clone();
        let args = self
            .config
            .game_overrides
            .get(game_id)
            .map(|o| o.launch_options.as_str())
            .unwrap_or("");
        let res = NativeProcessTracker::launch_executable(&exe_path, args);
        let lang = self.config.language;
        self.status_banner = match (lang, res) {
            (UiLanguage::Vi, Ok(())) => format!("Đang mở {display_name}"),
            (UiLanguage::En, Ok(())) => format!("Launching {display_name}"),
            (UiLanguage::Vi, Err(_)) => format!("Không mở được {display_name}"),
            (UiLanguage::En, Err(_)) => format!("Could not launch {display_name}"),
        };
    }

    fn spawn_restore_backup(&mut self, snapshot_dir: PathBuf) {
        let backups_dir = self.paths.backups_dir.clone();
        let lang = self.config.language;
        let tx = self.begin_worker();
        std::thread::spawn(move || {
            let message = match restore_backup_snapshot(&snapshot_dir) {
                Ok(_) => match lang {
                    UiLanguage::Vi => "Đã khôi phục bản sao lưu".to_string(),
                    UiLanguage::En => "Backup restored".to_string(),
                },
                Err(_) => match lang {
                    UiLanguage::Vi => "Không thể khôi phục bản sao lưu".to_string(),
                    UiLanguage::En => "Could not restore backup".to_string(),
                },
            };
            let backups = list_backups(&backups_dir);
            let _ = tx.send(WorkerEvent::ActionStatus { message, backups });
        });
    }

    fn spawn_sgdb_search(&mut self, game_id: String, query: String) {
        self.sgdb_picker.game_id = game_id.clone();
        self.sgdb_picker.query = query.clone();
        self.sgdb_picker.is_loading = true;
        self.sgdb_picker.error = None;
        let api_key = self.config.steamgriddb_api_key.clone();
        let lang = self.config.language;
        let tx = self.begin_worker();
        std::thread::spawn(move || {
            let client = SteamGridDbClient::new(api_key);
            let result = client.search_games(&query).map_err(|_| match lang {
                UiLanguage::Vi => "Không tìm thấy ảnh bìa online".to_string(),
                UiLanguage::En => "Could not search artwork online".to_string(),
            });
            let _ = tx.send(WorkerEvent::SgdbSearchFinished { game_id, result });
        });
    }

    fn spawn_sgdb_candidates(&mut self, sgdb_game_id: u64, slot: String) {
        self.sgdb_picker.is_loading = true;
        self.sgdb_picker.selected_sgdb_id = Some(sgdb_game_id);
        self.sgdb_picker.active_slot = slot.clone();
        self.sgdb_picker.error = None;
        let api_key = self.config.steamgriddb_api_key.clone();
        let tx = self.begin_worker();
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
        });
    }

    fn spawn_apply_sgdb_candidate(&mut self, appid_u32: u32, slot: String, url: String) {
        self.sgdb_picker.is_loading = true;
        let api_key = self.config.steamgriddb_api_key.clone();
        let cache_dir = self.paths.cache_art_dir.clone();
        let lang = self.config.language;
        let tx = self.begin_worker();
        std::thread::spawn(move || {
            let client = SteamGridDbClient::new(api_key);
            let msg = match client.download_image_bytes(&url) {
                Ok(bytes) => {
                    match apply_artwork_bytes_for_slot(appid_u32, &slot, &bytes, &cache_dir) {
                        Ok(_) => match lang {
                            UiLanguage::Vi => "Đã cập nhật ảnh bìa".to_string(),
                            UiLanguage::En => "Artwork updated".to_string(),
                        },
                        Err(_) => match lang {
                            UiLanguage::Vi => "Không lưu được ảnh bìa".to_string(),
                            UiLanguage::En => "Could not save artwork".to_string(),
                        },
                    }
                }
                Err(_) => match lang {
                    UiLanguage::Vi => "Không tải được ảnh bìa".to_string(),
                    UiLanguage::En => "Could not download artwork".to_string(),
                },
            };
            let _ = tx.send(WorkerEvent::SgdbApplied { message: msg });
        });
    }

    fn spawn_check_updates(&mut self) {
        let lang = self.config.language;
        self.update_status = match lang {
            UiLanguage::Vi => "Đang kiểm tra bản mới...".to_string(),
            UiLanguage::En => "Checking for updates...".to_string(),
        };
        let current = env!("CARGO_PKG_VERSION").to_string();
        let tx = self.begin_worker();
        std::thread::spawn(move || {
            let res = check_latest_release(OFFICIAL_UPDATE_REPO, &current);
            let _ = tx.send(WorkerEvent::UpdateCheckFinished(res));
        });
    }

    fn spawn_download_and_apply_update(&mut self, info: ReleaseCheckInfo) {
        let lang = self.config.language;
        self.update_status = match lang {
            UiLanguage::Vi => format!("Đang tải phiên bản {}...", info.latest_version),
            UiLanguage::En => format!("Downloading {}...", info.latest_version),
        };
        let updates_dir = self.paths.updates_dir.clone();
        let tx = self.begin_worker();
        std::thread::spawn(move || {
            let res = download_and_stage_update(&info, &updates_dir, |_phase, _pct| {});
            let _ = tx.send(WorkerEvent::UpdateReadyToSwap(res));
        });
    }

    fn spawn_provision_online_vdd(&mut self) {
        let lang = self.config.language;
        self.status_banner = match lang {
            UiLanguage::Vi => "Đang cài đặt màn hình ảo...".to_string(),
            UiLanguage::En => "Setting up virtual display...".to_string(),
        };
        let drivers_dir = self.paths.drivers_dir.clone();
        let gpu_name = self
            .doctor
            .streaming
            .adapters
            .iter()
            .find(|a| !a.is_software)
            .map(|a| a.description.clone());
        let tx = self.begin_worker();
        std::thread::spawn(move || {
            let res = warp_stream::display::provision_online_vdd(&drivers_dir, gpu_name.as_deref());
            let _ = tx.send(WorkerEvent::VddProvisionFinished(res));
        });
    }

    fn rebuild_watcher(&mut self) {
        self.watcher = DirectoryWatcher::watch(&self.config.scan_folders).ok();
    }

    fn save_config(&mut self) {
        if self.config.save(&self.paths.config_toml).is_err() {
            self.status_banner = match self.config.language {
                UiLanguage::Vi => "Không lưu được cài đặt".to_string(),
                UiLanguage::En => "Could not save settings".to_string(),
            };
        }
        if let Some(srv) = &self.host_server {
            srv.update_config(self.config.clone());
        }
    }

    fn execute_staged_update_and_exit(&mut self, staged: StagedHostUpdate, cx: &mut App) {
        let hidden = self.window_handle.is_none();
        if let Ok(cur_exe) = std::env::current_exe()
            && let Some(target_dir) = cur_exe.parent()
            && spawn_staged_apply_and_exit(&staged, target_dir, hidden).is_ok()
        {
            self.allow_exit = true;
            cx.quit();
        }
    }

    fn handle_nav_event(&mut self, ev: ConsoleNavEvent) {
        match ev {
            ConsoleNavEvent::PrevTabLb => {
                self.focused_input = FocusedTextInput::None;
                self.active_tab = self.active_tab.prev();
            }
            ConsoleNavEvent::NextTabRb => {
                self.focused_input = FocusedTextInput::None;
                self.active_tab = self.active_tab.next();
            }
            ConsoleNavEvent::QuickActionY => {
                self.focused_input = FocusedTextInput::None;
                if self.active_tab == ActiveTab::LinkQr {
                    self.refresh_qr_payload();
                } else {
                    self.refresh_qr_payload();
                    self.active_tab = ActiveTab::LinkQr;
                }
            }
            ConsoleNavEvent::BackB => {
                if self.focused_input != FocusedTextInput::None {
                    self.focused_input = FocusedTextInput::None;
                } else if self.selected_game_id.is_some() {
                    self.selected_game_id = None;
                } else if self.active_tab != ActiveTab::Home {
                    self.active_tab = ActiveTab::Home;
                }
            }
            ConsoleNavEvent::Left => {
                if self.active_tab == ActiveTab::Home {
                    self.home_focused_idx = self.home_focused_idx.saturating_sub(1);
                } else if self.active_tab == ActiveTab::Library {
                    let vis: Vec<String> = self
                        .games
                        .iter()
                        .filter(|g| self.show_hidden || !g.hidden)
                        .map(|g| g.scanned.game_id.clone())
                        .collect();
                    if !vis.is_empty() {
                        let cur = self
                            .selected_game_id
                            .as_ref()
                            .and_then(|id| vis.iter().position(|v| v == id))
                            .unwrap_or(0);
                        let next_id = vis[cur.saturating_sub(1)].clone();
                        self.select_library_game(next_id);
                    }
                }
            }
            ConsoleNavEvent::Right => {
                if self.active_tab == ActiveTab::Home {
                    let max_idx = self
                        .games
                        .iter()
                        .filter(|g| !g.hidden)
                        .count()
                        .saturating_sub(1);
                    if self.home_focused_idx < max_idx {
                        self.home_focused_idx += 1;
                    }
                } else if self.active_tab == ActiveTab::Library {
                    let vis: Vec<String> = self
                        .games
                        .iter()
                        .filter(|g| self.show_hidden || !g.hidden)
                        .map(|g| g.scanned.game_id.clone())
                        .collect();
                    if !vis.is_empty() {
                        let cur = self
                            .selected_game_id
                            .as_ref()
                            .and_then(|id| vis.iter().position(|v| v == id))
                            .unwrap_or(0);
                        let next_id = vis[(cur + 1).min(vis.len() - 1)].clone();
                        self.select_library_game(next_id);
                    }
                }
            }
            ConsoleNavEvent::ConfirmA => {
                if self.active_tab == ActiveTab::Home {
                    let visible: Vec<&LibraryGameItem> =
                        self.games.iter().filter(|g| !g.hidden).collect();
                    if let Some(item) = visible.get(self.home_focused_idx) {
                        let gid = item.scanned.game_id.clone();
                        self.launch_game_locally(&gid);
                    }
                } else if self.active_tab == ActiveTab::Library
                    && let Some(gid) = self.selected_game_id.clone()
                {
                    self.launch_game_locally(&gid);
                }
            }
            ConsoleNavEvent::DetailsX => {
                if self.active_tab == ActiveTab::Home {
                    let visible: Vec<&LibraryGameItem> =
                        self.games.iter().filter(|g| !g.hidden).collect();
                    if let Some(item) = visible.get(self.home_focused_idx) {
                        let gid = item.scanned.game_id.clone();
                        self.select_library_game(gid);
                        self.active_tab = ActiveTab::Library;
                    }
                }
            }
            ConsoleNavEvent::Up | ConsoleNavEvent::Down => {}
        }
    }

    fn select_library_game(&mut self, gid: String) {
        if self.sgdb_picker.game_id != gid {
            self.sgdb_picker = SgdbPickerState::default();
        }
        self.selected_game_id = Some(gid);
        self.focused_input = FocusedTextInput::None;
    }
}

/// Root GPUI View wrapping the shared `Entity<WarpHostState>`.
pub struct WarpConsoleView {
    state: Entity<WarpHostState>,
    focus_handle: FocusHandle,
}

impl Focusable for WarpConsoleView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl WarpConsoleView {
    fn new(state: Entity<WarpHostState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            focus_handle,
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ch = event.keystroke.key_char.as_deref();
        self.state.update(cx, |st, cx| {
            if st.focused_input != FocusedTextInput::None {
                match key {
                    "escape" | "enter" => {
                        if st.focused_input == FocusedTextInput::SgdbQuery {
                            if let Some(gid) = st.selected_game_id.clone() {
                                let q = st.sgdb_picker.query.clone();
                                st.spawn_sgdb_search(gid, q);
                            }
                        }
                        st.focused_input = FocusedTextInput::None;
                    }
                    "backspace" => match st.focused_input {
                        FocusedTextInput::LibrarySearch => {
                            st.search_query.pop();
                        }
                        FocusedTextInput::InspectorArgs => {
                            if let Some(gid) = st.selected_game_id.clone() {
                                let ov = st.config.game_overrides.entry(gid).or_default();
                                ov.launch_options.pop();
                                st.save_config();
                            }
                        }
                        FocusedTextInput::SgdbQuery => {
                            st.sgdb_picker.query.pop();
                        }
                        FocusedTextInput::SgdbApiKey => {
                            if let Some(k) = st.config.steamgriddb_api_key.as_mut() {
                                k.pop();
                                if k.is_empty() {
                                    st.config.steamgriddb_api_key = None;
                                }
                                st.save_config();
                            }
                        }
                        FocusedTextInput::None => {}
                    },
                    _ => {
                        if let Some(text) = ch
                            && !text.chars().any(char::is_control)
                        {
                            match st.focused_input {
                                FocusedTextInput::LibrarySearch => {
                                    st.search_query.push_str(text);
                                }
                                FocusedTextInput::InspectorArgs => {
                                    if let Some(gid) = st.selected_game_id.clone() {
                                        let ov = st.config.game_overrides.entry(gid).or_default();
                                        ov.launch_options.push_str(text);
                                        st.save_config();
                                    }
                                }
                                FocusedTextInput::SgdbQuery => {
                                    st.sgdb_picker.query.push_str(text);
                                }
                                FocusedTextInput::SgdbApiKey => {
                                    let entry = st
                                        .config
                                        .steamgriddb_api_key
                                        .get_or_insert_with(String::new);
                                    entry.push_str(text);
                                    st.save_config();
                                }
                                FocusedTextInput::None => {}
                            }
                        }
                    }
                }
                cx.notify();
                return;
            }

            let nav = match key {
                "left" => Some(ConsoleNavEvent::Left),
                "right" => Some(ConsoleNavEvent::Right),
                "up" => Some(ConsoleNavEvent::Up),
                "down" => Some(ConsoleNavEvent::Down),
                "enter" | "space" => Some(ConsoleNavEvent::ConfirmA),
                "escape" | "backspace" => Some(ConsoleNavEvent::BackB),
                "x" => Some(ConsoleNavEvent::DetailsX),
                "y" => Some(ConsoleNavEvent::QuickActionY),
                "[" | "q" => Some(ConsoleNavEvent::PrevTabLb),
                "]" | "e" | "tab" => Some(ConsoleNavEvent::NextTabRb),
                _ => None,
            };
            if let Some(ev) = nav {
                st.handle_nav_event(ev);
                cx.notify();
            }
        });
    }
}

impl Render for WarpConsoleView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state_entity = self.state.clone();
        let st = state_entity.read(cx);
        let strings = ui_strings(st.config.language);
        let paired = st
            .host_server
            .as_ref()
            .map(WarpHostServer::paired_clients)
            .unwrap_or_default();
        let is_streaming = st
            .host_server
            .as_ref()
            .is_some_and(WarpHostServer::is_streaming);
        let st_title_qr = state_entity.clone();
        let st_title_close = state_entity.clone();
        let titlebar = orbital_titlebar(
            &strings,
            &st.icons,
            &st.host_name,
            paired.len(),
            is_streaming,
            move |_, cx| {
                st_title_qr.update(cx, |s, cx| {
                    s.refresh_qr_payload();
                    s.active_tab = ActiveTab::LinkQr;
                    cx.notify();
                });
            },
            |window, _| window.minimize_window(),
            |window, _| window.zoom_window(),
            move |window, cx| {
                let min_to_tray = st_title_close.read(cx).config.minimize_to_tray_on_close;
                if min_to_tray {
                    st_title_close.update(cx, |s, cx| {
                        s.window_handle = None;
                        cx.notify();
                    });
                    window.remove_window();
                } else {
                    st_title_close.update(cx, |s, _| s.allow_exit = true);
                    cx.quit();
                }
            },
        );

        let st_nav = state_entity.clone();
        let nav_rail = orbital_nav_rail(
            st.active_tab,
            &strings,
            &st.icons,
            st.games.iter().filter(|g| !g.hidden).count(),
            paired.len(),
            move |tab, _, cx| {
                st_nav.update(cx, |s, cx| {
                    s.focused_input = FocusedTextInput::None;
                    if tab == ActiveTab::LinkQr {
                        s.refresh_qr_payload();
                    }
                    s.active_tab = tab;
                    cx.notify();
                });
            },
        );

        let hint_bar = controller_hint_bar(&strings, &st.status_banner, st.is_busy);

        let body: AnyElement = match st.active_tab {
            ActiveTab::Home => {
                let st_cb = state_entity.clone();
                render_station_home(
                    &strings,
                    &st.icons,
                    &st.config,
                    &st.games,
                    st.home_focused_idx,
                    &st.poster_cache,
                    &st.hero_cache,
                    &st.logo_cache,
                    &paired,
                    is_streaming,
                    st.firewall_allowed,
                    st.server_error.as_deref(),
                    st.is_busy,
                    move |act, _, cx| {
                        st_cb.update(cx, |s, cx| {
                            match act {
                                StationAction::OpenQrTab => {
                                    s.refresh_qr_payload();
                                    s.active_tab = ActiveTab::LinkQr;
                                }
                                StationAction::OpenLibraryTab => {
                                    s.active_tab = ActiveTab::Library;
                                }
                                StationAction::SelectGame(idx) => {
                                    s.home_focused_idx = idx;
                                }
                                StationAction::LaunchGame(gid) => {
                                    s.launch_game_locally(&gid);
                                }
                                StationAction::InspectGame(gid) => {
                                    s.selected_game_id = Some(gid);
                                    s.active_tab = ActiveTab::Library;
                                }
                                StationAction::OneClickSetup => {
                                    s.run_one_click_recommended_setup();
                                }
                                StationAction::AllowFirewall => {
                                    s.spawn_allow_firewall();
                                }
                                StationAction::AddFolder => {
                                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                        if !s.config.scan_folders.contains(&folder) {
                                            s.config.scan_folders.push(folder);
                                            s.save_config();
                                            s.rebuild_watcher();
                                            s.spawn_scan_and_optional_sync(true, false);
                                        }
                                    }
                                }
                            }
                            cx.notify();
                        });
                    },
                )
            }
            ActiveTab::Library => {
                let st_cb = state_entity.clone();
                render_library_view(
                    &strings,
                    &st.icons,
                    &st.config,
                    &st.games,
                    &st.poster_cache,
                    &st.hero_cache,
                    &st.thumb_cache,
                    &st.search_query,
                    st.only_xinput_filter,
                    st.show_hidden,
                    st.selected_game_id.as_deref(),
                    st.focused_input,
                    &st.sgdb_picker,
                    st.is_busy,
                    move |act, _, cx| {
                        st_cb.update(cx, |s, cx| {
                            match act {
                                LibraryAction::FocusInput(inp) => {
                                    if inp == FocusedTextInput::SgdbQuery
                                        && let Some(gid) = &s.selected_game_id
                                        && s.sgdb_picker.game_id != *gid
                                    {
                                        s.sgdb_picker.game_id = gid.clone();
                                        s.sgdb_picker.query = s
                                            .games
                                            .iter()
                                            .find(|g| g.scanned.game_id == *gid)
                                            .map(|g| g.scanned.name.clone())
                                            .unwrap_or_default();
                                    }
                                    s.focused_input = inp;
                                }
                                LibraryAction::ToggleFilterXInputOnly => {
                                    s.only_xinput_filter = !s.only_xinput_filter;
                                }
                                LibraryAction::ToggleShowHidden => {
                                    s.show_hidden = !s.show_hidden;
                                }
                                LibraryAction::AddFolder => {
                                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                        if !s.config.scan_folders.contains(&folder) {
                                            s.config.scan_folders.push(folder);
                                            s.save_config();
                                            s.rebuild_watcher();
                                            s.spawn_scan_and_optional_sync(true, false);
                                        }
                                    }
                                }
                                LibraryAction::RescanAndSync => {
                                    s.spawn_scan_and_optional_sync(true, false);
                                }
                                LibraryAction::SelectGame(gid) => {
                                    s.select_library_game(gid);
                                }
                                LibraryAction::CloseInspector => {
                                    s.selected_game_id = None;
                                    s.focused_input = FocusedTextInput::None;
                                }
                                LibraryAction::LaunchGame(gid) => {
                                    s.launch_game_locally(&gid);
                                }
                                LibraryAction::ToggleDisableSteamInput(gid) => {
                                    let ov = s.config.game_overrides.entry(gid).or_default();
                                    ov.disable_steam_input = !ov.disable_steam_input;
                                    s.save_config();
                                }
                                LibraryAction::ToggleHidden(gid) => {
                                    let ov =
                                        s.config.game_overrides.entry(gid.clone()).or_default();
                                    ov.hidden = !ov.hidden;
                                    let now_hidden = ov.hidden;
                                    if let Some(g) =
                                        s.games.iter_mut().find(|g| g.scanned.game_id == gid)
                                    {
                                        g.hidden = now_hidden;
                                    }
                                    s.save_config();
                                    s.clamp_home_focus();
                                    s.sync_server_catalog();
                                }
                                LibraryAction::PickCustomCover(gid) => {
                                    if let Some(img_path) = rfd::FileDialog::new()
                                        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                                        .pick_file()
                                    {
                                        let ov = s.config.game_overrides.entry(gid).or_default();
                                        ov.custom_cover = Some(img_path);
                                        ov.custom_art_locked = true;
                                        s.save_config();
                                        s.spawn_scan_and_optional_sync(false, false);
                                    }
                                }
                                LibraryAction::SearchSteamGridDb { game_id, query } => {
                                    s.spawn_sgdb_search(game_id, query);
                                }
                                LibraryAction::LoadSgdbCandidates { sgdb_game_id, slot } => {
                                    s.spawn_sgdb_candidates(sgdb_game_id, slot);
                                }
                                LibraryAction::ApplySgdbCandidate {
                                    game_id,
                                    appid_u32,
                                    slot,
                                    url,
                                    sgdb_game_id,
                                } => {
                                    let ov = s.config.game_overrides.entry(game_id).or_default();
                                    ov.sgdb_game_id = Some(sgdb_game_id);
                                    ov.custom_art_locked = true;
                                    s.save_config();
                                    s.spawn_apply_sgdb_candidate(appid_u32, slot, url);
                                }
                            }
                            cx.notify();
                        });
                    },
                )
            }
            ActiveTab::LinkQr => {
                let st_cb = state_entity.clone();
                render_qr_view(
                    &strings,
                    &st.icons,
                    st.qr_payload.as_ref(),
                    st.qr_expires_at,
                    st.qr_image.clone(),
                    &paired,
                    st.firewall_allowed,
                    st.server_error.as_deref(),
                    move |act, _, cx| {
                        st_cb.update(cx, |s, cx| {
                            match act {
                                QrAction::RefreshQrToken => s.refresh_qr_payload(),
                                QrAction::AllowFirewall => s.spawn_allow_firewall(),
                                QrAction::RevokeClient(uuid) => {
                                    if let Some(srv) = &s.host_server
                                        && srv.revoke_paired_client(&uuid)
                                    {
                                        s.status_banner = match s.config.language {
                                            UiLanguage::Vi => "Đã gỡ thiết bị".to_string(),
                                            UiLanguage::En => "Phone removed".to_string(),
                                        };
                                    }
                                }
                            }
                            cx.notify();
                        });
                    },
                )
            }
            ActiveTab::SteamSync => {
                let st_cb = state_entity.clone();
                render_sync_view(
                    &strings,
                    &st.icons,
                    &st.config,
                    &st.diff_entries,
                    &st.backups,
                    st.is_busy,
                    move |act, _, cx| {
                        st_cb.update(cx, |s, cx| {
                            match act {
                                SyncAction::OneClickRecommendedSetup => {
                                    s.run_one_click_recommended_setup();
                                }
                                SyncAction::AddFolder => {
                                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                        if !s.config.scan_folders.contains(&folder) {
                                            s.config.scan_folders.push(folder);
                                            s.save_config();
                                            s.rebuild_watcher();
                                            s.spawn_scan_and_optional_sync(true, false);
                                        }
                                    }
                                }
                                SyncAction::RemoveFolder(idx) => {
                                    if idx < s.config.scan_folders.len() {
                                        s.config.scan_folders.remove(idx);
                                        s.save_config();
                                        s.rebuild_watcher();
                                        s.spawn_scan_and_optional_sync(true, false);
                                    }
                                }
                                SyncAction::RescanAndSync => {
                                    s.spawn_scan_and_optional_sync(true, false);
                                }
                                SyncAction::RestoreBackup(dir) => {
                                    s.spawn_restore_backup(dir);
                                }
                                SyncAction::RefreshBackups => {
                                    s.backups = list_backups(&s.paths.backups_dir);
                                }
                            }
                            cx.notify();
                        });
                    },
                )
            }
            ActiveTab::System => {
                let host_version = env!("CARGO_PKG_VERSION");
                let st_cb = state_entity.clone();
                render_settings_view(
                    &strings,
                    &st.icons,
                    &st.config,
                    &st.doctor.steam_users,
                    st.start_with_windows,
                    st.firewall_allowed,
                    st.vdd_ready,
                    host_version,
                    st.release_info.as_ref(),
                    &st.update_status,
                    st.focused_input,
                    st.is_busy,
                    move |act, _, cx| {
                        st_cb.update(cx, |s, cx| {
                            match act {
                                SettingsAction::SetLanguage(lang) => {
                                    s.config.language = lang;
                                    s.save_config();
                                    s.tray = HostTray::new(Arc::clone(&s.tray_wake), lang).ok();
                                    s.status_banner = ui_strings(lang).ready_banner.to_string();
                                }
                                SettingsAction::ToggleAutoSyncStartup => {
                                    s.config.auto_sync_on_startup = !s.config.auto_sync_on_startup;
                                    s.save_config();
                                }
                                SettingsAction::ToggleMinimizeToTray => {
                                    s.config.minimize_to_tray_on_close =
                                        !s.config.minimize_to_tray_on_close;
                                    s.save_config();
                                }
                                SettingsAction::ToggleStartWithWindows => {
                                    let next = !s.start_with_windows;
                                    if let Ok(exe) = std::env::current_exe() {
                                        match set_start_with_windows(next, &exe) {
                                            Ok(()) => s.start_with_windows = next,
                                            Err(_) => {
                                                s.status_banner = match s.config.language {
                                                    UiLanguage::Vi => {
                                                        "Không đổi được chế độ khởi động".into()
                                                    }
                                                    UiLanguage::En => {
                                                        "Could not change startup setting".into()
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                SettingsAction::ToggleAutoFetchArtwork => {
                                    s.config.auto_fetch_artwork = !s.config.auto_fetch_artwork;
                                    s.save_config();
                                }
                                SettingsAction::FocusApiKeyInput => {
                                    s.focused_input = FocusedTextInput::SgdbApiKey;
                                }
                                SettingsAction::SelectSteamUser(uid) => {
                                    s.config.selected_steam_id3 = Some(uid);
                                    s.save_config();
                                }
                                SettingsAction::CheckForUpdates => s.spawn_check_updates(),
                                SettingsAction::InstallUpdateNow(info) => {
                                    s.spawn_download_and_apply_update(info);
                                }
                                SettingsAction::OneClickRecommendedSetup => {
                                    s.run_one_click_recommended_setup();
                                }
                                SettingsAction::AllowFirewall => s.spawn_allow_firewall(),
                                SettingsAction::ProvisionOnlineVdd => {
                                    s.spawn_provision_online_vdd();
                                }
                                SettingsAction::RefreshDoctor => {
                                    s.doctor = collect_doctor_report();
                                    s.vdd_ready = !matches!(
                                        warp_stream::display::detect_vdd_backend().kind,
                                        warp_stream::display::VddBackendKind::SoftFocusFallback
                                    );
                                    s.status_banner = match s.config.language {
                                        UiLanguage::Vi => "Đã kiểm tra lại hệ thống".into(),
                                        UiLanguage::En => "System rechecked".into(),
                                    };
                                }
                            }
                            cx.notify();
                        });
                    },
                )
            }
        };

        div()
            .id("warp_console_root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .bg(c_void_canvas())
            .font_family("Be Vietnam Pro")
            .flex()
            .flex_col()
            .child(titlebar)
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .flex()
                    .overflow_hidden()
                    .child(nav_rail)
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .overflow_hidden()
                            .child(body),
                    ),
            )
            .child(hint_bar)
    }
}

fn open_console_window(state: &Entity<WarpHostState>, cx: &mut App) {
    if let Some(handle) = state.read(cx).window_handle {
        let _ = handle.update(cx, |_, window, _| {
            window.activate_window();
        });
        return;
    }

    let bounds = Bounds::centered(None, size(px(1220.0), px(760.0)), cx);
    let state_for_build = state.clone();
    let state_for_close = state.clone();
    let state_for_handle = state.clone();
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("WarpStation".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            focus: true,
            show: true,
            is_movable: true,
            is_resizable: true,
            is_minimizable: true,
            window_min_size: Some(size(px(900.0), px(600.0))),
            ..Default::default()
        },
        move |window, cx| {
            let win_handle = window.window_handle().downcast::<WarpConsoleView>();
            state_for_handle.update(cx, |st, _| {
                st.window_handle = win_handle;
            });
            window.on_window_should_close(cx, move |_window, cx| {
                let min_to_tray = state_for_close.read(cx).config.minimize_to_tray_on_close;
                let allow_exit = state_for_close.read(cx).allow_exit;
                if min_to_tray && !allow_exit {
                    state_for_close.update(cx, |st, _| {
                        st.window_handle = None;
                    });
                    true
                } else {
                    cx.quit();
                    true
                }
            });
            cx.new(|cx| WarpConsoleView::new(state_for_build, window, cx))
        },
    )
    .detach();
}

/// Launches the GPU-accelerated GPUI Steam Console window and Windows System Tray.
pub fn run_gui(paths: PortablePaths, start_minimized: bool) -> Result<(), String> {
    let app = gpui::Application::with_platform(gpui_platform::current_platform(false))
        .with_quit_mode(QuitMode::Explicit);
    app.run(move |cx| {
        register_embedded_fonts(cx);
        let state = cx.new(|_| WarpHostState::new(paths, start_minimized));

        if !start_minimized {
            open_console_window(&state, cx);
        }

        let state_bg = state.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(75))
                    .await;
                cx.update(|cx| {
                    let mut reopen_window = false;
                    let mut quit_now = false;
                    let mut staged_update: Option<StagedHostUpdate> = None;

                    state_bg.update(cx, |st, cx| {
                        let mut changed = false;

                        if let Some(staged) = st
                            .host_server
                            .as_ref()
                            .and_then(WarpHostServer::take_pending_update_restart)
                            .or_else(|| st.pending_update_swap.take())
                        {
                            staged_update = Some(staged);
                            return;
                        }

                        let is_streaming = st
                            .host_server
                            .as_ref()
                            .is_some_and(WarpHostServer::is_streaming);

                        if st.tray_wake.swap(false, Ordering::AcqRel) || st.tray.is_some() {
                            if let Some(tray) = &mut st.tray {
                                tray.set_streaming(is_streaming);
                                for action in tray.poll_actions() {
                                    match action {
                                        TrayAction::ShowWindow => reopen_window = true,
                                        TrayAction::ShowQrLink => {
                                            st.refresh_qr_payload();
                                            st.active_tab = ActiveTab::LinkQr;
                                            reopen_window = true;
                                            changed = true;
                                        }
                                        TrayAction::SyncNow => {
                                            st.spawn_scan_and_optional_sync(true, false);
                                            changed = true;
                                        }
                                        TrayAction::Quit => {
                                            st.allow_exit = true;
                                            quit_now = true;
                                        }
                                    }
                                }
                            }
                        }

                        if let Some(rx) = &st.fw_rx
                            && let Ok(WorkerEvent::FirewallStatus { allowed, message }) =
                                rx.try_recv()
                        {
                            st.firewall_allowed = allowed;
                            if let Some(m) = message {
                                st.status_banner = m;
                            }
                            st.fw_rx = None;
                            changed = true;
                        }

                        while let Ok(ev) = st.worker_rx.try_recv() {
                            st.active_workers = st.active_workers.saturating_sub(1);
                            st.is_busy = st.active_workers > 0;
                            if matches!(
                                ev,
                                WorkerEvent::SgdbSearchFinished { .. }
                                    | WorkerEvent::SgdbCandidatesFinished { .. }
                                    | WorkerEvent::SgdbApplied { .. }
                            ) {
                                st.sgdb_picker.is_loading = false;
                            }
                            changed = true;
                            let lang = st.config.language;
                            match ev {
                                WorkerEvent::ScanAndSyncFinished {
                                    items,
                                    diff_entries,
                                    sync_status,
                                    backups,
                                } => {
                                    st.games = items;
                                    st.diff_entries = diff_entries;
                                    st.backups = backups;
                                    st.clamp_home_focus();
                                    st.rebuild_art_caches();
                                    st.sync_server_catalog();
                                    st.status_banner = sync_status.unwrap_or_else(|| {
                                        let count = st.games.iter().filter(|g| !g.hidden).count();
                                        match lang {
                                            UiLanguage::Vi => format!("{count} game sẵn sàng"),
                                            UiLanguage::En => format!("{count} games ready"),
                                        }
                                    });
                                }
                                WorkerEvent::ActionStatus { message, backups } => {
                                    st.status_banner = message;
                                    st.backups = backups;
                                }
                                WorkerEvent::FirewallStatus { .. } => {}
                                WorkerEvent::SgdbSearchFinished { game_id, result } => {
                                    if st.sgdb_picker.game_id == game_id {
                                        match result {
                                            Ok(matches) => {
                                                let first_id = matches.first().map(|m| m.id);
                                                st.sgdb_picker.matches = matches;
                                                if let Some(id) = first_id {
                                                    let slot =
                                                        if st.sgdb_picker.active_slot.is_empty() {
                                                            "poster".to_string()
                                                        } else {
                                                            st.sgdb_picker.active_slot.clone()
                                                        };
                                                    st.spawn_sgdb_candidates(id, slot);
                                                } else {
                                                    st.sgdb_picker.error = Some(
                                                        ui_strings(lang).no_art_found.to_string(),
                                                    );
                                                }
                                            }
                                            Err(e) => st.sgdb_picker.error = Some(e),
                                        }
                                    }
                                }
                                WorkerEvent::SgdbCandidatesFinished {
                                    sgdb_game_id,
                                    slot,
                                    candidates,
                                    thumbs,
                                } => {
                                    if st.sgdb_picker.selected_sgdb_id == Some(sgdb_game_id) {
                                        st.sgdb_picker.active_slot = slot;
                                        st.sgdb_picker.candidates = candidates;
                                        for (url, bytes) in thumbs {
                                            if let Some(tex) = decode_bytes_to_render_image(&bytes)
                                            {
                                                st.thumb_cache.insert(url, tex);
                                            }
                                        }
                                    }
                                }
                                WorkerEvent::SgdbApplied { message } => {
                                    st.status_banner = message;
                                    st.spawn_scan_and_optional_sync(false, false);
                                }
                                WorkerEvent::UpdateCheckFinished(res) => match res {
                                    Ok(info) => {
                                        st.update_status = match (lang, info.update_available) {
                                            (UiLanguage::Vi, true) => {
                                                format!("Có bản mới {}", info.latest_version)
                                            }
                                            (UiLanguage::Vi, false) => {
                                                "Bạn đang dùng bản mới nhất".to_string()
                                            }
                                            (UiLanguage::En, true) => {
                                                format!("Update {} available", info.latest_version)
                                            }
                                            (UiLanguage::En, false) => {
                                                "You're on the latest version".to_string()
                                            }
                                        };
                                        st.release_info = Some(info);
                                    }
                                    Err(_) => {
                                        st.update_status = match lang {
                                            UiLanguage::Vi => {
                                                "Không kiểm tra được cập nhật lúc này".to_string()
                                            }
                                            UiLanguage::En => {
                                                "Could not check for updates right now".to_string()
                                            }
                                        };
                                    }
                                },
                                WorkerEvent::UpdateReadyToSwap(res) => match res {
                                    Ok(staged) => st.pending_update_swap = Some(staged),
                                    Err(_) => {
                                        st.update_status = match lang {
                                            UiLanguage::Vi => {
                                                "Không tải được bản cập nhật".to_string()
                                            }
                                            UiLanguage::En => {
                                                "Could not download the update".to_string()
                                            }
                                        };
                                    }
                                },
                                WorkerEvent::VddProvisionFinished(res) => {
                                    st.doctor = collect_doctor_report();
                                    st.vdd_ready = !matches!(
                                        warp_stream::display::detect_vdd_backend().kind,
                                        warp_stream::display::VddBackendKind::SoftFocusFallback
                                    );
                                    st.status_banner = match (lang, res) {
                                        (UiLanguage::Vi, Ok(_)) => {
                                            "Màn hình ảo đã sẵn sàng".to_string()
                                        }
                                        (UiLanguage::En, Ok(_)) => {
                                            "Virtual display is ready".to_string()
                                        }
                                        (UiLanguage::Vi, Err(_)) => {
                                            "Chưa cài được màn hình ảo".to_string()
                                        }
                                        (UiLanguage::En, Err(_)) => {
                                            "Could not set up virtual display".to_string()
                                        }
                                    };
                                }
                            }
                        }

                        if st.last_watch_poll.elapsed() >= Duration::from_secs(2) {
                            st.last_watch_poll = Instant::now();
                            if let Some(watcher) = &st.watcher
                                && watcher.poll_changed()
                                && !st.is_busy
                            {
                                st.spawn_scan_and_optional_sync(
                                    st.config.auto_sync_on_startup,
                                    false,
                                );
                                changed = true;
                            }
                        }

                        if st.window_handle.is_some() {
                            if st.active_tab == ActiveTab::LinkQr {
                                if st.qr_expires_at.is_some_and(|exp| Instant::now() >= exp) {
                                    st.refresh_qr_payload();
                                }
                                changed = true; // Keep QR countdown bar smooth
                            }
                            if !is_streaming {
                                for nav_ev in st.gamepad_poller.poll() {
                                    st.handle_nav_event(nav_ev);
                                    changed = true;
                                }
                            }
                        }

                        if changed && st.window_handle.is_some() {
                            cx.notify();
                        }
                    });

                    if let Some(staged) = staged_update {
                        state_bg.update(cx, |st, cx| {
                            st.execute_staged_update_and_exit(staged, cx);
                        });
                    } else if quit_now {
                        cx.quit();
                    } else if reopen_window {
                        open_console_window(&state_bg, cx);
                    }
                });
            }
        })
        .detach();
    });
    Ok(())
}
