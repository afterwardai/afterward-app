//! The menu bar item and the small window under it. Follows three settings: show in the menu bar, what it says, and
//! keep the Dock icon.
use afterward_core::{background, settings::prefs};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, Rect, WebviewUrl, WebviewWindowBuilder, WindowEvent};

const TRAY: &str = "main";
const POPOVER: &str = "popover";
const WIDTH: f64 = 340.0;
/// How often the settings are read again, so a switch in Settings is seen almost at once.
const EVERY: Duration = Duration::from_secs(3);

/// When the popover last closed itself. Clicking the item while it is open first takes the focus away, which hides it;
/// without this the same click would open it again.
static HIDDEN: Mutex<Option<Instant>> = Mutex::new(None);

/// Show the main window, on a screen when one is named ("area/page?key=value").
pub fn show_main(app: &AppHandle, route: Option<&str>) {
    if let Some(p) = app.get_webview_window(POPOVER) {
        let _ = p.hide();
    }
    let Some(w) = app.get_webview_window("main") else { return };
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
    if let Some(r) = route.and_then(|r| serde_json::to_string(&format!("#/{r}")).ok()) {
        let _ = w.eval(format!("location.hash = {r}"));
    }
}

#[tauri::command]
pub fn open_main(app: AppHandle, route: Option<String>) {
    show_main(&app, route.as_deref())
}

/// The popover is as tall as what it has to say.
#[tauri::command]
pub fn popover_height(app: AppHandle, height: f64) {
    if let Some(p) = app.get_webview_window(POPOVER) {
        let _ = p.set_size(LogicalSize::new(WIDTH, height.clamp(120.0, 800.0)));
    }
}

fn toggle(app: &AppHandle, item: Rect) {
    let Some(p) = app.get_webview_window(POPOVER) else { return };
    if p.is_visible().unwrap_or(false) {
        let _ = p.hide();
        return;
    }
    if HIDDEN.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|at| at.elapsed() < Duration::from_millis(250)) {
        return;
    }
    let scale = p.scale_factor().unwrap_or(2.0);
    let (at, size) = (item.position.to_physical::<f64>(scale), item.size.to_physical::<f64>(scale));
    let width = WIDTH * scale;
    let mut x = at.x + size.width / 2.0 - width / 2.0;
    // Keep it on the screen the item is on.
    if let Ok(Some(m)) = app.monitor_from_point(at.x, at.y) {
        let right = f64::from(m.position().x) + f64::from(m.size().width);
        x = x.min(right - width - 8.0 * scale).max(f64::from(m.position().x) + 8.0 * scale);
    }
    let _ = p.set_position(PhysicalPosition::new(x, at.y + size.height + 4.0 * scale));
    let _ = p.show();
    let _ = p.set_focus();
}

pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    match event {
        WindowEvent::Focused(false) if window.label() == POPOVER => {
            *HIDDEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
            let _ = window.hide();
        }
        // With the menu bar item on, closing the window leaves Afterward running there. Quit from its menu or with ⌘Q.
        WindowEvent::CloseRequested { api, .. } if window.label() == "main" && prefs::load().show_menu_bar => {
            api.prevent_close();
            let _ = window.hide();
        }
        _ => {}
    }
}

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, POPOVER, WebviewUrl::App("index.html".into()))
        .initialization_script("window.__AFTERWARD_POPOVER__ = true;")
        .title("Afterward")
        .inner_size(WIDTH, 360.0)
        .decorations(false)
        // See-through, so the page can round its own corners.
        .transparent(true)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .visible(false)
        .build()?;
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "open", "Open Afterward", true, None::<&str>)?,
            &MenuItem::with_id(app, "quit", "Quit Afterward", true, None::<&str>)?,
        ],
    )?;
    TrayIconBuilder::with_id(TRAY)
        .icon(Image::from_bytes(include_bytes!("../icons/menubar.png"))?)
        .icon_as_template(true)
        .tooltip("Afterward")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show_main(app, None),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = e {
                toggle(tray.app_handle(), rect)
            }
        })
        .build(app)?;
    follow(app.clone());
    Ok(())
}

/// Keeps the item and the Dock icon matching the settings. Off the main thread: working out today's spend reads logs.
fn follow(app: AppHandle) {
    std::thread::spawn(move || {
        let mut shown: Option<(bool, String)> = None;
        let mut dock: Option<bool> = None;
        loop {
            let p = prefs::load();
            let now = (p.show_menu_bar, if p.show_menu_bar { background::menu_title(&p) } else { String::new() });
            if let Some(tray) = app.tray_by_id(TRAY) {
                if shown.as_ref() != Some(&now) {
                    let _ = tray.set_visible(now.0);
                    let _ = tray.set_title(Some(&now.1));
                    shown = Some(now);
                }
            }
            // Never hide both: there would be no way back in.
            let keep = p.show_dock_icon || !p.show_menu_bar;
            if dock != Some(keep) {
                #[cfg(target_os = "macos")]
                let _ = app.set_activation_policy(if keep { tauri::ActivationPolicy::Regular } else { tauri::ActivationPolicy::Accessory });
                dock = Some(keep);
            }
            std::thread::sleep(EVERY);
        }
    });
}
