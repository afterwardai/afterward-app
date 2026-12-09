//! Preferences, one JSON file in the app data folder (`<data dir>/Glean/prefs.json`). Port of Core/Prefs.swift and the
//! tool choices in Core/ToolCatalog.swift (`ToolSettings`). Keys keep the Swift meaning; names are snake_case.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

static LOCK: Mutex<()> = Mutex::new(());

/// Candidate project folders, relative to home (`ToolSettings.candidateRoots`).
pub const CANDIDATE_ROOTS: [&str; 10] =
    ["Developer", "Projects", "code", "src", "dev", "work", "repos", "GitHub", "Documents/GitHub", "Sites"];

/// Ceilings only catch a slip of the keyboard: heavy use is thousands of dollars a day at list prices.
pub const MAX_DAILY: f64 = 100_000.0;
pub const MAX_WEEKLY: f64 = 500_000.0;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Prefs {
    /// "light" | "dark" | "system". Light is the default, as in the Swift app.
    pub appearance: String,
    /// "decimal" (1 GB = 1000 MB, what macOS shows) | "binary" (1 GiB = 1024 MiB).
    pub units: String,
    pub onboarded: bool,
    /// None = never chosen: every tool counts as enabled.
    pub tools_enabled: Option<Vec<String>>,
    /// Tool ids the user has already been shown, so tools added later default to on.
    pub tools_seen: Vec<String>,
    /// None = use the candidate folders.
    pub repo_roots: Option<Vec<String>>,
    pub notify: bool,
    pub notify_agents: bool,
    pub digest_enabled: bool,
    pub rules_notify: bool,
    pub last_digest_week: String,
    /// Unix seconds; 0 = not paused.
    pub alerts_paused_until: f64,
    pub guard_floor_gb: f64,
    pub guard_rate_gb: f64,
    pub vault_days: u32,
    pub stale_days: u32,
    pub reclaim_delete_now: bool,
    pub keep_folders: Vec<String>,
    pub scan_every_hours: u32,
    pub scan_on_battery: bool,
    /// A background scan only notifies when at least this much is safe to clear.
    pub notify_min_gb: f64,
    pub show_menu_bar: bool,
    /// "safe" | "spend" | "icon"
    pub menu_bar_content: String,
    pub show_dock_icon: bool,
    /// Stored only. Registering with the OS is the shell's job.
    pub launch_at_login: bool,
    pub budget_daily: f64,
    pub budget_weekly: f64,
    /// Daily limit per tool id.
    pub agent_budgets: BTreeMap<String, f64>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            appearance: "light".into(),
            units: "decimal".into(),
            onboarded: false,
            tools_enabled: None,
            tools_seen: vec![],
            repo_roots: None,
            notify: true,
            notify_agents: true,
            digest_enabled: true,
            rules_notify: true,
            last_digest_week: String::new(),
            alerts_paused_until: 0.0,
            guard_floor_gb: 50.0,
            guard_rate_gb: 10.0,
            vault_days: 30,
            stale_days: 14,
            reclaim_delete_now: true,
            keep_folders: vec![],
            scan_every_hours: 6,
            scan_on_battery: true,
            notify_min_gb: 20.0,
            show_menu_bar: true,
            menu_bar_content: "safe".into(),
            show_dock_icon: true,
            launch_at_login: false,
            budget_daily: 0.0,
            budget_weekly: 0.0,
            agent_budgets: BTreeMap::new(),
        }
    }
}

impl Prefs {
    /// Before onboarding every tool counts as enabled. After it a tool is enabled when the user picked it, or when it is
    /// new since they last saw the list (so a newly supported agent is not silently off for existing users).
    pub fn tool_enabled(&self, id: &str) -> bool {
        match &self.tools_enabled {
            None => true,
            Some(list) => list.iter().any(|t| t == id) || !self.tools_seen.iter().any(|t| t == id),
        }
    }

    pub fn roots(&self, home: &Path) -> Vec<String> {
        self.repo_roots.clone().unwrap_or_else(|| CANDIDATE_ROOTS.iter().map(|r| home.join(r).to_string_lossy().to_string()).collect())
    }

    pub fn alerts_paused(&self, now_secs: f64) -> bool {
        self.alerts_paused_until > now_secs
    }

