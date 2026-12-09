//! What starts with the machine, and routine maintenance that says what it does before it runs. Port of Cleanup/Optimize.swift.
//! macOS: launch agents and daemons. Linux: XDG autostart. Windows: the Startup folder (listed, not switchable).
use super::util::*;
use serde::Serialize;
use std::collections::HashMap;
#[cfg(target_os = "macos")]
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct StartupItem {
    pub id: String,
    pub label: String,
    pub name: String,
    pub path: String,
    /// "Launch agent", "Launch agent (all users)", "Background service", "Autostart entry", "Startup folder"
    pub scope: String,
    pub enabled: bool,
    pub can_toggle: bool,
    pub app_path: Option<String>,
    /// Resident bytes right now, when it is running.
    pub memory: Option<u64>,
}

/// com.docker.helper -> Docker
pub fn display_name(label: &str) -> String {
    let skip = [
        "com",
        "ai",
        "org",
        "io",
        "net",
        "app",
        "co",
        "dev",
        "plist",
        "helper",
        "agent",
        "daemon",
        "launcher",
        "login",
        "loginitem",
        "desktop",
    ];
    let kept: Vec<&str> = label.split('.').filter(|p| !p.is_empty() && !skip.contains(&p.to_lowercase().as_str())).collect();
    let base = kept.first().copied().unwrap_or(label);
    let mut c = base.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn app_containing(program: Option<&str>) -> Option<String> {
    let p = program?;
    let i = p.find(".app/").map(|i| i + 4).or_else(|| p.ends_with(".app").then_some(p.len()))?;
    let s = &p[..i];
    Path::new(s).exists().then(|| s.to_string())
}

#[cfg(target_os = "macos")]
fn uid() -> String {
    run_out("id", &["-u"], None).1.trim().to_string()
}

pub fn scan() -> Vec<StartupItem> {
    #[cfg(target_os = "macos")]
    {
        scan_macos()
    }
    #[cfg(target_os = "linux")]
    {
        scan_linux()
    }
    #[cfg(target_os = "windows")]
    {
        scan_windows()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        vec![]
    }
}

#[cfg(target_os = "macos")]
fn scan_macos() -> Vec<StartupItem> {
    let uid = uid();
    let disabled = run_out("launchctl", &["print-disabled", &format!("gui/{uid}")], None).1;
    let mut off: std::collections::HashSet<String> = Default::default();
    for l in disabled.lines().filter(|l| l.contains("=>")) {
        if let Some((k, v)) = l.split_once("=>") {
            if v.contains("true") || v.contains("disabled") {
                off.insert(k.trim().trim_matches('"').to_string());
            }
        }
    }
    let home = home();
    let dirs: [(PathBuf, &str); 3] = [
        (home.join("Library/LaunchAgents"), "Launch agent"),
        ("/Library/LaunchAgents".into(), "Launch agent (all users)"),
        ("/Library/LaunchDaemons".into(), "Background service"),
    ];
    let mut out = vec![];
    for (dir, scope) in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for f in rd.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "plist")) {
            let path = f.path();
            // plutil reads both XML and binary plists.
            let (code, js) = run_out("plutil", &["-convert", "json", "-o", "-", &path.to_string_lossy()], None);
            let d: serde_json::Value = if code == 0 { serde_json::from_str(&js).unwrap_or_default() } else { serde_json::Value::Null };
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let label = d["Label"].as_str().map(String::from).unwrap_or(stem);
            if label.starts_with("com.apple.") {
                continue;
            }
            let run_at_load = d["RunAtLoad"].as_bool().unwrap_or(false);
            let keep_alive = !d["KeepAlive"].is_null();
            if !run_at_load && !keep_alive && scope != "Launch agent" {
                continue;
            }
            let program =
                d["Program"].as_str().map(String::from).or_else(|| d["ProgramArguments"].get(0).and_then(|p| p.as_str()).map(String::from));
            let name = display_name(&label);
            out.push(StartupItem {
                id: path.to_string_lossy().into_owned(),
                name: name.clone(),
                enabled: !off.contains(&label),
                can_toggle: scope == "Launch agent",
                label,
                path: path.to_string_lossy().into_owned(),
                scope: scope.into(),
                app_path: app_containing(program.as_deref()).or_else(|| app_named(&name, &home)),
                memory: None,
            });
        }
    }
    // Memory in use right now, by launchd label (ps shows the program, launchctl list shows the PID).
    let list = run_out("launchctl", &["list"], None).1;
    let mut pid_for: HashMap<String, u64> = HashMap::new();
    for l in list.lines().skip(1) {
        let c: Vec<&str> = l.split('\t').collect();
        if c.len() >= 3 {
            if let Ok(p) = c[0].trim().parse() {
                pid_for.insert(c[2].to_string(), p);
            }
        }
    }
    let mut rss: HashMap<u64, u64> = HashMap::new();
    for l in run_out("ps", &["-axo", "pid=,rss="], None).1.lines() {
        let c: Vec<&str> = l.split_whitespace().collect();
        if c.len() == 2 {
            if let (Ok(p), Ok(r)) = (c[0].parse::<u64>(), c[1].parse::<u64>()) {
                rss.insert(p, r * 1024);
            }
        }
    }
    for i in &mut out {
        i.memory = pid_for.get(&i.label).and_then(|p| rss.get(p)).copied();
    }
    out.sort_by(|a, b| b.memory.unwrap_or(0).cmp(&a.memory.unwrap_or(0)).then(a.name.cmp(&b.name)));
    out
}

