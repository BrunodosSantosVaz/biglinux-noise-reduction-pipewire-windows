//! The notification-area icon. Like the original's applet it stays beside the
//! clock when the window is closed, so the settings are one click away.

use eframe::egui;

pub const ICON_SIZE: usize = 64;
/// 64×64 RGBA made from `docs/icon.svg` (window, taskbar, tray and About).
pub const ICON_RGBA: &[u8] = include_bytes!("../assets/icon-64.rgba");

pub fn icon_data() -> egui::IconData {
    egui::IconData { rgba: ICON_RGBA.to_vec(), width: ICON_SIZE as u32, height: ICON_SIZE as u32 }
}

#[cfg(windows)]
pub struct Tray {
    _icon: tray_icon::TrayIcon,
}

#[cfg(not(windows))]
pub struct Tray;

fn show(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}

#[cfg(windows)]
impl Tray {
    pub fn new(ctx: &egui::Context) -> Option<Self> {
        use crate::i18n::tr;
        use tray_icon::menu::{Menu, MenuEvent, MenuItem};
        use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

        let menu = Menu::new();
        menu.append_items(&[
            &MenuItem::with_id("open", tr("Open"), true, None),
            &MenuItem::with_id("quit", tr("Quit"), true, None),
        ])
        .ok()?;
        let icon = Icon::from_rgba(ICON_RGBA.to_vec(), ICON_SIZE as u32, ICON_SIZE as u32).ok()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(tr("Filter noise"))
            .with_icon(icon)
            .build()
            .ok()?;
        let c = ctx.clone();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| match e.id.0.as_str() {
            "open" => show(&c),
            // Every change is saved when it is made, so leaving is just leaving.
            "quit" => std::process::exit(0),
            _ => {}
        }));
        let c = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show(&c);
            }
        }));
        Some(Self { _icon: tray })
    }
}

#[cfg(not(windows))]
impl Tray {
    pub fn new(_ctx: &egui::Context) -> Option<Self> {
        None
    }
}
