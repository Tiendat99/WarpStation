//! Orbital Cartridge Vault (clean poster grid) + Slide-Over Game Inspector & SteamGridDB Artwork Picker.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, TextureHandle, Vec2};
use warp_steam::artwork::GeneratedArtSet;
use warp_steam::scanner::ScannedGame;
use warp_steam::steamgriddb::{SgdbArtworkCandidate, SgdbGameSummary};
use warp_steam::sync::{DiffAction, SyncDiffPreview};
use warp_win::pe::{CompatibilityClass, PeArch};

use crate::config::HostConfig;
use crate::gui::theme::{
    ACCENT_DANGER, ACCENT_OK, ACCENT_PRIMARY, ACCENT_WARN, BG_CARD, BG_PANEL, BORDER_HAIRLINE,
    IconAtlas, TEXT_MUTED, TEXT_PRIMARY, UiStrings, pill_badge,
};

/// In-memory view model for one discovered game + its generated artwork.
#[derive(Debug, Clone)]
pub struct LibraryGameItem {
    pub scanned: ScannedGame,
    pub appid_u32: u32,
    pub hidden: bool,
    pub art_set: Option<GeneratedArtSet>,
}

/// Interactive SteamGridDB artwork picker state inside the Inspector Drawer.
#[derive(Debug, Clone, Default)]
pub struct SgdbPickerState {
    pub game_id: String,
    pub query: String,
    pub is_loading: bool,
    pub error: Option<String>,
    pub matches: Vec<SgdbGameSummary>,
    pub selected_sgdb_id: Option<u64>,
    pub active_slot: String,
    pub candidates: Vec<SgdbArtworkCandidate>,
}

/// Shared mutable view state passed to [`render_library_view`].
pub struct LibraryRenderCtx<'a> {
    pub strings: &'a UiStrings,
    pub icons: &'a IconAtlas,
    pub config: &'a mut HostConfig,
    pub games: &'a [LibraryGameItem],
    pub textures: &'a mut BTreeMap<u32, TextureHandle>,
    pub hero_textures: &'a mut BTreeMap<String, TextureHandle>,
    pub thumb_textures: &'a mut BTreeMap<String, TextureHandle>,
    pub search_query: &'a mut String,
    pub show_hidden: &'a mut bool,
    pub selected_game_id: &'a mut Option<String>,
    pub sgdb_picker: &'a mut SgdbPickerState,
    pub diff_preview: Option<&'a SyncDiffPreview>,
    pub is_busy: bool,
}

/// Actions emitted by `library_view` back to the top-level `WarpHostApp`.
#[derive(Debug)]
pub enum LibraryAction {
    AddFolder(PathBuf),
    RemoveFolder(usize),
    RescanNow,
    FetchAllArtwork,
    PreviewDiff,
    ApplySync,
    ConfigChanged,
    SetCustomCover {
        game_id: String,
        path: PathBuf,
    },
    SearchSteamGridDb {
        game_id: String,
        query: String,
    },
    LoadSgdbCandidates {
        sgdb_game_id: u64,
        slot: String,
    },
    ApplySgdbCandidate {
        game_id: String,
        appid_u32: u32,
        slot: String,
        url: String,
        sgdb_game_id: u64,
    },
    CloseDiffPreview,
}