#[cfg(target_os = "macos")]
fn app_named(name: &str, home: &Path) -> Option<String> {
    let n = name.to_lowercase();
    if n.len() <= 2 {
        return None;
    }
    for dir in [PathBuf::from("/Applications"), home.join("Applications")] {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let f = e.file_name().to_string_lossy().into_owned();
                if f.ends_with(".app") && f.to_lowercase().starts_with(&n) {
                    return Some(e.path().to_string_lossy().into_owned());
                }
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn scan_linux() -> Vec<StartupItem> {
    let home = home();
    let mut out = vec![];
    for (dir, user) in [(home.join(".config/autostart"), true), (std::path::PathBuf::from("/etc/xdg/autostart"), false)] {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for f in rd.flatten().filter(|f| f.path().extension().map_or(false, |e| e == "desktop")) {
            let text = std::fs::read_to_string(f.path()).unwrap_or_default();
            let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}=")).map(|v| v.trim().to_string()));
            let label = f.path().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let off = get("Hidden").as_deref() == Some("true") || get("X-GNOME-Autostart-enabled").as_deref() == Some("false");
            out.push(StartupItem {
                id: f.path().to_string_lossy().into_owned(),
                name: get("Name").unwrap_or_else(|| display_name(&label)),
                label,
                path: f.path().to_string_lossy().into_owned(),
                scope: if user { "Autostart entry".into() } else { "Autostart entry (all users)".into() },
                enabled: !off,
                can_toggle: user,
                app_path: None,
                memory: None,
            });
        }
    }
    out
}

#[cfg(target_os = "windows")]
fn scan_windows() -> Vec<StartupItem> {
    let Some(dir) = dirs::data_dir().map(|d| d.join("Microsoft/Windows/Start Menu/Programs/Startup")) else { return vec![] };
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.flatten()
        .filter(|f| f.file_name() != "desktop.ini")
        .map(|f| {
            let label = f.path().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            StartupItem {
                id: f.path().to_string_lossy().into_owned(),
                name: label.clone(),
                label,
                path: f.path().to_string_lossy().into_owned(),
                scope: "Startup folder".into(),
                enabled: true,
                can_toggle: false,
                app_path: None,
                memory: None,
            }
        })
        .collect()
}

/// Switch one of the person's own startup items on or off. The id must be one the scan found, and only user-scope items can change.
pub fn set_enabled(id: &str, on: bool) -> Result<(), String> {
    let items = scan();
    let item = items.iter().find(|i| i.id == id).ok_or("That item is no longer there.")?;
    if !item.can_toggle {
        return Err("This one needs an administrator to change.".into());
    }
    #[cfg(target_os = "macos")]
    {
        let target = format!("gui/{}/{}", uid(), item.label);
        if on {
            let r = run("launchctl", &["enable", &target], None);
            if r.0 != 0 {
                return Err(r.1);
            }
        } else {
            let r = run("launchctl", &["disable", &target], None);
            if r.0 != 0 {
                return Err(r.1);
            }
            let _ = run("launchctl", &["bootout", &target], None);
        }
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string(&item.path).map_err(|e| e.to_string())?;
        let mut lines: Vec<String> =
            text.lines().filter(|l| !l.starts_with("X-GNOME-Autostart-enabled=") && !l.starts_with("Hidden=")).map(String::from).collect();
        lines.push(format!("X-GNOME-Autostart-enabled={}", on));
        return std::fs::write(&item.path, lines.join("\n") + "\n").map_err(|e| e.to_string());
    }
    #[allow(unreachable_code)]
    Err("Switching startup items is not supported on this system.".into())
}

// ---- Maintenance -----------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub needs_password: bool,
    pub command: &'static str,
    pub last_run: Option<String>,
}

