//! The Sessions page: filter, group and count sessions in Rust so the window only draws what is on screen.
//! Port of Traces/SessionHistory.swift (model + metrics strip) and Core/Metrics.swift `PeriodStats`.
use super::index::{Session, AGENTS};
use super::notes;
use super::outcome::{self as made, States};
use super::parse::local_day;
use chrono::{Duration as CD, Utc};
use regex::bytes::RegexBuilder;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    sync::{Mutex, OnceLock},
};

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct Query {
    pub agent: Option<String>,
    /// Only the sessions of this project (the folder name shown in lists).
    pub project: Option<String>,
    /// Only this session, by log file. Used when another screen links to one.
    pub session: Option<String>,
    pub folder_deleted: bool,
    pub query: String,
    /// Index into the 60-day chart (59 is today).
    pub day: Option<usize>,
    /// any, starred, good, bad, tagged
    pub mark: String,
    /// 1, 7, 30 or 90
    pub period: u32,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub id: String,
    pub session_id: String,
    pub agent: String,
    pub title: String,
    pub cwd: String,
    pub project: String,
    pub branch: String,
    pub first: chrono::DateTime<Utc>,
    pub last: chrono::DateTime<Utc>,
    pub cost: f64,
    pub tokens: u64,
    pub bytes: u64,
    pub folder_exists: bool,
    pub resumable: bool,
    pub outcome: Outcome,
    pub prs: Vec<made::Pr>,
    pub note: notes::Note,
    pub trace: Option<TraceFacts>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub label: String,
    pub tone: String,
}

/// What the session's log says about how it went. Only Claude Code logs are read this deeply.
#[derive(Debug, Clone, Serialize)]
pub struct TraceFacts {
    pub prompts: usize,
    pub tool_calls: u32,
    pub tool_errors: u32,
    pub edits: u32,
    pub files: usize,
    pub peak_context: u64,
    pub loops: usize,
    pub compactions: u32,
    pub active_seconds: f64,
    pub wait_seconds: f64,
    pub last_text: String,
    pub loop_note: Option<String>,
    pub top_files: Vec<(String, u32)>,
}

/// "Running" while the log is fresh, then what the session left behind. Logs of other agents say only that they ended.
/// A link names a project by its repository ("app") or by one folder of it, such as a worktree.
pub fn in_project(cwd: &str, name: &str) -> bool {
    crate::base::project::project_from(cwd) == name
        || cwd.trim_end_matches('/').rsplit('/').next() == Some(name)
        || ["/.claude/worktrees/", "/.worktrees/"]
            .iter()
            .any(|m| cwd.split_once(m).is_some_and(|(_, rest)| rest.split('/').next() == Some(name)))
}

pub fn outcome(last: chrono::DateTime<Utc>, sum: &super::parse::Summary, claude: bool, states: &States) -> Outcome {
    let (label, tone) = if Utc::now() - last < CD::minutes(15) {
        ("Running".into(), "blue")
    } else if claude {
        made::label(&sum.made, states, sum.edits)
    } else {
        ("Finished".into(), "gray")
    };
    Outcome { label, tone: tone.into() }
}

fn folder_cache() -> &'static Mutex<HashMap<String, (bool, std::time::Instant)>> {
    static C: OnceLock<Mutex<HashMap<String, (bool, std::time::Instant)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// One existence check per distinct folder, remembered for a minute.
pub fn folder_exists(cwd: &str) -> bool {
    if cwd.is_empty() {
        return true;
    }
    let mut c = folder_cache().lock().unwrap();
    if let Some((v, at)) = c.get(cwd) {
        if at.elapsed().as_secs() < 60 {
            return *v;
        }
    }
    let v = std::path::Path::new(cwd).exists();
    c.insert(cwd.to_string(), (v, std::time::Instant::now()));
    v
}

