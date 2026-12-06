#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod brightness;
mod config;
mod curve;
mod display;
mod inactive;
mod requests;
mod solar;
mod tray;
mod ui;
mod updater;
mod weather;

use anyhow::Result;
use eframe::egui;
use std::sync::Arc;

use config::SharedState;
#[cfg(unix)]
use requests::Request;
use requests::Requests;

fn main() -> Result<()> {
    let cfg = config::load_config();
    let state = Arc::new(SharedState::new(cfg));
    let requests = Arc::new(Requests::default());

    #[cfg(unix)]
    watch_signals(Arc::clone(&requests))?;

    let state_bg = Arc::clone(&state);
    std::thread::spawn(move || brightness::run_loop(state_bg));

    let state_dim = Arc::clone(&state);
    std::thread::spawn(move || inactive::run_loop(state_dim));

    run(&state, &requests)
}

/// How long to wait for a panel before showing the window instead.
#[cfg(target_os = "linux")]
const PANEL_GRACE: std::time::Duration = std::time::Duration::from_secs(3);

/// Wayland cannot hide a window, so the tray outlives it: closing destroys the
/// window, and the next request opens a new one. Without a panel, the window is
/// the only way in, so it opens at launch and closing it quits.
#[cfg(target_os = "linux")]
fn run(state: &Arc<SharedState>, requests: &Arc<Requests>) -> Result<()> {
    let tray = tray::build(requests).and_then(|icon| Ok((icon, tray::Panel::connect()?)));
    let (_icon, panel) = match tray {
        Ok(tray) => tray,
        Err(e) => {
            eprintln!("Tray icon unavailable: {e}");
            return open_window(state, requests);
        }
    };

    if !panel.appears_within(PANEL_GRACE) {
        open_window(state, requests)?;
    }
    while panel.is_present() && requests.wait() == Request::OpenSettings {
        open_window(state, requests)?;
    }
    Ok(())
}

/// The one window hides and shows itself; its event loop also drives the tray.
#[cfg(not(target_os = "linux"))]
fn run(state: &Arc<SharedState>, requests: &Arc<Requests>) -> Result<()> {
    let _tray = tray::build(requests)?;
    open_window(state, requests)
}

/// Returns once the window is closed.
fn open_window(state: &Arc<SharedState>, requests: &Arc<Requests>) -> Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            // The .desktop file's name: how a Linux taskbar finds the icon.
            .with_app_id("sunrise-brightness")
            .with_title(config::TITLE)
            .with_inner_size([480.0, 640.0])
            .with_decorations(cfg!(target_os = "linux"))
            .with_resizable(false)
            .with_maximized(false),
        ..Default::default()
    };

    eframe::run_native(
        "Sunrise Brightness",
        native_options,
        Box::new(|cc| {
            // Waking the event loop on a request is what lets the app ask for
            // no periodic repaint at all while it sits hidden in the tray.
            requests.window_opened(cc.egui_ctx.clone());
            Ok(Box::new(ui::SettingsApp::new(
                Arc::clone(state),
                Arc::clone(requests),
            )))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

/// How long a stop signal waits for the event loop before exiting anyway.
/// Under the session's own deadline: systemd escalates after 5 s, and KWin
/// sends SIGABRT to a client that stopped answering, which leaves a core dump.
#[cfg(unix)]
const SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// Turns SIGTERM, SIGINT and SIGHUP into the tray's Quit, so logging out or
/// shutting down closes the window and returns from `main` like a user quit.
#[cfg(unix)]
fn watch_signals(requests: Arc<Requests>) -> Result<()> {
    let mut signals = signal_hook::iterator::Signals::new([
        signal_hook::consts::SIGTERM,
        signal_hook::consts::SIGINT,
        signal_hook::consts::SIGHUP,
    ])?;
    std::thread::spawn(move || {
        if signals.forever().next().is_none() {
            return;
        }
        requests.post(Request::Quit);

        // The event loop can be stuck on a compositor that is itself going
        // away; nothing is left to save, so leave on time rather than be killed.
        std::thread::sleep(SHUTDOWN_GRACE);
        std::process::exit(0);
    });
    Ok(())
}
