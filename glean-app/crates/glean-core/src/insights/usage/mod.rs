//! Usage rows and session records for every agent, read from the logs the agents already write.
//! Port of Insights/Usage*.swift. Every reader degrades to an empty result when its agent is not installed.
//!
//! Other modules can reuse this: `load(&LoadOpts::default())` returns every priced row and every session.
use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::{Serialize, Serializer};
use std::{
    any::Any,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, OnceLock,
    },
};

use super::pricing;

pub mod aider;
pub mod claude;
pub mod codex;
pub mod cursor;
pub mod gemini;
pub mod goose;
pub mod grok;
pub mod opencode;
pub mod pi;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Agent {
    Claude,
    Codex,
    Pi,
    OpenCode,
    Goose,
    Cursor,
    Grok,
    Gemini,
    Aider,
}

impl Agent {
    pub const ALL: [Agent; 9] =
        [Agent::Claude, Agent::Codex, Agent::Pi, Agent::OpenCode, Agent::Goose, Agent::Cursor, Agent::Grok, Agent::Gemini, Agent::Aider];
    pub fn id(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Pi => "pi",
            Agent::OpenCode => "opencode",
            Agent::Goose => "goose",
            Agent::Cursor => "cursor",
            Agent::Grok => "grok",
            Agent::Gemini => "gemini",
            Agent::Aider => "aider",
        }
    }
    /// What the UI calls it.
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Pi => "Pi",
            Agent::OpenCode => "OpenCode",
            Agent::Goose => "Goose",
            Agent::Cursor => "Cursor",
            Agent::Grok => "Grok",
            Agent::Gemini => "Gemini",
            Agent::Aider => "Aider",
        }
    }
    pub fn from_id(s: &str) -> Option<Agent> {
        Agent::ALL.into_iter().find(|a| a.id() == s.to_lowercase())
    }
}
impl Serialize for Agent {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.id())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct CostParts {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}
impl CostParts {
    pub fn total(&self) -> f64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
    pub fn cached(&self) -> f64 {
        self.cache_read + self.cache_write
    }
}
impl std::ops::Add for CostParts {
    type Output = CostParts;
    fn add(self, o: CostParts) -> CostParts {
        CostParts {
            input: self.input + o.input,
            output: self.output + o.output,
            cache_read: self.cache_read + o.cache_read,
            cache_write: self.cache_write + o.cache_write,
        }
    }
}
impl std::ops::AddAssign for CostParts {
    fn add_assign(&mut self, o: CostParts) {
        *self = *self + o
    }
}

/// One billable message or turn (or a per-day / per-session aggregate for agents that do not log per message).
#[derive(Debug, Clone, PartialEq)]
pub struct UsageRow {
    pub agent: Agent,
    pub day: NaiveDate,
    pub model: String,
    pub project: String,
    pub session: String,
    /// Uncached prompt tokens.
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Set when the agent reported its own cost (Pi, Goose, OpenCode, Aider).
    pub cost_override: Option<f64>,
}

