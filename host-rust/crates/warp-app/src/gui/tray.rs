//! System Tray icon (`<15 MB` idle footprint) and background minimize/restore lifecycle.

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Events translated from the Windows System Tray into the `egui` application loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    SyncNow,
    Quit,
}

/// Owns the Windows System Tray icon and its context menu items.
pub struct HostTray {
    _tray: TrayIcon,
    open_id: MenuId,
    sync_id: MenuId,
    quit_id: MenuId,
}

impl HostTray {
    /// Initializes the Windows System Tray icon and wires wakeup repaints to `ctx`.
    pub fn new(ctx: &egui::Context) -> Result<Self, String> {
        let menu = Menu::new();
        let open_item = MenuItem::new("Open WarpStation", true, None);
        let sync_item = MenuItem::new("Sync Steam Now", true, None);
        let quit_item = MenuItem::new("Quit WarpStation", true, None);

        let open_id = open_item.id().clone();
        let sync_id = sync_item.id().clone();
        let quit_id = quit_item.id().clone();

        menu.append(&open_item).map_err(|e| e.to_string())?;
        menu.append(&sync_item).map_err(|e| e.to_string())?;
        menu.append(&quit_item).map_err(|e| e.to_string())?;

        let icon = build_tray_rgba_icon()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("WarpStation Portable Host")
            .with_icon(icon)
            .build()
            .map_err(|e| e.to_string())?;

        let ctx_tray = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |_ev| {
            ctx_tray.request_repaint();
        }));
        let ctx_menu = ctx.clone();
        MenuEvent::set_event_handler(Some(move |_ev| {
            ctx_menu.request_repaint();
        }));

        Ok(Self {
            _tray: tray,
            open_id,
            sync_id,
            quit_id,
        })
    }

    /// Polls pending tray clicks and context-menu commands.
    #[must_use]
    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = ev
            {
                actions.push(TrayAction::ShowWindow);
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == self.open_id {
                actions.push(TrayAction::ShowWindow);
            } else if ev.id == self.sync_id {
                actions.push(TrayAction::SyncNow);
            } else if ev.id == self.quit_id {
                actions.push(TrayAction::Quit);
            }
        }
        actions
    }
}

fn build_tray_rgba_icon() -> Result<Icon, String> {
    const SIZE: usize = 32;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let center = (SIZE as f32 - 1.0) * 0.5;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let idx = (y * SIZE + x) * 4;
            let dx = (x as f32 - center).abs();
            let dy = (y as f32 - center).abs();
            let inside = dx <= 13.5 && dy <= 13.5 && (dx + dy) <= 22.0;
            if inside {
                let inner_w = ((8..=11).contains(&x) && (9..=22).contains(&y))
                    || ((20..=23).contains(&x) && (9..=22).contains(&y))
                    || ((15..=20).contains(&y) && (x as i32 - 16).abs() <= 4);
                if inner_w {
                    rgba[idx] = 245;
                    rgba[idx + 1] = 248;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = 255;
                } else {
                    rgba[idx] = 72;
                    rgba[idx + 1] = 132;
                    rgba[idx + 2] = 250;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }
    Icon::from_rgba(rgba, SIZE as u32, SIZE as u32).map_err(|e| e.to_string())
}
