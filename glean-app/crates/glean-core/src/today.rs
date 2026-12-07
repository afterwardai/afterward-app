//! The numbers behind the Today screen.
use crate::{sessions::{self, SessionInfo}, system::{self, Snapshot}};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Attention { pub id: String, pub tone: String, pub title: String, pub subtitle: String, pub why: String, pub action: String, pub goto: String }

#[derive(Debug, Clone, Serialize)]
pub struct Rule { pub id: String, pub name: String, pub detail: String, pub enabled: bool, pub next: Option<String> }

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub today: Vec<SessionInfo>,
    pub week_sessions: usize,
    pub tokens_in: u64, pub tokens_out: u64, pub cache_read: u64,
    pub tokens_series: Vec<f64>,
    pub system: Snapshot,
    pub attention: Vec<Attention>,
    pub rules: Vec<Rule>,
    /// False when no agent logs were found, so the UI says so instead of showing zeros as fact.
    pub has_logs: bool,
}

pub fn rules() -> Vec<Rule> {
    let r = |id: &str, name: &str, detail: &str| Rule { id: id.into(), name: name.into(), detail: detail.into(), enabled: false, next: None };
    vec![
        r("build", "Clear old build folders", "Runs when free space is below 60 GB"),
        r("merged", "Clean merged workspaces", "Asks first when a workspace holds more than 5 GB"),
        r("docker", "Prune Docker build cache", "Checks once a day"),
        r("transcripts", "Archive old transcripts", "Once a month, packed into a file you can restore"),
    ]
}

pub fn attention(s: &Snapshot) -> Vec<Attention> {
    let mut out = vec![];
    if s.disk_total > 0 {
        let free = s.disk_free as f64 / s.disk_total as f64;
        if free < 0.15 { out.push(Attention { id: "disk".into(), tone: "amber".into(), title: format!("Disk is {}% full", ((1.0 - free) * 100.0).round()), subtitle: "Less than 15% is free".into(), why: "Builds and agents slow down and can fail when the disk fills up. Clear build folders first: they come back on the next build.".into(), action: "Review".into(), goto: "cleanup".into() }) }
    }
    if s.memory_total > 0 {
        let used = s.memory_used as f64 / s.memory_total as f64;
        if used > 0.85 { out.push(Attention { id: "memory".into(), tone: "amber".into(), title: format!("Memory is {}% in use", (used * 100.0).round()), subtitle: format!("{} agents running", s.agents_running), why: "A local model plus agents can push the Mac into swap, which makes every call slower. Stop an idle agent or use a smaller model.".into(), action: "See agents".into(), goto: "agents".into() }) }
    }
    out
}

pub fn summary() -> Summary {
    let root = sessions::claude_root();
    let all = root.as_deref().map(|r| sessions::scan(r, 7)).unwrap_or_default();
    let start = chrono::Local::now().date_naive().and_hms_opt(0, 0, 0).and_then(|d| d.and_local_timezone(chrono::Local).single()).map(|d| d.with_timezone(&chrono::Utc));
    let today: Vec<_> = all.iter().filter(|s| start.map_or(false, |t| s.last >= t)).cloned().collect();
    let system = system::snapshot();
    Summary {
        week_sessions: all.len(), has_logs: !all.is_empty(),
        tokens_in: all.iter().map(|s| s.tokens_in).sum(), tokens_out: all.iter().map(|s| s.tokens_out).sum(), cache_read: all.iter().map(|s| s.cache_read).sum(),
        tokens_series: sessions::daily_tokens(&all, 7),
        attention: attention(&system), rules: rules(), today, system,
    }
}
