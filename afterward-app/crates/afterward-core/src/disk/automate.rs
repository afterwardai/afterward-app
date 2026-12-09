//! Rules that run by themselves, only ever on things you could get back. Port of Cleanup/Automate.swift.
//! The scheduler tick evaluates and dry-runs. It only cleans when the rule is enabled AND the person has allowed unattended
//! cleaning in settings; every run, dry or real, is written to the history.
use super::clean::{self, Env, Selection};
use super::scan::{Scan, Tier};
use super::util::*;
use super::{archive, docker, log, settings};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Stored {
    pub id: String,
    pub enabled: bool,
    pub days: u32,
    pub gb: u32,
    pub last_run: Option<String>,
    pub last_freed: u64,
    pub last_check: Option<String>,
}
impl Default for Stored {
    fn default() -> Self {
        Stored { id: String::new(), enabled: false, days: 14, gb: 20, last_run: None, last_freed: 0, last_check: None }
    }
}

/// Same four rules, in the same order, with the same ids and wording as today.rs.
pub fn defaults() -> Vec<Stored> {
    let s = |id: &str, days, gb| Stored { id: id.into(), days, gb, ..Default::default() };
    vec![s("build", 14, 60), s("merged", 3, 5), s("docker", 0, 20), s("transcripts", 60, 0)]
}

#[derive(Debug, Clone, Serialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub title: String,
    pub detail: String,
    pub tier: Tier,
    pub archived_not_deleted: bool,
    pub enabled: bool,
    pub days: u32,
    pub gb: u32,
    pub last_run: Option<String>,
    pub last_freed: u64,
    /// The next time the scheduler may run it on its own, when enabled.
    pub next: Option<String>,
    /// Hours between automatic runs.
    pub interval_hours: u32,
}

pub fn view(s: &Stored) -> Rule {
    let (name, title, detail, tier) = match s.id.as_str() {
        "build" => (
            "Clear old build folders",
            format!("Clear build folders nobody opened for {} days", s.days),
            format!("Runs when free space is below {} GB", s.gb),
            Tier::Rebuildable,
        ),
        "merged" => (
            "Clean merged workspaces",
            format!("Remove a workspace {} days after its pull request merges", s.days),
            format!("Asks first when a workspace holds more than {} GB", s.gb),
            Tier::OnRemote,
        ),
        "docker" => (
            "Prune Docker build cache",
            format!("Prune Docker build cache above {} GB", s.gb),
            "Checks once a day".to_string(),
            Tier::Rebuildable,
        ),
        _ => (
            "Archive old transcripts",
            format!("Archive transcripts older than {} days", s.days),
            "Once a month, packed into a file you can restore".to_string(),
            Tier::OnlyHere,
        ),
    };
    let interval_hours = if s.id == "transcripts" { 28 * 24 } else { 20 };
    let next = s.enabled.then(|| {
        s.last_run
            .as_deref()
            .and_then(parse_iso)
            .map(|t| (t + chrono::Duration::hours(interval_hours as i64)).to_rfc3339())
            .unwrap_or_else(now_iso)
    });
    Rule {
        id: s.id.clone(),
        name: name.into(),
        title,
        detail,
        tier,
        archived_not_deleted: s.id == "transcripts",
        enabled: s.enabled,
        days: s.days,
        gb: s.gb,
        last_run: s.last_run.clone(),
        last_freed: s.last_freed,
        next,
        interval_hours,
    }
}

pub fn stored() -> Vec<Stored> {
    let saved: Vec<Stored> = load("rules.json").unwrap_or_default();
    // Tolerant of an older file: a rule added later still shows up with its defaults.
    defaults()
        .into_iter()
        .map(|d| {
            saved
                .iter()
                .find(|s| s.id == d.id)
                .cloned()
                .map(|mut s| {
                    if s.id.is_empty() {
                        s.id = d.id.clone();
                    }
                    s
                })
                .unwrap_or(d)
        })
        .collect()
}
pub fn rules() -> Vec<Rule> {
    stored().iter().map(view).collect()
}
fn save_all(v: &[Stored]) {
    save("rules.json", &v)
}

pub fn update(id: &str, enabled: Option<bool>, days: Option<u32>, gb: Option<u32>) -> Result<Rule, String> {
    let mut all = stored();
    let r = all.iter_mut().find(|r| r.id == id).ok_or("Unknown rule.")?;
    if let Some(e) = enabled {
        r.enabled = e;
    }
    if let Some(d) = days {
        r.days = d.min(3650);
    }
    if let Some(g) = gb {
        r.gb = g.min(10_000);
    }
    let out = view(r);
    save_all(&all);
    Ok(out)
}

