//! System Tray icon (`<15 MB` idle footprint) decoupled from UI toolkit for GPUI.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Once, OnceLock};

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::config::UiLanguage;

static TRAY_HANDLERS_INIT: Once = Once::new();
static GLOBAL_TRAY_WAKE: OnceLock<Arc<AtomicBool>> = OnceLock::new();
static TRAY_EVENT_RX: OnceLock<Mutex<Receiver<TrayIconEvent>>> = OnceLock::new();
static MENU_EVENT_RX: OnceLock<Mutex<Receiver<MenuEvent>>> = OnceLock::new();

const TRAY_READY_PNG: &[u8] = include_bytes!("../../../../../assets/icons/tray_ready_64.png");
const TRAY_STREAMING_PNG: &[u8] =
    include_bytes!("../../../../../assets/icons/tray_streaming_64.png");

/// Events translated from the Windows System Tray into the GPUI controller loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    ShowQrLink,
    SyncNow,
    Quit,
}

/// Owns a single persistent Windows System Tray icon and its context menu items.
/// Language changes update menu item text and tooltip in place without destroying/recreating
/// the icon or overwriting global tray event handlers.
pub struct HostTray {
    tray: TrayIcon,
    open_item: MenuItem,
    qr_item: MenuItem,
    sync_item: MenuItem,
    quit_item: MenuItem,
    open_id: MenuId,
    qr_id: MenuId,
    sync_id: MenuId,
    quit_id: MenuId,
    ready_icon: Icon,
    streaming_icon: Icon,
    last_streaming: bool,
    lang: UiLanguage,
}

fn localized_labels(
    lang: UiLanguage,
) -> (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
) {
    match lang {
        UiLanguage::Vi => (
            "Mở WarpStation",
            "Kết nối điện thoại (QR)",
            "Đồng bộ game sang Steam",
            "Thoát",
            "WarpStation — Sẵn sàng chơi",
            "WarpStation — Đang chơi",
        ),
        UiLanguage::En => (
            "Open WarpStation",
            "Link Phone (QR)",
            "Sync Games to Steam",
            "Quit",
            "WarpStation — Ready to play",
            "WarpStation — Playing",
        ),
    }
}

impl HostTray {
    /// Initializes the Windows System Tray icon and registers global event handlers once per process.
    pub fn new(wake_flag: Arc<AtomicBool>, lang: UiLanguage) -> Result<Self, String> {
        let menu = Menu::new();
        let (open_lbl, qr_lbl, sync_lbl, quit_lbl, tip_ready, _) = localized_labels(lang);
        let open_item = MenuItem::new(open_lbl, true, None);
        let qr_item = MenuItem::new(qr_lbl, true, None);
        let sync_item = MenuItem::new(sync_lbl, true, None);
        let quit_item = MenuItem::new(quit_lbl, true, None);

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
            .with_tooltip(tip_ready)
            .with_icon(ready_icon.clone())
            .build()
            .map_err(|e| e.to_string())?;

        let shared_wake = GLOBAL_TRAY_WAKE.get_or_init(|| wake_flag).clone();
        TRAY_HANDLERS_INIT.call_once(|| {
            // `tray-icon`/`muda` suppress built-in receivers once `set_event_handler` is set,
            // so forward every event into our own channels to drain in `poll_actions()`.
            let (tray_tx, tray_rx): (Sender<TrayIconEvent>, Receiver<TrayIconEvent>) =
                mpsc::channel();
            let (menu_tx, menu_rx): (Sender<MenuEvent>, Receiver<MenuEvent>) = mpsc::channel();
            let _ = TRAY_EVENT_RX.set(Mutex::new(tray_rx));
            let _ = MENU_EVENT_RX.set(Mutex::new(menu_rx));

            let wake_tray = Arc::clone(&shared_wake);
            TrayIconEvent::set_event_handler(Some(move |ev| {
                let _ = tray_tx.send(ev);
                wake_tray.store(true, Ordering::Release);
            }));
            let wake_menu = shared_wake;
            MenuEvent::set_event_handler(Some(Arc::new(move |ev| {
                let _ = menu_tx.send(ev);
                wake_menu.store(true, Ordering::Release);
            })));
        });

        Ok(Self {
            tray,
            open_item,
            qr_item,
            sync_item,
            quit_item,
            open_id,
            qr_id,
            sync_id,
            quit_id,
            ready_icon,
            streaming_icon,
            last_streaming: false,
            lang,
        })
    }

    /// Updates menu labels and tooltip in place without recreating the tray icon or handlers.
    pub fn set_language(&mut self, lang: UiLanguage) {
        if self.lang == lang {
            return;
        }
        self.lang = lang;
        let (open_lbl, qr_lbl, sync_lbl, quit_lbl, tip_ready, tip_streaming) =
            localized_labels(lang);
        self.open_item.set_text(open_lbl);
        self.qr_item.set_text(qr_lbl);
        self.sync_item.set_text(sync_lbl);
        self.quit_item.set_text(quit_lbl);
        let tip = if self.last_streaming {
            tip_streaming
        } else {
            tip_ready
        };
        let _ = self.tray.set_tooltip(Some(tip));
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
        let (_, _, _, _, tip_ready, tip_streaming) = localized_labels(self.lang);
        let tip = if streaming { tip_streaming } else { tip_ready };
        let _ = self.tray.set_tooltip(Some(tip));
    }

    /// Polls pending tray clicks and context-menu commands.
    #[must_use]
    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        if let Some(rx) = TRAY_EVENT_RX.get()
            && let Ok(guard) = rx.lock()
        {
            while let Ok(ev) = guard.try_recv() {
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
        }
        if let Some(rx) = MENU_EVENT_RX.get()
            && let Ok(guard) = rx.lock()
        {
            while let Ok(ev) = guard.try_recv() {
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
