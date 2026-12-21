//! GPUI Library Vault (`2:3` Poster Grid) + Slide-over Cartridge Inspector Drawer + SteamGridDB Picker.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, RenderImage,
    StatefulInteractiveElement, Styled, StyledImage, div, img, prelude::FluentBuilder as _, px,
};
use warp_steam::artwork::GeneratedArtSet;
use warp_steam::scanner::ScannedGame;
use warp_steam::steamgriddb::{SgdbArtworkCandidate, SgdbGameSummary};
use warp_steam::storefronts::{GameLaunchSpec, GameSource};
use warp_win::pe::CompatibilityClass;

use crate::config::HostConfig;
use crate::gui::components::{orbital_button, pill_badge, poster_cartridge_card};
use crate::gui::station_view::compatibility_label;
use crate::gui::theme::{
    IconAtlas, UiStrings, c_cartridge_bay, c_hairline, c_ion_cyan, c_nebula_amber, c_nebula_muted,
    c_nova_coral, c_orbital_slate, c_phosphor_mint, c_starlight, c_surface_hover, c_void_canvas,
};

#[derive(Debug, Clone)]
pub struct LibraryGameItem {
    pub scanned: ScannedGame,
    pub source: GameSource,
    pub launch_spec: GameLaunchSpec,
    pub appid_u32: u32,
    pub hidden: bool,
    pub art_set: Option<GeneratedArtSet>,
}

