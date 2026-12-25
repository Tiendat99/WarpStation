//! Reusable WARP-BOY // ORBITAL CONSOLE GPUI components matching Android Jetpack Compose 1:1.

use std::sync::Arc;

use gpui::{
    AnyElement, BoxShadow, Div, FontWeight, Hsla, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, RenderImage, SharedString, Stateful, StatefulInteractiveElement, Styled,
    StyledImage, WindowControlArea, div, img, linear_color_stop, linear_gradient, point,
    prelude::FluentBuilder as _, px,
};
use warp_win::pe::CompatibilityClass;

use crate::gui::theme::{
    IconAtlas, UiStrings, c_cartridge_bay, c_hairline, c_ion_cyan, c_nebula_amber, c_nebula_muted,
    c_nova_coral, c_on_accent, c_orbital_slate, c_phosphor_mint, c_primary_fill, c_starlight,
    c_surface_hover, c_void_canvas, is_light_theme, with_alpha,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Home,
    Library,
    LinkQr,
    SteamSync,
    System,
}

impl ActiveTab {
    #[allow(dead_code)]
    pub const ALL: [Self; 5] = [
        Self::Home,
        Self::Library,
        Self::LinkQr,
        Self::SteamSync,
        Self::System,
    ];

    /// Minimalist 3-tab primary navigation (Play · Library · Settings), matching Android.
    /// `LinkQr` & `SteamSync` remain reachable via 1-click cards on Play & Library screens.
    pub const PRIMARY: [Self; 3] = [Self::Home, Self::Library, Self::System];

    #[must_use]
    pub const fn label(self, s: &UiStrings) -> &'static str {
        match self {
            Self::Home => s.tab_home,
            Self::Library => s.tab_library,
            Self::LinkQr => s.tab_qr,
            Self::SteamSync => s.tab_sync,
            Self::System => s.tab_system,
        }
    }

    #[must_use]
    pub fn icon(self, icons: &IconAtlas) -> Arc<RenderImage> {
        match self {
            Self::Home => Arc::clone(&icons.station),
            Self::Library => Arc::clone(&icons.library),
            Self::LinkQr => Arc::clone(&icons.qr),
            Self::SteamSync => Arc::clone(&icons.steam),
            Self::System => Arc::clone(&icons.settings),
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Home => Self::Library,
            Self::Library => Self::LinkQr,
            Self::LinkQr => Self::SteamSync,
            Self::SteamSync => Self::System,
            Self::System => Self::Home,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Home => Self::System,
            Self::Library => Self::Home,
            Self::LinkQr => Self::Library,
            Self::SteamSync => Self::LinkQr,
            Self::System => Self::SteamSync,
        }
    }
}

/// Orbital status pill matching Android `OrbitalPill`.
pub fn pill_badge(text: impl Into<SharedString>, accent: Hsla) -> Div {
    div()
        .px_2p5()
        .py_1()
        .rounded(px(999.0))
        .bg(with_alpha(accent, 0.14))
        .border_1()
        .border_color(with_alpha(accent, 0.48))
        .flex()
        .items_center()
        .gap_1p5()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(accent)
                .child(text.into()),
        )
}

/// Elevated Space-GameBoy section card matching Android Surface cards.
pub fn section_card(
    icon: Option<Arc<RenderImage>>,
    title: impl Into<SharedString>,
    accent: Hsla,
) -> Div {
    div()
        .w_full()
        .flex_shrink_0()
        .rounded(px(14.0))
        .bg(c_cartridge_bay())
        .border_1()
        .border_color(c_hairline())
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when_some(icon, |this, ic| {
                    this.child(img(ic).size(px(18.0)).object_fit(ObjectFit::Contain))
                })
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(accent)
                        .child(title.into()),
                ),
        )
}

/// Interactive orbital button with phosphor/cyan focus glow.
pub fn orbital_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    accent: Hsla,
    disabled: bool,
) -> Stateful<Div> {
    let bg = if disabled {
        c_surface_hover()
    } else if primary {
        c_primary_fill()
    } else {
        c_surface_hover()
    };
    let fg = if disabled {
        c_nebula_muted()
    } else if primary {
        c_on_accent()
    } else {
        c_starlight()
    };
    let border = if disabled {
        c_hairline()
    } else if primary {
        c_primary_fill()
    } else {
        with_alpha(accent, 0.55)
    };

    div()
        .id(id)
        .px_3p5()
        .py_2()
        .rounded(px(10.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(|h| {
                    h.bg(if primary {
                        with_alpha(accent, 0.92)
                    } else {
                        with_alpha(accent, 0.22)
                    })
                    .border_color(c_starlight())
                    .shadow(phosphor_focus_shadow(with_alpha(accent, 0.45)))
                })
                .active(|a| {
                    a.bg(if primary {
                        with_alpha(accent, 0.78)
                    } else {
                        with_alpha(accent, 0.34)
                    })
                })
        })
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(fg)
                .child(label.into()),
        )
}