fn task_defs() -> Vec<Task> {
    let t = |id, title, detail, needs_password, command| Task { id, title, detail, needs_password, command, last_run: None };
    if cfg!(target_os = "macos") {
        vec![
            t("dns", "Flush the DNS cache", "Fixes sites that will not load after a network change.", true, "dscacheutil -flushcache; killall -HUP mDNSResponder"),
            t("launch_services", "Rebuild Launch Services", "Fixes duplicate entries in the Open With menu.", false, "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -kill -r -domain local -domain system -domain user"),
            t("verify_disk", "Verify the startup disk", "Checks the file system for errors without changing anything.", false, "diskutil verifyVolume /"),
            t("spotlight", "Reindex Spotlight", "Rebuilds search for the startup disk. Takes a while and slows the Mac meanwhile.", true, "mdutil -E /"),
        ]
    } else if cfg!(target_os = "windows") {
        vec![t("dns", "Flush the DNS cache", "Fixes sites that will not load after a network change.", false, "ipconfig /flushdns")]
    } else {
        vec![
            t("dns", "Flush the DNS cache", "Fixes sites that will not load after a network change.", true, "resolvectl flush-caches"),
            t("trim", "Trim free space on SSDs", "Tells the drive which blocks are unused. Safe and quick.", true, "fstrim -av"),
        ]
    }
}

pub fn tasks() -> Vec<Task> {
    let last: HashMap<String, String> = load("maintenance.json").unwrap_or_default();
    task_defs()
        .into_iter()
        .map(|mut t| {
            t.last_run = last.get(t.id).cloned();
            t
        })
        .collect()
}

/// Dry run says what would run. Only a confirmed call runs it; password-needing tasks ask through the OS.
pub fn run_task(id: &str, confirm: bool) -> Result<serde_json::Value, String> {
    let t = task_defs().into_iter().find(|t| t.id == id).ok_or("Unknown task.")?;
    if !confirm {
        return Ok(serde_json::json!({ "dry_run": true, "id": t.id, "command": t.command, "needs_password": t.needs_password }));
    }
    let (code, out) = if t.needs_password {
        if cfg!(target_os = "macos") {
            run("osascript", &["-e", &format!("do shell script \"{}\" with administrator privileges", t.command)], None)
        } else if cfg!(target_os = "linux") {
            run("pkexec", &["sh", "-c", t.command], None)
        } else {
            run("sh", &["-c", t.command], None)
        }
    } else if cfg!(target_os = "windows") {
        run("cmd", &["/C", t.command], None)
    } else {
        run("sh", &["-c", t.command], None)
    };
    let message = if code == 0 {
        if id == "verify_disk" {
            if out.contains("appears to be OK") {
                "No problems found.".to_string()
            } else {
                "Finished. Open Disk Utility for details.".to_string()
            }
        } else {
            "Done.".to_string()
        }
    } else if out.contains("User canceled") {
        "Cancelled.".to_string()
    } else {
        format!("Could not run. {}", out.lines().last().unwrap_or(""))
    };
    if code == 0 {
        let mut m: HashMap<String, String> = load("maintenance.json").unwrap_or_default();
        m.insert(id.into(), now_iso());
        save("maintenance.json", &m);
    }
    Ok(serde_json::json!({ "dry_run": false, "id": id, "ok": code == 0, "message": message }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_come_from_labels() {
        assert_eq!(super::display_name("com.docker.helper"), "Docker");
        assert_eq!(super::display_name("com.google.keystone.agent"), "Google");
        assert_eq!(super::display_name("homebrew.mxcl.postgresql"), "Homebrew");
    }
    #[test]
    fn dry_run_shows_the_command_and_runs_nothing() {
        let id = super::task_defs()[0].id;
        let v = super::run_task(id, false).unwrap();
        assert_eq!(v["dry_run"], true);
        assert!(v["command"].as_str().unwrap().len() > 3);
        assert!(super::run_task("nope", false).is_err());
    }
}
