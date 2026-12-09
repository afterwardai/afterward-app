//! Port of App/Migration.swift, adapted: the Swift app kept preferences in UserDefaults and renamed its data folder
//! (`AIKeeper` → `Glean` → `Afterward`). Here the first run of the new app (a) copies files an older data folder had, never overwriting,
//! and (b) on macOS imports the Swift app's preferences once, read-only. Old copies are never touched.
use super::prefs::{self, Prefs};
use serde_json::Value;
use std::path::Path;

/// Earlier names of the data folder, as siblings of `Afterward` (`Migration.previousDataDirs`).
const PREVIOUS_DATA_DIRS: [&str; 2] = ["Glean", "AIKeeper"];
/// Every bundle id the Swift app has used. The newest is first.
#[cfg(target_os = "macos")]
const DEFAULTS_DOMAINS: [&str; 3] = ["io.getglean.glean", "chungquantin.ai-keeper", "co.architect.ai-keeper"];
const MARKER: &str = ".migrated-v1";

pub fn run(dir: &Path) {
    if dir.join(MARKER).exists() {
        return;
    }
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    if let Some(parent) = dir.parent() {
        if dir.file_name().map(|n| n == "Afterward").unwrap_or(false) {
            for old in PREVIOUS_DATA_DIRS {
                copy_missing(&parent.join(old), dir)
            }
        }
    }
    if !prefs::prefs_path(dir).exists() && std::env::var_os("AFTERWARD_NO_IMPORT").is_none() {
        if let Some(defaults) = swift_defaults() {
            let p = from_swift_defaults(&defaults);
            let _ = prefs::save_to(dir, &p);
        }
    }
    let _ = std::fs::write(dir.join(MARKER), b"");
}

/// Copies files the new folder does not already have. Failures skip the file; the source is never changed.
fn copy_missing(from: &Path, to: &Path) {
    let Ok(rd) = std::fs::read_dir(from) else { return };
    for e in rd.flatten() {
        let dest = to.join(e.file_name());
        if dest.exists() {
            continue;
        }
        let src = e.path();
        if src.is_dir() {
            let _ = std::fs::create_dir_all(&dest);
            copy_missing(&src, &dest)
        } else {
            let _ = std::fs::copy(&src, &dest);
        }
    }
}

