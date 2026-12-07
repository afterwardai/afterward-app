use glean_core::today;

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
        .invoke_handler(tauri::generate_handler![today_summary, call])
        .run(tauri::generate_context!())
        .expect("error while running Afterward");
}
