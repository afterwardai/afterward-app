use afterward_notify::{Deliver, Note};
use glean_core::today;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

/// The system banner. Not shown while Afterward is in front: the sidebar already says it.
struct Banner(AppHandle);

impl Deliver for Banner {
    fn deliver(&self, note: &Note) {
        let in_front = self.0.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
        if !in_front {
            // A refused banner is not an error: the note is in the app's own list either way.
            let _ = self.0.notification().builder().title(&note.title).body(&note.body).show();
        }
    }
}

#[tauri::command]
async fn today_summary(days: u32) -> today::Summary {
    // Scanning logs touches the disk, so keep it off the UI thread.
    tauri::async_runtime::spawn_blocking(move || today::summary(days)).await.unwrap_or_else(|_| today::summary(days))
}

/// The one command every other screen uses. Work runs off the UI thread.
#[tauri::command]
async fn call(module: String, method: String, args: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
    let args = args.unwrap_or(serde_json::Value::Null);
    tauri::async_runtime::spawn_blocking(move || glean_core::dispatch(&module, &method, args))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            glean_core::activity::start(Arc::new(Banner(app.handle().clone())));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![today_summary, call])
        .run(tauri::generate_context!())
        .expect("error while running Afterward");
}