    /// Clamp to the ranges the Swift steppers allow, and reject unknown choices.
    pub fn validate(&mut self) -> Result<(), String> {
        let one_of = |v: &str, ok: &[&str], what: &str| {
            if ok.contains(&v) {
                Ok(())
            } else {
                Err(format!("{what} must be one of {}", ok.join(", ")))
            }
        };
        one_of(&self.appearance, &["light", "dark", "system"], "appearance")?;
        one_of(&self.units, &["decimal", "binary"], "units")?;
        one_of(&self.menu_bar_content, &["safe", "spend", "icon"], "menu_bar_content")?;
        self.guard_floor_gb = self.guard_floor_gb.clamp(5.0, 500.0);
        self.guard_rate_gb = self.guard_rate_gb.clamp(1.0, 100.0);
        self.vault_days = self.vault_days.clamp(1, 365);
        self.stale_days = self.stale_days.clamp(3, 180);
        self.scan_every_hours = self.scan_every_hours.min(168);
        self.notify_min_gb = self.notify_min_gb.clamp(1.0, 500.0);
        self.budget_daily = self.budget_daily.clamp(0.0, MAX_DAILY);
        self.budget_weekly = self.budget_weekly.clamp(0.0, MAX_WEEKLY);
        for v in self.agent_budgets.values_mut() {
            *v = v.clamp(0.0, MAX_DAILY)
        }
        self.agent_budgets.retain(|_, v| *v > 0.0);
        if !self.show_menu_bar {
            self.show_dock_icon = true
        } // otherwise there would be no way to open the app
        Ok(())
    }
}

/// Where Glean keeps its own data. `GLEAN_DATA_DIR` or `GLEAN_DATA` replaces it (tests and the example binaries use that).
pub fn data_dir() -> PathBuf {
    if let Some(p) = ["GLEAN_DATA_DIR", "GLEAN_DATA"].iter().find_map(|v| std::env::var_os(v).filter(|p| !p.is_empty())) {
        return PathBuf::from(p);
    }
    // Tests never read or write the real folder.
    if cfg!(test) {
        return std::env::temp_dir().join("afterward-test-data");
    }
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("Glean")
}

pub fn prefs_path(dir: &Path) -> PathBuf {
    dir.join("prefs.json")
}

pub fn load_from(dir: &Path) -> Prefs {
    std::fs::read_to_string(prefs_path(dir)).ok().and_then(|s| serde_json::from_str::<Prefs>(&s).ok()).unwrap_or_default()
}

pub fn save_to(dir: &Path, p: &Prefs) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("prefs.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, prefs_path(dir)).map_err(|e| e.to_string())
}

pub fn load() -> Prefs {
    let d = data_dir();
    super::migrate::run(&d);
    load_from(&d)
}

/// Read-modify-write under a lock, validated, so two quick changes from the UI never overwrite each other.
pub fn update_in(dir: &Path, f: impl FnOnce(&mut Prefs)) -> Result<Prefs, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut p = load_from(dir);
    f(&mut p);
    p.validate()?;
    save_to(dir, &p)?;
    Ok(p)
}
pub fn update(f: impl FnOnce(&mut Prefs)) -> Result<Prefs, String> {
    let d = data_dir();
    super::migrate::run(&d);
    update_in(&d, f)
}

/// Set known keys from JSON. A value of the wrong type is an error, never silently ignored.
pub fn set_values_in(dir: &Path, values: &Map<String, Value>) -> Result<Prefs, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cur = load_from(dir);
    let Value::Object(mut obj) = serde_json::to_value(&cur).map_err(|e| e.to_string())? else {
        return Err("prefs are not an object".into());
    };
    for (k, v) in values {
        if !obj.contains_key(k) {
            return Err(format!("unknown setting {k}"));
        }
        obj.insert(k.clone(), v.clone());
    }
    let mut next: Prefs = serde_json::from_value(Value::Object(obj)).map_err(|e| format!("bad value: {e}"))?;
    next.validate()?;
    save_to(dir, &next)?;
    Ok(next)
}

// MARK: notifications (pure parts of Core/Notifications.swift and Prefs.swift)

/// A bigger daily budget for the "Raise budget" button: 25% more, to the next $5.
pub fn raised(budget: f64) -> f64 {
    ((budget * 1.25 / 5.0).ceil() * 5.0).max(5.0)
}