impl UsageRow {
    #[allow(clippy::too_many_arguments)] // one argument per column of the row
    pub fn new(
        agent: Agent,
        day: NaiveDate,
        model: &str,
        project: &str,
        session: &str,
        input: u64,
        output: u64,
        cache_read: u64,
        cache_write: u64,
    ) -> Self {
        UsageRow {
            agent,
            day,
            model: model.into(),
            project: project.into(),
            session: session.into(),
            input,
            output,
            cache_read,
            cache_write,
            cost_override: None,
        }
    }
    /// Model family for the model mix. Pi runs on one hosted model and reports its own cost, so its family is pinned.
    pub fn family(&self) -> &'static str {
        if self.agent == Agent::Pi {
            "Pi"
        } else {
            pricing::price(&self.model).family
        }
    }
    pub fn tokens(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
    pub fn cost(&self) -> f64 {
        self.cost_parts().total()
    }
    /// Where the cost comes from. When the agent reported its own cost the parts are scaled to match it, so the total is
    /// authoritative and the breakdown still shows roughly what the spend was for.
    pub fn cost_parts(&self) -> CostParts {
        let p = pricing::price(&self.model);
        let mut c = CostParts {
            input: self.input as f64 * p.input / 1e6,
            output: self.output as f64 * p.output / 1e6,
            cache_read: self.cache_read as f64 * p.input * p.cache_read_mult / 1e6,
            cache_write: self.cache_write as f64 * p.input * p.cache_write_mult / 1e6,
        };
        if let Some(reported) = self.cost_override {
            let t = c.total();
            if t > 0.0 {
                let k = reported / t;
                c = CostParts { input: c.input * k, output: c.output * k, cache_read: c.cache_read * k, cache_write: c.cache_write * k };
            } else {
                c = CostParts { input: reported, output: 0.0, cache_read: 0.0, cache_write: 0.0 };
            }
        }
        c
    }
    /// What the cache read saved against sending those tokens as fresh input, at this row's own prices.
    pub fn cache_saved(&self) -> f64 {
        let p = pricing::price(&self.model);
        self.cache_read as f64 * p.input * (1.0 - p.cache_read_mult).max(0.0) / 1e6
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionRec {
    pub file: String,
    pub session_id: String,
    pub agent: Agent,
    pub title: String,
    pub cwd: String,
    pub project: String,
    pub first: DateTime<Utc>,
    pub last: DateTime<Utc>,
    pub cost: f64,
    pub tokens: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct CodexLimits {
    pub primary_pct: f64,
    pub primary_resets: DateTime<Utc>,
    pub weekly_pct: f64,
    pub weekly_resets: DateTime<Utc>,
}

#[derive(Debug, Default, Clone)]
pub struct UsageData {
    pub rows: Vec<UsageRow>,
    pub sessions: Vec<SessionRec>,
    pub codex: Option<CodexLimits>,
}

#[derive(Debug, Clone)]
pub struct LoadOpts {
    /// Only read log files touched in the last `days` days (SQLite-backed agents are read whole).
    pub days: i64,
    pub home: Option<PathBuf>,
    pub only: Option<Vec<Agent>>,
}
impl Default for LoadOpts {
    fn default() -> Self {
        LoadOpts { days: 90, home: None, only: None }
    }
}

impl LoadOpts {
    pub fn home(&self) -> PathBuf {
        self.home.clone().or_else(dirs::home_dir).unwrap_or_default()
    }
    fn wants(&self, a: Agent) -> bool {
        self.only.as_ref().is_none_or(|o| o.contains(&a))
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Shared helpers

pub fn local_day(dt: DateTime<Utc>) -> NaiveDate {
    dt.with_timezone(&Local).date_naive()
}
pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}
pub fn from_ms(ms: f64) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp_millis(ms as i64)
}
pub fn from_secs(s: i64) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(s, 0)
}

fn last_component(s: &str) -> &str {
    s.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

/// The project a working directory belongs to: worktrees and Conductor workspaces map back to their repository name.
pub fn project_from(cwd: &str) -> String {
    if let Some(i) = cwd.find("/.claude/worktrees/") {
        return last_component(&cwd[..i]).to_string();
    }
    if let Some(i) = cwd.find("/conductor/workspaces/") {
        return cwd[i + "/conductor/workspaces/".len()..].split('/').next().unwrap_or("").to_string();
    }
    if cwd.is_empty() {
        "unknown".into()
    } else {
        last_component(cwd).to_string()
    }
}

/// Skill and slash-command expansions bury the real request after `ARGUMENTS:`; pasted images lead with `[Image: ...]`.
pub fn clean_title(t: &str) -> Option<String> {
    let mut t = t.to_string();
    if let Some(i) = t.find("ARGUMENTS:") {
        t = t[i + "ARGUMENTS:".len()..].to_string();
    } else if t.starts_with("Base directory for this skill") {
        return None;
    }
    while t.starts_with("[Image") {
        match t.find(']') {
            Some(e) => t = t[e + 1..].trim().to_string(),
            None => break,
        }
    }
    let t = t.replace('\n', " ");
    let t = t.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.chars().take(100).collect())
    }
}

pub fn file_sig(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(m) => {
            let mt = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
            format!("{mt}|{}", m.len())
        }
        Err(_) => String::new(),
    }
}
pub fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}
pub fn mtime(path: &Path) -> Option<DateTime<Utc>> {
    std::fs::metadata(path).ok()?.modified().ok().map(DateTime::<Utc>::from)
}