/// Phosphor mint focus glow shadow for selected Steam Big Screen cartridges.
#[must_use]
pub fn phosphor_focus_shadow(accent: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: with_alpha(accent, 0.42),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(16.0),
        spread_radius: px(1.0),
        inset: false,
    }]
}

/// Custom frameless Space Console titlebar (no ugly Windows white chrome).
#[allow(clippy::too_many_arguments)]
pub fn orbital_titlebar(
    strings: &UiStrings,
    icons: &IconAtlas,
    host_name: &str,
    paired_count: usize,
    is_streaming: bool,
    on_toggle_theme: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_open_qr: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_minimize: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_toggle_max: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_close_tray: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let status_dot = if is_streaming {
        c_ion_cyan()
    } else if paired_count > 0 {
        c_phosphor_mint()
    } else {
        c_nebula_amber()
    };
    let status_text = if is_streaming {
        strings.status_playing.to_string()
    } else if paired_count > 0 {
        match strings.lang {
            crate::config::UiLanguage::Vi => format!("{paired_count} máy đã ghép"),
            crate::config::UiLanguage::En => format!("{paired_count} linked"),
        }
    } else {
        strings.status_ready_qr.to_string()
    };

    div()
        .h(px(46.0))
        .w_full()
        .bg(c_orbital_slate())
        .border_b_1()
        .border_color(c_hairline())
        .px_4()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag)
                .flex()
                .items_center()
                .gap_3()
                .child(img(Arc::clone(&icons.logo)).size(px(26.0)).rounded(px(7.0)))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c_starlight())
                        .child("WarpStation"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c_nebula_muted())
                        .child(format!("• {host_name}")),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id("title_theme_toggle")
                        .cursor_pointer()
                        .px_2p5()
                        .py_1()
                        .rounded(px(999.0))
                        .bg(with_alpha(c_phosphor_mint(), 0.14))
                        .border_1()
                        .border_color(with_alpha(c_phosphor_mint(), 0.45))
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c_phosphor_mint())
                        .hover(|h| h.bg(with_alpha(c_phosphor_mint(), 0.24)))
                        .on_click(move |_, window, cx| on_toggle_theme(window, cx))
                        .child(if is_light_theme() {
                            match strings.lang {
                                crate::config::UiLanguage::Vi => "Tối",
                                crate::config::UiLanguage::En => "Dark",
                            }
                        } else {
                            match strings.lang {
                                crate::config::UiLanguage::Vi => "Sáng",
                                crate::config::UiLanguage::En => "Light",
                            }
                        }),
                )
                .child(
                    div()
                        .id("title_qr_pill")
                        .cursor_pointer()
                        .px_2p5()
                        .py_1()
                        .rounded(px(999.0))
                        .bg(with_alpha(status_dot, 0.14))
                        .border_1()
                        .border_color(with_alpha(status_dot, 0.45))
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .hover(|h| h.bg(with_alpha(status_dot, 0.24)))
                        .on_click(move |_, window, cx| on_open_qr(window, cx))
                        .child(div().size(px(7.0)).rounded(px(999.0)).bg(status_dot))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(status_dot)
                                .child(status_text),
                        ),
                )
                .child(window_ctrl_btn("win_min", "—", false, on_minimize))
                .child(window_ctrl_btn("win_max", "□", false, on_toggle_max))
                .child(window_ctrl_btn("win_close", "✕", true, on_close_tray)),
        )
        .into_any_element()
}

