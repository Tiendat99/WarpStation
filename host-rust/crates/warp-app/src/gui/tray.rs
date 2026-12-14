//! System Tray icon (`<15 MB` idle footprint) and background minimize/restore lifecycle.

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

const TRAY_READY_PNG: &[u8] = include_bytes!("../../../../../assets/icons/tray_ready_64.png");
const TRAY_STREAMING_PNG: &[u8] =
    include_bytes!("../../../../../assets/icons/tray_streaming_64.png");

/// Events translated from the Windows System Tray into the `egui` application loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    ShowQrLink,
    SyncNow,
    Quit,
}

/// Owns the Windows System Tray icon and its context menu items.
pub struct HostTray {
    tray: TrayIcon,
    open_id: MenuId,
    qr_id: MenuId,
    sync_id: MenuId,
    quit_id: MenuId,
    ready_icon: Icon,
    streaming_icon: Icon,
    last_streaming: bool,
}

impl HostTray {
    /// Initializes the Windows System Tray icon and wires wakeup repaints to `ctx`.
    pub fn new(ctx: &egui::Context) -> Result<Self, String> {
        let menu = Menu::new();
        let open_item = MenuItem::new("Open WarpStation", true, None);
        let qr_item = MenuItem::new("Link Android (QR Code)", true, None);
        let sync_item = MenuItem::new("Sync Steam Now", true, None);
        let quit_item = MenuItem::new("Quit WarpStation", true, None);

        let open_id = open_item.id().clone();
        let qr_id = qr_item.id().clone();
        let sync_id = sync_item.id().clone();
        let quit_id = quit_item.id().clone();

        menu.append(&open_item).map_err(|e| e.to_string())?;
        menu.append(&qr_item).map_err(|e| e.to_string())?;
        menu.append(&sync_item).map_err(|e| e.to_string())?;
        menu.append(&quit_item).map_err(|e| e.to_string())?;

        let ready_icon = load_png_tray_icon(TRAY_READY_PNG)?;
        let streaming_icon = load_png_tray_icon(TRAY_STREAMING_PNG)?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("WarpStation — Orbital Host")
            .with_icon(ready_icon.clone())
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
            tray,
            open_id,
            qr_id,
            sync_id,
            quit_id,
            ready_icon,
            streaming_icon,
            last_streaming: false,
        })
    }

    /// Updates tray icon badge when a live streaming session starts or stops.
    pub fn set_streaming(&mut self, streaming: bool) {
        if self.last_streaming == streaming {
            return;
        }
        self.last_streaming = streaming;
        let icon = if streaming {
            self.streaming_icon.clone()
        } else {
            self.ready_icon.clone()
        };
        let _ = self.tray.set_icon(Some(icon));
        let tip = if streaming {
            "WarpStation — Streaming Active"
        } else {
            "WarpStation — Orbital Host Ready"
        };
        let _ = self.tray.set_tooltip(Some(tip));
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
            } else if ev.id == self.qr_id {
                actions.push(TrayAction::ShowQrLink);
            } else if ev.id == self.sync_id {
                actions.push(TrayAction::SyncNow);
            } else if ev.id == self.quit_id {
                actions.push(TrayAction::Quit);
            }
        }
        actions
    }
}

fn load_png_tray_icon(png_bytes: &[u8]) -> Result<Icon, String> {
    let img = image::load_from_memory(png_bytes)
        .map_err(|e| format!("decode tray icon: {e}"))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).map_err(|e| e.to_string())
}
