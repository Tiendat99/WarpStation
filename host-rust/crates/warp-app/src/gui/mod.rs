//! Native DirectX 11 GPUI `WARP-BOY // ORBITAL CONSOLE` Host Window + System Tray (`tray-icon`).

pub mod components;
pub mod gamepad_nav;
pub mod library_view;
pub mod qr_view;
pub mod safe_worker;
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
use warp_steam::scanner::{
    DirectoryWatcher, LocalArtworkCandidates, ScannedGame, scan_game_directories,
};
use warp_steam::steamgriddb::{SgdbArtworkCandidate, SgdbGameSummary, SteamGridDbClient};
use warp_steam::storefronts::{
    GameLaunchSpec, GameSource, discover_all_storefronts, is_inside_steam_library,
};
use warp_steam::sync::{
    DesiredSyncGame, StateManifest, SteamUserPaths, SyncDiffEntry, SyncOutcome, compute_sync_diff,
    execute_safe_sync,
};
use warp_steam::vdf::{
    compute_long_appid, compute_shortcut_appid, parse_shortcuts_vdf, quote_vdf_path,
};
use warp_win::lnk::resolve_windows_shortcut_lnk;
use warp_win::network::{ensure_firewall_rules, is_firewall_allowed};
use warp_win::pe::{CompatibilityClass, PeArch, PeInspection, XInputDllTarget};
use warp_win::process::{
    SingleInstanceGuard, is_start_with_windows_enabled, set_start_with_windows,
};