// ---- History --------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub time: String,
    pub rule: String,
    pub name: String,
    pub mode: String,
    pub bytes: u64,
    pub count: usize,
    pub notes: Vec<String>,
}

pub fn history() -> Vec<Run> {
    let mut h: Vec<Run> = load("rule-runs.json").unwrap_or_default();
    h.reverse();
    h
}
fn add_history(r: Run) {
    let mut h: Vec<Run> = load("rule-runs.json").unwrap_or_default();
    h.push(r);
    let n = h.len();
    if n > 200 {
        h.drain(0..n - 200);
    }
    save("rule-runs.json", &h);
}

// ---- Evaluating -------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Default)]
pub struct Preview {
    pub bytes: u64,
    pub count: usize,
    pub ask_first: u64,
    pub notes: Vec<String>,
    #[serde(skip)]
    pub selection: Selection,
    #[serde(skip)]
    pub plan: Option<TranscriptPlan>,
}
#[derive(Debug, Clone)]
pub struct TranscriptPlan(pub archive::Plan);

/// What a rule would clear right now. Reads the scan; touches nothing.
pub fn preview(r: &Stored, scan: &Scan, home: &Path, now: chrono::DateTime<chrono::Utc>) -> Preview {
    let mut p = Preview::default();
    let cutoff = now - chrono::Duration::days(r.days as i64);
    match r.id.as_str() {
        "build" => {
            let hit: Vec<_> = scan
                .items
                .iter()
                .filter(|i| i.id == "build_folders")
                .flat_map(|i| i.entries.iter())
                .filter(|e| e.last_activity.as_deref().and_then(parse_iso).is_none_or(|t| t < cutoff) && !e.agent_running)
                .collect();
            p.bytes = hit.iter().map(|e| e.artifact_bytes).sum();
            p.count = hit.len();
            p.selection.entries = hit.iter().map(|e| e.id.clone()).collect();
        }
        "merged" => {
            let all: Vec<_> = scan
                .items
                .iter()
                .filter(|i| i.id == "merged")
                .flat_map(|i| i.entries.iter())
                .filter(|e| {
                    e.pr.as_ref()
                        .and_then(|p| p.merged_at.as_deref())
                        .or(e.last_activity.as_deref())
                        .and_then(parse_iso)
                        .is_none_or(|t| t < cutoff)
                        && !e.agent_running
                })
                .collect();
            let limit = r.gb as u64 * 1_000_000_000;
            let (small, big): (Vec<_>, Vec<_>) = all.into_iter().partition(|e| e.bytes <= limit);
            p.bytes = small.iter().map(|e| e.bytes).sum();
            p.count = small.len();
            p.ask_first = big.iter().map(|e| e.bytes).sum();
            p.selection.entries = small.iter().map(|e| e.id.clone()).collect();
        }
        "docker" => {
            let u = docker::usage();
            p.bytes = u.build_cache.unwrap_or(0).saturating_sub(r.gb as u64 * 1_000_000_000);
            if !u.state.is_empty() {
                p.notes.push(format!("Docker: {}", u.state.to_lowercase()));
            }
        }
        _ => {
            let plan = archive::candidates(&archive::root_for("claude", home), r.days, now);
            p.bytes = plan.bytes;
            p.count = plan.files.len();
            p.plan = Some(TranscriptPlan(plan));
        }
    }
    p
}

