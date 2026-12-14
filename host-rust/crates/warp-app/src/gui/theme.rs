//! WARP-BOY // ORBITAL CONSOLE theme, embedded brand/UI icon atlas, and bilingual strings.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};
use warp_steam::artwork::EMBEDDED_FONT_BYTES;

use crate::config::UiLanguage;

pub const BG_WINDOW: Color32 = Color32::from_rgb(7, 9, 15);
pub const BG_PANEL: Color32 = Color32::from_rgb(15, 20, 32);
pub const BG_CARD: Color32 = Color32::from_rgb(23, 31, 48);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(30, 41, 64);
pub const BORDER_HAIRLINE: Color32 = Color32::from_rgb(35, 48, 74);

pub const ACCENT_PRIMARY: Color32 = Color32::from_rgb(56, 189, 248);
pub const ACCENT_OK: Color32 = Color32::from_rgb(52, 211, 153);
pub const ACCENT_WARN: Color32 = Color32::from_rgb(251, 191, 36);
pub const ACCENT_DANGER: Color32 = Color32::from_rgb(251, 113, 133);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(248, 250, 252);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);

const APP_ICON_PNG: &[u8] = include_bytes!("../../../../../assets/icons/app_icon_256.png");
const UI_STATION_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_station.png");
const UI_LIBRARY_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_library.png");
const UI_QR_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_qr.png");
const UI_STEAM_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_steam.png");
const UI_SETTINGS_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_settings.png");
const UI_DOCTOR_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_doctor.png");
const UI_GAMEPAD_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_gamepad.png");
const UI_ART_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_art.png");
const UI_UPDATE_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_update.png");
const UI_FOCUS_PNG: &[u8] = include_bytes!("../../../../../assets/icons/ui_focus.png");

/// Preloaded GPU icon textures for the Orbital Console UI.
pub struct IconAtlas {
    pub logo: egui::TextureHandle,
    pub station: egui::TextureHandle,
    pub library: egui::TextureHandle,
    pub qr: egui::TextureHandle,
    pub steam: egui::TextureHandle,
    pub settings: egui::TextureHandle,
    pub doctor: egui::TextureHandle,
    pub gamepad: egui::TextureHandle,
    pub art: egui::TextureHandle,
    pub update: egui::TextureHandle,
    pub focus: egui::TextureHandle,
}

impl IconAtlas {
    pub fn load(ctx: &egui::Context) -> Result<Self, String> {
        Ok(Self {
            logo: load_tex(ctx, "ui_logo", APP_ICON_PNG)?,
            station: load_tex(ctx, "ui_station", UI_STATION_PNG)?,
            library: load_tex(ctx, "ui_library", UI_LIBRARY_PNG)?,
            qr: load_tex(ctx, "ui_qr", UI_QR_PNG)?,
            steam: load_tex(ctx, "ui_steam", UI_STEAM_PNG)?,
            settings: load_tex(ctx, "ui_settings", UI_SETTINGS_PNG)?,
            doctor: load_tex(ctx, "ui_doctor", UI_DOCTOR_PNG)?,
            gamepad: load_tex(ctx, "ui_gamepad", UI_GAMEPAD_PNG)?,
            art: load_tex(ctx, "ui_art", UI_ART_PNG)?,
            update: load_tex(ctx, "ui_update", UI_UPDATE_PNG)?,
            focus: load_tex(ctx, "ui_focus", UI_FOCUS_PNG)?,
        })
    }
}

fn load_tex(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Result<egui::TextureHandle, String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("decode icon {name}: {e}"))?
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_img = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Ok(ctx.load_texture(name, color_img, egui::TextureOptions::LINEAR))
}

/// Decodes the embedded 256×256 brand icon into `egui::IconData` for taskbar & window titlebar.
#[must_use]
pub fn load_window_icon_data() -> Option<egui::IconData> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

/// Installs the embedded Vietnamese-capable font and Orbital Game-Boy visuals.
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
    style.visuals.extreme_bg_color = Color32::from_rgb(5, 7, 12);
    style.visuals.override_text_color = Some(TEXT_PRIMARY);
    style.visuals.widgets.noninteractive.bg_fill = BG_CARD;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    style.visuals.widgets.noninteractive.corner_radius = CornerRadius::same(12);
    style.visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(10);
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(40, 56, 86);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_PRIMARY);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(10);
    style.visuals.widgets.active.bg_fill = ACCENT_PRIMARY;
    style.visuals.widgets.active.corner_radius = CornerRadius::same(10);
    style.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(56, 189, 248, 60);
    style.visuals.selection.stroke = Stroke::new(1.5_f32, ACCENT_PRIMARY);
    style.visuals.window_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    ctx.set_style(style);
}

