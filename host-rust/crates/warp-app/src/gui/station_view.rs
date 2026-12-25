//! Steam Big Screen Mode Home (`Station`) in GPUI:
//! Full-bleed Hero Banner + Logo + Ambient Glow + `WARP IN` CTA + Jump Back In Carousel + QR Quick Card.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, RenderImage,
    StatefulInteractiveElement, Styled, StyledImage, div, img, linear_color_stop, linear_gradient,
    prelude::FluentBuilder as _, px,
};
use warp_win::pe::CompatibilityClass;

use crate::config::HostConfig;
use crate::gui::components::{
    orbital_button, phosphor_focus_shadow, pill_badge, poster_cartridge_card, section_card,
};
use crate::gui::library_view::LibraryGameItem;
use crate::gui::theme::{
    IconAtlas, UiStrings, c_hairline, c_ion_cyan, c_nebula_amber, c_nebula_muted, c_phosphor_mint,
    c_starlight, with_alpha,
};
use crate::server::tls::PairedClientRecord;

#[derive(Debug, Clone)]
pub enum StationAction {
    OpenQrTab,
    OpenLibraryTab,
    SelectGame(usize),
    LaunchGame(String),
    InspectGame(String),
    OneClickSetup,
    AllowFirewall,
    AddFolder,
    SetFocusDpiScale(u32),
}