#[derive(Debug, Clone, Default)]
pub struct ManualAddFormState {
    pub open: bool,
    pub name: String,
    pub target: String,
    pub args: String,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusedTextInput {
    None,
    LibrarySearch,
    InspectorArgs,
    SgdbQuery,
    SgdbApiKey,
    ManualName,
    ManualTarget,
    ManualArgs,
}

#[derive(Debug, Clone)]
pub enum LibraryAction {
    FocusInput(FocusedTextInput),
    ToggleFilterXInputOnly,
    ToggleShowHidden,
    AddFolder,
    OpenManualAdd,
    CloseManualAdd,
    PickManualFile,
    SaveManualGame,
    RemoveManualGame(String),
    RescanAndSync,
    SelectGame(String),
    CloseInspector,
    LaunchGame(String),
    ToggleDisableSteamInput(String),
    ToggleHidden(String),
    PickCustomCover(String),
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
}

#[allow(clippy::too_many_arguments)]
pub fn render_library_view(
    strings: &UiStrings,
    icons: &IconAtlas,
    config: &HostConfig,
    games: &[LibraryGameItem],
    poster_cache: &BTreeMap<u32, Arc<RenderImage>>,
    hero_cache: &BTreeMap<String, Arc<RenderImage>>,
    thumb_cache: &BTreeMap<String, Arc<RenderImage>>,
    search_query: &str,
    only_xinput: bool,
    show_hidden: bool,
    selected_game_id: Option<&str>,
    focused_input: FocusedTextInput,
    sgdb_picker: &SgdbPickerState,
    manual_form: &ManualAddFormState,
    is_busy: bool,
    on_action: impl Fn(LibraryAction, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> AnyElement {
    let q_lower = search_query.trim().to_ascii_lowercase();
    let filtered: Vec<&LibraryGameItem> = games
        .iter()
        .filter(|g| show_hidden || !g.hidden)
        .filter(|g| {
            !only_xinput || g.scanned.pe.compatibility == CompatibilityClass::ZeroDriverXInputReady
        })
        .filter(|g| {
            if q_lower.is_empty() {
                true
            } else {
                let effective = config
                    .game_overrides
                    .get(&g.scanned.game_id)
                    .and_then(|o| o.custom_name.as_deref())
                    .unwrap_or(g.scanned.name.as_str());
                effective.to_ascii_lowercase().contains(&q_lower)
            }
        })
        .collect();

    let selected_item =
        selected_game_id.and_then(|id| games.iter().find(|g| g.scanned.game_id == id));

    div()
        .size_full()
        .flex()
        .overflow_hidden()
        // Left/Main Poster Vault
        .child(
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                // Toolbar
                .child({
                    let a_search = on_action.clone();
                    let a_xinput = on_action.clone();
                    let a_hidden = on_action.clone();
                    let a_add = on_action.clone();
                    let a_manual = on_action.clone();
                    let a_sync = on_action.clone();
                    let search_active = focused_input == FocusedTextInput::LibrarySearch;

                    div()
                        .w_full()
                        .px_6()
                        .py_4()
                        .border_b_1()
                        .border_color(c_hairline())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .id("lib_search_box")
                                .flex_1()
                                .max_w(px(360.0))
                                .px_3()
                                .py_2()
                                .rounded(px(10.0))
                                .bg(c_cartridge_bay())
                                .border_1()
                                .border_color(if search_active {
                                    c_phosphor_mint()
                                } else {
                                    c_hairline()
                                })
                                .cursor_text()
                                .on_click(move |_, w, cx| {
                                    a_search(
                                        LibraryAction::FocusInput(FocusedTextInput::LibrarySearch),
                                        w,
                                        cx,
                                    );
                                })
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(if search_query.is_empty() {
                                            c_nebula_muted()
                                        } else {
                                            c_starlight()
                                        })
                                        .child(if search_query.is_empty() {
                                            strings.search_games_hint.to_string()
                                        } else if search_active {
                                            format!("{search_query}|")
                                        } else {
                                            search_query.to_string()
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    orbital_button(
                                        "lib_filter_xinput",
                                        strings.filter_controller,
                                        only_xinput,
                                        c_phosphor_mint(),
                                        false,
                                    )
                                    .on_click(
                                        move |_, w, cx| {
                                            a_xinput(LibraryAction::ToggleFilterXInputOnly, w, cx);
                                        },
                                    ),
                                )
                                .child(
                                    orbital_button(
                                        "lib_filter_hidden",
                                        strings.show_hidden,
                                        show_hidden,
                                        c_nebula_amber(),
                                        false,
                                    )
                                    .on_click(
                                        move |_, w, cx| {
                                            a_hidden(LibraryAction::ToggleShowHidden, w, cx);
                                        },
                                    ),
                                )
                                .child(
                                    orbital_button(
                                        "lib_add_manual",
                                        strings.add_manual_game,
                                        manual_form.open,
                                        c_ion_cyan(),
                                        false,
                                    )
                                    .on_click(
                                        move |_, w, cx| {
                                            a_manual(LibraryAction::OpenManualAdd, w, cx);
                                        },
                                    ),
                                )
                                .child(
                                    orbital_button(
                                        "lib_add_folder",
                                        strings.add_folder,
                                        false,
                                        c_ion_cyan(),
                                        is_busy,
                                    )
                                    .on_click(
                                        move |_, w, cx| {
                                            a_add(LibraryAction::AddFolder, w, cx);
                                        },
                                    ),
                                )
                                .child(
                                    orbital_button(
                                        "lib_rescan",
                                        strings.rescan_sync,
                                        true,
                                        c_phosphor_mint(),
                                        is_busy,
                                    )
                                    .on_click(
                                        move |_, w, cx| {
                                            a_sync(LibraryAction::RescanAndSync, w, cx);
                                        },
                                    ),
                                ),
                        )
                })
                // 2:3 Poster Grid
                .child(
                    div()
                        .id("library_grid_scroll")
                        .flex_1()
                        .w_full()
                        .overflow_y_scroll()
                        .p_6()
                        .map(|this| {
                            if filtered.is_empty() {
                                this.flex().items_center().justify_center().child(
                                    div()
                                        .rounded(px(14.0))
                                        .bg(c_cartridge_bay())
                                        .border_1()
                                        .border_color(c_hairline())
                                        .p_6()
                                        .text_sm()
                                        .text_color(c_nebula_muted())
                                        .child(strings.no_games_hint),
                                )
                            } else {
                                this.flex().flex_wrap().items_start().gap_4().children(
                                    filtered.iter().enumerate().map(|(i, item)| {
                                        let is_sel =
                                            selected_game_id == Some(item.scanned.game_id.as_str());
                                        let gid = item.scanned.game_id.clone();
                                        let card_title = config
                                            .game_overrides
                                            .get(&gid)
                                            .and_then(|o| o.custom_name.clone())
                                            .unwrap_or_else(|| item.scanned.name.clone());
                                        let poster = poster_cache.get(&item.appid_u32).cloned();
                                        let act = on_action.clone();
                                        poster_cartridge_card(
                                            ("lib_card", i),
                                            card_title,
                                            poster,
                                            item.scanned.pe.compatibility,
                                            is_sel,
                                            148.0,
                                            222.0,
                                            Arc::clone(&icons.gamepad),
                                            move |w, cx| {
                                                act(LibraryAction::SelectGame(gid.clone()), w, cx);
                                            },
                                        )
                                    }),
                                )
                            }
                        }),
                ),
        )
        // Slide-Over Manual Add Game Drawer OR Cartridge Inspector Drawer
        .when(manual_form.open, |this| {
            this.child(render_manual_add_drawer(
                strings,
                manual_form,
                focused_input,
                on_action.clone(),
            ))
        })
        .when_some(selected_item.filter(|_| !manual_form.open), |this, item| {
            this.child(render_inspector_drawer(
                strings,
                icons,
                config,
                item,
                hero_cache.get(&item.scanned.game_id).cloned(),
                thumb_cache,
                focused_input,
                sgdb_picker,
                is_busy,
                on_action,
            ))
        })
        .into_any_element()
}

fn render_manual_add_drawer(
    strings: &UiStrings,
    form: &ManualAddFormState,
    focused_input: FocusedTextInput,
    on_action: impl Fn(LibraryAction, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> AnyElement {
    let a_close = on_action.clone();
    let a_name = on_action.clone();
    let a_target = on_action.clone();
    let a_args = on_action.clone();
    let a_pick = on_action.clone();
    let a_save = on_action.clone();
    let can_save = !form.name.trim().is_empty() && !form.target.trim().is_empty();

    div()
        .id("manual_add_drawer")
        .w(px(360.0))
        .h_full()
        .flex_shrink_0()
        .bg(c_orbital_slate())
        .border_l_1()
        .border_color(c_hairline())
        .p_5()
        .flex()
        .flex_col()
        .gap_3p5()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c_starlight())
                        .child(strings.manual_game_title),
                )
                .child(
                    orbital_button("manual_close_btn", "✕", false, c_nebula_muted(), false)
                        .on_click(move |_, w, cx| {
                            a_close(LibraryAction::CloseManualAdd, w, cx);
                        }),
                ),
        )
        .child(
            div()
                .id("manual_name_input")
                .w_full()
                .px_3()
                .py_2()
                .rounded(px(8.0))
                .bg(c_void_canvas())
                .border_1()
                .border_color(if focused_input == FocusedTextInput::ManualName {
                    c_phosphor_mint()
                } else {
                    c_hairline()
                })
                .cursor_text()
                .on_click(move |_, w, cx| {
                    a_name(
                        LibraryAction::FocusInput(FocusedTextInput::ManualName),
                        w,
                        cx,
                    );
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(if form.name.is_empty() {
                            c_nebula_muted()
                        } else {
                            c_starlight()
                        })
                        .child(if form.name.is_empty() {
                            strings.manual_name_placeholder.to_string()
                        } else if focused_input == FocusedTextInput::ManualName {
                            format!("{}|", form.name)
                        } else {
                            form.name.clone()
                        }),
                ),
        )
        .child(
            div()
                .id("manual_target_input")
                .w_full()
                .px_3()
                .py_2()
                .rounded(px(8.0))
                .bg(c_void_canvas())
                .border_1()
                .border_color(if focused_input == FocusedTextInput::ManualTarget {
                    c_phosphor_mint()
                } else {
                    c_hairline()
                })
                .cursor_text()
                .on_click(move |_, w, cx| {
                    a_target(
                        LibraryAction::FocusInput(FocusedTextInput::ManualTarget),
                        w,
                        cx,
                    );
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(if form.target.is_empty() {
                            c_nebula_muted()
                        } else {
                            c_starlight()
                        })
                        .child(if form.target.is_empty() {
                            strings.manual_target_placeholder.to_string()
                        } else if focused_input == FocusedTextInput::ManualTarget {
                            format!("{}|", form.target)
                        } else {
                            form.target.clone()
                        }),
                ),
        )
        .child(
            orbital_button(
                "manual_pick_btn",
                strings.manual_pick_file,
                false,
                c_ion_cyan(),
                false,
            )
            .on_click(move |_, w, cx| {
                a_pick(LibraryAction::PickManualFile, w, cx);
            }),
        )
        .child(
            div()
                .id("manual_args_input")
                .w_full()
                .px_3()
                .py_2()
                .rounded(px(8.0))
                .bg(c_void_canvas())
                .border_1()
                .border_color(if focused_input == FocusedTextInput::ManualArgs {
                    c_phosphor_mint()
                } else {
                    c_hairline()
                })
                .cursor_text()
                .on_click(move |_, w, cx| {
                    a_args(
                        LibraryAction::FocusInput(FocusedTextInput::ManualArgs),
                        w,
                        cx,
                    );
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(if form.args.is_empty() {
                            c_nebula_muted()
                        } else {
                            c_starlight()
                        })
                        .child(if form.args.is_empty() {
                            strings.manual_args_placeholder.to_string()
                        } else if focused_input == FocusedTextInput::ManualArgs {
                            format!("{}|", form.args)
                        } else {
                            form.args.clone()
                        }),
                ),
        )
        .child(
            orbital_button(
                "manual_save_btn",
                strings.manual_save,
                can_save,
                c_phosphor_mint(),
                !can_save,
            )
            .on_click(move |_, w, cx| {
                a_save(LibraryAction::SaveManualGame, w, cx);
            }),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_inspector_drawer(
    strings: &UiStrings,
    icons: &IconAtlas,
    config: &HostConfig,
    item: &LibraryGameItem,
    hero_tex: Option<Arc<RenderImage>>,
    thumb_cache: &BTreeMap<String, Arc<RenderImage>>,
    focused_input: FocusedTextInput,
    sgdb_picker: &SgdbPickerState,
    is_busy: bool,
    on_action: impl Fn(LibraryAction, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> AnyElement {
    let gid = item.scanned.game_id.clone();
    let ov = config.game_overrides.get(&gid).cloned().unwrap_or_default();
    let display_name = ov
        .custom_name
        .clone()
        .unwrap_or_else(|| item.scanned.name.clone());

    let a_close = on_action.clone();
    let a_launch = on_action.clone();
    let a_steam = on_action.clone();
    let a_hide = on_action.clone();
    let a_cover = on_action.clone();
    let a_args = on_action.clone();
    let a_sgdb_focus = on_action.clone();
    let a_sgdb_search = on_action.clone();

    let gid_launch = gid.clone();
    let gid_steam = gid.clone();
    let gid_hide = gid.clone();
    let gid_cover = gid.clone();
    let gid_sgdb = gid.clone();
    let gid_remove = gid.clone();
    let is_manual = item.source == GameSource::ManualCustom;
    let a_remove = on_action.clone();
    let sgdb_for_this_game = sgdb_picker.game_id == gid;
    let sgdb_query_str = if sgdb_for_this_game && !sgdb_picker.query.is_empty() {
        sgdb_picker.query.clone()
    } else {
        display_name.clone()
    };

    div()
        .id("inspector_drawer_scroll")
        .w(px(340.0))
        .h_full()
        .bg(c_orbital_slate())
        .border_l_1()
        .border_color(c_hairline())
        .overflow_y_scroll()
        .p_5()
        .flex()
        .flex_col()
        .gap_4()
        // Header + Close
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c_ion_cyan())
                        .child(strings.game_info_title),
                )
                .child(
                    orbital_button("insp_close", "✕", false, c_nebula_muted(), false).on_click(
                        move |_, w, cx| {
                            a_close(LibraryAction::CloseInspector, w, cx);
                        },
                    ),
                ),
        )
        // Hero thumbnail
        .when_some(hero_tex, |d, tex| {
            d.child(
                div()
                    .w_full()
                    .h(px(120.0))
                    .rounded(px(10.0))
                    .overflow_hidden()
                    .border_1()
                    .border_color(c_hairline())
                    .child(img(tex).size_full().object_fit(ObjectFit::Cover)),
            )
        })
        // Title & Compatibility badge
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c_starlight())
                        .child(display_name),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(pill_badge(item.source.badge_label(), c_ion_cyan()))
                        .child(pill_badge(
                            compatibility_label(item.scanned.pe.compatibility, strings),
                            match item.scanned.pe.compatibility {
                                CompatibilityClass::ZeroDriverXInputReady => c_phosphor_mint(),
                                CompatibilityClass::KbMouseOrDirectInput => c_ion_cyan(),
                                CompatibilityClass::AntiCheatOrUwpWarning => c_nebula_amber(),
                            },
                        )),
                ),
        )
        // Play + Remove Manual Game
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    orbital_button(
                        "insp_play",
                        strings.warp_in_launch,
                        true,
                        c_phosphor_mint(),
                        false,
                    )
                    .on_click(move |_, w, cx| {
                        a_launch(LibraryAction::LaunchGame(gid_launch.clone()), w, cx);
                    }),
                )
                .when(is_manual, |d| {
                    let cb = a_remove.clone();
                    let id_rm = gid_remove.clone();
                    d.child(
                        orbital_button(
                            "insp_remove_manual",
                            strings.manual_remove,
                            false,
                            c_nova_coral(),
                            false,
                        )
                        .on_click(move |_, w, cx| {
                            cb(LibraryAction::RemoveManualGame(id_rm.clone()), w, cx);
                        }),
                    )
                }),
        )
        // Launch Args input
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c_nebula_muted())
                        .child(strings.launch_args),
                )
                .child(
                    div()
                        .id("insp_args_box")
                        .w_full()
                        .px_3()
                        .py_2()
                        .rounded(px(8.0))
                        .bg(c_cartridge_bay())
                        .border_1()
                        .border_color(if focused_input == FocusedTextInput::InspectorArgs {
                            c_phosphor_mint()
                        } else {
                            c_hairline()
                        })
                        .cursor_text()
                        .on_click(move |_, w, cx| {
                            a_args(
                                LibraryAction::FocusInput(FocusedTextInput::InspectorArgs),
                                w,
                                cx,
                            );
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(if ov.launch_options.is_empty() {
                                    c_nebula_muted()
                                } else {
                                    c_starlight()
                                })
                                .child(if ov.launch_options.is_empty() {
                                    strings.launch_args_placeholder.to_string()
                                } else if focused_input == FocusedTextInput::InspectorArgs {
                                    format!("{}|", ov.launch_options)
                                } else {
                                    ov.launch_options.clone()
                                }),
                        ),
                ),
        )
        // Toggles & local cover
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    orbital_button(
                        "insp_steam_input",
                        format!(
                            "{}: {}",
                            strings.disable_steam_input,
                            if ov.disable_steam_input {
                                strings.on_label
                            } else {
                                strings.off_label
                            }
                        ),
                        ov.disable_steam_input,
                        c_ion_cyan(),
                        false,
                    )
                    .on_click(move |_, w, cx| {
                        a_steam(
                            LibraryAction::ToggleDisableSteamInput(gid_steam.clone()),
                            w,
                            cx,
                        );
                    }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            orbital_button(
                                "insp_pick_cover",
                                strings.pick_cover,
                                false,
                                c_ion_cyan(),
                                is_busy,
                            )
                            .on_click(move |_, w, cx| {
                                a_cover(LibraryAction::PickCustomCover(gid_cover.clone()), w, cx);
                            }),
                        )
                        .child(
                            orbital_button(
                                "insp_hide",
                                if item.hidden {
                                    strings.unhide_game
                                } else {
                                    strings.hide_game
                                },
                                false,
                                c_nebula_amber(),
                                false,
                            )
                            .on_click(move |_, w, cx| {
                                a_hide(LibraryAction::ToggleHidden(gid_hide.clone()), w, cx);
                            }),
                        ),
                ),
        )
        // SteamGridDB Picker
        .child(
            div()
                .w_full()
                .rounded(px(12.0))
                .bg(c_cartridge_bay())
                .border_1()
                .border_color(c_hairline())
                .p_3()
                .flex()
                .flex_col()
                .gap_2p5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(img(Arc::clone(&icons.art)).size(px(16.0)))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(c_phosphor_mint())
                                .child(strings.change_cover_title),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("sgdb_query_box")
                                .flex_1()
                                .px_2p5()
                                .py_1p5()
                                .rounded(px(8.0))
                                .bg(c_void_canvas())
                                .border_1()
                                .border_color(if focused_input == FocusedTextInput::SgdbQuery {
                                    c_phosphor_mint()
                                } else {
                                    c_hairline()
                                })
                                .cursor_text()
                                .on_click(move |_, w, cx| {
                                    a_sgdb_focus(
                                        LibraryAction::FocusInput(FocusedTextInput::SgdbQuery),
                                        w,
                                        cx,
                                    );
                                })
                                .child(div().text_xs().text_color(c_starlight()).child(
                                    if focused_input == FocusedTextInput::SgdbQuery {
                                        format!("{sgdb_query_str}|")
                                    } else {
                                        sgdb_query_str.clone()
                                    },
                                )),
                        )
                        .child(
                            orbital_button(
                                "sgdb_search_btn",
                                strings.find_label,
                                true,
                                c_ion_cyan(),
                                sgdb_picker.is_loading && sgdb_for_this_game,
                            )
                            .on_click(move |_, w, cx| {
                                a_sgdb_search(
                                    LibraryAction::SearchSteamGridDb {
                                        game_id: gid_sgdb.clone(),
                                        query: sgdb_query_str.clone(),
                                    },
                                    w,
                                    cx,
                                );
                            }),
                        ),
                )
                .when_some(
                    sgdb_picker.error.as_ref().filter(|_| sgdb_for_this_game),
                    |d, err| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(c_nebula_amber())
                                .child(err.clone()),
                        )
                    },
                )
                .when(
                    sgdb_for_this_game && sgdb_picker.selected_sgdb_id.is_some(),
                    |d| {
                        let sgdb_id = sgdb_picker.selected_sgdb_id.unwrap_or(0);
                        let a_slot = on_action.clone();
                        let slots = [
                            ("poster", strings.slot_poster),
                            ("hero", strings.slot_hero),
                            ("logo", strings.slot_logo),
                        ];
                        d.child(div().flex().items_center().gap_1p5().children(
                            slots.into_iter().enumerate().map(|(s_idx, (slot, lbl))| {
                                let active = sgdb_picker.active_slot == slot;
                                let cb = a_slot.clone();
                                orbital_button(
                                    ("sgdb_slot", s_idx),
                                    lbl,
                                    active,
                                    c_phosphor_mint(),
                                    sgdb_picker.is_loading,
                                )
                                .on_click(move |_, w, cx| {
                                    cb(
                                        LibraryAction::LoadSgdbCandidates {
                                            sgdb_game_id: sgdb_id,
                                            slot: slot.to_string(),
                                        },
                                        w,
                                        cx,
                                    );
                                })
                            }),
                        ))
                    },
                )
                .when(
                    sgdb_for_this_game && !sgdb_picker.candidates.is_empty(),
                    |d| {
                        let sgdb_id = sgdb_picker.selected_sgdb_id.unwrap_or(0);
                        let slot = sgdb_picker.active_slot.clone();
                        let appid_u32 = item.appid_u32;
                        let g_id = gid.clone();
                        let a_apply = on_action.clone();
                        d.child(
                            div().flex().flex_wrap().gap_2().children(
                                sgdb_picker.candidates.iter().take(6).enumerate().map(
                                    |(idx, cand)| {
                                        let thumb = thumb_cache.get(&cand.thumb).cloned();
                                        let url = cand.url.clone();
                                        let slot_c = slot.clone();
                                        let g_c = g_id.clone();
                                        let cb = a_apply.clone();
                                        div()
                                            .id(("sgdb_cand", idx))
                                            .w(px(94.0))
                                            .h(px(64.0))
                                            .rounded(px(8.0))
                                            .overflow_hidden()
                                            .bg(c_surface_hover())
                                            .border_1()
                                            .border_color(c_hairline())
                                            .cursor_pointer()
                                            .hover(|h| h.border_color(c_phosphor_mint()))
                                            .on_click(move |_, w, cx| {
                                                cb(
                                                    LibraryAction::ApplySgdbCandidate {
                                                        game_id: g_c.clone(),
                                                        appid_u32,
                                                        slot: slot_c.clone(),
                                                        url: url.clone(),
                                                        sgdb_game_id: sgdb_id,
                                                    },
                                                    w,
                                                    cx,
                                                );
                                            })
                                            .when_some(thumb, |d2, tex| {
                                                d2.child(
                                                    img(tex)
                                                        .size_full()
                                                        .object_fit(ObjectFit::Cover),
                                                )
                                            })
                                    },
                                ),
                            ),
                        )
                    },
                ),
        )
        .into_any_element()
}
