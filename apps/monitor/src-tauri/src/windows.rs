//! The main window, the mini monitor and the tray icon.

use crate::sampler::Control;
use crate::{auto, clean, junk};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, Url, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

/// The windows only ever show this app's own pages. A link that tried to take one anywhere
/// else would put a web page in reach of every command, so it is refused.
fn own_page(url: &Url) -> bool {
    matches!(url.host_str(), Some("tauri.localhost" | "localhost")) || url.scheme() == "tauri"
}

/// Builds the main window. In the tray there is none: the interface and the browser
/// engine under it are unloaded, and this builds them again in about a second.
pub fn create_main(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("ShiftEsc")
        .inner_size(1080.0, 760.0)
        .min_inner_size(680.0, 420.0)
        .decorations(false)
        .shadow(true)
        .disable_drag_drop_handler()
        .on_navigation(own_page)
        .background_color(tauri::utils::config::Color(0x1B, 0x1E, 0x23, 0xFF))
        .build()
        .map(|_| ())
}

pub fn show_main(app: &AppHandle) {
    app.state::<Arc<Control>>().hidden.store(false, Ordering::Relaxed);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        return;
    }
    // On its own thread: building a window from inside an event handler deadlocks on Windows.
    let app = app.clone();
    std::thread::spawn(move || create_main(&app));
}

/// Opens the small always-on-top strip of readings, or closes it when it is open.
pub fn toggle_mini_window(app: &AppHandle) -> Result<bool, String> {
    let ctl = app.state::<Arc<Control>>();
    if let Some(win) = app.get_webview_window("mini") {
        ctl.mini.store(false, Ordering::Relaxed);
        win.close().map_err(|e| e.to_string())?;
        return Ok(false);
    }
    let win = WebviewWindowBuilder::new(app, "mini", WebviewUrl::App("index.html#mini".into()))
        .title("ShiftEsc mini")
        .inner_size(430.0, 46.0)
        .decorations(false)
        .shadow(true)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .on_navigation(own_page)
        .build()
        .map_err(|e| e.to_string())?;
    if let (Ok(Some(monitor)), Ok(size)) = (win.primary_monitor(), win.outer_size()) {
        let x = monitor.size().width.saturating_sub(size.width + 24) as i32;
        let _ = win.set_position(PhysicalPosition::new(monitor.position().x + x, monitor.position().y + 24));
    }
    ctl.mini.store(true, Ordering::Relaxed);
    Ok(true)
}

// Async, because building a window from a blocking command deadlocks on Windows.
#[tauri::command]
pub async fn toggle_mini(app: AppHandle) -> Result<bool, String> {
    toggle_mini_window(&app)
}

#[tauri::command]
pub fn mini_open(ctl: State<Arc<Control>>) -> bool {
    ctl.mini.load(Ordering::Relaxed)
}

#[tauri::command]
pub fn open_main(app: AppHandle) {
    show_main(&app);
}

pub fn tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("open", "Open ShiftEsc")?,
            &item("mini", "Mini monitor")?,
            &item("free", "Free memory")?,
            &item("game", "Game mode on or off")?,
            &item("quit", "Quit")?,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id("main").tooltip("ShiftEsc").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "mini" => {
                let app = app.clone();
                std::thread::spawn(move || toggle_mini_window(&app));
            }
            // Both work without the window, which isn't loaded while ShiftEsc sits in the tray.
            "free" => {
                let app = app.clone();
                std::thread::spawn(move || {
                    let plan = app.state::<auto::EngineState>().lock().unwrap().plan();
                    let result = clean::run(&plan);
                    if app.get_webview_window("main").is_some() {
                        let _ = app.emit("cleaned", &result);
                    } else {
                        let _ =
                            app.notification().builder().title("Memory freed").body(format!("{} more is available now.", junk::size_text(result.freed))).show();
                    }
                });
            }
            "game" => {
                let app = app.clone();
                std::thread::spawn(move || {
                    let state = auto::toggle_game(&app);
                    if app.get_webview_window("main").is_none() {
                        let _ = app.notification().builder().title(if state.active { "Game mode is on" } else { "Game mode is off" }).show();
                    }
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_apps_own_pages_load() {
        let page = |url: &str| own_page(&Url::parse(url).unwrap());
        assert!(page("http://tauri.localhost/index.html#mini"));
        assert!(page("http://localhost:1421/"));
        assert!(page("tauri://localhost/index.html"));
        assert!(!page("https://example.com/"));
        assert!(!page("http://tauri.localhost.example.com/"));
        assert!(!page("file:///C:/Windows/win.ini"));
    }
}
