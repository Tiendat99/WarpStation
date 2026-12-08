//! Dark modern theme, rounded styling, embedded Vietnamese-capable font setup, and bilingual UI strings.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};
use warp_steam::artwork::EMBEDDED_FONT_BYTES;

use crate::config::UiLanguage;

pub const BG_WINDOW: Color32 = Color32::from_rgb(15, 19, 28);
pub const BG_PANEL: Color32 = Color32::from_rgb(22, 28, 40);
pub const BG_CARD: Color32 = Color32::from_rgb(29, 36, 52);
pub const ACCENT_PRIMARY: Color32 = Color32::from_rgb(78, 139, 255);
pub const ACCENT_OK: Color32 = Color32::from_rgb(68, 204, 136);
pub const ACCENT_WARN: Color32 = Color32::from_rgb(245, 180, 66);
pub const ACCENT_DANGER: Color32 = Color32::from_rgb(235, 92, 92);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(154, 166, 188);

/// Installs the embedded Vietnamese-capable font (`BeVietnamPro-Medium.ttf`) and dark modern rounded styling.
pub fn configure_theme(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "be_vietnam_pro".to_owned(),
        Arc::new(FontData::from_static(EMBEDDED_FONT_BYTES)),
    );
    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "be_vietnam_pro".to_owned());
    }
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.push("be_vietnam_pro".to_owned());
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.window_fill = BG_WINDOW;
    style.visuals.panel_fill = BG_PANEL;
    style.visuals.extreme_bg_color = Color32::from_rgb(11, 14, 21);
    style.visuals.widgets.noninteractive.bg_fill = BG_CARD;
    style.visuals.widgets.noninteractive.corner_radius = CornerRadius::same(10);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(38, 47, 67);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(52, 66, 94);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    style.visuals.widgets.active.bg_fill = ACCENT_PRIMARY;
    style.visuals.widgets.active.corner_radius = CornerRadius::same(8);
    style.visuals.selection.bg_fill = ACCENT_PRIMARY;
    style.visuals.window_stroke = Stroke::new(1.0_f32, Color32::from_rgb(44, 54, 76));
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    ctx.set_style(style);
}

/// Bilingual label dictionary (`Tiếng Việt` / `English`).
#[derive(Debug, Clone, Copy)]
pub struct UiStrings {
    pub tab_library: &'static str,
    pub tab_settings: &'static str,
    pub tab_doctor: &'static str,
    pub add_folder: &'static str,
    pub scan_now: &'static str,
    pub preview_diff: &'static str,
    pub apply_sync: &'static str,
    pub steam_status: &'static str,
    pub scan_folders: &'static str,
    pub no_folders_hint: &'static str,
    pub no_games_hint: &'static str,
    pub show_hidden: &'static str,
    pub launch_args: &'static str,
    pub disable_steam_input: &'static str,
    pub pick_cover: &'static str,
    pub hide_game: &'static str,
    pub unhide_game: &'static str,
    pub diff_preview_title: &'static str,
    pub close: &'static str,
    pub language_label: &'static str,
    pub auto_sync_startup: &'static str,
    pub minimize_to_tray: &'static str,
    pub start_with_windows: &'static str,
    pub steam_account: &'static str,
    pub backups_title: &'static str,
    pub restore_btn: &'static str,
    pub refresh_doctor: &'static str,
}

#[must_use]
pub const fn ui_strings(lang: UiLanguage) -> UiStrings {
    match lang {
        UiLanguage::Vi => UiStrings {
            tab_library: "Thư viện Game",
            tab_settings: "Cài đặt & Backup",
            tab_doctor: "System Doctor",
            add_folder: "+ Thêm thư mục",
            scan_now: "Quét lại",
            preview_diff: "Xem trước Diff",
            apply_sync: "Đồng bộ Steam",
            steam_status: "Trạng thái Steam",
            scan_folders: "Thư mục quét game",
            no_folders_hint: "Chưa có thư mục game. Hãy bấm \"+ Thêm thư mục\" để bắt đầu.",
            no_games_hint: "Chưa tìm thấy file .exe game nào trong các thư mục đã chọn.",
            show_hidden: "Hiện game đã ẩn",
            launch_args: "Tham số",
            disable_steam_input: "Tắt Steam Input (dùng Shim)",
            pick_cover: "Chọn ảnh bìa",
            hide_game: "Ẩn",
            unhide_game: "Hiện lại",
            diff_preview_title: "Xem trước thay đổi Steam (Dry-Run Diff)",
            close: "Đóng",
            language_label: "Ngôn ngữ giao diện",
            auto_sync_startup: "Tự động đồng bộ nền khi mở app (chỉ ghi khi có thay đổi)",
            minimize_to_tray: "Thu gọn xuống System Tray khi đóng cửa sổ",
            start_with_windows: "Khởi động cùng Windows (chạy ngầm Tray)",
            steam_account: "Tài khoản Steam (SteamID3)",
            backups_title: "Bản sao lưu Steam (1-Click Restore — kiểm tra SHA-256)",
            restore_btn: "Khôi phục",
            refresh_doctor: "Kiểm tra lại phần cứng",
        },
        UiLanguage::En => UiStrings {
            tab_library: "Game Library",
            tab_settings: "Settings & Backups",
            tab_doctor: "System Doctor",
            add_folder: "+ Add Folder",
            scan_now: "Scan Now",
            preview_diff: "Preview Diff",
            apply_sync: "Sync to Steam",
            steam_status: "Steam Status",
            scan_folders: "Game Scan Folders",
            no_folders_hint: "No game folders configured. Click \"+ Add Folder\" to begin.",
            no_games_hint: "No game executables discovered in the selected folders.",
            show_hidden: "Show hidden games",
            launch_args: "Args",
            disable_steam_input: "Disable Steam Input (Shim)",
            pick_cover: "Pick Cover",
            hide_game: "Hide",
            unhide_game: "Unhide",
            diff_preview_title: "Steam Sync Dry-Run Diff Preview",
            close: "Close",
            language_label: "Interface Language",
            auto_sync_startup: "Background auto-sync on startup (only writes on diff)",
            minimize_to_tray: "Minimize to System Tray on window close",
            start_with_windows: "Start with Windows (minimized in Tray)",
            steam_account: "Steam Account (SteamID3)",
            backups_title: "Steam Backups (1-Click SHA-256 Verified Restore)",
            restore_btn: "Restore",
            refresh_doctor: "Re-run Inspector",
        },
    }
}
