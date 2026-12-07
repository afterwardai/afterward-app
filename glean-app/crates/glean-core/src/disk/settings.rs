//! Cleanup preferences, kept in `disk-settings.json` in the Glean data folder.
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
    fn default() -> Self { Settings { floor_gb: 50.0, rate_gb: 10.0, stale_days: 14, vault_days: 30, roots: vec![], allow_unattended: false, keep_days_claude: 60, keep_days_codex: 60 } }
}

pub fn get() -> Settings { load("disk-settings.json").unwrap_or_default() }
pub fn put(s: &Settings) { save("disk-settings.json", s) }
