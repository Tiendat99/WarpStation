//! Simplified gamer-friendly Settings tab in GPUI.

use std::sync::Arc;

use gpui::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use warp_steam::vdf::SteamUserInfo;

use crate::config::{HostConfig, UiLanguage};
use crate::gui::components::{orbital_button, pill_badge, section_card};
use crate::gui::library_view::FocusedTextInput;
use crate::gui::theme::{
    IconAtlas, UiStrings, c_hairline, c_ion_cyan, c_nebula_amber, c_nebula_muted, c_phosphor_mint,
    c_starlight, c_void_canvas,
};
use crate::updater::ReleaseCheckInfo;

#[derive(Debug, Clone)]
pub enum SettingsAction {
    SetLanguage(UiLanguage),
    ToggleAutoSyncStartup,
    ToggleMinimizeToTray,
    ToggleStartWithWindows,
    ToggleAutoFetchArtwork,
    FocusApiKeyInput,
    SelectSteamUser(u32),
    CheckForUpdates,
    InstallUpdateNow(ReleaseCheckInfo),
    OneClickRecommendedSetup,
    AllowFirewall,
    ProvisionOnlineVdd,
    SetFocusDpiScale(u32),
    RefreshDoctor,
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings_view(
    strings: &UiStrings,
    icons: &IconAtlas,
    config: &HostConfig,
    steam_users: &[SteamUserInfo],
    start_with_windows: bool,
    firewall_allowed: bool,
    vdd_ready: bool,
    host_version: &str,
    release_info: Option<&ReleaseCheckInfo>,
    update_status: &str,
    focused_input: FocusedTextInput,
    is_busy: bool,
    on_action: impl Fn(SettingsAction, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> AnyElement {
    let a_chk = on_action.clone();
    let a_inst = on_action.clone();
    let a_setup = on_action.clone();
    let a_fw = on_action.clone();
    let a_vi = on_action.clone();
    let a_en = on_action.clone();
    let a_sync = on_action.clone();
    let a_tray = on_action.clone();
    let a_sww = on_action.clone();
    let a_vdd_onl = on_action.clone();
    let a_doc = on_action.clone();
    let a_art = on_action.clone();
    let a_key = on_action.clone();

    div()
        .id("settings_view_scroll")
        .size_full()
        .overflow_y_scroll()
        .p_6()
        .flex()
        .flex_col()
        .gap_5()
        // 1. Updates
        .child(
            section_card(
                Some(Arc::clone(&icons.update)),
                strings.updates_title,
                c_phosphor_mint(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(pill_badge(format!("v{host_version}"), c_ion_cyan()))
                    .when_some(release_info, |d, info| {
                        if info.update_available {
                            d.child(pill_badge(info.latest_version.clone(), c_phosphor_mint()))
                        } else {
                            d.child(pill_badge(strings.up_to_date, c_phosphor_mint()))
                        }
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .child(
                        orbital_button(
                            "set_chk_upd",
                            strings.check_updates,
                            false,
                            c_ion_cyan(),
                            is_busy,
                        )
                        .on_click(move |_, w, cx| {
                            a_chk(SettingsAction::CheckForUpdates, w, cx);
                        }),
                    )
                    .when_some(release_info.filter(|r| r.update_available), |d, info| {
                        let info_c = info.clone();
                        let cb = a_inst.clone();
                        d.child(
                            orbital_button(
                                "set_install_upd",
                                format!("{} ({})", strings.update_now, info.latest_version),
                                true,
                                c_phosphor_mint(),
                                is_busy,
                            )
                            .on_click(move |_, w, cx| {
                                cb(SettingsAction::InstallUpdateNow(info_c.clone()), w, cx);
                            }),
                        )
                    }),
            )
            .when(!update_status.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(c_nebula_muted())
                        .child(update_status.to_string()),
                )
            }),
        )
        // 2. General
        .child(
            section_card(
                Some(Arc::clone(&icons.settings)),
                strings.tab_system,
                c_ion_cyan(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c_starlight())
                            .child(strings.language_label),
                    )
                    .child(
                        orbital_button(
                            "lang_vi",
                            "Tiếng Việt",
                            config.language == UiLanguage::Vi,
                            c_phosphor_mint(),
                            false,
                        )
                        .on_click(move |_, w, cx| {
                            a_vi(SettingsAction::SetLanguage(UiLanguage::Vi), w, cx);
                        }),
                    )
                    .child(
                        orbital_button(
                            "lang_en",
                            "English",
                            config.language == UiLanguage::En,
                            c_phosphor_mint(),
                            false,
                        )
                        .on_click(move |_, w, cx| {
                            a_en(SettingsAction::SetLanguage(UiLanguage::En), w, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        orbital_button(
                            "set_auto_sync",
                            format!(
                                "{}: {}",
                                strings.auto_sync_startup,
                                if config.auto_sync_on_startup {
                                    strings.on_label
                                } else {
                                    strings.off_label
                                }
                            ),
                            config.auto_sync_on_startup,
                            c_phosphor_mint(),
                            false,
                        )
                        .on_click(move |_, w, cx| {
                            a_sync(SettingsAction::ToggleAutoSyncStartup, w, cx);
                        }),
                    )
                    .child(
                        orbital_button(
                            "set_min_tray",
                            format!(
                                "{}: {}",
                                strings.minimize_to_tray,
                                if config.minimize_to_tray_on_close {
                                    strings.on_label
                                } else {
                                    strings.off_label
                                }
                            ),
                            config.minimize_to_tray_on_close,
                            c_phosphor_mint(),
                            false,
                        )
                        .on_click(move |_, w, cx| {
                            a_tray(SettingsAction::ToggleMinimizeToTray, w, cx);
                        }),
                    )
                    .child(
                        orbital_button(
                            "set_sww",
                            format!(
                                "{}: {}",
                                strings.start_with_windows,
                                if start_with_windows {
                                    strings.on_label
                                } else {
                                    strings.off_label
                                }
                            ),
                            start_with_windows,
                            c_ion_cyan(),
                            false,
                        )
                        .on_click(move |_, w, cx| {
                            a_sww(SettingsAction::ToggleStartWithWindows, w, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .child(
                        orbital_button(
                            "set_1click_setup",
                            strings.one_click_setup,
                            true,
                            c_phosphor_mint(),
                            is_busy,
                        )
                        .on_click(move |_, w, cx| {
                            a_setup(SettingsAction::OneClickRecommendedSetup, w, cx);
                        }),
                    )
                    .child(pill_badge(
                        if firewall_allowed {
                            strings.firewall_ok
                        } else {
                            strings.firewall_warn
                        },
                        if firewall_allowed {
                            c_phosphor_mint()
                        } else {
                            c_nebula_amber()
                        },
                    ))
                    .when(!firewall_allowed, |d| {
                        d.child(
                            orbital_button(
                                "set_allow_fw",
                                strings.allow_firewall,
                                true,
                                c_nebula_amber(),
                                is_busy,
                            )
                            .on_click(move |_, w, cx| {
                                a_fw(SettingsAction::AllowFirewall, w, cx);
                            }),
                        )
                    }),
            ),
        )
        // 3. Gaming Display (Virtual Display)
        .child(
            section_card(
                Some(Arc::clone(&icons.focus)),
                strings.virtual_display_title,
                c_phosphor_mint(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(pill_badge(
                        if vdd_ready {
                            strings.on_label
                        } else {
                            strings.off_label
                        },
                        if vdd_ready {
                            c_phosphor_mint()
                        } else {
                            c_nebula_amber()
                        },
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(c_nebula_muted())
                            .child(if vdd_ready {
                                strings.virtual_display_ready
                            } else {
                                strings.virtual_display_missing
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .when(!vdd_ready, |d| {
                        d.child(
                            orbital_button(
                                "set_vdd_online",
                                strings.virtual_display_setup,
                                true,
                                c_phosphor_mint(),
                                is_busy,
                            )
                            .on_click(move |_, w, cx| {
                                a_vdd_onl(SettingsAction::ProvisionOnlineVdd, w, cx);
                            }),
                        )
                    })
                    .child(
                        orbital_button(
                            "set_refresh_doc",
                            strings.recheck_label,
                            false,
                            c_nebula_muted(),
                            is_busy,
                        )
                        .on_click(move |_, w, cx| {
                            a_doc(SettingsAction::RefreshDoctor, w, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c_starlight())
                            .child(strings.focus_dpi_label),
                    )
                    .children([100u32, 125, 150, 175, 200].into_iter().map(|pct| {
                        let cb = on_action.clone();
                        orbital_button(
                            ("set_focus_dpi", pct as usize),
                            format!("{pct}%"),
                            config.focus_dpi_scale_percent == pct,
                            c_phosphor_mint(),
                            false,
                        )
                        .on_click(move |_, w, cx| {
                            cb(SettingsAction::SetFocusDpiScale(pct), w, cx);
                        })
                    })),
            ),
        )
        // 4. Artwork & Steam Account
        .child(
            section_card(
                Some(Arc::clone(&icons.art)),
                strings.artwork_and_steam_title,
                c_nebula_amber(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        orbital_button(
                            "set_auto_art",
                            format!(
                                "{}: {}",
                                strings.auto_fetch_art,
                                if config.auto_fetch_artwork {
                                    strings.on_label
                                } else {
                                    strings.off_label
                                }
                            ),
                            config.auto_fetch_artwork,
                            c_phosphor_mint(),
                            false,
                        )
                        .on_click(move |_, w, cx| {
                            a_art(SettingsAction::ToggleAutoFetchArtwork, w, cx);
                        }),
                    )
                    .child(
                        div()
                            .id("set_sgdb_key_box")
                            .flex_1()
                            .max_w(px(300.0))
                            .px_3()
                            .py_2()
                            .rounded(px(8.0))
                            .bg(c_void_canvas())
                            .border_1()
                            .border_color(if focused_input == FocusedTextInput::SgdbApiKey {
                                c_phosphor_mint()
                            } else {
                                c_hairline()
                            })
                            .cursor_text()
                            .on_click(move |_, w, cx| {
                                a_key(SettingsAction::FocusApiKeyInput, w, cx);
                            })
                            .child(div().text_xs().text_color(c_starlight()).child(
                                match config.steamgriddb_api_key.as_deref() {
                                    Some(k) if !k.is_empty() => {
                                        let masked = "•".repeat(k.len().min(12));
                                        if focused_input == FocusedTextInput::SgdbApiKey {
                                            format!("{masked}|")
                                        } else {
                                            masked
                                        }
                                    }
                                    _ if focused_input == FocusedTextInput::SgdbApiKey => {
                                        "|".to_string()
                                    }
                                    _ => strings.sgdb_key_placeholder.to_string(),
                                },
                            )),
                    ),
            )
            .when(!steam_users.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(c_nebula_muted())
                                .child(strings.steam_account_label),
                        )
                        .children(steam_users.iter().enumerate().map(|(i, user)| {
                            let selected = config.selected_steam_id3 == Some(user.steam_id3)
                                || (config.selected_steam_id3.is_none() && user.most_recent);
                            let uid = user.steam_id3;
                            let cb = on_action.clone();
                            orbital_button(
                                ("steam_usr", i),
                                user.persona_name.clone(),
                                selected,
                                c_ion_cyan(),
                                false,
                            )
                            .on_click(move |_, w, cx| {
                                cb(SettingsAction::SelectSteamUser(uid), w, cx);
                            })
                        })),
                )
            }),
        )
        .into_any_element()
}
