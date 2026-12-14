//! Station Home overview and Instant QR Code Pairing Terminal (`warpstation://pair/v1`).

use std::collections::BTreeMap;
use std::time::Instant;

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, TextureHandle, Vec2};
use qrcode::{EcLevel, QrCode};
use warp_proto::pairing::QrPairingPayload;

use crate::gui::library_view::LibraryGameItem;
use crate::gui::theme::{
    ACCENT_OK, ACCENT_PRIMARY, ACCENT_WARN, BG_CARD, BG_PANEL, BORDER_HAIRLINE, IconAtlas,
    TEXT_MUTED, TEXT_PRIMARY, UiStrings, pill_badge,
};
use crate::server::tls::PairedClientRecord;

/// Actions emitted by Station Home or Link QR view.
#[derive(Debug)]
pub enum StationAction {
    OpenQrLinkTab,
    OpenLibraryTab,
    RefreshQrToken,
    GenerateFallbackPin,
    RevokeClient(String),
    SyncSteamNow,
    FetchAllArtwork,
}

/// Renders the Orbital Station Home dashboard.
#[allow(clippy::too_many_arguments)]
pub fn render_station_home(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    strings: &UiStrings,
    icons: &IconAtlas,
    games: &[LibraryGameItem],
    hero_textures: &mut BTreeMap<String, TextureHandle>,
    paired_clients: &[PairedClientRecord],
    is_streaming: bool,
    steam_detected: bool,
    vdd_ready: bool,
    host_version: &str,
    is_busy: bool,
) -> Vec<StationAction> {
    let mut actions = Vec::new();
    let visible_count = games.iter().filter(|g| !g.hidden).count();

    egui::ScrollArea::vertical().show(ui, |ui| {
        // Hero Showcase Banner
        let featured = games.iter().find(|g| !g.hidden);
        egui::Frame::new()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(egui::Margin::same(18))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if let Some(item) = featured
                    && let Some(tex) = load_hero_tex(ctx, item, hero_textures)
                {
                    let avail_w = ui.available_width();
                    let hero_h = (avail_w * 0.28).clamp(150.0, 220.0);
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(avail_w, hero_h), egui::Sense::hover());
                    ui.painter().image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 195),
                    );
                    // Bottom dark gradient scrim
                    let scrim = egui::Rect::from_min_max(
                        egui::pos2(rect.min.x, rect.center().y - 10.0),
                        rect.max,
                    );
                    ui.painter().rect_filled(
                        scrim,
                        CornerRadius::same(8),
                        Color32::from_rgba_unmultiplied(7, 9, 15, 205),
                    );
                    ui.painter().text(
                        egui::pos2(rect.min.x + 16.0, rect.max.y - 44.0),
                        egui::Align2::LEFT_BOTTOM,
                        "ORBITAL GAME STATION",
                        egui::FontId::proportional(11.0),
                        ACCENT_PRIMARY,
                    );
                    ui.painter().text(
                        egui::pos2(rect.min.x + 16.0, rect.max.y - 14.0),
                        egui::Align2::LEFT_BOTTOM,
                        &item.scanned.name,
                        egui::FontId::proportional(24.0),
                        TEXT_PRIMARY,
                    );
                    ui.add_space(12.0);
                } else {
                    ui.horizontal(|ui| {
                        ui.image((icons.logo.id(), Vec2::splat(52.0)));
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("WARP-BOY // ORBITAL STATION")
                                    .size(20.0)
                                    .strong()
                                    .color(ACCENT_PRIMARY),
                            );
                            ui.label(
                                RichText::new("Portable PC-to-Android Game Console Host")
                                    .color(TEXT_MUTED),
                            );
                        });
                    });
                    ui.add_space(10.0);
                }

                ui.horizontal_wrapped(|ui| {
                    pill_badge(
                        ui,
                        if is_streaming {
                            "STREAMING LIVE"
                        } else {
                            "STATION ONLINE"
                        },
                        if is_streaming { ACCENT_PRIMARY } else { ACCENT_OK },
                    );
                    pill_badge(
                        ui,
                        &format!("{visible_count} CARTRIDGES"),
                        ACCENT_PRIMARY,
                    );
                    pill_badge(
                        ui,
                        &format!("{} LINKED", paired_clients.len()),
                        if paired_clients.is_empty() {
                            ACCENT_WARN
                        } else {
                            ACCENT_OK
                        },
                    );
                    pill_badge(
                        ui,
                        if steam_detected { "STEAM OK" } else { "STEAM MISSING" },
                        if steam_detected { ACCENT_OK } else { ACCENT_WARN },
                    );
                    pill_badge(
                        ui,
                        if vdd_ready { "FOCUS VDD READY" } else { "STANDARD MODE" },
                        if vdd_ready { ACCENT_OK } else { TEXT_MUTED },
                    );
                    pill_badge(ui, &format!("v{host_version}"), TEXT_MUTED);
                });

                ui.add_space(14.0);
                ui.horizontal_wrapped(|ui| {
                    let qr_btn = egui::Button::image_and_text(
                        (icons.qr.id(), Vec2::splat(18.0)),
                        RichText::new("Link Android (QR Code)")
                            .color(Color32::from_rgb(3, 21, 34))
                            .strong(),
                    )
                    .fill(ACCENT_PRIMARY);
                    if ui.add(qr_btn).clicked() {
                        actions.push(StationAction::OpenQrLinkTab);
                    }

                    let lib_btn = egui::Button::image_and_text(
                        (icons.library.id(), Vec2::splat(18.0)),
                        strings.tab_library,
                    );
                    if ui.add(lib_btn).clicked() {
                        actions.push(StationAction::OpenLibraryTab);
                    }

                    let art_btn = egui::Button::image_and_text(
                        (icons.art.id(), Vec2::splat(18.0)),
                        strings.fetch_all_art,
                    );
                    if ui.add_enabled(!is_busy, art_btn).clicked() {
                        actions.push(StationAction::FetchAllArtwork);
                    }

                    let sync_btn = egui::Button::image_and_text(
                        (icons.steam.id(), Vec2::splat(18.0)),
                        strings.apply_sync,
                    );
                    if ui.add_enabled(!is_busy, sync_btn).clicked() {
                        actions.push(StationAction::SyncSteamNow);
                    }
                });
            });

        ui.add_space(12.0);

        // Paired Devices Quick Strip
        egui::Frame::new()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.image((icons.gamepad.id(), Vec2::splat(18.0)));
                    ui.label(RichText::new("LINKED HANDHELDS").strong());
                });
                ui.add_space(6.0);
                if paired_clients.is_empty() {
                    ui.label(
                        RichText::new(
                            "No handheld paired yet. Click \"Link Android (QR Code)\" and scan once with your phone.",
                        )
                        .color(TEXT_MUTED),
                    );
                } else {
                    for dev in paired_clients {
                        ui.horizontal(|ui| {
                            pill_badge(ui, "TLS 1.3", ACCENT_OK);
                            ui.label(RichText::new(&dev.device_name).strong());
                            ui.label(RichText::new(&dev.client_uuid).color(TEXT_MUTED).small());
                        });
                    }
                }
            });
    });

    actions
}

