//! Cleanup preferences, kept in `disk-settings.json` in the Afterward data folder.
use super::util::{load, save};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Alert when free space falls below this many GB (Guard.swift: 50).
    pub floor_gb: f64,
    /// Alert when free space falls this many GB in about ten minutes (Guard.swift: 10).
    pub rate_gb: f64,
    /// A workspace with no activity for this long becomes a candidate (Prefs.staleDays: 14).
    pub stale_days: u32,
    /// Recovery snapshots are kept this many days (Prefs.vaultDays: 30).
    pub vault_days: u32,
    /// Repo folders to look in. Empty means the usual places under the home folder.
    pub roots: Vec<String>,
    /// Rules may clear things when nobody is looking. Off until the person says yes, once, here.
    pub allow_unattended: bool,
    /// Archive transcripts after this many days, per source (Prefs.keepDays: 60).
    pub keep_days_claude: u32,
    pub keep_days_codex: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            floor_gb: 50.0,
            rate_gb: 10.0,
            stale_days: 14,
            vault_days: 30,
            roots: vec![],
            allow_unattended: false,
            keep_days_claude: 60,
            keep_days_codex: 60,
        }
    }
}

/// What Cleanup uses. Alert levels, idle days, snapshot days and project folders are whatever the Settings screen shows.
pub fn get() -> Settings {
    with_prefs(load("disk-settings.json").unwrap_or_default(), &crate::settings::load())
}

fn with_prefs(mut s: Settings, p: &crate::settings::Prefs) -> Settings {
    s.floor_gb = p.guard_floor_gb;
    s.rate_gb = p.guard_rate_gb;
    s.stale_days = p.stale_days;
    s.vault_days = p.vault_days;
    if let Some(roots) = &p.repo_roots {
        s.roots = roots.clone();
    }
    s
}
pub fn put(s: &Settings) {
    save("disk-settings.json", s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_settings_screen_wins() {
        let p = crate::settings::Prefs { stale_days: 45, guard_floor_gb: 120.0, repo_roots: Some(vec!["/p".into()]), ..Default::default() };
        let s = with_prefs(Settings::default(), &p);
        assert_eq!((s.stale_days, s.floor_gb, s.roots), (45, 120.0, vec!["/p".to_string()]));
    }
}
