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

/// A hidden window is not redrawn, so egui would never see the command:
/// bring the window back with Win32 first, then tell egui.
#[cfg(windows)]
fn native_show() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW};
    let title: Vec<u16> = crate::i18n::tr("Filter noise").encode_utf16().chain(Some(0)).collect();
    unsafe {
        let h = FindWindowW(std::ptr::null(), title.as_ptr());
        if !h.is_null() {
            ShowWindow(h, SW_SHOW);
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
        }
    }
}

fn show(ctx: &egui::Context) {
    #[cfg(windows)]
    native_show();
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
            match e {
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => show(&c),
                _ => {}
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