/// Renders the clean Game Vault poster grid, Slide-Over Inspector Drawer, and Dry-Run Diff modal.
pub fn render_library_view(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    view: LibraryRenderCtx<'_>,
) -> Vec<LibraryAction> {
    let LibraryRenderCtx {
        strings,
        icons,
        config,
        games,
        textures,
        hero_textures,
        thumb_textures,
        search_query,
        show_hidden,
        selected_game_id,
        sgdb_picker,
        diff_preview,
        is_busy,
    } = view;
    let mut actions = Vec::new();

    // Compact Orbital Command Bar
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(search_query)
                        .hint_text(strings.search_games_hint)
                        .desired_width(210.0),
                );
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
                let art_btn = egui::Button::image_and_text(
                    (icons.art.id(), Vec2::splat(16.0)),
                    strings.fetch_all_art,
                );
                if ui.add_enabled(!is_busy, art_btn).clicked() {
                    actions.push(LibraryAction::FetchAllArtwork);
                }
                if ui
                    .add_enabled(!is_busy, egui::Button::new(strings.preview_diff))
                    .clicked()
                {
                    actions.push(LibraryAction::PreviewDiff);
                }
                let sync_btn = egui::Button::image_and_text(
                    (icons.steam.id(), Vec2::splat(16.0)),
                    RichText::new(strings.apply_sync)
                        .color(Color32::from_rgb(3, 21, 34))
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
                ui.label(
                    RichText::new(strings.no_folders_hint)
                        .color(TEXT_MUTED)
                        .small(),
                );
            } else {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for (idx, folder) in config.scan_folders.iter().enumerate() {
                        egui::Frame::new()
                            .fill(BG_PANEL)
                            .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(folder.to_string_lossy().as_ref()).small(),
                                    );
                                    if ui.small_button("×").clicked() {
                                        actions.push(LibraryAction::RemoveFolder(idx));
                                    }
                                });
                            });
                    }
                });
            }
        });

    ui.add_space(10.0);

    let q_lower = search_query.trim().to_ascii_lowercase();
    let visible_games: Vec<&LibraryGameItem> = games
        .iter()
        .filter(|g| {
            (*show_hidden || !g.hidden)
                && (q_lower.is_empty()
                    || effective_game_name(config, g)
                        .to_ascii_lowercase()
                        .contains(&q_lower))
        })
        .collect();

    if visible_games.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new(strings.no_games_hint).color(TEXT_MUTED));
        });
    } else {
        egui::ScrollArea::vertical().show(ui, |ui| {
            let avail_w = ui.available_width();
            let card_w = 186.0f32;
            let cols = ((avail_w / (card_w + 14.0)).floor() as usize).max(1);

            for row_chunk in visible_games.chunks(cols) {
                ui.horizontal_top(|ui| {
                    for item in row_chunk {
                        let is_selected =
                            selected_game_id.as_deref() == Some(&item.scanned.game_id);
                        let display_name = effective_game_name(config, item);
                        render_clean_poster_card(
                            ui,
                            ctx,
                            item,
                            &display_name,
                            is_selected,
                            textures,
                            card_w,
                            selected_game_id,
                            sgdb_picker,
                            &mut actions,
                        );
                        ui.add_space(8.0);
                    }
                });
                ui.add_space(10.0);
            }
        });
    }

    // Slide-Over Game Inspector Drawer
    if let Some(sel_id) = selected_game_id.clone()
        && let Some(item) = games.iter().find(|g| g.scanned.game_id == sel_id)
    {
        render_inspector_drawer(
            ctx,
            strings,
            icons,
            config,
            item,
            hero_textures,
            thumb_textures,
            selected_game_id,
            sgdb_picker,
            &mut actions,
        );
    }

    if let Some(preview) = diff_preview {
        render_diff_preview_window(ctx, strings, preview, &mut actions);
    }

    actions
}

fn effective_game_name(config: &HostConfig, item: &LibraryGameItem) -> String {
    config
        .game_overrides
        .get(&item.scanned.game_id)
        .and_then(|ov| ov.custom_name.clone())
        .unwrap_or_else(|| item.scanned.name.clone())
}

