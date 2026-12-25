//! WARP-BOY // ORBITAL CONSOLE design tokens, font registration, icon atlas, and gamer-friendly Vi/En strings.

use std::borrow::Cow;
use std::sync::Arc;

use gpui::{App, Hsla, RenderImage, rgba};
use image::{Frame, ImageBuffer, Rgba};
use qrcode::{EcLevel, QrCode};
use warp_steam::artwork::EMBEDDED_FONT_BYTES;

use crate::config::{ThemeMode, UiLanguage};

use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE_THEME_IS_LIGHT: AtomicBool = AtomicBool::new(false);

/// Switches the active global GPUI color palette between Dark and Light mode.
pub fn set_active_theme(mode: ThemeMode) {
    ACTIVE_THEME_IS_LIGHT.store(matches!(mode, ThemeMode::Light), Ordering::Relaxed);
}

/// Returns `true` when Light Mode is currently active.
#[must_use]
pub fn is_light_theme() -> bool {
    ACTIVE_THEME_IS_LIGHT.load(Ordering::Relaxed)
}

// ============================================================================
// Unified Violet x Emerald Palette (Dark & Light, 1:1 synced with Android)
// ============================================================================

#[inline]
pub fn c_void_canvas() -> Hsla {
    if is_light_theme() {
        rgba(0xF6F4_FBFF).into()
    } else {
        rgba(0x0A08_12FF).into()
    }
}

#[inline]
pub fn c_orbital_slate() -> Hsla {
    if is_light_theme() {
        rgba(0xFFFF_FFFF).into()
    } else {
        rgba(0x1310_20FF).into()
    }
}

#[inline]
pub fn c_cartridge_bay() -> Hsla {
    if is_light_theme() {
        rgba(0xEDE9_FEFF).into()
    } else {
        rgba(0x1A15_2CFF).into()
    }
}

#[inline]
pub fn c_surface_hover() -> Hsla {
    if is_light_theme() {
        rgba(0xE2DC_F8FF).into()
    } else {
        rgba(0x241D_3BFF).into()
    }
}

#[inline]
pub fn c_hairline() -> Hsla {
    if is_light_theme() {
        rgba(0xD8D0_ECFF).into()
    } else {
        rgba(0x2D24_48FF).into()
    }
}

/// Primary brand accent for text/borders: Luminous Violet (Dark, >=5.5:1) / Royal Violet (Light, >=5.7:1).
#[inline]
pub fn c_phosphor_mint() -> Hsla {
    if is_light_theme() {
        rgba(0x7C3A_EDFF).into()
    } else {
        rgba(0xA78B_FAFF).into()
    }
}

/// Secondary / Live status accent: Emerald (Dark, >=9:1) / Deep Jade (Light, >=5.5:1).
#[inline]
pub fn c_ion_cyan() -> Hsla {
    if is_light_theme() {
        rgba(0x0478_57FF).into()
    } else {
        rgba(0x34D3_99FF).into()
    }
}

#[inline]
pub fn c_nebula_amber() -> Hsla {
    if is_light_theme() {
        rgba(0xB453_09FF).into()
    } else {
        rgba(0xFBBF_24FF).into()
    }
}

#[inline]
pub fn c_nova_coral() -> Hsla {
    if is_light_theme() {
        rgba(0xBE12_3CFF).into()
    } else {
        rgba(0xFB71_85FF).into()
    }
}

#[inline]
pub fn c_starlight() -> Hsla {
    if is_light_theme() {
        rgba(0x1812_2BFF).into()
    } else {
        rgba(0xF5F3_FFFF).into()
    }
}

#[inline]
pub fn c_nebula_muted() -> Hsla {
    if is_light_theme() {
        rgba(0x5B52_73FF).into()
    } else {
        rgba(0xADA6_C9FF).into()
    }
}

/// Solid rich accent button background providing >=5.7:1 contrast with white text in BOTH modes.
#[inline]
pub fn c_primary_fill() -> Hsla {
    if is_light_theme() {
        rgba(0x6D28_D9FF).into()
    } else {
        rgba(0x7C3A_EDFF).into()
    }
}

/// High-contrast text color placed on solid primary/danger accent buttons.
#[inline]
pub fn c_on_accent() -> Hsla {
    rgba(0xFFFF_FFFF).into()
}

#[inline]
pub fn with_alpha(color: Hsla, alpha: f32) -> Hsla {
    Hsla { a: alpha, ..color }
}

