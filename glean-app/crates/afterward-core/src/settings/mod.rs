//! Settings: preferences, first run, notification state, data locations. Port of Core/Prefs.swift, Core/Notifications.swift
//! (the parts that are not OS notification delivery), App/SettingsView.swift data, App/Onboarding.swift state and
//! App/Migration.swift. Everything the UI reads goes through `call`.
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

mod migrate;
pub mod prefs;
pub use prefs::{load, Prefs};

pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    // Any of these can change what Cleanup lists, so its remembered scan is no longer right.
    if matches!(method, "set" | "set_many" | "reset" | "finish_onboarding" | "set_roots") {
        crate::disk::forget_scan();
    }
    match method {
        "get" => crate::json(prefs::load()),
        "set" => {
            let key = args.get("key").and_then(Value::as_str).ok_or("key is required")?;
            let mut m = serde_json::Map::new();
            m.insert(key.into(), args.get("value").cloned().ok_or("value is required")?);
            set(&m)
        }
        "set_many" => set(args.get("values").and_then(Value::as_object).ok_or("values is required")?),
        "reset" => {
            // Keeps the first-run flag and tool choices: resetting preferences should not re-run onboarding.
            let cur = prefs::load();
            crate::json(prefs::update(|p| {
                *p = Prefs {
                    onboarded: cur.onboarded,
                    tools_enabled: cur.tools_enabled.clone(),
                    tools_seen: cur.tools_seen.clone(),
                    repo_roots: cur.repo_roots.clone(),
                    ..Prefs::default()
                }
            })?)
        }
        "first_run" => {
            let p = prefs::load();
            crate::json(json!({ "first_run": !p.onboarded }))
        }
        "finish_onboarding" => finish_onboarding(args),
        "set_tools" => {
            let ids = strings(args.get("enabled"));
            crate::json(prefs::update(|p| {
                p.tools_enabled = Some(ids.clone());
                mark_seen(p)
            })?)
        }
        "detect_roots" => crate::json(detect_roots(&dirs::home_dir().unwrap_or_default(), &prefs::load())),
        "set_roots" => {
            let r = strings(args.get("roots"));
            crate::json(prefs::update(|p| p.repo_roots = Some(r))?)
        }
        "data_info" => crate::json(data_info()),
        "notify_state" => crate::json(notify_state(&prefs::load())),
        "pause_alerts" => {
            let until = args.get("until").and_then(Value::as_f64).unwrap_or(0.0);
            crate::json(prefs::update(|p| p.alerts_paused_until = until)?)
        }
        "raise_budget" => {
            let mut raised = 0.0;
            let p = prefs::update(|p| {
                if p.budget_daily > 0.0 {
                    raised = prefs::raised(p.budget_daily);
                    p.budget_daily = raised
                }
            })?;
            crate::json(json!({ "raised_to": raised, "prefs": p }))
        }
        "mark_digest_sent" => crate::json(prefs::update(|p| p.last_digest_week = prefs::week_id(&chrono::Local::now()))?),
        "reveal" => reveal(args.get("path").and_then(Value::as_str).ok_or("path is required")?),
        _ => Err(format!("settings.{method} is not implemented")),
    }
}