pub fn to_row(s: &Session, note: notes::Note, states: &States) -> Row {
    let sum = &s.sum;
    let full = super::index::read_in_full(s.agent());
    let exists = folder_exists(&sum.cwd);
    let trace = full.then(|| {
        let mut files: Vec<(String, u32)> = sum.files.iter().map(|(k, v)| (k.clone(), *v)).collect();
        files.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        files.truncate(6);
        TraceFacts {
            prompts: sum.prompts.len(),
            tool_calls: sum.tool_calls,
            tool_errors: sum.tool_errors,
            edits: sum.edits,
            files: sum.files.len(),
            peak_context: sum.peak_context,
            loops: sum.loops.len(),
            compactions: sum.compactions,
            active_seconds: sum.active_seconds(),
            wait_seconds: sum.wait_seconds,
            last_text: sum.last_text.chars().take(420).collect(),
            loop_note: sum.loops.first().map(|l| format!("{}: {}", l.what, l.detail)),
            top_files: files,
        }
    });
    Row {
        id: s.id().into(),
        session_id: sum.session_id.clone(),
        agent: s.agent().into(),
        title: s.title(),
        cwd: sum.cwd.clone(),
        project: s.project(),
        branch: sum.branch.clone(),
        first: s.first(),
        last: s.last(),
        cost: s.cost(),
        tokens: sum.tokens(),
        bytes: sum.bytes,
        folder_exists: exists,
        resumable: exists && !sum.cwd.is_empty() && matches!(s.agent(), "Claude" | "Codex" | "Pi" | "OpenCode"),
        outcome: outcome(s.last(), sum, full, states),
        prs: made::with_states(&sum.made, states),
        note,
        trace,
    }
}

// MARK: full-text search through the raw logs (the Swift app shells out to grep; this reads the files directly)

/// The last search: its words, how many logs there were, and which of them matched.
type LastSearch = Option<(String, usize, HashSet<String>)>;

fn search_cache() -> &'static Mutex<LastSearch> {
    static C: OnceLock<Mutex<LastSearch>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

pub fn file_contains(path: &str, re: &regex::bytes::Regex) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let mut buf = Vec::new();
    // Logs are read whole: a phrase can sit anywhere, and the regex engine scans at memory speed.
    f.read_to_end(&mut buf).is_ok() && re.is_match(&buf)
}

pub fn search_files(q: &str, files: &[String]) -> HashSet<String> {
    let key = (q.to_lowercase(), files.len());
    if let Some((k, n, set)) = search_cache().lock().unwrap().as_ref() {
        if *k == key.0 && *n == key.1 {
            return set.clone();
        }
    }
    let re = RegexBuilder::new(&regex::escape(q)).case_insensitive(true).build().unwrap();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let hits = Mutex::new(HashSet::new());
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    std::thread::scope(|sc| {
        for _ in 0..n {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(f) = files.get(i) else { break };
                if file_contains(f, &re) {
                    hits.lock().unwrap().insert(f.clone());
                }
            });
        }
    });
    let set = hits.into_inner().unwrap();
    *search_cache().lock().unwrap() = Some((key.0, key.1, set.clone()));
    set
}

// MARK: filtering

pub fn day_start_epoch(day: i64) -> i64 {
    day * 86_400 - chrono::Local::now().offset().local_minus_utc() as i64
}

pub fn matches_mark(mark: &str, n: &notes::Note) -> bool {
    match mark {
        "starred" => n.starred,
        "good" => n.verdict == 1,
        "bad" => n.verdict == -1,
        "tagged" => !n.tags.is_empty(),
        _ => true,
    }
}

pub fn filter<'a>(
    all: &'a [Session],
    q: &Query,
    matches: Option<&HashSet<String>>,
    notes_map: &std::collections::BTreeMap<String, notes::Note>,
) -> Vec<&'a Session> {
    let today = local_day(Utc::now());
    let day = q.day.filter(|d| *d < 60).map(|d| today - (59 - d as i64));
    let ql = q.query.to_lowercase();
    all.iter()
        .filter(|s| {
            if let Some(f) = &q.session {
                if !f.is_empty() {
                    return s.id() == f;
                }
            }
            if let Some(p) = &q.project {
                if !p.is_empty() && !in_project(&s.sum.cwd, p) {
                    return false;
                }
            }
            if let Some(a) = &q.agent {
                if !a.is_empty() && s.agent() != a {
                    return false;
                }
            }
            if let Some(d) = day {
                if local_day(s.last()) != d {
                    return false;
                }
            }
            if q.folder_deleted && folder_exists(&s.sum.cwd) {
                return false;
            }
            if !q.mark.is_empty() && q.mark != "any" {
                let n = notes_map.get(s.id()).cloned().unwrap_or_default();
                if !matches_mark(&q.mark, &n) {
                    return false;
                }
            }
            if ql.is_empty() {
                return true;
            }
            let title_hit = s.title().to_lowercase().contains(&ql);
            match matches {
                Some(m) => m.contains(s.id()) || title_hit,
                None => title_hit || s.project().to_lowercase().contains(&ql),
            }
        })
        .collect()
}