use crate::cli::{DoctorReport, collect_doctor_report};
use crate::config::{
    HostConfig, ManualGameEntry, ManualLaunchKind, PortablePaths, UiLanguage,
    detect_recommended_game_folders,
};
use crate::gui::components::{ActiveTab, controller_hint_bar, orbital_nav_rail, orbital_titlebar};
use crate::gui::gamepad_nav::{ConsoleNavEvent, GamepadNavPoller};
use crate::gui::library_view::{
    FocusedTextInput, LibraryAction, LibraryGameItem, ManualAddFormState, SgdbPickerState,
    render_library_view,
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
use crate::logger::{log_error, log_info, log_warn};
use crate::server::session::NativeProcessTracker;
use crate::server::{ServerGameAssetMeta, WarpHostServer};
use crate::updater::{
    OFFICIAL_UPDATE_REPO, ReleaseCheckInfo, StagedHostUpdate, check_latest_release,
    download_and_stage_update, spawn_staged_apply_and_exit,
};

struct DecodedArtCaches {
    posters: BTreeMap<u32, Arc<RenderImage>>,
    heroes: BTreeMap<String, Arc<RenderImage>>,
    logos: BTreeMap<String, Arc<RenderImage>>,
}

enum WorkerEvent {
    DoctorFinished {
        report: Box<DoctorReport>,
        vdd_ready: bool,
        announce: bool,
    },
    ScanAndSyncFinished {
        items: Vec<LibraryGameItem>,
        diff_entries: Vec<SyncDiffEntry>,
        sync_status: Option<String>,
        backups: Vec<BackupSummary>,
        art_caches: DecodedArtCaches,
    },
    ActionStatus {
        message: String,
        backups: Vec<BackupSummary>,
    },
    FirewallStatus {
        allowed: bool,
        message: Option<String>,
    },
    FolderPicked(Option<PathBuf>),
    CoverPicked {
        game_id: String,
        path: Option<PathBuf>,
    },
    ManualFilePicked(Option<PathBuf>),
    SgdbSearchFinished {
        game_id: String,
        result: Result<Vec<SgdbGameSummary>, String>,
    },
    SgdbCandidatesFinished {
        sgdb_game_id: u64,
        slot: String,
        candidates: Vec<SgdbArtworkCandidate>,
        thumbs: Vec<(String, Arc<RenderImage>)>,
    },
    SgdbApplied {
        message: String,
    },
    UpdateCheckFinished(Result<ReleaseCheckInfo, String>),
    UpdateReadyToSwap(Result<StagedHostUpdate, String>),
    VddProvisionFinished(Result<String, String>),
    VddXmlWritten(Result<String, String>),
}

/// Persistent Host application state shared across tray minimize/restore cycles.
pub struct WarpHostState {
    paths: PortablePaths,
    config: HostConfig,
    doctor: Option<DoctorReport>,
    doctor_checking: bool,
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
    manual_form: ManualAddFormState,
    status_banner: String,
    is_busy: bool,
    active_workers: usize,
    scan_in_flight: bool,
    pending_rescan: Option<(bool, bool)>,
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
    last_qr_secs_left: u64,
    release_info: Option<ReleaseCheckInfo>,
    update_status: String,
    pending_update_swap: Option<StagedHostUpdate>,
    window_handle: Option<WindowHandle<WarpConsoleView>>,
}

impl WarpHostState {
    fn new(paths: PortablePaths, _start_minimized: bool) -> Result<Self, String> {
        let icons = IconAtlas::load()?;
        let mut config = HostConfig::load_or_default(&paths.config_toml);
        crate::gui::theme::set_active_theme(config.theme_mode);
        let host_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "WarpStation".to_string());

        // Zero-friction open-and-play: auto-detect non-Steam game folders on first launch.
        if config.scan_folders.is_empty() {
            let detected = detect_recommended_game_folders(None);
            if !detected.is_empty() {
                config.scan_folders = detected;
                let _ = config.save(&paths.config_toml);
            }
        }

        let backups = list_backups(&paths.backups_dir);
        let start_with_windows = is_start_with_windows_enabled();
        let tray_wake = Arc::new(AtomicBool::new(false));
        let tray = match HostTray::new(Arc::clone(&tray_wake), config.language) {
            Ok(t) => Some(t),
            Err(e) => {
                log_warn(&format!("HostTray::new failed: {e}"));
                None
            }
        };
        let watcher = DirectoryWatcher::watch(&config.scan_folders).ok();
        let (worker_tx, worker_rx) = mpsc::channel();
        let initial_banner = ui_strings(config.language).ready_banner.to_string();
        let (host_server, server_error) =
            match WarpHostServer::start(paths.clone(), config.clone(), config.control_port) {
                Ok(srv) => (Some(srv), None),
                Err(err) => {
                    log_error(&format!("WarpHostServer::start failed: {err}"));
                    (None, Some(err))
                }
            };

        let paired_empty = host_server
            .as_ref()
            .is_some_and(|s| s.paired_clients().is_empty());

        let mut st = Self {
            paths,
            config,
            doctor: None,
            doctor_checking: false,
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
            manual_form: ManualAddFormState::default(),
            status_banner: initial_banner,
            is_busy: false,
            active_workers: 0,
            scan_in_flight: false,
            pending_rescan: None,
            vdd_ready: false,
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
            last_qr_secs_left: u64::MAX,
            release_info: None,
            update_status: String::new(),
            pending_update_swap: None,
            window_handle: None,
        };

        st.refresh_qr_payload();
        st.spawn_firewall_check();
        // Run Doctor/DXGI/MF probe strictly on a background MTA thread (never STA UI thread).
        // `DoctorFinished` triggers the initial read-only game scan once `steam_path` is known.
        st.spawn_doctor_check(false);
        Ok(st)
    }

    fn spawn_doctor_check(&mut self, announce: bool) {
        if self.doctor_checking {
            return;
        }
        self.doctor_checking = true;
        if announce {
            self.status_banner = ui_strings(self.config.language).doctor_checking.to_string();
        }
        let tx = self.begin_worker();
        let tx_err = tx.clone();
        let _ = crate::gui::safe_worker::spawn_guarded(
            "warp-doctor-mta",
            move |err| {
                let _ = tx_err.send(WorkerEvent::ActionStatus {
                    message: format!("Doctor check error: {err}"),
                    backups: Vec::new(),
                });
            },
            move || {
                let report = collect_doctor_report();
                let vdd_ready = !matches!(
                    warp_stream::display::detect_vdd_backend().kind,
                    warp_stream::display::VddBackendKind::SoftFocusFallback
                );
                let _ = tx.send(WorkerEvent::DoctorFinished {
                    report: Box::new(report),
                    vdd_ready,
                    announce,
                });
            },
        );
    }

    fn spawn_pick_folder(&mut self) {
        let tx = self.begin_worker();
        let tx_err = tx.clone();
        let _ = crate::gui::safe_worker::spawn_guarded(
            "warp-rfd-folder",
            move |err| {
                let _ = tx_err.send(WorkerEvent::ActionStatus {
                    message: format!("Folder picker error: {err}"),
                    backups: Vec::new(),
                });
            },
            move || {
                let picked = rfd::FileDialog::new().pick_folder();
                let _ = tx.send(WorkerEvent::FolderPicked(picked));
            },
        );
    }

    fn spawn_pick_cover(&mut self, game_id: String) {
        let tx = self.begin_worker();
        let tx_err = tx.clone();
        let _ = crate::gui::safe_worker::spawn_guarded(
            "warp-rfd-cover",
            move |err| {
                let _ = tx_err.send(WorkerEvent::ActionStatus {
                    message: format!("Cover picker error: {err}"),
                    backups: Vec::new(),
                });
            },
            move || {
                let picked = rfd::FileDialog::new()
                    .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                    .pick_file();
                let _ = tx.send(WorkerEvent::CoverPicked {
                    game_id,
                    path: picked,
                });
            },
        );
    }

    fn spawn_pick_manual_file(&mut self) {
        let tx = self.begin_worker();
        let tx_err = tx.clone();
        let _ = crate::gui::safe_worker::spawn_guarded(
            "warp-rfd-manual",
            move |err| {
                let _ = tx_err.send(WorkerEvent::ActionStatus {
                    message: format!("File picker error: {err}"),
                    backups: Vec::new(),
                });
            },
            move || {
                let picked = rfd::FileDialog::new()
                    .add_filter("Game / Shortcut", &["exe", "lnk"])
                    .pick_file();
                let _ = tx.send(WorkerEvent::ManualFilePicked(picked));
            },
        );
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
        let detected = detect_recommended_game_folders(None);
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
        let drivers_dir = self.paths.drivers_dir.clone();
        let gpu_name = self.doctor.as_ref().and_then(|d| {
            d.streaming
                .adapters
                .iter()
                .find(|a| !a.is_software)
                .map(|a| a.description.clone())
        });
        let tx = self.begin_worker();
        let _ = std::thread::Builder::new()
            .name("warp-vdd-xml".into())
            .spawn(move || {
                let res = warp_stream::display::write_vdd_settings_xml(
                    &drivers_dir,
                    gpu_name.as_deref(),
                    &[],
                )
                .map(|o| o.message)
                .map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::VddXmlWritten(res));
            });
        // Scan read-only immediately (do not kill Steam unexpectedly during Quick Setup).
        self.spawn_scan_and_optional_sync(false, false);
    }

    fn resolve_steam_user_paths(&self) -> Option<SteamUserPaths> {
        let doc = self.doctor.as_ref()?;
        let steam_root = doc.steam_registry.steam_path.as_ref()?;
        let steam_id3 = self.config.selected_steam_id3.or_else(|| {
            doc.steam_users
                .iter()
                .find(|u| u.most_recent)
                .or_else(|| doc.steam_users.first())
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
        if self.scan_in_flight {
            let prev = self.pending_rescan.unwrap_or((false, false));
            self.pending_rescan = Some((prev.0 || run_auto_sync, prev.1 || force_art_refresh));
            return;
        }
        self.scan_in_flight = true;

        let lang = self.config.language;
        self.status_banner = match (lang, run_auto_sync) {
            (UiLanguage::Vi, true) => "Đang cập nhật game & Steam...".to_string(),
            (UiLanguage::Vi, false) => "Đang tìm game...".to_string(),
            (UiLanguage::En, true) => "Updating games & Steam...".to_string(),
            (UiLanguage::En, false) => "Scanning games...".to_string(),
        };

        let config = self.config.clone();
        let paths = self.paths.clone();
        let steam_root = self
            .doctor
            .as_ref()
            .and_then(|d| d.steam_registry.steam_path.clone());
        let steam_paths = self.resolve_steam_user_paths();
        let tx = self.begin_worker();

        let _ = std::thread::Builder::new()
            .name("warp-scan-worker".into())
            .spawn(move || {
                // 1. Discover official storefront libraries (Steam Native, Epic, GOG, Xbox, Ubi, EA, Battle.net, Riot).
                let storefronts = discover_all_storefronts(steam_root.as_deref());
                let steam_libs = storefronts.steam_library_dirs;

                // 2. Scan user non-Steam folders (strictly excluding native Steam libraries to avoid duplicates).
                let folder_roots: Vec<PathBuf> = config
                    .scan_folders
                    .iter()
                    .filter(|p| !is_inside_steam_library(p, &steam_libs))
                    .cloned()
                    .collect();
                let scanned_folders = scan_game_directories(&folder_roots);

                let prev_state = StateManifest::load(&paths.state_json).unwrap_or_default();
                let mut items = Vec::new();
                let mut desired = Vec::new();
                let mut seen_keys = std::collections::BTreeSet::new();

                // 2A. User-added manual games (highest priority)
                for mg in &config.manual_games {
                    let target_trim = mg.target.trim();
                    if mg.name.trim().is_empty() || target_trim.is_empty() {
                        continue;
                    }
                    let (launch_spec, exe_path, start_dir) = match mg.launch_kind {
                        ManualLaunchKind::LauncherUri => (
                            GameLaunchSpec::LauncherUri {
                                uri: target_trim.to_string(),
                                hint_process_names: Vec::new(),
                            },
                            PathBuf::from(target_trim),
                            mg.start_dir.clone().unwrap_or_else(|| PathBuf::from(".")),
                        ),
                        ManualLaunchKind::ShortcutLnk => {
                            let lnk_path = PathBuf::from(target_trim);
                            if let Some(resolved) = resolve_windows_shortcut_lnk(&lnk_path) {
                                let dir = mg
                                    .start_dir
                                    .clone()
                                    .or(resolved.working_dir)
                                    .unwrap_or_else(|| {
                                        resolved
                                            .target_path
                                            .parent()
                                            .unwrap_or(std::path::Path::new("."))
                                            .to_path_buf()
                                    });
                                let combined_args = if mg.launch_options.trim().is_empty() {
                                    resolved.arguments
                                } else {
                                    mg.launch_options.clone()
                                };
                                (
                                    GameLaunchSpec::DirectExe {
                                        exe_path: resolved.target_path.clone(),
                                        start_dir: dir.clone(),
                                        args: combined_args,
                                    },
                                    resolved.target_path,
                                    dir,
                                )
                            } else {
                                let dir = mg.start_dir.clone().unwrap_or_else(|| {
                                    lnk_path
                                        .parent()
                                        .unwrap_or(std::path::Path::new("."))
                                        .to_path_buf()
                                });
                                (
                                    GameLaunchSpec::LauncherUri {
                                        uri: target_trim.to_string(),
                                        hint_process_names: Vec::new(),
                                    },
                                    lnk_path,
                                    dir,
                                )
                            }
                        }
                        ManualLaunchKind::DirectExe => {
                            let exe = PathBuf::from(target_trim);
                            let dir = mg.start_dir.clone().unwrap_or_else(|| {
                                exe.parent()
                                    .unwrap_or(std::path::Path::new("."))
                                    .to_path_buf()
                            });
                            (
                                GameLaunchSpec::DirectExe {
                                    exe_path: exe.clone(),
                                    start_dir: dir.clone(),
                                    args: mg.launch_options.clone(),
                                },
                                exe,
                                dir,
                            )
                        }
                    };
                    let ov = config
                        .game_overrides
                        .get(&mg.game_id)
                        .cloned()
                        .unwrap_or_default();
                    let effective_name = ov.custom_name.clone().unwrap_or_else(|| mg.name.clone());
                    let make_pe = || PeInspection {
                        arch: PeArch::X64,
                        file_description: None,
                        product_name: None,
                        imported_dlls: Vec::new(),
                        xinput_target: XInputDllTarget::XInput1_4,
                        engine_markers: Vec::new(),
                        blocking_markers: Vec::new(),
                        compatibility: CompatibilityClass::ZeroDriverXInputReady,
                    };
                    let pe = if exe_path.is_file() {
                        warp_win::pe::inspect_pe_executable(&exe_path).unwrap_or_else(|_| make_pe())
                    } else {
                        make_pe()
                    };
                    let quoted_target = quote_vdf_path(&exe_path);
                    let appid_u32 = compute_shortcut_appid(&quoted_target, &effective_name);
                    let art_opts = ArtworkFetchOptions {
                        steamgriddb_api_key: config.steamgriddb_api_key.as_deref(),
                        auto_fetch_online: config.auto_fetch_artwork && !ov.custom_art_locked,
                        force_refresh: force_art_refresh && !ov.custom_art_locked,
                        preferred_sgdb_game_id: ov.sgdb_game_id,
                    };
                    let art_set = ensure_game_artwork_with_options(
                        appid_u32,
                        &effective_name,
                        &exe_path,
                        ov.custom_cover.as_deref(),
                        &LocalArtworkCandidates::default(),
                        &paths.cache_art_dir,
                        &art_opts,
                    )
                    .ok();
                    if mg.sync_to_steam && exe_path.is_file() {
                        desired.push(DesiredSyncGame {
                            game_id: mg.game_id.clone(),
                            name: effective_name.clone(),
                            exe_path: exe_path.clone(),
                            start_dir: start_dir.clone(),
                            launch_options: ov.launch_options.clone(),
                            compatibility: pe.compatibility,
                            disable_steam_input: ov.disable_steam_input,
                            hidden: ov.hidden || mg.hidden,
                            custom_cover: ov.custom_cover.clone(),
                            art_set: art_set.clone(),
                        });
                    }
                    seen_keys.insert(effective_name.to_ascii_lowercase());
                    items.push(LibraryGameItem {
                        scanned: ScannedGame {
                            game_id: mg.game_id.clone(),
                            name: mg.name.clone(),
                            exe_path,
                            start_dir,
                            pe,
                            local_art: LocalArtworkCandidates::default(),
                        },
                        source: GameSource::ManualCustom,
                        launch_spec,
                        appid_u32,
                        hidden: ov.hidden || mg.hidden,
                        art_set,
                    });
                }

                // 2B. Storefront-discovered games (Steam Native, Epic, GOG, Xbox, Ubisoft, EA, Battle.net, Riot)
                for sg in storefronts.games {
                    let norm_name = sg.name.to_ascii_lowercase();
                    if !seen_keys.insert(norm_name) {
                        continue;
                    }
                    let ov = config
                        .game_overrides
                        .get(&sg.game_id)
                        .cloned()
                        .unwrap_or_default();
                    let effective_name = ov.custom_name.clone().unwrap_or_else(|| sg.name.clone());
                    let quoted_exe = quote_vdf_path(&sg.exe_path);
                    let appid_u32 = match sg.launch_spec {
                        GameLaunchSpec::SteamAppId { app_id } => app_id as u32,
                        _ => compute_shortcut_appid(&quoted_exe, &effective_name),
                    };
                    let art_opts = ArtworkFetchOptions {
                        steamgriddb_api_key: config.steamgriddb_api_key.as_deref(),
                        auto_fetch_online: config.auto_fetch_artwork && !ov.custom_art_locked,
                        force_refresh: force_art_refresh && !ov.custom_art_locked,
                        preferred_sgdb_game_id: ov.sgdb_game_id,
                    };
                    let art_set = ensure_game_artwork_with_options(
                        appid_u32,
                        &effective_name,
                        &sg.exe_path,
                        ov.custom_cover.as_deref(),
                        &sg.local_art,
                        &paths.cache_art_dir,
                        &art_opts,
                    )
                    .ok();
                    if sg.source.can_sync_to_steam_shortcuts() && sg.exe_path.is_file() {
                        desired.push(DesiredSyncGame {
                            game_id: sg.game_id.clone(),
                            name: effective_name,
                            exe_path: sg.exe_path.clone(),
                            start_dir: sg.install_dir.clone(),
                            launch_options: ov.launch_options.clone(),
                            compatibility: sg.pe.compatibility,
                            disable_steam_input: ov.disable_steam_input,
                            hidden: ov.hidden,
                            custom_cover: ov.custom_cover.clone(),
                            art_set: art_set.clone(),
                        });
                    }
                    items.push(LibraryGameItem {
                        scanned: ScannedGame {
                            game_id: sg.game_id,
                            name: sg.name,
                            exe_path: sg.exe_path,
                            start_dir: sg.install_dir,
                            pe: sg.pe,
                            local_art: sg.local_art,
                        },
                        source: sg.source,
                        launch_spec: sg.launch_spec,
                        appid_u32,
                        hidden: ov.hidden,
                        art_set,
                    });
                }

                // 2C. Standalone folder games (strictly non-Steam)
                for sc in scanned_folders {
                    if is_inside_steam_library(&sc.exe_path, &steam_libs) {
                        continue;
                    }
                    if !seen_keys.insert(sc.name.to_ascii_lowercase()) {
                        continue;
                    }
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

                    let launch_spec = GameLaunchSpec::DirectExe {
                        exe_path: sc.exe_path.clone(),
                        start_dir: sc.start_dir.clone(),
                        args: ov.launch_options.clone(),
                    };
                    items.push(LibraryGameItem {
                        scanned: sc,
                        source: GameSource::StandaloneFolder,
                        launch_spec,
                        appid_u32,
                        hidden: ov.hidden,
                        art_set,
                    });
                }

                items.sort_by_key(|g| g.scanned.name.to_lowercase());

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
                            Err(err) => {
                                log_error(&format!("execute_safe_sync failed: {err}"));
                                Some(match lang {
                                    UiLanguage::Vi => "Không thể đồng bộ Steam lúc này".to_string(),
                                    UiLanguage::En => "Could not sync Steam right now".to_string(),
                                })
                            }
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

                // Decode all artwork images OFF the GPUI UI thread so UI never freezes.
                let mut posters = BTreeMap::new();
                let mut heroes = BTreeMap::new();
                let mut logos = BTreeMap::new();
                for item in &items {
                    if let Some(art) = &item.art_set {
                        if let Some(tex) = load_file_to_render_image(&art.poster_path) {
                            posters.insert(item.appid_u32, tex);
                        }
                        if let Some(tex) = load_file_to_render_image(&art.hero_path) {
                            heroes.insert(item.scanned.game_id.clone(), tex);
                        }
                        if let Some(tex) = load_file_to_render_image(&art.logo_path) {
                            logos.insert(item.scanned.game_id.clone(), tex);
                        }
                    }
                }

                let backups = list_backups(&paths.backups_dir);
                log_info(&format!(
                    "Scan finished: {} games discovered ({} backups)",
                    items.len(),
                    backups.len()
                ));
                let _ = tx.send(WorkerEvent::ScanAndSyncFinished {
                    items,
                    diff_entries,
                    sync_status,
                    backups,
                    art_caches: DecodedArtCaches {
                        posters,
                        heroes,
                        logos,
                    },
                });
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
            let (long_app_id, launch_uri, launch_args) = match &g.launch_spec {
                GameLaunchSpec::SteamAppId { app_id } => (*app_id, None, String::new()),
                GameLaunchSpec::LauncherUri { uri, .. } => (0, Some(uri.clone()), String::new()),
                GameLaunchSpec::ShellAppId { aumid } => {
                    (0, Some(format!("shell:AppsFolder\\{aumid}")), String::new())
                }
                GameLaunchSpec::DirectExe { args, .. } => {
                    let effective_args = ov
                        .map(|o| o.launch_options.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| args.clone());
                    (compute_long_appid(g.appid_u32), None, effective_args)
                }
            };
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
                    launch_via_steam: matches!(g.launch_spec, GameLaunchSpec::SteamAppId { .. }),
                    exe_path: g.scanned.exe_path.clone(),
                    launch_uri,
                    launch_args,
                    art_set: g.art_set.clone(),
                },
            );
        }
        // Always include Steam Big Picture entry when Steam is detected.
        if self
            .doctor
            .as_ref()
            .is_some_and(|d| d.steam_registry.steam_path.is_some())
        {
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
        let override_args = self
            .config
            .game_overrides
            .get(game_id)
            .map(|o| o.launch_options.as_str())
            .unwrap_or("");
        let res = match &item.launch_spec {
            GameLaunchSpec::SteamAppId { app_id } => {
                NativeProcessTracker::launch_steam_rungameid(*app_id).map(|_| ())
            }
            GameLaunchSpec::LauncherUri { uri, .. } => NativeProcessTracker::launch_uri(uri),
            GameLaunchSpec::ShellAppId { aumid } => {
                NativeProcessTracker::launch_uri(&format!("shell:AppsFolder\\{aumid}"))
            }
            GameLaunchSpec::DirectExe { exe_path, args, .. } => {
                let effective = if !override_args.trim().is_empty() {
                    override_args
                } else {
                    args.as_str()
                };
                NativeProcessTracker::launch_executable(exe_path, effective)
            }
        };
        if let Err(ref e) = res {
            log_warn(&format!("launch_game_locally({display_name}) failed: {e}"));
        }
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
                if let Ok(bytes) = client.download_image_bytes(&c.thumb)
                    && let Some(tex) = decode_bytes_to_render_image(&bytes)
                {
                    thumbs.push((c.thumb.clone(), tex));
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
        let gpu_name = self.doctor.as_ref().and_then(|d| {
            d.streaming
                .adapters
                .iter()
                .find(|a| !a.is_software)
                .map(|a| a.description.clone())
        });
        let tx = self.begin_worker();
        let _ = std::thread::Builder::new()
            .name("warp-vdd-provision".into())
            .spawn(move || {
                let res =
                    warp_stream::display::provision_online_vdd(&drivers_dir, gpu_name.as_deref());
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
                        .min(16)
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
                    "escape" => {
                        st.focused_input = FocusedTextInput::None;
                    }
                    "enter" => {
                        if st.focused_input == FocusedTextInput::SgdbQuery
                            && let Some(gid) = st.selected_game_id.clone()
                        {
                            let q = st.sgdb_picker.query.clone();
                            st.spawn_sgdb_search(gid, q);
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
                        FocusedTextInput::ManualName => {
                            st.manual_form.name.pop();
                        }
                        FocusedTextInput::ManualTarget => {
                            st.manual_form.target.pop();
                        }
                        FocusedTextInput::ManualArgs => {
                            st.manual_form.args.pop();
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
                                FocusedTextInput::ManualName => {
                                    st.manual_form.name.push_str(text);
                                }
                                FocusedTextInput::ManualTarget => {
                                    st.manual_form.target.push_str(text);
                                }
                                FocusedTextInput::ManualArgs => {
                                    st.manual_form.args.push_str(text);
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
        let st_title_theme = state_entity.clone();
        let st_title_qr = state_entity.clone();
        let st_title_close = state_entity.clone();
        let titlebar = orbital_titlebar(
            &strings,
            &st.icons,
            &st.host_name,
            paired.len(),
            is_streaming,
            move |_, cx| {
                st_title_theme.update(cx, |s, cx| {
                    s.config.theme_mode = match s.config.theme_mode {
                        crate::config::ThemeMode::Dark => crate::config::ThemeMode::Light,
                        crate::config::ThemeMode::Light => crate::config::ThemeMode::Dark,
                    };
                    crate::gui::theme::set_active_theme(s.config.theme_mode);
                    s.save_config();
                    cx.notify();
                });
            },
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
                let (min_to_tray, has_tray, allow_exit) = {
                    let s = st_title_close.read(cx);
                    (
                        s.config.minimize_to_tray_on_close,
                        s.tray.is_some(),
                        s.allow_exit,
                    )
                };
                if min_to_tray && has_tray && !allow_exit {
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
                    if tab == ActiveTab::LinkQr
                        && (s.qr_payload.is_none()
                            || s.qr_expires_at.is_none_or(|exp| exp <= Instant::now()))
                    {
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
                                    s.manual_form.open = false;
                                    s.select_library_game(gid);
                                    s.active_tab = ActiveTab::Library;
                                }
                                StationAction::OneClickSetup => {
                                    s.run_one_click_recommended_setup();
                                }
                                StationAction::AllowFirewall => {
                                    s.spawn_allow_firewall();
                                }
                                StationAction::AddFolder => {
                                    s.spawn_pick_folder();
                                }
                                StationAction::SetFocusDpiScale(pct) => {
                                    s.config.focus_dpi_scale_percent = pct;
                                    s.save_config();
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
                    &st.manual_form,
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
                                    s.spawn_pick_folder();
                                }
                                LibraryAction::OpenManualAdd => {
                                    s.manual_form.open = true;
                                    s.focused_input = FocusedTextInput::ManualName;
                                }
                                LibraryAction::CloseManualAdd => {
                                    s.manual_form.open = false;
                                    s.focused_input = FocusedTextInput::None;
                                }
                                LibraryAction::PickManualFile => {
                                    s.spawn_pick_manual_file();
                                }
                                LibraryAction::SaveManualGame => {
                                    let name = s.manual_form.name.trim().to_string();
                                    let target = s.manual_form.target.trim().to_string();
                                    if !name.is_empty() && !target.is_empty() {
                                        let lower = target.to_ascii_lowercase();
                                        let launch_kind = if lower.contains("://")
                                            || lower.starts_with("shell:")
                                        {
                                            ManualLaunchKind::LauncherUri
                                        } else if lower.ends_with(".lnk") {
                                            ManualLaunchKind::ShortcutLnk
                                        } else {
                                            ManualLaunchKind::DirectExe
                                        };
                                        let start_dir =
                                            if matches!(launch_kind, ManualLaunchKind::LauncherUri)
                                            {
                                                None
                                            } else {
                                                std::path::Path::new(&target)
                                                    .parent()
                                                    .map(std::path::Path::to_path_buf)
                                            };
                                        let hash =
                                            crc32fast::hash(format!("{name}|{target}").as_bytes());
                                        let game_id = format!("manual_{hash:08x}");
                                        s.config.manual_games.retain(|g| g.game_id != game_id);
                                        s.config.manual_games.push(ManualGameEntry {
                                            game_id,
                                            name,
                                            target,
                                            launch_kind,
                                            start_dir,
                                            launch_options: s.manual_form.args.trim().to_string(),
                                            sync_to_steam: false,
                                            hidden: false,
                                        });
                                        s.manual_form = ManualAddFormState::default();
                                        s.focused_input = FocusedTextInput::None;
                                        s.save_config();
                                        s.spawn_scan_and_optional_sync(false, false);
                                    }
                                }
                                LibraryAction::RemoveManualGame(gid) => {
                                    s.config.manual_games.retain(|g| g.game_id != gid);
                                    s.selected_game_id = None;
                                    s.save_config();
                                    s.spawn_scan_and_optional_sync(false, false);
                                }
                                LibraryAction::RescanAndSync => {
                                    s.spawn_scan_and_optional_sync(false, false);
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
                                    s.spawn_pick_cover(gid);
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
                    st.is_busy,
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
                                    s.spawn_pick_folder();
                                }
                                SyncAction::RemoveFolder(idx) => {
                                    if idx < s.config.scan_folders.len() {
                                        s.config.scan_folders.remove(idx);
                                        s.save_config();
                                        s.rebuild_watcher();
                                        s.spawn_scan_and_optional_sync(false, false);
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
                let empty_users = Vec::new();
                let steam_users = st
                    .doctor
                    .as_ref()
                    .map(|d| &d.steam_users)
                    .unwrap_or(&empty_users);
                render_settings_view(
                    &strings,
                    &st.icons,
                    &st.config,
                    steam_users,
                    st.start_with_windows,
                    st.firewall_allowed,
                    st.vdd_ready,
                    host_version,
                    st.release_info.as_ref(),
                    &st.update_status,
                    st.focused_input,
                    st.is_busy || st.doctor_checking,
                    move |act, _, cx| {
                        st_cb.update(cx, |s, cx| {
                            match act {
                                SettingsAction::SetLanguage(lang) => {
                                    s.config.language = lang;
                                    s.save_config();
                                    // Update the single persistent tray icon in place (never recreate global handlers).
                                    if let Some(tray) = &mut s.tray {
                                        tray.set_language(lang);
                                    }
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
                                SettingsAction::SetFocusDpiScale(pct) => {
                                    s.config.focus_dpi_scale_percent = pct.clamp(100, 200);
                                    s.save_config();
                                }
                                SettingsAction::RefreshDoctor => {
                                    s.spawn_doctor_check(true);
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

#[cfg(target_os = "windows")]
fn apply_hwnd_app_icon(title: &str) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowThreadProcessId, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED,
        LoadImageW, SendMessageW, WM_SETICON,
    };
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: Looks up our process's GPUI top-level window by title+PID and applies embedded `warpstation.ico`.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title_w.as_ptr());
        if hwnd.is_null() {
            return;
        }
        let mut owner_pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut owner_pid);
        if owner_pid != std::process::id() {
            return;
        }
        let hinst = GetModuleHandleW(std::ptr::null());
        let res_id_1 = std::ptr::without_provenance::<u16>(1);
        let big = LoadImageW(hinst, res_id_1, IMAGE_ICON, 48, 48, LR_SHARED);
        let small = LoadImageW(hinst, res_id_1, IMAGE_ICON, 16, 16, LR_SHARED);
        if !big.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big as isize);
        }
        if !small.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
        }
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
                let (min_to_tray, has_tray, allow_exit) = {
                    let s = state_for_close.read(cx);
                    (
                        s.config.minimize_to_tray_on_close,
                        s.tray.is_some(),
                        s.allow_exit,
                    )
                };
                if min_to_tray && has_tray && !allow_exit {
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
pub fn run_gui(
    paths: PortablePaths,
    start_minimized: bool,
    instance_guard: Arc<SingleInstanceGuard>,
) -> Result<(), String> {
    let init_err: Arc<std::sync::Mutex<Option<String>>> = Arc::new(std::sync::Mutex::new(None));
    let init_err_run = Arc::clone(&init_err);
    let app = gpui::Application::with_platform(gpui_platform::current_platform(false))
        .with_quit_mode(QuitMode::Explicit);
    app.run(move |cx| {
        register_embedded_fonts(cx);
        let initial_state = match WarpHostState::new(paths, start_minimized) {
            Ok(s) => s,
            Err(err) => {
                log_error(&format!("WarpHostState::new failed: {err}"));
                if let Ok(mut g) = init_err_run.lock() {
                    *g = Some(err);
                }
                cx.quit();
                return;
            }
        };
        let state = cx.new(|_| initial_state);

        if !start_minimized {
            open_console_window(&state, cx);
        }

        #[cfg(target_os = "windows")]
        let mut icon_applied = false;
        let state_bg = state.clone();
        let guard_bg = Arc::clone(&instance_guard);
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(75))
                    .await;
                cx.update(|cx| {
                    let mut reopen_window = guard_bg.poll_show_requested();
                    let mut quit_now = false;
                    let mut staged_update: Option<StagedHostUpdate> = None;

                    #[cfg(target_os = "windows")]
                    if !icon_applied && state_bg.read(cx).window_handle.is_some() {
                        apply_hwnd_app_icon("WarpStation");
                        icon_applied = true;
                    }

                    let window_is_active = state_bg
                        .read(cx)
                        .window_handle
                        .and_then(|h| h.update(cx, |_, window, _| window.is_window_active()).ok())
                        .unwrap_or(false);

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
                                WorkerEvent::DoctorFinished {
                                    report,
                                    vdd_ready,
                                    announce,
                                } => {
                                    let is_first = st.doctor.is_none();
                                    st.doctor_checking = false;
                                    log_info(&format!(
                                        "Doctor finished: steam_found={}, vdd_ready={vdd_ready}",
                                        report.steam_registry.steam_path.is_some()
                                    ));
                                    st.doctor = Some(*report);
                                    st.vdd_ready = vdd_ready;
                                    if is_first {
                                        st.spawn_scan_and_optional_sync(false, false);
                                    } else {
                                        st.sync_server_catalog();
                                    }
                                    if announce {
                                        st.status_banner = match lang {
                                            UiLanguage::Vi => "Đã kiểm tra lại hệ thống".into(),
                                            UiLanguage::En => "System rechecked".into(),
                                        };
                                    }
                                }
                                WorkerEvent::ScanAndSyncFinished {
                                    items,
                                    diff_entries,
                                    sync_status,
                                    backups,
                                    art_caches,
                                } => {
                                    st.scan_in_flight = false;
                                    st.games = items;
                                    st.diff_entries = diff_entries;
                                    st.backups = backups;
                                    st.poster_cache = art_caches.posters;
                                    st.hero_cache = art_caches.heroes;
                                    st.logo_cache = art_caches.logos;
                                    st.clamp_home_focus();
                                    st.sync_server_catalog();
                                    st.status_banner = sync_status.unwrap_or_else(|| {
                                        let count = st.games.iter().filter(|g| !g.hidden).count();
                                        match lang {
                                            UiLanguage::Vi => format!("{count} game sẵn sàng"),
                                            UiLanguage::En => format!("{count} games ready"),
                                        }
                                    });
                                    if let Some((sync_steam, force_art)) = st.pending_rescan.take()
                                    {
                                        st.spawn_scan_and_optional_sync(sync_steam, force_art);
                                    }
                                }
                                WorkerEvent::FolderPicked(Some(folder)) => {
                                    if !st.config.scan_folders.contains(&folder) {
                                        st.config.scan_folders.push(folder);
                                        st.save_config();
                                        st.rebuild_watcher();
                                        st.spawn_scan_and_optional_sync(false, false);
                                    }
                                }
                                WorkerEvent::FolderPicked(None) => {}
                                WorkerEvent::CoverPicked {
                                    game_id,
                                    path: Some(img_path),
                                } => {
                                    let ov = st.config.game_overrides.entry(game_id).or_default();
                                    ov.custom_cover = Some(img_path);
                                    ov.custom_art_locked = true;
                                    st.save_config();
                                    st.spawn_scan_and_optional_sync(false, false);
                                }
                                WorkerEvent::CoverPicked { path: None, .. } => {}
                                WorkerEvent::ManualFilePicked(Some(file)) => {
                                    st.manual_form.open = true;
                                    if st.manual_form.name.trim().is_empty()
                                        && let Some(stem) =
                                            file.file_stem().and_then(|s| s.to_str())
                                    {
                                        st.manual_form.name = stem.to_string();
                                    }
                                    st.manual_form.target = file.to_string_lossy().to_string();
                                }
                                WorkerEvent::ManualFilePicked(None) => {}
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
                                        for (url, tex) in thumbs {
                                            st.thumb_cache.insert(url, tex);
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
                                    Err(e) => {
                                        log_warn(&format!("Update check failed: {e}"));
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
                                    Err(e) => {
                                        log_error(&format!("Update download failed: {e}"));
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
                                WorkerEvent::VddXmlWritten(res) => {
                                    if let Err(e) = res {
                                        log_warn(&format!("write_vdd_settings_xml failed: {e}"));
                                    }
                                }
                                WorkerEvent::VddProvisionFinished(res) => {
                                    match &res {
                                        Ok(msg) => {
                                            log_info(&format!("VDD provision ok: {msg}"));
                                            st.status_banner = match lang {
                                                UiLanguage::Vi => {
                                                    "Màn hình ảo đã sẵn sàng".to_string()
                                                }
                                                UiLanguage::En => {
                                                    "Virtual display is ready".to_string()
                                                }
                                            };
                                        }
                                        Err(e) => {
                                            log_error(&format!("VDD provision failed: {e}"));
                                            st.status_banner = match lang {
                                                UiLanguage::Vi => {
                                                    format!("Chưa cài được màn hình ảo: {e}")
                                                }
                                                UiLanguage::En => {
                                                    format!("Virtual display setup failed: {e}")
                                                }
                                            };
                                        }
                                    }
                                    st.spawn_doctor_check(false);
                                }
                            }
                        }

                        if st.last_watch_poll.elapsed() >= Duration::from_secs(2) {
                            st.last_watch_poll = Instant::now();
                            if let Some(watcher) = &st.watcher
                                && watcher.poll_changed()
                                && !st.scan_in_flight
                            {
                                // Background file change triggers read-only rescan (never kills Steam!).
                                st.spawn_scan_and_optional_sync(false, false);
                                changed = true;
                            }
                        }

                        if st.window_handle.is_some() {
                            if st.active_tab == ActiveTab::LinkQr {
                                let secs_left = st
                                    .qr_expires_at
                                    .map(|exp| {
                                        exp.saturating_duration_since(Instant::now()).as_secs()
                                    })
                                    .unwrap_or(0);
                                if secs_left == 0 {
                                    st.refresh_qr_payload();
                                    st.last_qr_secs_left = u64::MAX;
                                    changed = true;
                                } else if secs_left != st.last_qr_secs_left {
                                    // Throttle redraw to 1 Hz instead of full redraw every 75ms!
                                    st.last_qr_secs_left = secs_left;
                                    changed = true;
                                }
                            }
                            if !is_streaming && window_is_active {
                                for nav_ev in st.gamepad_poller.poll() {
                                    st.handle_nav_event(nav_ev);
                                    changed = true;
                                }
                            } else {
                                st.gamepad_poller.reset();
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
                        #[cfg(target_os = "windows")]
                        {
                            icon_applied = false;
                        }
                    }
                });
            }
        })
        .detach();
    });
    if let Ok(mut g) = init_err.lock()
        && let Some(err) = g.take()
    {
        return Err(err);
    }
    Ok(())
}