/// Run one rule. Dry run (confirm false) evaluates and reports. Confirmed, it does what the rule says through the guarded Trash.
pub fn run(id: &str, scan: &Scan, env: &Env, confirm: bool, mode: &str) -> Result<Run, String> {
    let all = stored();
    let r = all.iter().find(|r| r.id == id).ok_or("Unknown rule.")?.clone();
    let now = chrono::Utc::now();
    let v = view(&r);
    let p = preview(&r, scan, &env.home, now);
    let mut notes = p.notes.clone();
    if p.ask_first > 0 {
        notes.push(format!("{} more is in workspaces over {} GB, so it needs your say-so.", crate::disk::fmt_bytes(p.ask_first), r.gb));
    }
    if !confirm {
        notes.insert(
            0,
            if p.bytes > 0 {
                format!("Would clear {}.", crate::disk::fmt_bytes(p.bytes))
            } else {
                "Nothing matches this rule right now.".into()
            },
        );
        return Ok(Run { time: now_iso(), rule: r.id, name: v.name, mode: "dry_run".into(), bytes: p.bytes, count: p.count, notes });
    }
    let (mut freed, mut count) = (0u64, 0usize);
    match r.id.as_str() {
        "build" | "merged" => {
            if p.selection.entries.is_empty() {
                notes.push("Nothing matches this rule right now.".into());
            } else {
                let out = clean::run(scan, &p.selection, env, &[], true);
                freed = out.freed;
                count = out.removed;
                notes.push(format!(
                    "Moved {} to the Trash ({} item{}).",
                    crate::disk::fmt_bytes(freed),
                    count,
                    if count == 1 { "" } else { "s" }
                ));
                if !out.failures.is_empty() {
                    notes.push(format!(
                        "{} item{} could not be removed.",
                        out.failures.len(),
                        if out.failures.len() == 1 { "" } else { "s" }
                    ));
                }
            }
        }
        "docker" => {
            if p.bytes == 0 {
                notes.push(format!("The cache is under {} GB, so nothing to prune.", r.gb));
            } else if docker::prune_build_cache(r.gb) {
                freed = p.bytes;
                notes.push(format!("Pruned about {}, keeping {} GB.", crate::disk::fmt_bytes(freed), r.gb));
            } else {
                notes.push("Docker could not prune the cache.".into());
            }
        }
        _ => match p.plan {
            Some(TranscriptPlan(plan)) if !plan.files.is_empty() => match archive::archive(&plan, "claude", None, &|ps| env.remove(ps)) {
                Ok(f) => {
                    freed = plan.bytes;
                    count = plan.files.len();
                    notes.push(format!(
                        "Archived {} to {}. Restore from History.",
                        crate::disk::fmt_bytes(freed),
                        f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    ));
                    log::record(freed, count, "transcripts");
                }
                Err(e) => notes.push(e),
            },
            _ => notes.push("No transcripts are old enough.".into()),
        },
    }
    let mut all = stored();
    if let Some(s) = all.iter_mut().find(|s| s.id == id) {
        s.last_run = Some(now_iso());
        s.last_freed = freed;
        s.last_check = Some(now_iso());
    }
    save_all(&all);
    let run = Run { time: now_iso(), rule: r.id, name: v.name, mode: mode.into(), bytes: freed, count, notes };
    add_history(run.clone());
    Ok(run)
}

/// Called every so often by the app. Evaluates enabled rules that are due. Never cleans unless the person allowed it.
pub fn tick(scan: impl Fn() -> Scan, env: &Env, free_bytes: Option<u64>) -> Vec<Run> {
    let st = settings::get();
    let mut out = vec![];
    let mut cached: Option<Scan> = None;
    for r in stored().into_iter().filter(|r| r.enabled) {
        let v = view(&r);
        let last = r.last_check.as_deref().or(r.last_run.as_deref()).and_then(parse_iso);
        if last.is_some_and(|l| (chrono::Utc::now() - l).num_hours() < v.interval_hours as i64) {
            continue;
        }
        // The build rule only acts while free space is low.
        if r.id == "build" {
            if let Some(f) = free_bytes {
                if f >= r.gb as u64 * 1_000_000_000 {
                    continue;
                }
            }
        }
        let s = cached.get_or_insert_with(&scan);
        let mode = if st.allow_unattended { "auto" } else { "dry_run" };
        let res = run(&r.id, s, env, st.allow_unattended, mode);
        if let Ok(mut run) = res {
            if !st.allow_unattended {
                run.notes.push("Waiting for you: unattended cleaning is off in settings.".into());
                add_history(run.clone());
                let mut all = stored();
                if let Some(x) = all.iter_mut().find(|x| x.id == r.id) {
                    x.last_check = Some(now_iso());
                }
                save_all(&all);
            }
            out.push(run);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_rules_match_today_rs() {
        let today = crate::today::rules();
        let mine = rules();
        assert_eq!(today.len(), mine.len());
        for (t, m) in today.iter().zip(&mine) {
            assert_eq!(t.id, m.id);
            assert_eq!(t.name, m.name);
            assert_eq!(t.detail, m.detail);
        }
    }
    #[test]
    fn update_is_clamped_and_unknown_ids_fail() {
        std::env::set_var("AFTERWARD_DATA", std::env::temp_dir().join(format!("afterward-test-rules-{}", std::process::id())));
        assert!(update("nope", Some(true), None, None).is_err());
        let r = update("build", Some(true), Some(99_999), None).unwrap();
        assert!(r.enabled && r.days == 3650 && r.next.is_some());
        let r2 = update("build", Some(false), None, None).unwrap();
        assert!(!r2.enabled && r2.next.is_none());
    }
}