/// Sessions per day for 60 days, one column per agent in `AGENTS` order. Counts every session, not just the filtered ones.
pub fn chart(all: &[Session]) -> Vec<Value> {
    let today = local_day(Utc::now());
    let mut counts = vec![[0u32; AGENTS.len()]; 60];
    for s in all {
        let ago = today - local_day(s.last());
        if !(0..60).contains(&ago) {
            continue;
        }
        if let Some(col) = AGENTS.iter().position(|a| *a == s.agent()) {
            counts[59 - ago as usize][col] += 1
        }
    }
    counts
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let epoch = day_start_epoch(today - (59 - i as i64));
            json!({ "day": chrono::DateTime::<Utc>::from_timestamp(epoch, 0).unwrap_or_default(), "counts": c })
        })
        .collect()
}

// MARK: period numbers (port of PeriodStats.compute)

#[derive(Debug, Default, Serialize)]
pub struct Series {
    pub tokens: Vec<f64>,
    pub cost: Vec<f64>,
    pub sessions: Vec<f64>,
    pub active: Vec<f64>,
    pub tool_calls: Vec<f64>,
    pub errors: Vec<f64>,
}

#[derive(Debug, Default, Serialize)]
pub struct Stats {
    pub period: u32,
    pub hourly: bool,
    pub tokens: f64,
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub cost: f64,
    pub sessions: u32,
    pub active_seconds: f64,
    pub tool_calls: u32,
    pub tool_errors: u32,
    pub edits: u32,
    pub loops: u32,
    pub avg_cost: f64,
    pub fail_rate: f64,
    /// Pull requests opened in these sessions that are now merged, and what those sessions cost for each.
    pub merged_prs: u32,
    pub cost_per_merged: f64,
    pub series: Series,
}

pub fn stats(all: &[Session], period: u32, agent: Option<&str>, states: &States) -> Stats {
    let now = Utc::now().timestamp();
    let since = now - period as i64 * 86_400;
    let span = (now - since) as f64;
    let hourly = span <= 90_000.0;
    let n = if hourly { 24 } else { ((span / 86_400.0).round() as usize).max(2) };
    let size = span / n as f64;
    let slot = |t: i64| -> usize { (((t - since) as f64 / size) as i64).clamp(0, n as i64 - 1) as usize };
    let mut st = Stats { period, hourly, ..Default::default() };
    let z = || vec![0.0; n];
    let (mut merged, mut merged_cost) = (HashSet::new(), 0.0);
    let mut se = Series { tokens: z(), cost: z(), sessions: z(), active: z(), tool_calls: z(), errors: z() };
    for s in all {
        if let Some(a) = agent {
            if !a.is_empty() && s.agent() != a {
                continue;
            }
        }
        for (day, d) in &s.sum.daily {
            let start = day_start_epoch(*day);
            if start < since {
                continue;
            }
            let tok = d[1] + d[2] + d[3] + d[4];
            st.tokens += tok;
            st.input += d[1];
            st.output += d[2];
            st.cache_read += d[3];
            st.cache_write += d[4];
            st.cost += d[0];
            let i = slot(start);
            se.tokens[i] += tok;
            se.cost[i] += d[0];
        }
        if s.last().timestamp() < since {
            continue;
        }
        st.sessions += 1;
        let before = merged.len();
        merged.extend(s.sum.made.prs.iter().filter(|p| states.get(&p.url).is_some_and(|x| x.state == "MERGED")).map(|p| p.url.clone()));
        if merged.len() > before {
            merged_cost += s.cost()
        }
        let i = slot(s.last().timestamp());
        se.sessions[i] += 1.0;
        if super::index::read_in_full(s.agent()) {
            let t = &s.sum;
            st.active_seconds += t.active_seconds();
            st.tool_calls += t.tool_calls;
            st.tool_errors += t.tool_errors;
            st.edits += t.edits;
            st.loops += t.loops.len() as u32;
            se.active[i] += t.active_seconds();
            se.tool_calls[i] += t.tool_calls as f64;
            se.errors[i] += t.tool_errors as f64;
        }
    }
    st.avg_cost = if st.sessions > 0 { st.cost / st.sessions as f64 } else { 0.0 };
    st.fail_rate = if st.tool_calls > 0 { st.tool_errors as f64 / st.tool_calls as f64 } else { 0.0 };
    st.merged_prs = merged.len() as u32;
    st.cost_per_merged = if merged.is_empty() { 0.0 } else { merged_cost / merged.len() as f64 };
    st.series = se;
    st
}