/// Parsed results keyed by (kind, path), valid while size and modification time are unchanged. A reload then only
/// re-reads the few logs that are still being written.
type Cache = Mutex<HashMap<(&'static str, String), (String, Arc<dyn Any + Send + Sync>)>>;
fn cache() -> &'static Cache {
    static C: OnceLock<Cache> = OnceLock::new();
    C.get_or_init(Default::default)
}

pub fn cached<T: Send + Sync + 'static>(kind: &'static str, key: &Path, sig: String, parse: impl FnOnce() -> T) -> Arc<T> {
    let k = (kind, key.to_string_lossy().to_string());
    if let Some((s, v)) = cache().lock().unwrap().get(&k) {
        if *s == sig {
            if let Ok(v) = v.clone().downcast::<T>() {
                return v;
            }
        }
    }
    let v = Arc::new(parse());
    cache().lock().unwrap().insert(k, (sig, v.clone() as Arc<dyn Any + Send + Sync>));
    v
}

/// Run `f` over `items` on a few threads, keeping the order of the results.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let n = items.len();
    if n == 0 {
        return Vec::new();
    }
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<Option<R>>> = Mutex::new((0..n).map(|_| None).collect());
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8).min(n);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break;
                }
                let r = f(&items[i]);
                out.lock().unwrap()[i] = Some(r);
            });
        }
    });
    out.into_inner().unwrap().into_iter().map(|x| x.unwrap()).collect()
}

/// Every `*.jsonl` file under `root` modified within `days` days.
pub fn recent_jsonl(root: &Path, days: i64) -> Vec<PathBuf> {
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(days.max(0) as u64 * 86_400);
    walkdir::WalkDir::new(root)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().and_then(|x| x.to_str()) == Some("jsonl"))
        .filter(|e| e.metadata().ok().and_then(|m| m.modified().ok()).is_some_and(|t| t >= cutoff))
        .map(|e| e.into_path())
        .collect()
}

/// Text column of any SQLite storage class as a string; NULL is "".
pub fn sql_text(r: &rusqlite::Row, i: usize) -> String {
    use rusqlite::types::ValueRef::*;
    match r.get_ref(i) {
        Ok(Text(t)) => String::from_utf8_lossy(t).to_string(),
        Ok(Integer(n)) => n.to_string(),
        Ok(Real(f)) => f.to_string(),
        _ => String::new(),
    }
}
pub fn sql_int(r: &rusqlite::Row, i: usize) -> i64 {
    use rusqlite::types::ValueRef::*;
    match r.get_ref(i) {
        Ok(Integer(n)) => n,
        Ok(Real(f)) => f as i64,
        Ok(Text(t)) => std::str::from_utf8(t).ok().and_then(|s| s.parse().ok()).unwrap_or(0),
        _ => 0,
    }
}
pub fn sql_real(r: &rusqlite::Row, i: usize) -> Option<f64> {
    use rusqlite::types::ValueRef::*;
    match r.get_ref(i) {
        Ok(Integer(n)) => Some(n as f64),
        Ok(Real(f)) => Some(f),
        _ => None,
    }
}
pub fn open_ro(path: &Path) -> Option<rusqlite::Connection> {
    use rusqlite::OpenFlags;
    rusqlite::Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()
}

