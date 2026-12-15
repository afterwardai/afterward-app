//! Afterward core. The UI (Tauri today, a CLI later) only talks to this crate through `dispatch`.
use serde_json::Value;

pub mod activity;
pub mod agents;
pub mod background;
pub mod base;
pub mod disk;
pub mod insights;
pub mod library;
pub mod limits;
pub mod safety;
pub mod sessions;
pub mod settings;
pub mod system;
pub mod today;
pub mod traces;
pub mod wrapped;

/// One entry point for every screen: `module.method(args) -> json`.
/// Each module owns its own `call`. Add methods there, never here.
pub fn dispatch(module: &str, method: &str, args: Value) -> Result<Value, String> {
    // Slow work shows in the sidebar; `activity` decides which calls count.
    activity::track(module, method, &args, || route(module, method, &args))
}

fn route(module: &str, method: &str, args: &Value) -> Result<Value, String> {
    match module {
        "activity" => activity::call(method, args),
        "background" => background::call(method),
        "traces" => traces::call(method, args),
        "insights" => insights::call(method, args),
        "disk" => disk::call(method, args),
        "library" => library::call(method, args),
        "limits" => limits::call(method, args),
        "agents" => agents::call(method, args),
        "settings" => settings::call(method, args),
        "wrapped" => wrapped::call(method, args),
        _ => Err(format!("unknown module {module}")),
    }
}

/// Helper for module `call` implementations.
pub fn json<T: serde::Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}
