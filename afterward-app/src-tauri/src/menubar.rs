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

/// The popover as the system's own menu bar popovers are: a panel that does not activate the app. Showing a normal window
/// from another app's full-screen Space makes macOS switch Space to bring Afterward forward, which takes focus away and
/// closes the popover again; a non-activating panel appears right where you are.
#[cfg(target_os = "macos")]
mod panel {
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{define_class, ClassType};
    use objc2_app_kit::{NSPanel, NSWindow, NSWindowCollectionBehavior as B, NSWindowStyleMask};

    define_class!(
        // A borderless panel refuses to become the key window by default. This one accepts it, so it still gets clicks and
        // tells us when you click away.
        #[unsafe(super(NSPanel))]
        #[name = "AfterwardPopoverPanel"]
        struct PopoverPanel;

        impl PopoverPanel {
            #[unsafe(method(canBecomeKeyWindow))]
            fn can_become_key(&self) -> bool {
                true
            }
            #[unsafe(method(canBecomeMainWindow))]
            fn can_become_main(&self) -> bool {
                false
            }
        }
    );

    fn window(w: &tauri::WebviewWindow) -> Option<&'static NSWindow> {
        let ptr = w.ns_window().ok()?;
        // SAFETY: `ns_window` is this window's live NSWindow, which lives as long as the app.
        Some(unsafe { &*(ptr as *const NSWindow) })
    }

    /// Turn the popover's window into a non-activating panel. Called once, on the main thread, before it is first shown.
    pub fn make(w: &tauri::WebviewWindow) {
        let Some(win) = window(w) else { return };
        let class: &AnyClass = PopoverPanel::class();
        let now: &AnyObject = win.as_ref();
        // Swapping the class is only sound when the new one lays out its instances the same way; if not, leave it alone.
        if now.class().instance_size() != class.instance_size() {
            return;
        }
        // SAFETY: same instance size, the new class only overrides two methods, and nothing else uses the window yet.
        unsafe { AnyObject::set_class(now, class) };
        win.setStyleMask(win.styleMask() | NSWindowStyleMask::NonactivatingPanel);
        let panel: &NSPanel = unsafe { &*(win as *const NSWindow as *const NSPanel) };
        panel.setFloatingPanel(true);
        win.setHidesOnDeactivate(false);
        win.setCollectionBehavior(B::CanJoinAllSpaces | B::FullScreenAuxiliary | B::IgnoresCycle);
        win.setLevel(25); // NSStatusWindowLevel
    }

    /// Show it in front and make it the key window without bringing Afterward forward.
    pub fn present(w: &tauri::WebviewWindow) {
        match window(w) {
            Some(win) => win.makeKeyAndOrderFront(None),
            None => {
                let _ = w.show();
            }
        }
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
    #[cfg(target_os = "macos")]
    panel::present(&p);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = p.show();
        let _ = p.set_focus();
    }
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
    let popover = WebviewWindowBuilder::new(app, POPOVER, WebviewUrl::App("index.html".into()))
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
    #[cfg(target_os = "macos")]
    panel::make(&popover);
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