// ---------------------------------------------------------------------------------------------------------------------
// Loading

pub fn load(opts: &LoadOpts) -> UsageData {
    let home = opts.home();
    let mut out = UsageData::default();

    if opts.wants(Agent::Claude) {
        let (rows, sessions) = claude::load(&home.join(".claude").join("projects"), opts.days);
        out.rows.extend(rows);
        out.sessions.extend(sessions);
    }
    if opts.wants(Agent::Codex) {
        let (rows, sessions, lim) = codex::load(&home.join(".codex").join("sessions"), opts.days);
        out.rows.extend(rows);
        out.sessions.extend(sessions);
        out.codex = lim.filter(|l| l.primary_resets > Utc::now() || l.weekly_resets > Utc::now());
    }
    if opts.wants(Agent::Pi) {
        let (rows, sessions) = pi::load(&home.join(".pi").join("agent").join("sessions"), opts.days);
        out.rows.extend(rows);
        out.sessions.extend(sessions);
    }
    type Loader = fn(&Path) -> (Vec<UsageRow>, Vec<SessionRec>);
    let adapters: [(Agent, Loader); 6] = [
        (Agent::OpenCode, opencode::load),
        (Agent::Goose, goose::load),
        (Agent::Cursor, cursor::load),
        (Agent::Grok, grok::load),
        (Agent::Gemini, gemini::load),
        (Agent::Aider, aider::load),
    ];
    for (agent, load) in adapters {
        if !opts.wants(agent) {
            continue;
        }
        let (rows, sessions) = load(&home);
        out.rows.extend(rows);
        out.sessions.extend(sessions);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_names() {
        assert_eq!(project_from("/Users/x/Developer/glean"), "glean");
        assert_eq!(project_from("/Users/x/Developer/glean/.claude/worktrees/feat-a"), "glean");
        assert_eq!(project_from("/Users/x/conductor/workspaces/glean/lima"), "glean");
        assert_eq!(project_from(""), "unknown");
    }
    #[test]
    fn titles() {
        assert_eq!(clean_title("Base directory for this skill: /x"), None);
        assert_eq!(clean_title("/skill ARGUMENTS: fix the retry loop\n"), Some("fix the retry loop".into()));
        assert_eq!(clean_title("[Image: a.png] look at this"), Some("look at this".into()));
        assert_eq!(clean_title("a\nb"), Some("a b".into()));
    }
    #[test]
    fn cost_math_and_override() {
        let day = today();
        let mut r = UsageRow::new(Agent::Claude, day, "claude-sonnet-5-5", "p", "s", 1_000_000, 1_000_000, 1_000_000, 1_000_000);
        let c = r.cost_parts();
        assert!((c.input - 3.0).abs() < 1e-9 && (c.output - 15.0).abs() < 1e-9);
        assert!((c.cache_read - 0.3).abs() < 1e-9 && (c.cache_write - 3.75).abs() < 1e-9);
        assert!((r.cost() - 22.05).abs() < 1e-9);
        assert!((r.cache_saved() - 2.7).abs() < 1e-9);
        r.cost_override = Some(11.025);
        assert!((r.cost() - 11.025).abs() < 1e-9);
        assert!((r.cost_parts().output - 7.5).abs() < 1e-9);
        // No tokens: the reported cost lands on input.
        let mut z = UsageRow::new(Agent::Pi, day, "x", "p", "s", 0, 0, 0, 0);
        z.cost_override = Some(0.5);
        assert_eq!(z.cost_parts().input, 0.5);
        assert_eq!(z.family(), "Pi");
    }
    #[test]
    fn par_map_keeps_order() {
        let v: Vec<u32> = (0..100).collect();
        assert_eq!(par_map(&v, |x| x * 2), (0..100).map(|x| x * 2).collect::<Vec<_>>());
    }
}