/// Renders a crisp Game-Boy LCD pill badge.
pub fn pill_badge(ui: &mut egui::Ui, text: &str, accent: Color32) {
    let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28);
    let border = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 115);
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).color(accent).small().strong());
        });
}

/// Bilingual label dictionary (`Tiếng Việt` / `English`).
#[derive(Debug, Clone, Copy)]
pub struct UiStrings {
    pub tab_station: &'static str,
    pub tab_library: &'static str,
    pub tab_link: &'static str,
    pub tab_settings: &'static str,
    pub tab_doctor: &'static str,
    pub add_folder: &'static str,
    pub scan_now: &'static str,
    pub fetch_all_art: &'static str,
    pub preview_diff: &'static str,
    pub apply_sync: &'static str,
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
    pub search_games_hint: &'static str,
}

#[must_use]
pub const fn ui_strings(lang: UiLanguage) -> UiStrings {
    match lang {
        UiLanguage::Vi => UiStrings {
            tab_station: "Trạm Game",
            tab_library: "Thư viện",
            tab_link: "Ghép QR",
            tab_settings: "Cài đặt",
            tab_doctor: "Hệ thống",
            add_folder: "+ Thư mục",
            scan_now: "Quét lại",
            fetch_all_art: "Tìm ảnh SteamGridDB",
            preview_diff: "Xem Diff",
            apply_sync: "Đồng bộ Steam",
            no_folders_hint: "Chưa có thư mục game. Bấm \"+ Thư mục\" để quét game.",
            no_games_hint: "Chưa có game nào. Hãy thêm thư mục game của bạn.",
            show_hidden: "Hiện game ẩn",
            launch_args: "Tham số chạy",
            disable_steam_input: "Tắt Steam Input (dùng Shim)",
            pick_cover: "Chọn ảnh từ máy",
            hide_game: "Ẩn game",
            unhide_game: "Hiện lại",
            diff_preview_title: "Xem trước đồng bộ Steam (Dry-Run Diff)",
            close: "Đóng",
            language_label: "Ngôn ngữ",
            auto_sync_startup: "Tự động đồng bộ Steam khi mở app (chỉ ghi khi có thay đổi)",
            minimize_to_tray: "Thu gọn xuống System Tray khi đóng cửa sổ",
            start_with_windows: "Khởi động cùng Windows (chạy ngầm Tray, 0 cửa sổ)",
            steam_account: "Tài khoản Steam (SteamID3)",
            backups_title: "Sao lưu Steam (1-Click Restore — SHA-256)",
            restore_btn: "Khôi phục",
            refresh_doctor: "Quét lại phần cứng",
            search_games_hint: "Tìm nhanh tên game...",
        },
        UiLanguage::En => UiStrings {
            tab_station: "Station",
            tab_library: "Vault",
            tab_link: "Link QR",
            tab_settings: "Settings",
            tab_doctor: "System",
            add_folder: "+ Add Folder",
            scan_now: "Rescan",
            fetch_all_art: "Fetch SteamGridDB Art",
            preview_diff: "Preview Diff",
            apply_sync: "Sync Steam",
            no_folders_hint: "No game folders added yet. Click \"+ Add Folder\" to begin.",
            no_games_hint: "No games discovered yet. Add a folder to populate your vault.",
            show_hidden: "Show hidden",
            launch_args: "Launch Args",
            disable_steam_input: "Disable Steam Input (Use Shim)",
            pick_cover: "Pick Local Cover",
            hide_game: "Hide Game",
            unhide_game: "Unhide",
            diff_preview_title: "Steam Sync Dry-Run Diff Preview",
            close: "Close",
            language_label: "Interface Language",
            auto_sync_startup: "Auto-sync Steam on startup (only writes on diff)",
            minimize_to_tray: "Minimize to System Tray on close",
            start_with_windows: "Start with Windows (silent Tray mode)",
            steam_account: "Steam Account (SteamID3)",
            backups_title: "Steam Backups (1-Click SHA-256 Restore)",
            restore_btn: "Restore",
            refresh_doctor: "Re-scan Hardware",
            search_games_hint: "Search game vault...",
        },
    }
}