#[allow(clippy::too_many_arguments)]
pub fn render_station_home(
    strings: &UiStrings,
    icons: &IconAtlas,
    config: &HostConfig,
    games: &[LibraryGameItem],
    focused_idx: usize,
    poster_cache: &BTreeMap<u32, Arc<RenderImage>>,
    hero_cache: &BTreeMap<String, Arc<RenderImage>>,
    logo_cache: &BTreeMap<String, Arc<RenderImage>>,
    paired_clients: &[PairedClientRecord],
    is_streaming: bool,
    firewall_allowed: bool,
    server_error: Option<&str>,
    is_busy: bool,
    on_action: impl Fn(StationAction, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> AnyElement {
    let visible: Vec<&LibraryGameItem> = games.iter().filter(|g| !g.hidden).collect();
    let clamped_idx = if visible.is_empty() {
        0
    } else {
        focused_idx.min(visible.len() - 1)
    };
    let featured = visible.get(clamped_idx).copied();

    div()
        .id("station_scroll")
        .size_full()
        .overflow_y_scroll()
        .p_6()
        .flex()
        .flex_col()
        .gap_5()
        .when(server_error.is_some(), |this| {
            this.child(
                div()
                    .w_full()
                    .rounded(px(12.0))
                    .bg(with_alpha(c_nebula_amber(), 0.12))
                    .border_1()
                    .border_color(c_nebula_amber())
                    .px_4()
                    .py_3()
                    .text_xs()
                    .text_color(c_nebula_amber())
                    .child(strings.server_error_banner),
            )
        })
        // 1. Figma Bento Dashboard: Hero Showcase (Left ~65%) + Focus/Network Stack (Right ~35%)
        .child({
            let hero_tex = featured.and_then(|g| hero_cache.get(&g.scanned.game_id).cloned());
            let has_hero_art = hero_tex.is_some();
            let logo_tex = featured.and_then(|g| logo_cache.get(&g.scanned.game_id).cloned());
            let has_logo = featured.is_some_and(|g| logo_cache.contains_key(&g.scanned.game_id));
            let featured_title = featured
                .map(|g| {
                    config
                        .game_overrides
                        .get(&g.scanned.game_id)
                        .and_then(|o| o.custom_name.clone())
                        .unwrap_or_else(|| g.scanned.name.clone())
                })
                .unwrap_or_else(|| "WarpStation".to_string());
            let featured_id = featured.map(|g| g.scanned.game_id.clone());
            let act_launch = on_action.clone();
            let act_inspect = on_action.clone();
            let act_qr = on_action.clone();
            let act_qr2 = on_action.clone();
            let act_fw = on_action.clone();
            let act_setup = on_action.clone();
            let act_dpi = on_action.clone();
            let hdr_active = warp_win::watchdog::is_output_hdr_active(None);
            let color_tag = if hdr_active {
                "HDR10 Active"
            } else {
                "SDR BT.709 Limited"
            };
            let focus_title = "Focus Mode";
            let focus_desc = match strings.lang {
                crate::config::UiLanguage::Vi => format!("DPI ảo · {color_tag}"),
                crate::config::UiLanguage::En => format!("Virtual DPI · {color_tag}"),
            };

            div()
                .w_full()
                .flex_shrink_0()
                .h(px(260.0))
                .flex()
                .gap_4()
                .child(
                    // Left Bento: Hero Showcase
                    div()
                        .flex_1()
                        .h_full()
                        .rounded(px(16.0))
                        .overflow_hidden()
                        .relative()
                        .bg(linear_gradient(
                            135.0,
                            linear_color_stop(with_alpha(c_phosphor_mint(), 0.24), 0.0),
                            linear_color_stop(with_alpha(c_ion_cyan(), 0.14), 1.0),
                        ))
                        .border_1()
                        .border_color(c_hairline())
                        .shadow(phosphor_focus_shadow(with_alpha(c_phosphor_mint(), 0.18)))
                        .when_some(hero_tex, |d, tex| {
                            d.child(img(tex).size_full().object_fit(ObjectFit::Cover))
                        })
                        .when(has_hero_art, |d| {
                            d.child(div().absolute().inset_0().bg(linear_gradient(
                                180.0,
                                linear_color_stop(gpui::rgba(0x0A08_1226), 0.0),
                                linear_color_stop(gpui::rgba(0x0A08_12E6), 1.0),
                            )))
                        })
                        .child(
                            div()
                                .absolute()
                                .top_4()
                                .left_5()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(pill_badge(
                                    if is_streaming {
                                        strings.status_playing.to_string()
                                    } else {
                                        color_tag.to_string()
                                    },
                                    c_ion_cyan(),
                                )),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom_5()
                                .left_6()
                                .right_6()
                                .flex()
                                .flex_col()
                                .gap_2p5()
                                .when_some(logo_tex, |d, logo| {
                                    d.child(
                                        img(logo)
                                            .h(px(64.0))
                                            .w(px(260.0))
                                            .object_fit(ObjectFit::Contain),
                                    )
                                })
                                .when(!has_logo, |d| {
                                    d.child(
                                        div()
                                            .text_2xl()
                                            .font_weight(FontWeight::EXTRA_BOLD)
                                            .text_color(if has_hero_art {
                                                gpui::rgba(0xF8FA_FCFF).into()
                                            } else {
                                                c_starlight()
                                            })
                                            .child(featured_title.clone()),
                                    )
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2p5()
                                        .when_some(featured_id.clone(), |d, gid| {
                                            let gid_l = gid.clone();
                                            let gid_i = gid;
                                            let al = act_launch.clone();
                                            let ai = act_inspect.clone();
                                            d.child(
                                                orbital_button(
                                                    "hero_warp_in",
                                                    strings.warp_in_launch,
                                                    true,
                                                    c_phosphor_mint(),
                                                    false,
                                                )
                                                .on_click(move |_, w, cx| {
                                                    al(
                                                        StationAction::LaunchGame(gid_l.clone()),
                                                        w,
                                                        cx,
                                                    );
                                                }),
                                            )
                                            .child(
                                                orbital_button(
                                                    "hero_inspect",
                                                    strings.inspect_details,
                                                    false,
                                                    c_ion_cyan(),
                                                    false,
                                                )
                                                .on_click(move |_, w, cx| {
                                                    ai(
                                                        StationAction::InspectGame(gid_i.clone()),
                                                        w,
                                                        cx,
                                                    );
                                                }),
                                            )
                                        })
                                        .when(featured_id.is_none(), |d| {
                                            let as_cb = act_setup.clone();
                                            d.child(
                                                orbital_button(
                                                    "hero_1click_setup",
                                                    strings.one_click_setup,
                                                    true,
                                                    c_phosphor_mint(),
                                                    is_busy,
                                                )
                                                .on_click(move |_, w, cx| {
                                                    as_cb(StationAction::OneClickSetup, w, cx);
                                                }),
                                            )
                                        })
                                        .child(
                                            orbital_button(
                                                "hero_qr_link",
                                                strings.link_phone_qr,
                                                false,
                                                c_phosphor_mint(),
                                                false,
                                            )
                                            .on_click(
                                                move |_, w, cx| {
                                                    act_qr(StationAction::OpenQrTab, w, cx);
                                                },
                                            ),
                                        ),
                                ),
                        ),
                )
                // Right Bento Stack: Focus Mode + Device/Network
                .child(
                    div()
                        .w(px(300.0))
                        .flex_shrink_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            section_card(
                                Some(Arc::clone(&icons.focus)),
                                focus_title,
                                c_phosphor_mint(),
                            )
                            .flex_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c_nebula_muted())
                                    .child(focus_desc),
                            )
                            .child(
                                div().flex().items_center().gap_1p5().children(
                                    [100u32, 125, 150, 175].into_iter().map(|pct| {
                                        let active = config.focus_dpi_scale_percent == pct;
                                        let cb = act_dpi.clone();
                                        orbital_button(
                                            ("home_dpi", pct as usize),
                                            format!("{pct}%"),
                                            active,
                                            c_phosphor_mint(),
                                            false,
                                        )
                                        .on_click(
                                            move |_, w, cx| {
                                                cb(StationAction::SetFocusDpiScale(pct), w, cx);
                                            },
                                        )
                                    }),
                                ),
                            ),
                        )
                        .child(
                            section_card(
                                Some(Arc::clone(&icons.qr)),
                                if paired_clients.is_empty() {
                                    strings.link_phone_qr
                                } else {
                                    match strings.lang {
                                        crate::config::UiLanguage::Vi => "Thiết bị & Mạng",
                                        crate::config::UiLanguage::En => "Device & Network",
                                    }
                                },
                                c_ion_cyan(),
                            )
                            .flex_1()
                            .child(div().text_xs().text_color(c_nebula_muted()).child(
                                if !firewall_allowed {
                                    strings.firewall_warn.to_string()
                                } else if paired_clients.is_empty() {
                                    strings.qr_subtitle.to_string()
                                } else {
                                    format!(
                                        "{} paired · Port {}",
                                        paired_clients.len(),
                                        config.control_port
                                    )
                                },
                            ))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        orbital_button(
                                            "bento_open_qr",
                                            strings.tab_qr,
                                            true,
                                            c_phosphor_mint(),
                                            false,
                                        )
                                        .on_click(
                                            move |_, w, cx| {
                                                act_qr2(StationAction::OpenQrTab, w, cx);
                                            },
                                        ),
                                    )
                                    .when(!firewall_allowed, |d| {
                                        d.child(
                                            orbital_button(
                                                "bento_allow_fw",
                                                strings.allow_firewall,
                                                false,
                                                c_nebula_amber(),
                                                false,
                                            )
                                            .on_click(
                                                move |_, w, cx| {
                                                    act_fw(StationAction::AllowFirewall, w, cx);
                                                },
                                            ),
                                        )
                                    }),
                            ),
                        ),
                )
        })
        // 3. Horizontal Jump-Back-In Shelf (Steam Big Screen Carousel)
        .child({
            let act_lib = on_action.clone();
            let act_prev = on_action.clone();
            let act_next = on_action.clone();
            let count = visible.len().min(16);
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .text_color(c_starlight())
                                .child(strings.recent_games),
                        )
                        .when(count > 1, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .children((0..count).map(|dot_i| {
                                        let is_cur = dot_i == clamped_idx;
                                        let cb = on_action.clone();
                                        div()
                                            .id(("home_dot", dot_i))
                                            .cursor_pointer()
                                            .h(px(6.0))
                                            .w(if is_cur { px(18.0) } else { px(6.0) })
                                            .rounded(px(99.0))
                                            .bg(if is_cur {
                                                c_phosphor_mint()
                                            } else {
                                                with_alpha(c_nebula_muted(), 0.45)
                                            })
                                            .on_click(move |_, w, cx| {
                                                cb(StationAction::SelectGame(dot_i), w, cx);
                                            })
                                    })),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .when(count > 1, |d| {
                            let prev_i = clamped_idx.saturating_sub(1);
                            let next_i = (clamped_idx + 1).min(count - 1);
                            d.child(
                                orbital_button(
                                    "home_prev",
                                    "‹",
                                    false,
                                    c_ion_cyan(),
                                    clamped_idx == 0,
                                )
                                .on_click(move |_, w, cx| {
                                    act_prev(StationAction::SelectGame(prev_i), w, cx);
                                }),
                            )
                            .child(
                                orbital_button(
                                    "home_next",
                                    "›",
                                    false,
                                    c_ion_cyan(),
                                    clamped_idx + 1 >= count,
                                )
                                .on_click(move |_, w, cx| {
                                    act_next(StationAction::SelectGame(next_i), w, cx);
                                }),
                            )
                        })
                        .child(
                            orbital_button(
                                "home_see_all",
                                format!("{} ({})", strings.tab_library, visible.len()),
                                false,
                                c_ion_cyan(),
                                false,
                            )
                            .on_click(move |_, w, cx| {
                                act_lib(StationAction::OpenLibraryTab, w, cx);
                            }),
                        ),
                )
        })
        .map(|this| {
            if visible.is_empty() {
                let act_add = on_action.clone();
                let act_setup = on_action.clone();
                this.child(
                    section_card(
                        Some(Arc::clone(&icons.library)),
                        strings.tab_library,
                        c_phosphor_mint(),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(c_nebula_muted())
                            .child(strings.no_games_hint),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                orbital_button(
                                    "empty_1click",
                                    strings.one_click_setup,
                                    true,
                                    c_phosphor_mint(),
                                    is_busy,
                                )
                                .on_click(move |_, w, cx| {
                                    act_setup(StationAction::OneClickSetup, w, cx);
                                }),
                            )
                            .child(
                                orbital_button(
                                    "empty_add_folder",
                                    strings.add_folder,
                                    false,
                                    c_ion_cyan(),
                                    is_busy,
                                )
                                .on_click(move |_, w, cx| {
                                    act_add(StationAction::AddFolder, w, cx);
                                }),
                            ),
                    ),
                )
            } else {
                this.child(
                    div()
                        .id("jump_back_in_carousel")
                        .w_full()
                        .flex_shrink_0()
                        .overflow_x_scroll()
                        .py_2()
                        .flex()
                        .items_center()
                        .gap_4()
                        .children(visible.iter().take(16).enumerate().map(|(idx, item)| {
                            let is_focused = idx == clamped_idx;
                            let poster = poster_cache.get(&item.appid_u32).cloned();
                            let gid = item.scanned.game_id.clone();
                            let card_title = config
                                .game_overrides
                                .get(&gid)
                                .and_then(|o| o.custom_name.clone())
                                .unwrap_or_else(|| item.scanned.name.clone());
                            let act = on_action.clone();
                            let (w, h) = if is_focused {
                                (168.0, 252.0)
                            } else {
                                (148.0, 222.0)
                            };
                            poster_cartridge_card(
                                ("home_card", idx),
                                card_title,
                                poster,
                                item.scanned.pe.compatibility,
                                is_focused,
                                w,
                                h,
                                Arc::clone(&icons.gamepad),
                                move |win, cx| {
                                    if is_focused {
                                        act(StationAction::LaunchGame(gid.clone()), win, cx);
                                    } else {
                                        act(StationAction::SelectGame(idx), win, cx);
                                    }
                                },
                            )
                        })),
                )
            }
        })
        .into_any_element()
}

pub fn compatibility_label(c: CompatibilityClass, strings: &UiStrings) -> &'static str {
    match c {
        CompatibilityClass::ZeroDriverXInputReady => strings.compat_controller,
        CompatibilityClass::KbMouseOrDirectInput => strings.compat_kb_mouse,
        CompatibilityClass::AntiCheatOrUwpWarning => strings.compat_notice,
    }
}