// MARK: the call

pub fn run(all: &[Session], q: &Query, notes_map: &std::collections::BTreeMap<String, notes::Note>, tags: Vec<String>) -> Value {
    let want_text = q.query.chars().count() >= 3;
    let matches = want_text.then(|| {
        let files: Vec<String> = all.iter().map(|s| s.id().to_string()).collect();
        let mut hits = search_files(&q.query, &files);
        if let Some(db) = super::opencode::db_path() {
            hits.extend(super::opencode::search(&db, &q.query))
        }
        hits
    });
    let rows_all = filter(all, q, matches.as_ref(), notes_map);
    let states = made::states();
    let limit = if q.limit == 0 { 100 } else { q.limit.min(2000) };
    let page: Vec<Row> = rows_all
        .iter()
        .skip(q.offset)
        .take(limit)
        .map(|s| to_row(s, notes_map.get(s.id()).cloned().unwrap_or_default(), &states))
        .collect();
    let period = if [1, 7, 30, 90].contains(&q.period) { q.period } else { 7 };
    // Newest first: what is on screen is asked about before the rest of the period.
    let since = Utc::now() - CD::days(period as i64);
    made::refresh_later(
        page.iter()
            .flat_map(|r| r.prs.iter().map(|p| p.url.clone()))
            .chain(all.iter().filter(|s| s.last() >= since).flat_map(|s| s.sum.made.prs.iter().map(|p| p.url.clone())))
            .collect(),
    );
    json!({
        "total": all.len(),
        "shown": rows_all.len(),
        "bytes": rows_all.iter().map(|s| s.sum.bytes).sum::<u64>(),
        "has_more": q.offset + page.len() < rows_all.len(),
        "agents": AGENTS,
        "chart": chart(all),
        "rows": page,
        "stats": stats(all, period, q.agent.as_deref(), &states),
        "tags": tags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traces::parse::Summary;
    use std::sync::Arc;

    fn sess(file: &str, agent: &str, title: &str, cwd: &str, ago_h: i64, cost: f64) -> Session {
        let last = Utc::now() - CD::hours(ago_h);
        let mut s = Summary {
            file: file.into(),
            agent: agent.into(),
            title: title.into(),
            cwd: cwd.into(),
            first: Some(last - CD::minutes(5)),
            last: Some(last),
            cost,
            ..Default::default()
        };
        s.daily.insert(local_day(last), [cost, 100.0, 50.0, 0.0, 0.0]);
        Session { sum: Arc::new(s), side_cost: 0.0 }
    }

    fn fixture() -> Vec<Session> {
        vec![
            sess("/a.jsonl", "Claude", "Fix retry loop", "/nope/app", 1, 1.5),
            sess("/b.jsonl", "Codex", "Port the parser", "/nope/web", 30, 0.5),
            sess("/c.jsonl", "Claude", "Write docs", "/", 24 * 5, 2.0),
        ]
    }

    #[test]
    fn a_project_is_found_by_its_repository_or_a_folder_of_it() {
        let tree = "/u/dev/app/.claude/worktrees/chart-5a/crates/x";
        assert!(in_project(tree, "app"), "the repository");
        assert!(in_project(tree, "chart-5a"), "the worktree, even from a folder inside it");
        assert!(in_project("/u/conductor/workspaces/app/lisbon", "lisbon"));
        assert!(in_project("/u/dev/app/", "app"));
        assert!(!in_project(tree, "dev"));
        assert!(!in_project("/u/dev/app", "ap"));
    }

    #[test]
    fn a_link_narrows_to_one_project_or_one_session() {
        let all = vec![sess("/a.jsonl", "Claude", "one", "/w/api", 1, 0.0), sess("/b.jsonl", "Codex", "two", "/w/web", 2, 0.0)];
        let ids = |q: Query| filter(&all, &q, None, &Default::default()).iter().map(|s| s.id().to_string()).collect::<Vec<_>>();
        assert_eq!(ids(Query { project: Some("web".into()), ..Default::default() }), ["/b.jsonl"]);
        // A linked session shows whatever the other filters say.
        assert_eq!(ids(Query { session: Some("/a.jsonl".into()), agent: Some("Codex".into()), ..Default::default() }), ["/a.jsonl"]);
    }

    #[test]
    fn filters_by_agent_title_and_deleted_folder() {
        let all = fixture();
        let none = std::collections::BTreeMap::new();
        let q = Query { agent: Some("Codex".into()), ..Default::default() };
        assert_eq!(filter(&all, &q, None, &none).len(), 1);
        let q = Query { query: "RETRY".into(), ..Default::default() };
        assert_eq!(filter(&all, &q, None, &none)[0].id(), "/a.jsonl");
        let q = Query { folder_deleted: true, ..Default::default() };
        assert_eq!(filter(&all, &q, None, &none).len(), 2, "/ exists, /nope/* do not");
        // a raw-log match keeps a session whose title does not contain the words
        let m: HashSet<String> = ["/c.jsonl".to_string()].into();
        let q = Query { query: "zzz".into(), ..Default::default() };
        assert_eq!(filter(&all, &q, Some(&m), &none)[0].id(), "/c.jsonl");
    }

    #[test]
    fn marks_filter_uses_notes() {
        let all = fixture();
        let mut nm = std::collections::BTreeMap::new();
        nm.insert("/b.jsonl".to_string(), notes::Note { verdict: -1, ..Default::default() });
        let q = Query { mark: "bad".into(), ..Default::default() };
        assert_eq!(filter(&all, &q, None, &nm).len(), 1);
        let q = Query { mark: "starred".into(), ..Default::default() };
        assert_eq!(filter(&all, &q, None, &nm).len(), 0);
    }

    #[test]
    fn chart_counts_every_session_by_agent() {
        let c = chart(&fixture());
        assert_eq!(c.len(), 60);
        let total: u64 = c.iter().map(|d| d["counts"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).sum::<u64>()).sum();
        assert_eq!(total, 3);
    }

    #[test]
    fn day_filter_picks_the_clicked_day() {
        let all = fixture();
        let none = std::collections::BTreeMap::new();
        let q = Query { day: Some(59 - 5), ..Default::default() };
        let r = filter(&all, &q, None, &none);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id(), "/c.jsonl");
    }

    #[test]
    fn period_stats_sum_and_split_into_slots() {
        let s = stats(&fixture(), 7, None, &Default::default());
        assert_eq!(s.sessions, 3);
        assert!((s.cost - 4.0).abs() < 1e-9);
        assert_eq!(s.series.sessions.len(), 7);
        assert_eq!(s.series.sessions.iter().sum::<f64>() as u32, 3);
        let day = stats(&fixture(), 1, None, &Default::default());
        assert!(day.hourly);
        assert_eq!(day.series.sessions.len(), 24);
        assert_eq!(day.sessions, 1, "only the session from an hour ago is inside 24 hours");
        let codex = stats(&fixture(), 7, Some("Codex"), &Default::default());
        assert_eq!(codex.sessions, 1);
    }

    #[test]
    fn full_text_search_reads_files() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a.jsonl");
        let b = d.path().join("b.jsonl");
        std::fs::write(&a, "hello NEEDLE world").unwrap();
        std::fs::write(&b, "nothing").unwrap();
        let files = vec![a.to_string_lossy().to_string(), b.to_string_lossy().to_string()];
        let hit = search_files("needle", &files);
        assert_eq!(hit.len(), 1);
        assert!(hit.contains(&files[0]));
        // regex characters in the query are literals
        assert!(search_files("a.b(", &files).is_empty());
    }

    #[test]
    fn running_means_touched_in_the_last_quarter_hour() {
        let (sum, none) = (Summary { edits: 1, ..Default::default() }, Default::default());
        let said = |ago: i64, claude: bool| outcome(Utc::now() - CD::minutes(ago), &sum, claude, &none).label;
        assert_eq!(said(3, true), "Running");
        assert_eq!(said(40, true), "Not committed");
        assert_eq!(said(40, false), "Finished", "other agents' logs say no more than that");
    }

    #[test]
    fn run_pages_and_reports() {
        let all = fixture();
        let v = run(&all, &Query { limit: 2, ..Default::default() }, &Default::default(), vec![]);
        assert_eq!(v["total"], 3);
        assert_eq!(v["rows"].as_array().unwrap().len(), 2);
        assert_eq!(v["has_more"], true);
        assert_ne!(v["rows"][0]["outcome"]["label"], "Running", "an hour old is not running");
    }
}