fn window_ctrl_btn(
    id: &'static str,
    symbol: &'static str,
    danger: bool,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let hover_bg = if danger {
        with_alpha(c_nova_coral(), 0.25)
    } else {
        c_surface_hover()
    };
    let hover_fg = if danger {
        c_nova_coral()
    } else {
        c_starlight()
    };
    div()
        .id(id)
        .w(px(30.0))
        .h(px(26.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(c_nebula_muted())
        .hover(move |h| h.bg(hover_bg).text_color(hover_fg))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(symbol)
}

/// SteamOS Big Screen Left Orbital Rail (`Home`, `Library`, `Link QR`, `Steam Sync`, `System`).
pub fn orbital_nav_rail(
    active: ActiveTab,
    strings: &UiStrings,
    icons: &IconAtlas,
    games_count: usize,
    paired_count: usize,
    on_select: impl Fn(ActiveTab, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> AnyElement {
    div()
        .w(px(196.0))
        .h_full()
        .bg(c_orbital_slate())
        .border_r_1()
        .border_color(c_hairline())
        .px_3()
        .py_4()
        .flex()
        .flex_col()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .children(ActiveTab::PRIMARY.into_iter().map(|tab| {
                    let is_active = tab == active;
                    let cb = on_select.clone();
                    let badge = match tab {
                        ActiveTab::Library if games_count > 0 => Some(games_count.to_string()),
                        ActiveTab::LinkQr if paired_count > 0 => Some(paired_count.to_string()),
                        _ => None,
                    };
                    div()
                        .id(("nav_tab", tab as usize))
                        .w_full()
                        .px_3()
                        .py_2p5()
                        .rounded(px(10.0))
                        .cursor_pointer()
                        .bg(if is_active {
                            c_cartridge_bay()
                        } else {
                            with_alpha(c_orbital_slate(), 0.0)
                        })
                        .border_1()
                        .border_color(if is_active {
                            c_phosphor_mint()
                        } else {
                            with_alpha(c_hairline(), 0.0)
                        })
                        .when(is_active, |d| {
                            d.shadow(phosphor_focus_shadow(with_alpha(c_phosphor_mint(), 0.30)))
                        })
                        .hover(|h| {
                            h.bg(c_surface_hover())
                                .border_color(with_alpha(c_ion_cyan(), 0.5))
                        })
                        .on_click(move |_, window, cx| cb(tab, window, cx))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .child(div().w(px(3.0)).h(px(16.0)).rounded(px(99.0)).bg(
                                    if is_active {
                                        c_phosphor_mint()
                                    } else {
                                        with_alpha(c_hairline(), 0.0)
                                    },
                                ))
                                .child(
                                    img(tab.icon(icons))
                                        .size(px(16.0))
                                        .object_fit(ObjectFit::Contain),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(if is_active {
                                            FontWeight::BOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(if is_active {
                                            c_starlight()
                                        } else {
                                            c_nebula_muted()
                                        })
                                        .child(tab.label(strings)),
                                ),
                        )
                        .when_some(badge, |d, b| {
                            d.child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(6.0))
                                    .bg(if is_active {
                                        with_alpha(c_phosphor_mint(), 0.2)
                                    } else {
                                        c_surface_hover()
                                    })
                                    .text_xs()
                                    .text_color(if is_active {
                                        c_phosphor_mint()
                                    } else {
                                        c_nebula_muted()
                                    })
                                    .child(b),
                            )
                        })
                })),
        )
        .child(
            div()
                .rounded(px(10.0))
                .bg(with_alpha(c_cartridge_bay(), 0.7))
                .border_1()
                .border_color(c_hairline())
                .p_2p5()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c_phosphor_mint())
                        .child(strings.nav_tagline),
                ),
        )
        .into_any_element()
}