fn set(values: &serde_json::Map<String, Value>) -> Result<Value, String> {
    let dir = crate::base::paths::data_dir();
    migrate_once(&dir);
    crate::json(prefs::set_values_in(&dir, values)?)
}
fn migrate_once(dir: &Path) {
    migrate::run(dir)
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn mark_seen(p: &mut Prefs) {
    for t in crate::agents::catalog::TOOLS {
        if !p.tools_seen.iter().any(|s| s == t.id) {
            p.tools_seen.push(t.id.into())
        }
    }
}

fn finish_onboarding(args: &Value) -> Result<Value, String> {
    let enabled = args.get("enabled").map(|v| strings(Some(v)));
    let roots = args.get("roots").map(|v| strings(Some(v)));
    crate::json(prefs::update(|p| {
        p.onboarded = true;
        if let Some(e) = enabled {
            p.tools_enabled = Some(e)
        }
        if let Some(r) = roots {
            p.repo_roots = Some(r)
        }
        mark_seen(p);
    })?)
}

#[derive(Serialize, Debug, PartialEq)]
pub struct RootInfo {
    pub path: String,
    pub repos: usize,
}

fn repo_count(dir: &Path) -> usize {
    std::fs::read_dir(dir).map(|rd| rd.flatten().filter(|e| e.path().join(".git").exists()).count()).unwrap_or(0)
}

/// Folders that hold git repos, from the common names (port of `detectProjectRoots` without the per-tool discovery,
/// which belongs to the disk module). Most repos first.
pub fn detect_roots(home: &Path, _p: &Prefs) -> Vec<RootInfo> {
    let mut out: Vec<RootInfo> = prefs::CANDIDATE_ROOTS
        .iter()
        .map(|r| home.join(r))
        .filter_map(|p| {
            let n = repo_count(&p);
            (n > 0).then(|| RootInfo { path: p.to_string_lossy().to_string(), repos: n })
        })
        .collect();
    out.sort_by(|a, b| b.repos.cmp(&a.repos).then(a.path.cmp(&b.path)));
    out
}

#[derive(Serialize)]
struct DataInfo {
    dir: String,
    bytes: u64,
    prefs_file: String,
    quarantine: String,
    reads: Vec<ReadSource>,
}
#[derive(Serialize)]
struct ReadSource {
    label: String,
    path: String,
    exists: bool,
}

/// "What it reads" for the privacy page: the real places, with whether each exists on this machine.
fn data_info() -> DataInfo {
    let dir = crate::base::paths::data_dir();
    let home = dirs::home_dir().unwrap_or_default();
    let bytes =
        walkdir::WalkDir::new(&dir).into_iter().flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum();
    let src = |label: &str, rel: &str| {
        let p = home.join(rel);
        ReadSource { label: label.into(), exists: p.exists(), path: p.to_string_lossy().to_string() }
    };
    DataInfo {
        dir: dir.to_string_lossy().to_string(),
        bytes,
        prefs_file: prefs::prefs_path(&dir).to_string_lossy().to_string(),
        quarantine: dir.join("SkillQuarantine").to_string_lossy().to_string(),
        reads: vec![
            src("Claude Code sessions", ".claude/projects"),
            src("Claude Code settings", ".claude/settings.json"),
            src("Claude Code MCP servers", ".claude.json"),
            src("Codex sessions", ".codex/sessions"),
            src("Codex settings", ".codex/config.toml"),
            src("Shared skills", ".agents/skills"),
        ],
    }
}

fn notify_state(p: &Prefs) -> Value {
    let now = chrono::Local::now();
    json!({
        "paused": p.alerts_paused(now.timestamp() as f64), "paused_until": p.alerts_paused_until,
        "digest_due": p.digest_enabled && p.notify && prefs::digest_due(&now, &p.last_digest_week),
        "week_id": prefs::week_id(&now),
        // What each notification kind offers (NotificationKind in Swift), so the shell can register the same buttons.
        "kinds": [
            { "kind": "general", "actions": [], "goto": "today/briefing" },
            { "kind": "disk", "actions": ["clearBuild", "open"], "goto": "cleanup/clean" },
            { "kind": "agent", "actions": ["openSession", "later"], "goto": "sessions/live" },
            { "kind": "budget", "actions": ["raiseBudget", "seeSpend"], "goto": "insights/cost" },
            { "kind": "rule", "actions": ["undoClean", "review"], "goto": "cleanup/clean" },
            { "kind": "digest", "actions": ["undoClean", "review"], "goto": "today/briefing" },
        ],
    })
}

/// Shows a path in the file manager. Only paths that exist inside the home folder or Afterward's own data folder.
fn reveal(path: &str) -> Result<Value, String> {
    let p = PathBuf::from(path);
    let home = dirs::home_dir().unwrap_or_default();
    if !p.exists() {
        return Err("That path no longer exists.".into());
    }
    let real = p.canonicalize().map_err(|e| e.to_string())?;
    if !(real.starts_with(&home) || real.starts_with(crate::base::paths::data_dir())) {
        return Err("Only paths in your home folder can be shown.".into());
    }
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-R").arg(&real).status();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(format!("/select,{}", real.display())).status();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open")
        .arg(if real.is_dir() { real.clone() } else { real.parent().unwrap_or(&real).to_path_buf() })
        .status();
    r.map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detect_roots_counts_repos_and_sorts() {
        let h = tempfile::tempdir().unwrap();
        for (root, repos) in [("Developer", 3), ("code", 1), ("empty", 0)] {
            for i in 0..repos {
                std::fs::create_dir_all(h.path().join(root).join(format!("r{i}/.git"))).unwrap();
            }
        }
        std::fs::create_dir_all(h.path().join("empty")).unwrap();
        let r = detect_roots(h.path(), &Prefs::default());
        assert_eq!(r.iter().map(|x| x.repos).collect::<Vec<_>>(), vec![3, 1]);
        assert!(r[0].path.ends_with("Developer"));
    }
    #[test]
    fn unknown_method_is_an_error() {
        assert!(call("nope", &Value::Null).is_err());
    }
}