/// Renders the Instant QR Code Pairing Terminal + Fallback 6-Digit PIN + Device Manager.
#[allow(clippy::too_many_arguments)]
pub fn render_link_qr_view(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    icons: &IconAtlas,
    qr_payload: Option<&QrPairingPayload>,
    qr_expires_at: Option<Instant>,
    qr_texture: &mut Option<(String, TextureHandle)>,
    active_pin: Option<&(String, Instant)>,
    paired_clients: &[PairedClientRecord],
) -> Vec<StationAction> {
    let mut actions = Vec::new();

    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Frame::new()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.image((icons.qr.id(), Vec2::splat(24.0)));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("INSTANT QR PAIRING TERMINAL")
                                .size(17.0)
                                .strong()
                                .color(ACCENT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(
                                "Open WarpStation on Android -> Tap \"Scan PC QR\" -> Point camera here. Zero IP typing.",
                            )
                            .color(TEXT_MUTED),
                        );
                    });
                });

                ui.add_space(16.0);

                ui.horizontal_top(|ui| {
                    // Left: High-contrast QR Code card
                    if let Some(payload) = qr_payload {
                        let uri = payload.to_uri();
                        if let Some(tex) = ensure_qr_texture(ctx, &uri, qr_texture) {
                            egui::Frame::new()
                                .fill(Color32::WHITE)
                                .stroke(Stroke::new(3.0_f32, ACCENT_PRIMARY))
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(egui::Margin::same(14))
                                .show(ui, |ui| {
                                    ui.image((tex.id(), Vec2::splat(220.0)));
                                });
                        }
                    }

                    ui.add_space(18.0);

                    // Right: Live telemetry + countdown + fallback PIN
                    ui.vertical(|ui| {
                        if let Some(payload) = qr_payload {
                            let secs_left = qr_expires_at
                                .map(|exp| exp.saturating_duration_since(Instant::now()).as_secs())
                                .unwrap_or(0);
                            ui.horizontal(|ui| {
                                pill_badge(
                                    ui,
                                    &format!("TOKEN ACTIVE {secs_left}s"),
                                    if secs_left > 15 { ACCENT_OK } else { ACCENT_WARN },
                                );
                                pill_badge(
                                    ui,
                                    &format!("PORT {}", payload.control_port),
                                    ACCENT_PRIMARY,
                                );
                            });
                            ui.add_space(8.0);
                            ui.label(RichText::new(format!("Host: {}", payload.host_name)).strong());
                            ui.label(
                                RichText::new(format!(
                                    "LAN / VPN IPs: {}",
                                    payload.addresses.join(", ")
                                ))
                                .color(TEXT_MUTED)
                                .small(),
                            );
                            if !payload.mac_address.is_empty() {
                                ui.label(
                                    RichText::new(format!("Wake-on-LAN MAC: {}", payload.mac_address))
                                        .color(TEXT_MUTED)
                                        .small(),
                                );
                            }
                            ui.label(
                                RichText::new(format!(
                                    "TLS SHA-256: {}…",
                                    &payload.host_fingerprint_hex[..16.min(payload.host_fingerprint_hex.len())]
                                ))
                                .monospace()
                                .color(TEXT_MUTED)
                                .small(),
                            );
                        }

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Refresh QR Token").clicked() {
                                actions.push(StationAction::RefreshQrToken);
                            }
                            if ui.button("Fallback: 6-Digit PIN").clicked() {
                                actions.push(StationAction::GenerateFallbackPin);
                            }
                        });

                        if let Some((pin, exp)) = active_pin {
                            let left = exp.saturating_duration_since(Instant::now()).as_secs();
                            if left > 0 {
                                ui.add_space(8.0);
                                egui::Frame::new()
                                    .fill(BG_PANEL)
                                    .stroke(Stroke::new(1.0_f32, ACCENT_PRIMARY))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!("Manual PIN: {pin}  ({left}s)"))
                                                .size(18.0)
                                                .monospace()
                                                .strong()
                                                .color(ACCENT_PRIMARY),
                                        );
                                    });
                            }
                        }
                    });
                });
            });

        ui.add_space(12.0);

        // Paired devices management
        egui::Frame::new()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("PAIRED ANDROID DEVICES").strong());
                ui.add_space(6.0);
                if paired_clients.is_empty() {
                    ui.label(RichText::new("No paired devices.").color(TEXT_MUTED));
                } else {
                    for client in paired_clients {
                        ui.horizontal(|ui| {
                            pill_badge(ui, "PAIRED", ACCENT_OK);
                            ui.label(RichText::new(&client.device_name).strong());
                            ui.label(
                                RichText::new(format!("({})", client.client_uuid))
                                    .color(TEXT_MUTED)
                                    .small(),
                            );
                            if ui.small_button("Revoke").clicked() {
                                actions.push(StationAction::RevokeClient(
                                    client.client_uuid.clone(),
                                ));
                            }
                        });
                    }
                }
            });
    });

    actions
}