#[allow(clippy::too_many_arguments)]
fn render_clean_poster_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    item: &LibraryGameItem,
    display_name: &str,
    is_selected: bool,
    textures: &mut BTreeMap<u32, TextureHandle>,
    card_w: f32,
    selected_game_id: &mut Option<String>,
    sgdb_picker: &mut SgdbPickerState,
    actions: &mut Vec<LibraryAction>,
) {
    let poster_tex = load_or_get_poster_texture(ctx, item, textures);
    let border_color = if is_selected {
        ACCENT_PRIMARY
    } else {
        BORDER_HAIRLINE
    };

    let resp = egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(
            if is_selected { 2.0_f32 } else { 1.0_f32 },
            border_color,
        ))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(card_w - 16.0);
            let img_w = card_w - 18.0;
            let img_h = img_w * 1.45;
            if let Some(tex) = poster_tex {
                ui.add(
                    egui::Image::new(&tex)
                        .fit_to_exact_size(Vec2::new(img_w, img_h))
                        .corner_radius(CornerRadius::same(8)),
                );
            } else {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(img_w, img_h), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), BG_PANEL);
            }

            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(display_name).strong().size(13.5)).truncate());
            ui.add_space(2.0);
            let (badge_text, badge_color) = match item.scanned.pe.compatibility {
                CompatibilityClass::ZeroDriverXInputReady => ("XINPUT", ACCENT_OK),
                CompatibilityClass::KbMouseOrDirectInput => ("KB+M", ACCENT_PRIMARY),
                CompatibilityClass::AntiCheatOrUwpWarning => ("ANTI-CHEAT", ACCENT_WARN),
            };
            let arch = match item.scanned.pe.arch {
                PeArch::X64 => "x64",
                PeArch::X86 => "x86",
            };
            ui.horizontal(|ui| {
                pill_badge(ui, badge_text, badge_color);
                ui.label(RichText::new(arch).color(TEXT_MUTED).small());
            });
        })
        .response
        .interact(egui::Sense::click());

    if resp.clicked() {
        *selected_game_id = Some(item.scanned.game_id.clone());
        if sgdb_picker.game_id != item.scanned.game_id {
            *sgdb_picker = SgdbPickerState {
                game_id: item.scanned.game_id.clone(),
                query: display_name.to_string(),
                active_slot: "poster".to_string(),
                ..Default::default()
            };
        }
    }

    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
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