const APP_ICON_PNG: &[u8] = include_bytes!("../../../../../assets/icons/app_icon_256.png");
const UI_STATION_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_station.png");
const UI_LIBRARY_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_library.png");
const UI_QR_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_qr.png");
const UI_STEAM_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_steam.png");
const UI_SETTINGS_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_settings.png");
const UI_GAMEPAD_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_gamepad.png");
const UI_ART_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_art.png");
const UI_UPDATE_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_update.png");
const UI_FOCUS_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_focus.png");

/// Registers Vietnamese-capable `Be Vietnam Pro` font with GPUI's text system.
pub fn register_embedded_fonts(cx: &App) {
    let _ = cx
        .text_system()
        .add_fonts(vec![Cow::Borrowed(EMBEDDED_FONT_BYTES)]);
}

/// Converts an RGBA8 `image::RgbaImage` into a BGRA `gpui::RenderImage` for GPU upload.
#[must_use]
pub fn rgba_to_render_image(mut img: ImageBuffer<Rgba<u8>, Vec<u8>>) -> Arc<RenderImage> {
    // GPUI RenderImage expects BGRA pixel order on all platforms.
    for px in img.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Arc::new(RenderImage::new([Frame::new(img)]))
}

/// Decodes PNG/JPEG/WebP/ICO bytes into a GPUI `RenderImage` with dimension/memory safety guards.
pub fn decode_bytes_to_render_image(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    if !crate::gui::safe_worker::validate_image_buffer(rgba.width(), rgba.height(), 2048) {
        crate::logger::log_warn(&format!(
            "Rejected oversized/invalid RenderImage buffer ({}x{})",
            rgba.width(),
            rgba.height()
        ));
        return None;
    }
    Some(rgba_to_render_image(rgba))
}

/// Loads an image file from disk into a GPUI `RenderImage` with dimension/memory safety guards.
pub fn load_file_to_render_image(path: &std::path::Path) -> Option<Arc<RenderImage>> {
    let rgba = image::open(path).ok()?.to_rgba8();
    if !crate::gui::safe_worker::validate_image_buffer(rgba.width(), rgba.height(), 2048) {
        crate::logger::log_warn(&format!(
            "Rejected oversized/invalid image file {:?} ({}x{})",
            path,
            rgba.width(),
            rgba.height()
        ));
        return None;
    }
    Some(rgba_to_render_image(rgba))
}

/// Renders a crisp high-contrast QR code (`warpstation://pair/v1?...`) into a GPUI `RenderImage`.
#[must_use]
pub fn generate_qr_render_image(uri: &str) -> Option<Arc<RenderImage>> {
    let code = QrCode::with_error_correction_level(uri.as_bytes(), EcLevel::M).ok()?;
    let qr_w = code.width();
    let colors = code.to_colors();
    let quiet = 4usize;
    let scale = 8usize;
    let total_modules = qr_w + quiet * 2;
    let px_size = (total_modules * scale) as u32;
    let mut bgra = vec![255u8; (px_size * px_size * 4) as usize];
    for my in 0..qr_w {
        for mx in 0..qr_w {
            if matches!(colors[my * qr_w + mx], qrcode::Color::Dark) {
                let start_x = (mx + quiet) * scale;
                let start_y = (my + quiet) * scale;
                for dy in 0..scale {
                    for dx in 0..scale {
                        let idx = ((start_y + dy) * px_size as usize + (start_x + dx)) * 4;
                        // GPUI RenderImage expects BGRA byte order (`#07090F` -> [0x0F, 0x09, 0x07, 0xFF]).
                        bgra[idx] = 15;
                        bgra[idx + 1] = 9;
                        bgra[idx + 2] = 7;
                        bgra[idx + 3] = 255;
                    }
                }
            }
        }
    }
    let img = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(px_size, px_size, bgra)?;
    Some(Arc::new(RenderImage::new([Frame::new(img)])))
}

/// Preloaded GPU `RenderImage` icons for the Console UI.
#[derive(Clone)]
pub struct IconAtlas {
    pub logo: Arc<RenderImage>,
    pub station: Arc<RenderImage>,
    pub library: Arc<RenderImage>,
    pub qr: Arc<RenderImage>,
    pub steam: Arc<RenderImage>,
    pub settings: Arc<RenderImage>,
    pub gamepad: Arc<RenderImage>,
    pub art: Arc<RenderImage>,
    pub update: Arc<RenderImage>,
    pub focus: Arc<RenderImage>,
}