fn ensure_qr_texture(
    ctx: &egui::Context,
    uri: &str,
    cache: &mut Option<(String, TextureHandle)>,
) -> Option<TextureHandle> {
    if let Some((cached_uri, tex)) = cache
        && cached_uri == uri
    {
        return Some(tex.clone());
    }
    let code = QrCode::with_error_correction_level(uri.as_bytes(), EcLevel::M).ok()?;
    let qr_w = code.width();
    let colors = code.to_colors();
    let quiet = 4usize;
    let scale = 8usize;
    let total_modules = qr_w + quiet * 2;
    let px_size = total_modules * scale;
    let mut rgba = vec![255u8; px_size * px_size * 4];
    for my in 0..qr_w {
        for mx in 0..qr_w {
            if matches!(colors[my * qr_w + mx], qrcode::Color::Dark) {
                let start_x = (mx + quiet) * scale;
                let start_y = (my + quiet) * scale;
                for dy in 0..scale {
                    for dx in 0..scale {
                        let idx = ((start_y + dy) * px_size + (start_x + dx)) * 4;
                        rgba[idx] = 10;
                        rgba[idx + 1] = 14;
                        rgba[idx + 2] = 24;
                        rgba[idx + 3] = 255;
                    }
                }
            }
        }
    }
    let color_img = egui::ColorImage::from_rgba_unmultiplied([px_size, px_size], &rgba);
    let tex = ctx.load_texture("warp_pair_qr", color_img, egui::TextureOptions::NEAREST);
    *cache = Some((uri.to_string(), tex.clone()));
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
        format!("hero_{}", item.scanned.game_id),
        color_img,
        egui::TextureOptions::LINEAR,
    );
    cache.insert(item.scanned.game_id.clone(), tex.clone());
    Some(tex)
}
