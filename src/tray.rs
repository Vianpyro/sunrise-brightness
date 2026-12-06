use anyhow::Result;
use std::sync::Arc;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

use crate::config;
use crate::requests::{Request, Requests};

/// The icon lives as long as the returned value.
pub fn build(requests: &Arc<Requests>) -> Result<TrayIcon> {
    let menu = Menu::new();
    let settings = MenuItem::new("Settings", true, None);
    let quit = MenuItem::new("Quit", true, None);
    menu.append(&settings)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&quit)?;

    let (settings, quit) = (settings.id().clone(), quit.id().clone());
    let on_menu = Arc::clone(requests);
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == settings {
            on_menu.post(Request::OpenSettings);
        } else if event.id == quit {
            on_menu.post(Request::Quit);
        }
    }));

    // A left click opens the menu on Windows, but is only reported on Linux.
    #[cfg(target_os = "linux")]
    {
        use tray_icon::MouseButton;
        let on_click = Arc::clone(requests);
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            } = event
            {
                on_click.post(Request::OpenSettings);
            }
        }));
    }
    // The default sink is an unbounded channel nobody reads, so hovering the
    // icon would grow it forever. Drop the events instead.
    #[cfg(not(target_os = "linux"))]
    TrayIconEvent::set_event_handler(Some(|_| {}));

    Ok(TrayIconBuilder::new()
        .with_id("sunrise-brightness")
        .with_menu(Box::new(menu))
        .with_title("Sunrise Brightness")
        .with_tooltip(format!("Sunrise Brightness v{}", config::VERSION))
        .with_icon(sun_icon())
        .build()?)
}

/// Whether the desktop shows tray icons. GNOME needs an extension for it, which
/// Ubuntu ships; without one, a hidden app would be out of reach.
#[cfg(target_os = "linux")]
pub struct Panel(zbus::blocking::fdo::DBusProxy<'static>);

#[cfg(target_os = "linux")]
impl Panel {
    pub fn connect() -> Result<Self> {
        let bus = zbus::blocking::Connection::session()?;
        Ok(Self(zbus::blocking::fdo::DBusProxy::new(&bus)?))
    }

    pub fn is_present(&self) -> bool {
        let watcher = zbus::names::BusName::from_static_str("org.kde.StatusNotifierWatcher")
            .expect("a valid bus name");
        self.0.name_has_owner(watcher).unwrap_or(false)
    }

    /// At login the app can start before the panel does.
    pub fn appears_within(&self, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        while !self.is_present() {
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        true
    }
}

fn sun_icon() -> Icon {
    let size: u32 = 32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let center = size as f32 / 2.0;
    let radius = center - 4.0;

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center + 0.5;
            let dy = y as f32 - center + 0.5;
            let dist = (dx * dx + dy * dy).sqrt();
            let i = ((y * size + x) * 4) as usize;

            if dist <= radius {
                let t = dist / radius;
                rgba[i] = 255;
                rgba[i + 1] = (210.0 + 45.0 * (1.0 - t)) as u8;
                rgba[i + 2] = (60.0 * (1.0 - t)) as u8;
                rgba[i + 3] = 255;
            }
        }
    }

    Icon::from_rgba(rgba, size, size).expect("failed to create tray icon")
}
