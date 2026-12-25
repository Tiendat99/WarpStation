//! 100% QR-Only Linking View — clean Space Visor QR + Linked Phones (zero IP/UUID/TLS jargon).

use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, RenderImage,
    StatefulInteractiveElement, Styled, StyledImage, div, img, prelude::FluentBuilder as _, px,
};
use warp_proto::pairing::{QR_TOKEN_TTL_SECS, QrPairingPayload};

use crate::gui::components::{orbital_button, phosphor_focus_shadow, pill_badge, section_card};
use crate::gui::theme::{
    IconAtlas, UiStrings, c_cartridge_bay, c_hairline, c_ion_cyan, c_nebula_amber, c_nebula_muted,
    c_nova_coral, c_phosphor_mint, c_starlight, c_void_canvas, with_alpha,
};
use crate::server::tls::PairedClientRecord;

#[derive(Debug, Clone)]
pub enum QrAction {
    RefreshQrToken,
    AllowFirewall,
    RevokeClient(String),
}

#[allow(clippy::too_many_arguments)]
pub fn render_qr_view(
    strings: &UiStrings,
    icons: &IconAtlas,
    qr_payload: Option<&QrPairingPayload>,
    qr_expires_at: Option<Instant>,
    qr_image: Option<Arc<RenderImage>>,
    paired_clients: &[PairedClientRecord],
    firewall_allowed: bool,
    is_busy: bool,
    server_error: Option<&str>,
    on_action: impl Fn(QrAction, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> AnyElement {
    let secs_left = qr_expires_at
        .map(|exp| exp.saturating_duration_since(Instant::now()).as_secs())
        .unwrap_or(0);
    let ttl_ratio = (secs_left as f32 / QR_TOKEN_TTL_SECS as f32).clamp(0.0, 1.0);
    let a_refresh = on_action.clone();
    let a_fw = on_action.clone();

    div()
        .id("qr_view_scroll")
        .size_full()
        .overflow_y_scroll()
        .p_6()
        .flex()
        .flex_col()
        .gap_5()
        .when(server_error.is_some(), |d| {
            d.child(
                div()
                    .w_full()
                    .rounded(px(12.0))
                    .bg(with_alpha(c_nova_coral(), 0.14))
                    .border_1()
                    .border_color(c_nova_coral())
                    .p_3()
                    .text_xs()
                    .text_color(c_nova_coral())
                    .child(strings.server_error_banner),
            )
        })
        // Main Space Visor QR Card
        .child(
            div()
                .w_full()
                .flex_shrink_0()
                .rounded(px(16.0))
                .bg(c_cartridge_bay())
                .border_1()
                .border_color(c_hairline())
                .p_6()
                .flex()
                .items_center()
                .gap_8()
                // Left: High-contrast Phosphor-framed QR
                .child(
                    div()
                        .p_4()
                        .rounded(px(16.0))
                        .bg(c_void_canvas())
                        .border_2()
                        .border_color(c_phosphor_mint())
                        .shadow(phosphor_focus_shadow(with_alpha(c_phosphor_mint(), 0.35)))
                        .child(
                            div()
                                .size(px(248.0))
                                .rounded(px(10.0))
                                .bg(gpui::rgba(0xFFFF_FFFF))
                                .p_2()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when_some(qr_image, |d, tex| {
                                    d.child(img(tex).size_full().object_fit(ObjectFit::Contain))
                                })
                                .when(qr_payload.is_none(), |d| {
                                    d.child(
                                        div()
                                            .text_xs()
                                            .text_color(gpui::rgba(0x1812_2BFF))
                                            .child(strings.refresh_qr),
                                    )
                                }),
                        ),
                )
                // Right: Friendly instructions, countdown bar & actions
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(img(Arc::clone(&icons.qr)).size(px(22.0)))
                                .child(
                                    div()
                                        .text_xl()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c_starlight())
                                        .child(strings.link_phone_qr),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c_nebula_muted())
                                .child(strings.qr_subtitle),
                        )
                        .when(qr_payload.is_some(), |d| {
                            d.child(div().flex().items_center().gap_2().child(pill_badge(
                                format!("{} {secs_left}s", strings.qr_refresh_in),
                                if secs_left > 15 {
                                    c_phosphor_mint()
                                } else {
                                    c_nebula_amber()
                                },
                            )))
                            // Countdown Bar
                            .child(
                                div()
                                    .w_full()
                                    .h(px(6.0))
                                    .rounded(px(99.0))
                                    .bg(c_void_canvas())
                                    .overflow_hidden()
                                    .child(div().h_full().w(gpui::relative(ttl_ratio)).bg(
                                        if secs_left > 15 {
                                            c_phosphor_mint()
                                        } else {
                                            c_nebula_amber()
                                        },
                                    )),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .child(
                                    orbital_button(
                                        "qr_refresh_btn",
                                        strings.refresh_qr,
                                        true,
                                        c_phosphor_mint(),
                                        false,
                                    )
                                    .on_click(
                                        move |_, w, cx| {
                                            a_refresh(QrAction::RefreshQrToken, w, cx);
                                        },
                                    ),
                                )
                                .when(!firewall_allowed, |d| {
                                    d.child(
                                        orbital_button(
                                            "qr_allow_fw_btn",
                                            strings.allow_firewall,
                                            true,
                                            c_nebula_amber(),
                                            is_busy,
                                        )
                                        .on_click(
                                            move |_, w, cx| {
                                                a_fw(QrAction::AllowFirewall, w, cx);
                                            },
                                        ),
                                    )
                                }),
                        ),
                ),
        )
        // Linked Phones
        .child(
            section_card(
                Some(Arc::clone(&icons.gamepad)),
                strings.linked_devices,
                c_ion_cyan(),
            )
            .map(|this| {
                if paired_clients.is_empty() {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(c_nebula_muted())
                            .child(strings.no_linked_devices),
                    )
                } else {
                    this.children(paired_clients.iter().enumerate().map(|(idx, client)| {
                        let uuid = client.client_uuid.clone();
                        let act = on_action.clone();
                        div()
                            .w_full()
                            .rounded(px(10.0))
                            .bg(c_void_canvas())
                            .border_1()
                            .border_color(c_hairline())
                            .px_4()
                            .py_3()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(pill_badge(
                                        strings.device_linked_badge,
                                        c_phosphor_mint(),
                                    ))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c_starlight())
                                            .child(client.device_name.clone()),
                                    ),
                            )
                            .child(
                                orbital_button(
                                    ("revoke_client", idx),
                                    strings.revoke_device,
                                    false,
                                    c_nova_coral(),
                                    false,
                                )
                                .on_click(move |_, w, cx| {
                                    act(QrAction::RevokeClient(uuid.clone()), w, cx);
                                }),
                            )
                    }))
                }
            }),
        )
        .into_any_element()
}