#[allow(clippy::too_many_arguments)]
fn render_inspector_drawer(
    ctx: &egui::Context,
    strings: &UiStrings,
    icons: &IconAtlas,
    config: &mut HostConfig,
    item: &LibraryGameItem,
    hero_textures: &mut BTreeMap<String, TextureHandle>,
    thumb_textures: &mut BTreeMap<String, TextureHandle>,
    selected_game_id: &mut Option<String>,
    sgdb_picker: &mut SgdbPickerState,
    actions: &mut Vec<LibraryAction>,
) {
    egui::SidePanel::right("game_inspector_drawer")
        .resizable(true)
        .default_width(380.0)
        .min_width(320.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.image((icons.gamepad.id(), Vec2::splat(18.0)));
                    ui.label(
                        RichText::new("CARTRIDGE INSPECTOR")
                            .strong()
                            .color(ACCENT_PRIMARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("✕").clicked() {
                            *selected_game_id = None;
                        }
                    });
                });
                ui.separator();

                if let Some(hero_tex) = load_hero_tex(ctx, item, hero_textures) {
                    let w = ui.available_width();
                    ui.add(
                        egui::Image::new(&hero_tex)
                            .fit_to_exact_size(Vec2::new(w, w * 0.32))
                            .corner_radius(CornerRadius::same(10)),
                    );
                    ui.add_space(6.0);
                }

                let ov = config
                    .game_overrides
                    .entry(item.scanned.game_id.clone())
                    .or_default();

                let mut name_buf = ov
                    .custom_name
                    .clone()
                    .unwrap_or_else(|| item.scanned.name.clone());
                ui.label(RichText::new("Title").color(TEXT_MUTED).small());
                if ui
                    .add(egui::TextEdit::singleline(&mut name_buf).desired_width(f32::INFINITY))
                    .changed()
                {
                    ov.custom_name = if name_buf.trim().is_empty() || name_buf == item.scanned.name
                    {
                        None
                    } else {
                        Some(name_buf)
                    };
                    actions.push(LibraryAction::ConfigChanged);
                }

                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("EXE: {}", item.scanned.exe_path.display()))
                        .color(TEXT_MUTED)
                        .small(),
                );

                ui.add_space(6.0);
                ui.label(RichText::new(strings.launch_args).color(TEXT_MUTED).small());
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut ov.launch_options)
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    actions.push(LibraryAction::ConfigChanged);
                }

                if ui
                    .checkbox(&mut ov.disable_steam_input, strings.disable_steam_input)
                    .changed()
                {
                    actions.push(LibraryAction::ConfigChanged);
                }

                ui.horizontal(|ui| {
                    if ui.button(strings.pick_cover).clicked()
                        && let Some(file) = rfd::FileDialog::new()
                            .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                            .pick_file()
                    {
                        actions.push(LibraryAction::SetCustomCover {
                            game_id: item.scanned.game_id.clone(),
                            path: file,
                        });
                    }
                    let hide_lbl = if ov.hidden {
                        strings.unhide_game
                    } else {
                        strings.hide_game
                    };
                    if ui.button(hide_lbl).clicked() {
                        ov.hidden = !ov.hidden;
                        actions.push(LibraryAction::ConfigChanged);
                    }
                });

                ui.add_space(10.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.image((icons.art.id(), Vec2::splat(16.0)));
                    ui.label(
                        RichText::new("STEAMGRIDDB ARTWORK PICKER")
                            .strong()
                            .color(ACCENT_PRIMARY),
                    );
                });

                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut sgdb_picker.query)
                            .desired_width(ui.available_width() - 80.0),
                    );
                    if ui
                        .add_enabled(!sgdb_picker.is_loading, egui::Button::new("Search"))
                        .clicked()
                    {
                        actions.push(LibraryAction::SearchSteamGridDb {
                            game_id: item.scanned.game_id.clone(),
                            query: sgdb_picker.query.clone(),
                        });
                    }
                });

                if sgdb_picker.is_loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Querying SteamGridDB...")
                                .color(TEXT_MUTED)
                                .small(),
                        );
                    });
                }
                if let Some(err) = &sgdb_picker.error {
                    ui.label(RichText::new(err).color(ACCENT_WARN).small());
                }

                if !sgdb_picker.matches.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for m in sgdb_picker.matches.iter().take(6) {
                            let selected = sgdb_picker.selected_sgdb_id == Some(m.id);
                            if ui.selectable_label(selected, &m.name).clicked() {
                                actions.push(LibraryAction::LoadSgdbCandidates {
                                    sgdb_game_id: m.id,
                                    slot: sgdb_picker.active_slot.clone(),
                                });
                            }
                        }
                    });
                }

                if let Some(sgdb_id) = sgdb_picker.selected_sgdb_id {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for slot in ["poster", "grid", "hero", "logo"] {
                            if ui
                                .selectable_label(
                                    sgdb_picker.active_slot == slot,
                                    slot.to_uppercase(),
                                )
                                .clicked()
                            {
                                actions.push(LibraryAction::LoadSgdbCandidates {
                                    sgdb_game_id: sgdb_id,
                                    slot: slot.to_string(),
                                });
                            }
                        }
                    });
                }

                if !sgdb_picker.candidates.is_empty() {
                    ui.add_space(6.0);
                    for cand in sgdb_picker.candidates.iter().take(6) {
                        egui::Frame::new()
                            .fill(BG_PANEL)
                            .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if let Some(tex) = thumb_textures.get(&cand.thumb) {
                                        ui.image((tex.id(), Vec2::new(72.0, 48.0)));
                                    }
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "{}x{} • {}",
                                                cand.width, cand.height, cand.style
                                            ))
                                            .small(),
                                        );
                                        if ui.small_button("Apply Art").clicked() {
                                            actions.push(LibraryAction::ApplySgdbCandidate {
                                                game_id: item.scanned.game_id.clone(),
                                                appid_u32: item.appid_u32,
                                                slot: sgdb_picker.active_slot.clone(),
                                                url: cand.url.clone(),
                                                sgdb_game_id: sgdb_picker
                                                    .selected_sgdb_id
                                                    .unwrap_or(0),
                                            });
                                        }
                                    });
                                });
                            });
                    }
                }
            });
        });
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

fn load_hero_tex(
    ctx: &egui::Context,
    item: &LibraryGameItem,
    cache: &mut BTreeMap<String, TextureHandle>,
) -> Option<TextureHandle> {
    if let Some(existing) = cache.get(&item.scanned.game_id) {
        return Some(existing.clone());
    }
    let path = item.art_set.as_ref().map(|a| &a.hero_path)?;
    let img = image::open(path).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_img = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    let tex = ctx.load_texture(
        format!("insp_hero_{}", item.scanned.game_id),
        color_img,
        egui::TextureOptions::LINEAR,
    );
    cache.insert(item.scanned.game_id.clone(), tex.clone());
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
                            .color(TEXT_PRIMARY)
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