#[cfg(target_os = "macos")]
fn swift_defaults() -> Option<Value> {
    use std::process::{Command, Stdio};
    for domain in DEFAULTS_DOMAINS {
        let Ok(export) = Command::new("defaults").args(["export", domain, "-"]).stderr(Stdio::null()).output() else { continue };
        if !export.status.success() || export.stdout.is_empty() {
            continue;
        }
        let Ok(mut conv) = Command::new("plutil")
            .args(["-convert", "json", "-o", "-", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut si) = conv.stdin.take() {
            use std::io::Write;
            let _ = si.write_all(&export.stdout);
        }
        let Ok(out) = conv.wait_with_output() else { continue };
        if let Ok(v @ Value::Object(_)) = serde_json::from_slice::<Value>(&out.stdout) {
            if v.get("onboarded").is_some() || v.get("budget.daily").is_some() || v.get("tools.enabled").is_some() {
                return Some(v);
            }
        }
    }
    None
}
#[cfg(not(target_os = "macos"))]
fn swift_defaults() -> Option<Value> {
    None
}

/// Maps the Swift UserDefaults keys (Prefs.Key, ToolSettings) onto the new preferences.
pub fn from_swift_defaults(d: &Value) -> Prefs {
    let mut p = Prefs::default();
    let b = |k: &str| d.get(k).and_then(Value::as_bool);
    let n = |k: &str| d.get(k).and_then(Value::as_f64);
    let list =
        |k: &str| d.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>());
    if let Some(v) = b("onboarded") {
        p.onboarded = v
    }
    p.tools_enabled = list("tools.enabled");
    if let Some(v) = list("tools.seen") {
        p.tools_seen = v
    }
    p.repo_roots = list("repo.roots");
    if let Some(v) = n("staleDays").filter(|v| *v > 0.0) {
        p.stale_days = v as u32
    }
    if let Some(v) = n("guard.floorGB") {
        p.guard_floor_gb = v
    }
    if let Some(v) = n("guard.rateGB") {
        p.guard_rate_gb = v
    }
    if let Some(v) = b("notify") {
        p.notify = v
    }
    if let Some(v) = b("notify.agents") {
        p.notify_agents = v
    }
    if let Some(v) = n("budget.daily") {
        p.budget_daily = v
    }
    if let Some(v) = n("budget.weekly") {
        p.budget_weekly = v
    }
    if let Some(v) = n("vault.days") {
        p.vault_days = v as u32
    }
    if let Some(v) = b("reclaim.deleteNow") {
        p.reclaim_delete_now = v
    }
    if let Some(v) = b("rules.notify") {
        p.rules_notify = v
    }
    if let Some(v) = b("menubar.show") {
        p.show_menu_bar = v
    }
    if let Some(v) = d.get("menubar.content").and_then(Value::as_str) {
        p.menu_bar_content = if v == "iconOnly" { "icon".into() } else { v.into() }
    }
    if let Some(v) = b("dock.show") {
        p.show_dock_icon = v
    }
    if let Some(v) = n("scan.everyHours") {
        p.scan_every_hours = v as u32
    }
    if let Some(v) = d.get("appearance").and_then(Value::as_str) {
        p.appearance = v.into()
    }
    if let Some(v) = b("scan.onBattery") {
        p.scan_on_battery = v
    }
    if let Some(v) = list("cleanup.keepFolders") {
        p.keep_folders = v
    }
    if let Some(v) = b("digest.enabled") {
        p.digest_enabled = v
    }
    if let Some(v) = d.get("digest.lastWeek").and_then(Value::as_str) {
        p.last_digest_week = v.into()
    }
    if let Some(o) = d.as_object() {
        for (k, v) in o {
            if let (Some(id), Some(x)) = (k.strip_prefix("budget.agent."), v.as_f64()) {
                if x > 0.0 {
                    p.agent_budgets.insert(id.into(), x);
                }
            }
        }
    }
    let _ = p.validate();
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_swift_keys() {
        let d: Value = serde_json::json!({"onboarded": true, "tools.enabled": ["claude","codex"], "tools.seen": ["claude","codex","pi"], "budget.daily": 25.0,
            "budget.agent.claude": 10.0, "budget.agent.codex": 0.0, "menubar.content": "iconOnly", "appearance": "dark", "staleDays": 30, "scan.everyHours": 0});
        let p = from_swift_defaults(&d);
        assert!(p.onboarded && p.budget_daily == 25.0 && p.stale_days == 30 && p.scan_every_hours == 0);
        assert_eq!(p.menu_bar_content, "icon");
        assert_eq!(p.agent_budgets.len(), 1);
        assert!(!p.tool_enabled("pi") && p.tool_enabled("claude"));
        assert_eq!(p.appearance, "dark");
    }
    #[test]
    fn copies_only_missing_files_from_old_data_dir() {
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join("AIKeeper");
        let new = root.path().join("Afterward");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("a.json"), "old").unwrap();
        std::fs::write(old.join("b.json"), "old").unwrap();
        std::fs::write(new.join("b.json"), "new").unwrap();
        std::env::set_var("AFTERWARD_NO_IMPORT", "1");
        run(&new);
        assert_eq!(std::fs::read_to_string(new.join("a.json")).unwrap(), "old");
        assert_eq!(std::fs::read_to_string(new.join("b.json")).unwrap(), "new");
        assert!(old.join("a.json").exists());
    }
    #[test]
    fn the_glean_folder_is_copied_and_wins_over_an_older_one() {
        let root = tempfile::tempdir().unwrap();
        let glean = root.path().join("Glean");
        let aikeeper = root.path().join("AIKeeper");
        let new = root.path().join("Afterward");
        std::fs::create_dir_all(glean.join("cleanup")).unwrap();
        std::fs::create_dir_all(&aikeeper).unwrap();
        std::fs::write(glean.join("cleanup/log.json"), "glean").unwrap();
        std::fs::write(glean.join("prefs.json"), "glean").unwrap();
        std::fs::write(aikeeper.join("prefs.json"), "aikeeper").unwrap();
        std::env::set_var("AFTERWARD_NO_IMPORT", "1");
        run(&new);
        assert_eq!(std::fs::read_to_string(new.join("cleanup/log.json")).unwrap(), "glean");
        assert_eq!(std::fs::read_to_string(new.join("prefs.json")).unwrap(), "glean");
        assert!(glean.join("prefs.json").exists(), "the old folder is left alone");
    }
}
