//! Game library grid, compatibility badges (`Zero-Driver XInput Ready` / `KB+M` / `Anti-Cheat`), and Dry-Run Diff preview.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, TextureHandle, Vec2};
use warp_steam::artwork::GeneratedArtSet;
use warp_steam::scanner::ScannedGame;
use warp_steam::sync::{DiffAction, SyncDiffPreview};
use warp_win::pe::{CompatibilityClass, PeArch};

use crate::config::HostConfig;
use crate::gui::theme::{
    ACCENT_DANGER, ACCENT_OK, ACCENT_PRIMARY, ACCENT_WARN, BG_CARD, TEXT_MUTED, UiStrings,
};

/// In-memory view model for one discovered game + its generated artwork.
#[derive(Debug, Clone)]
pub struct LibraryGameItem {
    pub scanned: ScannedGame,
    pub appid_u32: u32,
    pub hidden: bool,
    pub art_set: Option<GeneratedArtSet>,
}

/// Shared mutable view state passed to [`render_library_view`].
pub struct LibraryRenderCtx<'a> {
    pub strings: &'a UiStrings,
    pub config: &'a mut HostConfig,
    pub games: &'a [LibraryGameItem],
    pub textures: &'a mut BTreeMap<u32, TextureHandle>,
    pub show_hidden: &'a mut bool,
    pub diff_preview: Option<&'a SyncDiffPreview>,
    pub is_busy: bool,
}

/// Actions emitted by `library_view` back to the top-level `WarpHostApp`.
#[derive(Debug)]
pub enum LibraryAction {
    AddFolder(PathBuf),
    RemoveFolder(usize),
    RescanNow,
    PreviewDiff,
    ApplySync,
    ConfigChanged,
    SetCustomCover { game_id: String, path: PathBuf },
    CloseDiffPreview,
}

/// Renders the Game Library tab, compatibility badges, and Dry-Run Diff modal.
pub fn render_library_view(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    view: LibraryRenderCtx<'_>,
) -> Vec<LibraryAction> {
    let LibraryRenderCtx {
        strings,
        config,
        games,
        textures,
        show_hidden,
        diff_preview,
        is_busy,
    } = view;
    let mut actions = Vec::new();

    // Top control strip: folder management + scan + sync
    egui::Frame::new()
        .fill(BG_CARD)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(strings.scan_folders).strong());
                if ui
                    .add_enabled(!is_busy, egui::Button::new(strings.add_folder))
                    .clicked()
                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                {
                    actions.push(LibraryAction::AddFolder(folder));
                }
                if ui
                    .add_enabled(!is_busy, egui::Button::new(strings.scan_now))
                    .clicked()
                {
                    actions.push(LibraryAction::RescanNow);
                }
                if ui
                    .add_enabled(!is_busy, egui::Button::new(strings.preview_diff))
                    .clicked()
                {
                    actions.push(LibraryAction::PreviewDiff);
                }
                let sync_btn = egui::Button::new(
                    RichText::new(strings.apply_sync)
                        .color(Color32::WHITE)
                        .strong(),
                )
                .fill(ACCENT_PRIMARY);
                if ui.add_enabled(!is_busy, sync_btn).clicked() {
                    actions.push(LibraryAction::ApplySync);
                }
                ui.checkbox(show_hidden, strings.show_hidden);
            });

            if config.scan_folders.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(strings.no_folders_hint).color(TEXT_MUTED));
            } else {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for (idx, folder) in config.scan_folders.iter().enumerate() {
                        egui::Frame::new()
                            .fill(Color32::from_rgb(38, 46, 66))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(folder.to_string_lossy().as_ref());
                                    if ui.small_button("x").clicked() {
                                        actions.push(LibraryAction::RemoveFolder(idx));
                                    }
                                });
                            });
                    }
                });
            }
        });

    ui.add_space(10.0);

    // Drag-and-drop cover assignment onto any game is supported if dropped while hovering,
    // or user clicks "Pick Cover" directly on a game card.
    let visible_games: Vec<&LibraryGameItem> =
        games.iter().filter(|g| *show_hidden || !g.hidden).collect();

    if visible_games.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new(strings.no_games_hint).color(TEXT_MUTED));
        });
    } else {
        egui::ScrollArea::vertical().show(ui, |ui| {
            let avail_w = ui.available_width();
            let card_w = 240.0f32;
            let cols = ((avail_w / (card_w + 14.0)).floor() as usize).max(1);

            for row_chunk in visible_games.chunks(cols) {
                ui.horizontal_top(|ui| {
                    for item in row_chunk {
                        render_game_card(
                            ui,
                            ctx,
                            strings,
                            config,
                            item,
                            textures,
                            card_w,
                            &mut actions,
                        );
                        ui.add_space(6.0);
                    }
                });
                ui.add_space(8.0);
            }
        });
    }

    if let Some(preview) = diff_preview {
        render_diff_preview_window(ctx, strings, preview, &mut actions);
    }

    actions
}

