//! Steam Sync tab (`Steam Sync`): Scan folders, Dry-Run Diff Preview, Safe Sync, and 20-Snapshot Backups.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use warp_steam::backup::BackupSummary;
use warp_steam::sync::{DiffAction, SyncDiffEntry};

use crate::config::HostConfig;
use crate::gui::components::{orbital_button, pill_badge, section_card};
use crate::gui::theme::{
    IconAtlas, UiStrings, c_hairline, c_ion_cyan, c_nebula_amber, c_nebula_muted, c_nova_coral,
    c_phosphor_mint, c_starlight, c_void_canvas,
};

#[derive(Debug, Clone)]
pub enum SyncAction {
    OneClickRecommendedSetup,
    AddFolder,
    RemoveFolder(usize),
    RescanAndSync,
    RestoreBackup(PathBuf),
    RefreshBackups,
}

#[allow(clippy::too_many_arguments)]
pub fn render_sync_view(
    strings: &UiStrings,
    icons: &IconAtlas,
    config: &HostConfig,
    diff_entries: &[SyncDiffEntry],
    backups: &[BackupSummary],
    is_busy: bool,
    on_action: impl Fn(SyncAction, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> AnyElement {
    let a_1click = on_action.clone();
    let a_add = on_action.clone();
    let a_sync = on_action.clone();
    let a_ref_bk = on_action.clone();

    div()
        .id("sync_view_scroll")
        .size_full()
        .overflow_y_scroll()
        .p_6()
        .flex()
        .flex_col()
        .gap_5()
        // 1. Game Scan Folders
        .child(
            section_card(
                Some(Arc::clone(&icons.steam)),
                strings.game_folders_title,
                c_ion_cyan(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .child(
                        orbital_button(
                            "sync_1click_setup",
                            strings.one_click_setup,
                            true,
                            c_phosphor_mint(),
                            is_busy,
                        )
                        .on_click(move |_, w, cx| {
                            a_1click(SyncAction::OneClickRecommendedSetup, w, cx);
                        }),
                    )
                    .child(
                        orbital_button(
                            "sync_add_folder",
                            strings.add_folder,
                            false,
                            c_ion_cyan(),
                            is_busy,
                        )
                        .on_click(move |_, w, cx| {
                            a_add(SyncAction::AddFolder, w, cx);
                        }),
                    )
                    .child(
                        orbital_button(
                            "sync_apply_now",
                            strings.rescan_sync,
                            true,
                            c_ion_cyan(),
                            is_busy,
                        )
                        .on_click(move |_, w, cx| {
                            a_sync(SyncAction::RescanAndSync, w, cx);
                        }),
                    ),
            )
            .map(|this| {
                if config.scan_folders.is_empty() {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(c_nebula_muted())
                            .child(strings.no_folders_hint),
                    )
                } else {
                    this.children(config.scan_folders.iter().enumerate().map(|(idx, path)| {
                        let act = on_action.clone();
                        div()
                            .w_full()
                            .rounded(px(8.0))
                            .bg(c_void_canvas())
                            .border_1()
                            .border_color(c_hairline())
                            .px_3()
                            .py_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(c_starlight())
                                    .child(path.to_string_lossy().to_string()),
                            )
                            .child(
                                orbital_button(
                                    ("rm_folder", idx),
                                    "✕",
                                    false,
                                    c_nova_coral(),
                                    is_busy,
                                )
                                .on_click(move |_, w, cx| {
                                    act(SyncAction::RemoveFolder(idx), w, cx);
                                }),
                            )
                    }))
                }
            }),
        )
        // 2. Steam Library Status
        .child(
            section_card(
                Some(Arc::clone(&icons.steam)),
                strings.steam_list_title,
                c_phosphor_mint(),
            )
            .map(|this| {
                if diff_entries.is_empty() {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(c_nebula_muted())
                            .child(strings.steam_list_empty),
                    )
                } else {
                    this.children(diff_entries.iter().take(24).map(|entry| {
                        let (tag, accent) = match entry.action {
                            DiffAction::Add => (strings.diff_add, c_phosphor_mint()),
                            DiffAction::Update => (strings.diff_update, c_ion_cyan()),
                            DiffAction::Unchanged => (strings.diff_keep, c_nebula_muted()),
                            DiffAction::Warning => (strings.diff_warn, c_nebula_amber()),
                        };
                        div()
                            .w_full()
                            .rounded(px(8.0))
                            .bg(c_void_canvas())
                            .border_1()
                            .border_color(c_hairline())
                            .px_3()
                            .py_2()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(pill_badge(tag, accent))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c_starlight())
                                    .child(entry.app_name.clone()),
                            )
                    }))
                    .when(diff_entries.len() > 24, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(c_nebula_muted())
                                .child(format!("+{}", diff_entries.len() - 24)),
                        )
                    })
                }
            }),
        )
        // 3. Backups (1-Click Restore)
        .child(
            section_card(
                Some(Arc::clone(&icons.art)),
                strings.backups_title,
                c_nebula_amber(),
            )
            .child(
                orbital_button(
                    "sync_refresh_backups",
                    strings.refresh_backups,
                    false,
                    c_ion_cyan(),
                    is_busy,
                )
                .on_click(move |_, w, cx| {
                    a_ref_bk(SyncAction::RefreshBackups, w, cx);
                }),
            )
            .map(|d| {
                if backups.is_empty() {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(c_nebula_muted())
                            .child(strings.no_backups_hint),
                    )
                } else {
                    d.children(backups.iter().take(10).enumerate().map(|(idx, snap)| {
                        let dir = snap.snapshot_dir.clone();
                        let act = on_action.clone();
                        div()
                            .w_full()
                            .rounded(px(8.0))
                            .bg(c_void_canvas())
                            .border_1()
                            .border_color(c_hairline())
                            .px_3()
                            .py_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c_starlight())
                                    .child(snap.manifest.timestamp_label.clone()),
                            )
                            .child(
                                orbital_button(
                                    ("restore_bk", idx),
                                    strings.restore_backup,
                                    false,
                                    c_phosphor_mint(),
                                    is_busy,
                                )
                                .on_click(move |_, w, cx| {
                                    act(SyncAction::RestoreBackup(dir.clone()), w, cx);
                                }),
                            )
                    }))
                    .when(backups.len() > 10, |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(c_nebula_muted())
                                .child(format!("+{}", backups.len() - 10)),
                        )
                    })
                }
            }),
        )
        .into_any_element()
}