impl IconAtlas {
    pub fn load() -> Result<Self, String> {
        let dec = |name: &str, bytes: &[u8]| {
            decode_bytes_to_render_image(bytes)
                .ok_or_else(|| format!("failed to decode embedded icon {name}"))
        };
        Ok(Self {
            logo: dec("app_icon_256", APP_ICON_PNG)?,
            station: dec("ui_station", UI_STATION_PNG)?,
            library: dec("ui_library", UI_LIBRARY_PNG)?,
            qr: dec("ui_qr", UI_QR_PNG)?,
            steam: dec("ui_steam", UI_STEAM_PNG)?,
            settings: dec("ui_settings", UI_SETTINGS_PNG)?,
            gamepad: dec("ui_gamepad", UI_GAMEPAD_PNG)?,
            art: dec("ui_art", UI_ART_PNG)?,
            update: dec("ui_update", UI_UPDATE_PNG)?,
            focus: dec("ui_focus", UI_FOCUS_PNG)?,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct UiStrings {
    pub lang: UiLanguage,
    pub tab_home: &'static str,
    pub tab_library: &'static str,
    pub tab_qr: &'static str,
    pub tab_sync: &'static str,
    pub tab_system: &'static str,
    pub nav_tagline: &'static str,
    pub status_playing: &'static str,
    pub status_ready_qr: &'static str,
    pub link_phone_qr: &'static str,
    pub warp_in_launch: &'static str,
    pub inspect_details: &'static str,
    pub game_info_title: &'static str,
    pub one_click_setup: &'static str,
    pub add_folder: &'static str,
    pub add_manual_game: &'static str,
    pub manual_game_title: &'static str,
    pub manual_name_placeholder: &'static str,
    pub manual_target_placeholder: &'static str,
    pub manual_args_placeholder: &'static str,
    pub manual_pick_file: &'static str,
    pub manual_save: &'static str,
    pub manual_remove: &'static str,
    pub doctor_checking: &'static str,
    pub rescan_sync: &'static str,
    pub game_folders_title: &'static str,
    pub steam_list_title: &'static str,
    pub steam_list_empty: &'static str,
    pub backups_title: &'static str,
    pub refresh_backups: &'static str,
    pub restore_backup: &'static str,
    pub no_backups_hint: &'static str,
    pub diff_add: &'static str,
    pub diff_update: &'static str,
    pub diff_keep: &'static str,
    pub diff_warn: &'static str,
    pub no_folders_hint: &'static str,
    pub no_games_hint: &'static str,
    pub filter_controller: &'static str,
    pub show_hidden: &'static str,
    pub compat_controller: &'static str,
    pub compat_kb_mouse: &'static str,
    pub compat_notice: &'static str,
    pub launch_args: &'static str,
    pub launch_args_placeholder: &'static str,
    pub disable_steam_input: &'static str,
    pub on_label: &'static str,
    pub off_label: &'static str,
    pub pick_cover: &'static str,
    pub change_cover_title: &'static str,
    pub find_label: &'static str,
    pub slot_poster: &'static str,
    pub slot_hero: &'static str,
    pub slot_logo: &'static str,
    pub hide_game: &'static str,
    pub unhide_game: &'static str,
    pub language_label: &'static str,
    pub auto_sync_startup: &'static str,
    pub minimize_to_tray: &'static str,
    pub start_with_windows: &'static str,
    pub updates_title: &'static str,
    pub check_updates: &'static str,
    pub update_now: &'static str,
    pub up_to_date: &'static str,
    pub allow_firewall: &'static str,
    pub firewall_ok: &'static str,
    pub firewall_warn: &'static str,
    pub virtual_display_title: &'static str,
    pub virtual_display_ready: &'static str,
    pub virtual_display_missing: &'static str,
    pub virtual_display_setup: &'static str,
    pub focus_dpi_label: &'static str,
    pub recheck_label: &'static str,
    pub artwork_and_steam_title: &'static str,
    pub auto_fetch_art: &'static str,
    pub sgdb_key_placeholder: &'static str,
    pub steam_account_label: &'static str,
    pub search_games_hint: &'static str,
    pub recent_games: &'static str,
    pub linked_devices: &'static str,
    pub device_linked_badge: &'static str,
    pub no_linked_devices: &'static str,
    pub refresh_qr: &'static str,
    pub revoke_device: &'static str,
    pub qr_subtitle: &'static str,
    pub qr_refresh_in: &'static str,
    pub server_error_banner: &'static str,
    pub hint_select: &'static str,
    pub hint_inspect: &'static str,
    pub hint_qr: &'static str,
    pub hint_tabs: &'static str,
    pub hint_back: &'static str,
    pub ready_banner: &'static str,
    pub no_art_found: &'static str,
}

#[must_use]
pub const fn ui_strings(lang: UiLanguage) -> UiStrings {
    match lang {
        UiLanguage::Vi => UiStrings {
            lang,
            tab_home: "Trang chủ",
            tab_library: "Thư viện",
            tab_qr: "Kết nối",
            tab_sync: "Steam",
            tab_system: "Cài đặt",
            nav_tagline: "Quét QR là chơi",
            status_playing: "Đang chơi",
            status_ready_qr: "Chờ kết nối",
            link_phone_qr: "Kết nối điện thoại",
            warp_in_launch: "CHƠI NGAY",
            inspect_details: "Chi tiết",
            game_info_title: "Thông tin game",
            one_click_setup: "Thiết lập nhanh",
            add_folder: "+ Thư mục",
            add_manual_game: "+ Thêm game",
            manual_game_title: "Thêm game thủ công",
            manual_name_placeholder: "Tên game...",
            manual_target_placeholder: "Đường dẫn .exe / .lnk hoặc liên kết mở game (vd: epic://...)",
            manual_args_placeholder: "Tham số (tuỳ chọn, vd: -fullscreen)",
            manual_pick_file: "Chọn .exe / .lnk",
            manual_save: "Lưu game",
            manual_remove: "Xoá game này",
            doctor_checking: "Đang kiểm tra phần cứng...",
            rescan_sync: "Đồng bộ Steam",
            game_folders_title: "Thư mục chứa game",
            steam_list_title: "Trạng thái đồng bộ Steam",
            steam_list_empty: "Chưa có thay đổi nào cần đồng bộ sang Steam.",
            backups_title: "Bản sao lưu",
            refresh_backups: "Làm mới",
            restore_backup: "Khôi phục",
            no_backups_hint: "Chưa có bản sao lưu nào.",
            diff_add: "Mới",
            diff_update: "Cập nhật",
            diff_keep: "Sẵn sàng",
            diff_warn: "Lưu ý",
            no_folders_hint: "Chưa có thư mục game. Bấm \"Thiết lập nhanh\" hoặc \"+ Thêm thư mục\".",
            no_games_hint: "Chưa có game nào. Hãy thêm thư mục chứa game để bắt đầu chơi.",
            filter_controller: "Tay cầm",
            show_hidden: "Game ẩn",
            compat_controller: "Tay cầm",
            compat_kb_mouse: "Chuột & Phím",
            compat_notice: "Lưu ý",
            launch_args: "Tuỳ chọn mở game",
            launch_args_placeholder: "Ví dụ: -fullscreen",
            disable_steam_input: "Dùng tay cầm WarpStation",
            on_label: "Bật",
            off_label: "Tắt",
            pick_cover: "Chọn ảnh từ máy",
            change_cover_title: "Đổi ảnh bìa",
            find_label: "Tìm",
            slot_poster: "Ảnh dọc",
            slot_hero: "Ảnh nền",
            slot_logo: "Logo",
            hide_game: "Ẩn game",
            unhide_game: "Hiện lại",
            language_label: "Ngôn ngữ",
            auto_sync_startup: "Tự đồng bộ Steam khi mở",
            minimize_to_tray: "Chạy ngầm khi đóng cửa sổ",
            start_with_windows: "Mở cùng Windows",
            updates_title: "Cập nhật",
            check_updates: "Kiểm tra",
            update_now: "Cập nhật ngay",
            up_to_date: "Đã mới nhất",
            allow_firewall: "Cho phép kết nối",
            firewall_ok: "Mạng sẵn sàng",
            firewall_warn: "Cần cho phép kết nối qua mạng",
            virtual_display_title: "Màn hình chơi game",
            virtual_display_ready: "Sẵn sàng tự tắt màn hình PC khi chơi trên điện thoại.",
            virtual_display_missing: "Cài đặt để tự tối ưu màn hình khi chơi trên điện thoại.",
            virtual_display_setup: "Cài đặt màn hình ảo",
            focus_dpi_label: "Tỉ lệ phóng to (FOCUS)",
            recheck_label: "Kiểm tra lại",
            artwork_and_steam_title: "Ảnh bìa & Tài khoản Steam",
            auto_fetch_art: "Tự tải ảnh bìa đẹp",
            sgdb_key_placeholder: "Mã SteamGridDB (không bắt buộc)",
            steam_account_label: "Tài khoản Steam",
            search_games_hint: "Tìm tên game...",
            recent_games: "Chơi gần đây",
            linked_devices: "Thiết bị đã kết nối",
            device_linked_badge: "Đã ghép",
            no_linked_devices: "Chưa có điện thoại nào. Mở WarpStation trên điện thoại và quét mã QR bên trên.",
            refresh_qr: "Đổi mã QR",
            revoke_device: "Gỡ",
            qr_subtitle: "Mở WarpStation trên điện thoại và hướng camera vào mã QR để chơi ngay.",
            qr_refresh_in: "Tự làm mới sau",
            server_error_banner: "Không khởi động được kết nối. Hãy mở lại WarpStation.",
            hint_select: "Chơi",
            hint_inspect: "Chi tiết",
            hint_qr: "Kết nối",
            hint_tabs: "Chuyển mục",
            hint_back: "Quay lại",
            ready_banner: "Sẵn sàng chơi",
            no_art_found: "Không tìm thấy ảnh phù hợp",
        },
        UiLanguage::En => UiStrings {
            lang,
            tab_home: "Home",
            tab_library: "Library",
            tab_qr: "Connect",
            tab_sync: "Steam",
            tab_system: "Settings",
            nav_tagline: "Scan QR & Play",
            status_playing: "Playing",
            status_ready_qr: "Ready to link",
            link_phone_qr: "Link Phone",
            warp_in_launch: "PLAY NOW",
            inspect_details: "Details",
            game_info_title: "Game Info",
            one_click_setup: "Quick Setup",
            add_folder: "+ Folder",
            add_manual_game: "+ Add Game",
            manual_game_title: "Add Game Manually",
            manual_name_placeholder: "Game title...",
            manual_target_placeholder: ".exe / .lnk path or launch link (e.g. epic://...)",
            manual_args_placeholder: "Arguments (optional, e.g. -fullscreen)",
            manual_pick_file: "Browse .exe / .lnk",
            manual_save: "Save Game",
            manual_remove: "Remove Game",
            doctor_checking: "Checking hardware...",
            rescan_sync: "Sync to Steam",
            game_folders_title: "Game Folders",
            steam_list_title: "Steam Library Status",
            steam_list_empty: "No pending changes to sync to Steam.",
            backups_title: "Backups",
            refresh_backups: "Refresh",
            restore_backup: "Restore",
            no_backups_hint: "No backups yet.",
            diff_add: "New",
            diff_update: "Update",
            diff_keep: "Ready",
            diff_warn: "Notice",
            no_folders_hint: "No game folders yet. Click \"Quick Setup\" or \"+ Add Folder\".",
            no_games_hint: "No games found yet. Add a game folder to start playing.",
            filter_controller: "Controller",
            show_hidden: "Hidden",
            compat_controller: "Controller",
            compat_kb_mouse: "KB & Mouse",
            compat_notice: "Notice",
            launch_args: "Launch Options",
            launch_args_placeholder: "Example: -fullscreen",
            disable_steam_input: "Use WarpStation Controller",
            on_label: "On",
            off_label: "Off",
            pick_cover: "Pick Cover Image",
            change_cover_title: "Change Artwork",
            find_label: "Search",
            slot_poster: "Poster",
            slot_hero: "Banner",
            slot_logo: "Logo",
            hide_game: "Hide Game",
            unhide_game: "Unhide",
            language_label: "Language",
            auto_sync_startup: "Sync Steam on startup",
            minimize_to_tray: "Keep running in tray when closed",
            start_with_windows: "Start with Windows",
            updates_title: "Updates",
            check_updates: "Check",
            update_now: "Update Now",
            up_to_date: "Up to date",
            allow_firewall: "Allow Connection",
            firewall_ok: "Network Ready",
            firewall_warn: "Allow network access so your phone can connect",
            virtual_display_title: "Gaming Display",
            virtual_display_ready: "Ready to optimize your screen while playing on phone.",
            virtual_display_missing: "Install to automatically optimize screen size for phone play.",
            virtual_display_setup: "Set Up Virtual Display",
            focus_dpi_label: "FOCUS Display Scale",
            recheck_label: "Recheck",
            artwork_and_steam_title: "Artwork & Steam Account",
            auto_fetch_art: "Auto-fetch cover art",
            sgdb_key_placeholder: "SteamGridDB key (optional)",
            steam_account_label: "Steam Account",
            search_games_hint: "Search games...",
            recent_games: "Jump Back In",
            linked_devices: "Linked Phones",
            device_linked_badge: "Linked",
            no_linked_devices: "No phone linked yet. Open WarpStation on your phone and scan the QR code above.",
            refresh_qr: "New QR Code",
            revoke_device: "Remove",
            qr_subtitle: "Open WarpStation on your phone and aim at this QR code to play right away.",
            qr_refresh_in: "Refreshes in",
            server_error_banner: "Could not start connection service. Please restart WarpStation.",
            hint_select: "Play",
            hint_inspect: "Details",
            hint_qr: "Connect",
            hint_tabs: "Switch Tab",
            hint_back: "Back",
            ready_banner: "Ready to play",
            no_art_found: "No matching artwork found",
        },
    }
}