#[allow(clippy::too_many_arguments)]
fn render_game_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    strings: &UiStrings,
    config: &mut HostConfig,
    item: &LibraryGameItem,
    textures: &mut BTreeMap<u32, TextureHandle>,
    card_w: f32,
    actions: &mut Vec<LibraryAction>,
) {
    let poster_tex = load_or_get_poster_texture(ctx, item, textures);

    let frame_resp = egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(44, 54, 78)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(card_w - 20.0);

            // Poster preview (`600x900` scaled cleanly)
            let img_w = card_w - 22.0;
            let img_h = img_w * 1.25;
            if let Some(tex) = poster_tex {
                ui.add(
                    egui::Image::new(&tex)
                        .fit_to_exact_size(Vec2::new(img_w, img_h))
                        .corner_radius(CornerRadius::same(8)),
                );
            } else {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(img_w, img_h), egui::Sense::hover());
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(8),
                    Color32::from_rgb(20, 25, 38),
                );
            }

            ui.add_space(6.0);

            // Editable game name
            let ov = config
                .game_overrides
                .entry(item.scanned.game_id.clone())
                .or_default();
            let mut name_buf = ov
                .custom_name
                .clone()
                .unwrap_or_else(|| item.scanned.name.clone());
            if ui
                .add(egui::TextEdit::singleline(&mut name_buf).desired_width(f32::INFINITY))
                .changed()
            {
                ov.custom_name = if name_buf.trim().is_empty() || name_buf == item.scanned.name {
                    None
                } else {
                    Some(name_buf)
                };
                actions.push(LibraryAction::ConfigChanged);
            }

            // Compatibility badge + arch
            let (badge_text, badge_color) = match item.scanned.pe.compatibility {
                CompatibilityClass::ZeroDriverXInputReady => {
                    ("Zero-Driver XInput Ready", ACCENT_OK)
                }
                CompatibilityClass::KbMouseOrDirectInput => ("KB+M / DirectInput", ACCENT_PRIMARY),
                CompatibilityClass::AntiCheatOrUwpWarning => ("Anti-Cheat / UWP", ACCENT_WARN),
            };
            let arch_str = match item.scanned.pe.arch {
                PeArch::X64 => "x64",
                PeArch::X86 => "x86",
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("[{badge_text}]"))
                        .color(badge_color)
                        .small(),
                );
                ui.label(RichText::new(arch_str).color(TEXT_MUTED).small());
            });

            // Launch options
            ui.horizontal(|ui| {
                ui.label(RichText::new(strings.launch_args).color(TEXT_MUTED).small());
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut ov.launch_options)
                            .desired_width(ui.available_width()),
                    )
                    .changed()
                {
                    actions.push(LibraryAction::ConfigChanged);
                }
            });

            // Toggles & cover picker
            if ui
                .checkbox(&mut ov.disable_steam_input, strings.disable_steam_input)
                .changed()
            {
                actions.push(LibraryAction::ConfigChanged);
            }

            ui.horizontal(|ui| {
                if ui.small_button(strings.pick_cover).clicked()
                    && let Some(file) = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                        .pick_file()
                {
                    actions.push(LibraryAction::SetCustomCover {
                        game_id: item.scanned.game_id.clone(),
                        path: file,
                    });
                }

                let hide_label = if ov.hidden {
                    strings.unhide_game
                } else {
                    strings.hide_game
                };
                if ui.small_button(hide_label).clicked() {
                    ov.hidden = !ov.hidden;
                    actions.push(LibraryAction::ConfigChanged);
                }
            });
        });

    // Support drag-and-drop cover image directly onto a card
    if frame_resp.response.hovered() {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(file) = dropped.first()
            && let Some(path) = &file.path
        {
            actions.push(LibraryAction::SetCustomCover {
                game_id: item.scanned.game_id.clone(),
                path: path.clone(),
            });
        }
    }
}

fn load_or_get_poster_texture(
    ctx: &egui::Context,
    item: &LibraryGameItem,
    textures: &mut BTreeMap<u32, TextureHandle>,
) -> Option<TextureHandle> {
    if let Some(existing) = textures.get(&item.appid_u32) {
        return Some(existing.clone());
    }
    let poster_path = item.art_set.as_ref().map(|a| &a.poster_path)?;
    let img = image::open(poster_path).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_img = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    let tex = ctx.load_texture(
        format!("poster_{}", item.appid_u32),
        color_img,
        egui::TextureOptions::LINEAR,
    );
    textures.insert(item.appid_u32, tex.clone());
    Some(tex)
}

fn render_diff_preview_window(
    ctx: &egui::Context,
    strings: &UiStrings,
    preview: &SyncDiffPreview,
    actions: &mut Vec<LibraryAction>,
) {
    let mut open = true;
    egui::Window::new(strings.diff_preview_title)
        .open(&mut open)
        .resizable(true)
        .default_width(560.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for entry in &preview.entries {
                        let (tag, color) = match entry.action {
                            DiffAction::Add => ("[+] ADD", ACCENT_OK),
                            DiffAction::Update => ("[~] UPDATE", ACCENT_PRIMARY),
                            DiffAction::Unchanged => ("[=] KEEP", TEXT_MUTED),
                            DiffAction::Warning => ("[!] WARN", ACCENT_DANGER),
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tag).color(color).monospace().strong());
                            ui.label(RichText::new(&entry.app_name).strong());
                            ui.label(
                                RichText::new(format!(
                                    "({:#010x}) — {}",
                                    entry.appid_u32, entry.details
                                ))
                                .color(TEXT_MUTED)
                                .small(),
                            );
                        });
                    }
                });

            ui.separator();
            ui.horizontal(|ui| {
                if preview.has_changes() {
                    let apply_btn = egui::Button::new(
                        RichText::new(strings.apply_sync)
                            .color(Color32::WHITE)
                            .strong(),
                    )
                    .fill(ACCENT_PRIMARY);
                    if ui.add(apply_btn).clicked() {
                        actions.push(LibraryAction::ApplySync);
                    }
                }
                if ui.button(strings.close).clicked() {
                    actions.push(LibraryAction::CloseDiffPreview);
                }
            });
        });

    if !open {
        actions.push(LibraryAction::CloseDiffPreview);
    }
}
