//! The scan that runs by itself, and the numbers the menu bar shows. It only looks: nothing is ever removed from here.
use crate::disk::{self, fmt_bytes, scan::Scan};
use crate::insights::Spend;
use crate::settings::prefs::{self, Prefs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Mutex;

const FILE: &str = "last-scan.json";
const SPEND_EVERY: i64 = 5 * 60;

/// What the last scan found, kept on disk so the menu bar has a number as soon as the app starts.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Last {
    /// Unix seconds.
    pub at: i64,
    pub safe_bytes: u64,
    pub projects: usize,
    pub workspaces: usize,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn last() -> Option<Last> {
    crate::base::cleanup_store::load(FILE)
}

fn digest(sc: &Scan, at: i64) -> Last {
    let safe = || sc.items.iter().filter(|i| i.tier.is_safe());
    let projects = safe().filter(|i| i.id == "build_folders").map(|i| i.entries.len()).sum();
    let workspaces = safe().filter(|i| i.id != "build_folders").flat_map(|i| &i.entries).filter(|e| e.kind == "workspace").count();
    Last { at, safe_bytes: sc.safe_bytes, projects, workspaces }
}

/// Every scan, whoever asked for it, updates the number.
pub fn remember(sc: &Scan) {
    crate::base::cleanup_store::save(FILE, &digest(sc, now()));
}

/// After a cleanup the old number would promise space that is already gone.
pub fn cleared(bytes: u64) {
    if let Some(mut l) = last() {
        l.safe_bytes = l.safe_bytes.saturating_sub(bytes);
        crate::base::cleanup_store::save(FILE, &l);
    }
}

/// Whether a scan should start now. `every` is in hours; 0 means only when asked.
fn due(every: u32, last_at: i64, now: i64, on_battery: bool, on_battery_too: bool) -> bool {
    every > 0 && now - last_at >= i64::from(every) * 3600 && (on_battery_too || !on_battery)
}

fn on_battery() -> bool {
    cfg!(target_os = "macos")
        && std::process::Command::new("pmset")
            .args(["-g", "batt"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("'Battery Power'"))
}

static SCANNING: AtomicBool = AtomicBool::new(false);
/// When a scan was last started from here, so one that fails is not retried every few seconds.
static STARTED: AtomicI64 = AtomicI64::new(0);
/// True while a scan nobody asked for runs: its end is not news, only what it found is.
pub fn is_quiet() -> bool {
    SCANNING.load(Ordering::SeqCst)
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// The notification after a background scan, when there is enough to be worth interrupting for.
fn news(l: &Last, min_gb: f64) -> Option<afterward_notify::Message> {
    if (l.safe_bytes as f64) < min_gb * 1e9 {
        return None;
    }
    let mut parts = vec![];
    if l.projects > 0 {
        parts.push(format!("build folders from {}", plural(l.projects, "project")))
    }
    if l.workspaces > 0 {
        parts.push(plural(l.workspaces, "finished workspace"))
    }
    let mut body = if parts.is_empty() { "Caches and other things that come back".to_string() } else { parts.join(" and ") };
    body[..1].make_ascii_uppercase();
    Some(afterward_notify::Message {
        kind: afterward_notify::Kind::Disk,
        key: "scan:safe".into(),
        quiet_for_ms: 24 * 3_600_000,
        title: format!("{} safe to clear", fmt_bytes(l.safe_bytes)),
        body: format!("{body}."),
        route: "cleanup/clean".into(),
    })
}

fn scan_now() {
    if SCANNING.swap(true, Ordering::SeqCst) {
        return;
    }
    STARTED.store(now(), Ordering::SeqCst);
    std::thread::spawn(|| {
        let ran = std::panic::catch_unwind(|| disk::current_scan(true));
        SCANNING.store(false, Ordering::SeqCst);
        if ran.is_ok() {
            if let Some(m) = last().and_then(|l| news(&l, prefs::load().notify_min_gb)) {
                crate::activity::say(m)
            }
        }
    });
}

/// Called by the watcher. Waits for setup to be finished, so the first scan never surprises anyone.
pub(crate) fn tick() {
    let p = prefs::load();
    if !p.onboarded {
        return;
    }
    let at = last().map_or(0, |l| l.at).max(STARTED.load(Ordering::SeqCst));
    // Asking about the battery starts a process, so only ask when everything else says yes.
    if due(p.scan_every_hours, at, now(), false, true) && due(p.scan_every_hours, at, now(), on_battery(), p.scan_on_battery) {
        scan_now()
    }
}

pub(crate) fn spend() -> Spend {
    static CACHE: Mutex<Option<(i64, Spend)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = c.as_ref() {
        if now() - at < SPEND_EVERY {
            return v.clone();
        }
    }
    let v = crate::insights::spend_week();
    *c = Some((now(), v.clone()));
    v
}

/// The text beside the menu bar icon.
fn title(content: &str, safe: Option<u64>, spend: impl FnOnce() -> f64) -> String {
    match content {
        "safe" => safe.filter(|b| *b > 0).map(fmt_bytes).unwrap_or_default(),
        "spend" => format!("${:.2}", spend()),
        _ => String::new(),
    }
}

pub fn menu_title(p: &Prefs) -> String {
    title(&p.menu_bar_content, last().map(|l| l.safe_bytes), || spend().today)
}

fn status() -> Value {
    let p = prefs::load();
    let l = last();
    let d = disk::storage::disk_info();
    let scanning = SCANNING.load(Ordering::SeqCst) || crate::activity::running("disk.scan");
    json!({
        "last": l, "scanning": scanning, "spend": spend(), "budget_daily": p.budget_daily, "disk_total": d.total, "disk_free": d.free,
        "agents": crate::activity::agents(), "plans": crate::limits::plans(),
    })
}

pub fn call(method: &str) -> Result<Value, String> {
    match method {
        "status" => Ok(status()),
        "scan" => {
            scan_now();
            Ok(json!({ "ok": true }))
        }
        _ => Err(format!("background.{method} is not implemented")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_is_due_after_the_interval_and_respects_the_battery_choice() {
        let hour = 3600;
        assert!(due(6, 0, 6 * hour, false, false));
        assert!(!due(6, 0, 6 * hour - 1, false, false));
        assert!(!due(0, 0, 99 * hour, false, true), "only when asked");
        assert!(!due(1, 0, 9 * hour, true, false));
        assert!(due(1, 0, 9 * hour, true, true));
    }

    #[test]
    fn only_a_worthwhile_amount_is_announced_and_it_says_what_it_is() {
        let l = Last { at: 1, safe_bytes: 103_000_000_000, projects: 13, workspaces: 1 };
        let m = news(&l, 20.0).unwrap();
        assert_eq!(
            (m.title.as_str(), m.body.as_str()),
            ("103 GB safe to clear", "Build folders from 13 projects and 1 finished workspace.")
        );
        assert!(news(&l, 200.0).is_none());
        assert_eq!(news(&Last { projects: 0, workspaces: 0, ..l }, 1.0).unwrap().body, "Caches and other things that come back.");
    }

    #[test]
    fn the_menu_bar_says_what_was_chosen() {
        let free = || 12.4;
        assert_eq!(title("safe", Some(103_000_000_000), free), "103 GB");
        assert_eq!(title("safe", None, free), "");
        assert_eq!(title("safe", Some(0), free), "");
        assert_eq!(title("spend", None, free), "$12.40");
        assert_eq!(title("icon", Some(5), free), "");
    }
}