/// "2026-W48": one value per calendar week (ISO weeks), so the digest goes out once a week.
pub fn week_id<Tz: chrono::TimeZone>(d: &chrono::DateTime<Tz>) -> String {
    use chrono::Datelike;
    let w = d.iso_week();
    format!("{}-W{}", w.year(), w.week())
}

/// Friday from 5 pm, once per week.
pub fn digest_due<Tz: chrono::TimeZone>(now: &chrono::DateTime<Tz>, last_week: &str) -> bool {
    use chrono::{Datelike, Timelike};
    now.weekday() == chrono::Weekday::Fri && now.hour() >= 17 && last_week != week_id(now)
}

/// True when `path` is one of the folders to keep, or sits inside one.
pub fn is_kept(path: &str, keep: &[String]) -> bool {
    keep.iter().any(|k| path == k || path.starts_with(&if k.ends_with('/') { k.clone() } else { format!("{k}/") }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn defaults_round_trip_and_survive_missing_file() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load_from(d.path()), Prefs::default());
        let p = update_in(d.path(), |p| {
            p.budget_daily = 20.0;
            p.agent_budgets.insert("claude".into(), 5.0);
        })
        .unwrap();
        assert_eq!(load_from(d.path()), p);
        assert_eq!(p.budget_daily, 20.0);
    }

    #[test]
    fn set_values_checks_keys_types_and_ranges() {
        let d = tempfile::tempdir().unwrap();
        let mut m = Map::new();
        m.insert("stale_days".into(), 1000.into());
        assert_eq!(set_values_in(d.path(), &m).unwrap().stale_days, 180);
        let mut bad = Map::new();
        bad.insert("nope".into(), 1.into());
        assert!(set_values_in(d.path(), &bad).is_err());
        let mut wrong = Map::new();
        wrong.insert("notify".into(), "yes".into());
        assert!(set_values_in(d.path(), &wrong).is_err());
        let mut look = Map::new();
        look.insert("appearance".into(), "neon".into());
        assert!(set_values_in(d.path(), &look).is_err());
        // Nothing was written by the failed calls.
        assert_eq!(load_from(d.path()).stale_days, 180);
        assert_eq!(load_from(d.path()).appearance, "light");
    }

    #[test]
    fn dock_icon_stays_when_menu_bar_is_off() {
        let mut p = Prefs { show_menu_bar: false, show_dock_icon: false, ..Prefs::default() };
        p.validate().unwrap();
        assert!(p.show_dock_icon);
    }

    #[test]
    fn new_tools_default_on_after_onboarding() {
        let mut p = Prefs::default();
        assert!(p.tool_enabled("claude"));
        p.tools_enabled = Some(vec!["claude".into()]);
        p.tools_seen = vec!["claude".into(), "codex".into()];
        assert!(p.tool_enabled("claude"));
        assert!(!p.tool_enabled("codex")); // seen and not picked
        assert!(p.tool_enabled("brand-new")); // never shown
    }

    #[test]
    fn raised_budget_is_25_percent_to_the_next_5() {
        assert_eq!(raised(20.0), 25.0);
        assert_eq!(raised(1.0), 5.0);
        assert_eq!(raised(30.0), 40.0);
    }

    #[test]
    fn digest_is_friday_evening_once_a_week() {
        let fri_6pm = chrono::Utc.with_ymd_and_hms(2026, 12, 4, 18, 0, 0).unwrap();
        let fri_noon = chrono::Utc.with_ymd_and_hms(2026, 12, 4, 12, 0, 0).unwrap();
        let sat = chrono::Utc.with_ymd_and_hms(2026, 12, 5, 18, 0, 0).unwrap();
        assert!(digest_due(&fri_6pm, ""));
        assert!(!digest_due(&fri_noon, ""));
        assert!(!digest_due(&sat, ""));
        assert!(!digest_due(&fri_6pm, &week_id(&fri_6pm)));
        assert_eq!(week_id(&fri_6pm), "2026-W49");
    }

    #[test]
    fn kept_folders_cover_their_children_only() {
        let keep = vec!["/a/b".to_string()];
        assert!(is_kept("/a/b", &keep) && is_kept("/a/b/c", &keep));
        assert!(!is_kept("/a/bc", &keep));
    }
}