/// Steam Big Screen Bottom Hint Bar (`A` Select • `X` Details • `Y` QR • `LB/RB` Tabs • `B` Back).
pub fn controller_hint_bar(strings: &UiStrings, status_banner: &str, is_busy: bool) -> AnyElement {
    div()
        .h(px(38.0))
        .w_full()
        .bg(c_orbital_slate())
        .border_t_1()
        .border_color(c_hairline())
        .px_4()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(is_busy, |d| {
                    d.child(div().size(px(8.0)).rounded(px(99.0)).bg(c_nebula_amber()))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(if is_busy {
                            c_nebula_amber()
                        } else {
                            c_nebula_muted()
                        })
                        .child(status_banner.to_string()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(hint_chip("A", strings.hint_select, c_phosphor_mint()))
                .child(hint_chip("X", strings.hint_inspect, c_ion_cyan()))
                .child(hint_chip("Y", strings.hint_qr, c_nebula_amber()))
                .child(hint_chip("LB/RB", strings.hint_tabs, c_nebula_muted()))
                .child(hint_chip("B", strings.hint_back, c_nova_coral())),
        )
        .into_any_element()
}

fn hint_chip(key: &'static str, label: &'static str, accent: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            div()
                .px_1p5()
                .py_0p5()
                .rounded(px(5.0))
                .bg(with_alpha(accent, 0.16))
                .border_1()
                .border_color(with_alpha(accent, 0.55))
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(accent)
                .child(key),
        )
        .child(div().text_xs().text_color(c_nebula_muted()).child(label))
}

/// Steam 2:3 Poster Cartridge card matching Android `SteamPosterCard`.
#[allow(clippy::too_many_arguments)]
pub fn poster_cartridge_card(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    poster: Option<Arc<RenderImage>>,
    compatibility: CompatibilityClass,
    focused: bool,
    width_px: f32,
    height_px: f32,
    _fallback_icon: Arc<RenderImage>,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let title_str: SharedString = title.into();
    let has_poster = poster.is_some();
    let compat_color = match compatibility {
        CompatibilityClass::ZeroDriverXInputReady => c_phosphor_mint(),
        CompatibilityClass::KbMouseOrDirectInput => c_ion_cyan(),
        CompatibilityClass::AntiCheatOrUwpWarning => c_nebula_amber(),
    };

    div()
        .id(id)
        .flex_shrink_0()
        .w(px(width_px))
        .h(px(height_px))
        .rounded(px(12.0))
        .overflow_hidden()
        .relative()
        .cursor_pointer()
        .bg(c_cartridge_bay())
        .border_2()
        .border_color(if focused {
            c_phosphor_mint()
        } else {
            c_hairline()
        })
        .when(focused, |d| {
            d.shadow(phosphor_focus_shadow(c_phosphor_mint()))
        })
        .hover(|h| {
            h.border_color(c_starlight())
                .bg(c_surface_hover())
                .shadow(phosphor_focus_shadow(with_alpha(compat_color, 0.45)))
        })
        .active(|a| a.border_color(c_phosphor_mint()).bg(c_cartridge_bay()))
        .on_click(move |_, window, cx| on_click(window, cx))
        .map(|this| {
            if let Some(tex) = poster {
                this.child(img(tex).size_full().object_fit(ObjectFit::Cover))
            } else {
                let initials: String = title_str
                    .split_whitespace()
                    .filter_map(|w| w.chars().next())
                    .take(2)
                    .collect::<String>()
                    .to_uppercase();
                let monogram = if initials.is_empty() {
                    "WS".to_string()
                } else {
                    initials
                };
                let hash = title_str.bytes().fold(0u32, |acc, b| {
                    acc.wrapping_mul(31).wrapping_add(u32::from(b))
                });
                let (c1, c2) = match hash % 4 {
                    0 => (gpui::rgba(0x4C1D_95FF), gpui::rgba(0x0596_69FF)),
                    1 => (gpui::rgba(0x5B21_B6FF), gpui::rgba(0x1E1B_4BFF)),
                    2 => (gpui::rgba(0x065F_46FF), gpui::rgba(0x6D28_D9FF)),
                    _ => (gpui::rgba(0x7C3A_EDFF), gpui::rgba(0x0F76_6EFF)),
                };
                this.bg(gpui::linear_gradient(
                    135.0,
                    gpui::linear_color_stop(c1, 0.0),
                    gpui::linear_color_stop(c2, 1.0),
                ))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .p_3()
                .gap_2()
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(gpui::rgba(0xFFFF_FFEE))
                        .child(monogram),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(gpui::rgba(0xE2E8_F0CC))
                        .child(title_str.clone()),
                )
            }
        })
        // Top-right compatibility status dot
        .child(
            div()
                .absolute()
                .top_2()
                .right_2()
                .size(px(9.0))
                .rounded(px(99.0))
                .bg(compat_color)
                .border_1()
                .border_color(c_void_canvas()),
        )
        // Focused quick-play phosphor badge
        .when(focused, |d| {
            d.child(
                div()
                    .absolute()
                    .top_2()
                    .left_2()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(6.0))
                    .bg(with_alpha(c_primary_fill(), 0.94))
                    .text_xs()
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(c_on_accent())
                    .child("▶"),
            )
        })
        // Bottom gradient title scrim only when focused AND poster artwork is present (avoids duplicate title)
        .when(focused && has_poster, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .pt_5()
                    .pb_2()
                    .px_2p5()
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(gpui::rgba(0x0A08_1200), 0.0),
                        linear_color_stop(gpui::rgba(0x0A08_12EA), 1.0),
                    ))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(gpui::rgba(0xF8FA_FCFF))
                            .text_ellipsis()
                            .child(title_str),
                    ),
            )
        })
}
