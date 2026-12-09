//! The numbers behind the Today screen.
use crate::{
    sessions::{self, SessionInfo},
    system::{self, Snapshot},
};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Attention {
    pub id: String,
    pub tone: String,
    pub title: String,
    pub subtitle: String,
    pub why: String,
    pub action: String,
    pub goto: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub enabled: bool,
    pub next: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    /// The newest sessions in the range, at most six.
    pub recent: Vec<SessionInfo>,
    /// Sessions in the picked range, and how many of those were active today.
    pub sessions: usize,
    pub today_sessions: usize,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub cache_read: u64,
    pub tokens_series: Vec<f64>,
    pub system: Snapshot,
    pub attention: Vec<Attention>,
    pub rules: Vec<Rule>,
    /// False when no agent logs were found, so the UI says so instead of showing zeros as fact.
    pub has_logs: bool,
}

pub fn rules() -> Vec<Rule> {
    let r =
        |id: &str, name: &str, detail: &str| Rule { id: id.into(), name: name.into(), detail: detail.into(), enabled: false, next: None };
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
        if free < 0.15 {
            out.push(Attention { id: "disk".into(), tone: "amber".into(), title: format!("Disk is {}% full", ((1.0 - free) * 100.0).round()), subtitle: "Less than 15% is free".into(), why: "Builds and agents slow down and can fail when the disk fills up. Clear build folders first: they come back on the next build.".into(), action: "Review".into(), goto: "cleanup".into() })
        }
    }
    if s.memory_total > 0 {
        let used = s.memory_used as f64 / s.memory_total as f64;
        if used > 0.85 {
            out.push(Attention { id: "memory".into(), tone: "amber".into(), title: format!("Memory is {}% in use", (used * 100.0).round()), subtitle: format!("{} agents running", s.agents_running), why: "A local model plus agents can push the Mac into swap, which makes every call slower. Stop an idle agent or use a smaller model.".into(), action: "See agents".into(), goto: "agents".into() })
        }
    }
    out
}

/// Sessions last active inside the range. Their token counts cover the whole session.
fn in_range(all: Vec<SessionInfo>, days: u32, now: DateTime<Utc>) -> Vec<SessionInfo> {
    all.into_iter().filter(|s| now - s.last <= Duration::days(days.into())).collect()
}

/// `days` is the range the screen shows: 1, 7, 30 or 90. Memory, disk and attention are always "now".
pub fn summary(days: u32) -> Summary {
    let days = days.clamp(1, 90);
    let now = Utc::now();
    let root = sessions::claude_root();
    let all = in_range(root.as_deref().map(|r| sessions::scan(r, days.into())).unwrap_or_default(), days, now);
    let start = chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|d| d.and_local_timezone(chrono::Local).single())
        .map(|d| d.with_timezone(&Utc));
    let system = system::snapshot();
    Summary {
        sessions: all.len(),
        has_logs: root.as_deref().is_some_and(|r| r.exists()),
        today_sessions: all.iter().filter(|s| start.is_some_and(|t| s.last >= t)).count(),
        tokens_in: all.iter().map(|s| s.tokens_in).sum(),
        tokens_out: all.iter().map(|s| s.tokens_out).sum(),
        cache_read: all.iter().map(|s| s.cache_read).sum(),
        tokens_series: if days == 1 { sessions::hourly_tokens(&all, now) } else { sessions::daily_tokens(&all, days as usize) },
        recent: all.into_iter().take(6).collect(),
        attention: attention(&system),
        rules: rules(),
        system,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_keeps_only_sessions_inside_it() {
        let now = Utc::now();
        let at = |hours: i64| SessionInfo {
            id: hours.to_string(),
            file: String::new(),
            agent: "a".into(),
            project: "p".into(),
            title: "t".into(),
            last: now - Duration::hours(hours),
            tokens_in: 1,
            tokens_out: 1,
            cache_read: 0,
        };
        let all = vec![at(2), at(30), at(24 * 20)];
        assert_eq!(in_range(all.clone(), 1, now).len(), 1);
        assert_eq!(in_range(all.clone(), 7, now).len(), 2);
        assert_eq!(in_range(all.clone(), 30, now).len(), 3);
        let h = sessions::hourly_tokens(&all, now);
        assert_eq!((h.len(), h[21], h.iter().sum::<f64>()), (24, 2.0, 2.0));
    }
}
