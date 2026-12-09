//! Finds every agent session log, summarises each once, and remembers the result by file size and date.
//! Claude Code logs get the full summary; Codex and Pi logs get the basics (title, folder, tokens, cost).
use super::clean::{clean_title, project_from};
use super::parse::{local_day, parse_file, Summary};
use super::pricing;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, SystemTime},
};

/// Bump when the parser changes what it stores, so old cached summaries are read again.
const PARSER_VERSION: u32 = 7;
pub const MAX_FILES: usize = 3000;

/// The agents this module can list, in the order the activity chart stacks them.
pub const AGENTS: [&str; 4] = ["Claude", "Codex", "Pi", "OpenCode"];

/// Agents whose every prompt and tool call can be read, not just their totals.
pub fn read_in_full(agent: &str) -> bool {
    matches!(agent, "" | "Claude" | "OpenCode")
}

#[derive(Clone)]
pub struct Session {
    pub sum: Arc<Summary>,
    /// Cost of OpenCode child sessions. Claude helper logs are already inside `sum`.
    pub side_cost: f64,
}

impl Session {
    pub fn agent(&self) -> &str {
        if self.sum.agent.is_empty() {
            "Claude"
        } else {
            &self.sum.agent
        }
    }
    pub fn id(&self) -> &str {
        &self.sum.file
    }
    pub fn first(&self) -> DateTime<Utc> {
        self.sum.first.unwrap_or_default()
    }
    pub fn last(&self) -> DateTime<Utc> {
        self.sum.last.unwrap_or_default()
    }
    pub fn cost(&self) -> f64 {
        self.sum.cost + self.side_cost
    }
    pub fn project(&self) -> String {
        project_from(&self.sum.cwd)
    }
    pub fn title(&self) -> String {
        if self.sum.title.is_empty() {
            default_title(self.agent())
        } else {
            self.sum.title.clone()
        }
    }
}

fn default_title(agent: &str) -> String {
    if agent == "Claude" {
        "Untitled session".into()
    } else {
        format!("{agent} session")
    }
}

// MARK: cache

type Cache = HashMap<String, (String, Arc<Summary>)>;
fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}
static RESTORED: OnceLock<()> = OnceLock::new();

#[derive(Serialize, Deserialize)]
struct Disk {
    version: u32,
    items: HashMap<String, DiskItem>,
}
#[derive(Serialize, Deserialize)]
struct DiskItem {
    sig: String,
    s: Summary,
}

pub fn data_dir() -> PathBuf {
    if let Ok(c) = std::env::var("GLEAN_DATA") {
        if !c.is_empty() {
            return PathBuf::from(c);
        }
    }
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("Glean")
}
fn disk_file() -> PathBuf {
    data_dir().join("traces-index-v1.json")
}

fn restore() {
    RESTORED.get_or_init(|| {
        if let Ok(f) = File::open(disk_file()) {
            if let Ok(d) = serde_json::from_reader::<_, Disk>(BufReader::new(f)) {
                if d.version == PARSER_VERSION {
                    let mut c = cache().lock().unwrap();
                    for (k, v) in d.items {
                        c.insert(k, (v.sig, Arc::new(v.s)));
                    }
                }
            }
        }
    });
}

fn save(keep: &std::collections::HashSet<String>) {
    let items: HashMap<String, DiskItem> = {
        let mut c = cache().lock().unwrap();
        c.retain(|k, _| keep.contains(k));
        c.iter().map(|(k, (sig, s))| (k.clone(), DiskItem { sig: sig.clone(), s: (**s).clone() })).collect()
    };
    let dir = data_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let tmp = dir.join("traces-index-v1.json.tmp");
    if let Ok(f) = File::create(&tmp) {
        if serde_json::to_writer(std::io::BufWriter::new(f), &Disk { version: PARSER_VERSION, items }).is_ok() {
            let _ = std::fs::rename(&tmp, disk_file());
        }
    }
}

/// Running agents change their logs constantly; writing the index once a minute is enough for the next start.
fn due_to_save() -> bool {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
        return false;
    }
    *last = Some(std::time::Instant::now());
    true
}

fn signature(p: &Path) -> String {
    let m = std::fs::metadata(p).ok();
    let t = m
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("v{PARSER_VERSION}|{t}|{}", m.map(|m| m.len()).unwrap_or(0))
}

// MARK: discovery

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Claude,
    Codex,
    Pi,
}

pub struct Roots {
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
    pub pi: Option<PathBuf>,
    /// OpenCode's database.
    pub opencode: Option<PathBuf>,
}
impl Roots {
    pub fn real() -> Roots {
        let h = dirs::home_dir();
        Roots {
            claude: h.as_ref().map(|h| h.join(".claude/projects")),
            codex: h.as_ref().map(|h| h.join(".codex/sessions")),
            pi: h.as_ref().map(|h| h.join(".pi/agent/sessions")),
            opencode: super::opencode::db_path(),
        }
    }
}

/// Log files changed within `days`, newest first, at most `MAX_FILES`.
pub fn discover(roots: &Roots, days: u64) -> Vec<(PathBuf, Kind, SystemTime)> {
    let cutoff = SystemTime::now() - Duration::from_secs(days * 86_400);
    let mut out: Vec<(PathBuf, Kind, SystemTime)> = vec![];
    let keep = |p: &Path| -> Option<SystemTime> {
        if p.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            return None;
        }
        let m = std::fs::metadata(p).and_then(|m| m.modified()).ok()?;
        (m >= cutoff).then_some(m)
    };
    if let Some(root) = &roots.claude {
        if let Ok(projects) = std::fs::read_dir(root) {
            for pr in projects.flatten() {
                if let Ok(files) = std::fs::read_dir(pr.path()) {
                    for f in files.flatten() {
                        if let Some(m) = keep(&f.path()) {
                            out.push((f.path(), Kind::Claude, m))
                        }
                    }
                }
            }
        }
    }
    for (root, kind) in [(&roots.codex, Kind::Codex), (&roots.pi, Kind::Pi)] {
        if let Some(r) = root {
            for e in walkdir::WalkDir::new(r).max_depth(6).into_iter().flatten() {
                if e.file_type().is_file() {
                    if let Some(m) = keep(e.path()) {
                        out.push((e.path().to_path_buf(), kind, m))
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| b.2.cmp(&a.2));
    out.truncate(MAX_FILES);
    out
}

// MARK: loading

/// Every session in `roots` changed within `days`. Logs already summarised and unchanged are not read again.
pub fn load(roots: &Roots, days: u64) -> Vec<Session> {
    restore();
    let mut files = discover(roots, days);
    let helpers: Vec<_> = files
        .iter()
        .filter(|f| f.1 == Kind::Claude)
        .flat_map(|f| helper_files(&f.0))
        .map(|p| (p, Kind::Claude, SystemTime::UNIX_EPOCH))
        .collect();
    files.extend(helpers);
    let mut todo: Vec<(PathBuf, Kind, String)> = vec![];
    let mut have: Vec<(PathBuf, Arc<Summary>)> = vec![];
    {
        let c = cache().lock().unwrap();
        for (p, k, _) in &files {
            let key = p.to_string_lossy().to_string();
            let sig = signature(p);
            match c.get(&key) {
                Some((s, sum)) if *s == sig => have.push((p.clone(), sum.clone())),
                _ => todo.push((p.clone(), *k, sig)),
            }
        }
    }
    let parsed = parse_many(todo);
    let changed = !parsed.is_empty();
    {
        let mut c = cache().lock().unwrap();
        for (key, sig, sum) in &parsed {
            c.insert(key.clone(), (sig.clone(), sum.clone()));
        }
    }
    if changed && due_to_save() {
        save(&files.iter().map(|f| f.0.to_string_lossy().to_string()).collect());
    }
    let mut all: Vec<Arc<Summary>> = have.into_iter().map(|h| h.1).collect();
    all.extend(parsed.into_iter().map(|p| p.2));
    let mut out = assemble(all);
    if let Some(db) = &roots.opencode {
        out.extend(super::opencode::sessions(db, days));
        out.sort_by(|a, b| b.last().cmp(&a.last()).then_with(|| a.id().cmp(b.id())));
    }
    out
}

/// Where a Claude session writes the logs of the helpers it starts: `<session>/subagents/**/agent-*.jsonl`.
fn helper_files(session: &Path) -> impl Iterator<Item = PathBuf> {
    walkdir::WalkDir::new(session.with_extension("").join("subagents"))
        .max_depth(5)
        .into_iter()
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy();
            e.file_type().is_file() && n.starts_with("agent-") && n.ends_with(".jsonl")
        })
        .map(|e| e.into_path())
}

/// The session log a helper's log belongs to: the one whose folder it sits in, which is also what the opened trace reads.
/// Older versions wrote helpers beside the session, naming it only inside.
fn owner_of(helper: &Summary) -> String {
    let path = Path::new(&helper.file);
    let folder = path.ancestors().find(|a| a.file_name().is_some_and(|n| n == "subagents")).and_then(Path::parent);
    let owner = match folder {
        Some(f) => f.with_extension("jsonl"),
        None => path.with_file_name(format!("{}.jsonl", helper.session_id)),
    };
    owner.to_string_lossy().to_string()
}

/// Helper logs fold into the session they belong to; logs with nothing in them are dropped.
pub fn assemble(all: Vec<Arc<Summary>>) -> Vec<Session> {
    let mut helpers: HashMap<String, Vec<Arc<Summary>>> = HashMap::new();
    for s in &all {
        if s.agent == "Claude" && s.sidechain_only {
            helpers.entry(owner_of(s)).or_default().push(s.clone())
        }
    }
    for h in helpers.values_mut() {
        h.sort_by(|a, b| a.file.cmp(&b.file))
    }
    let mut out: Vec<Session> = all
        .into_iter()
        .filter(|s| counts(s))
        .map(|s| {
            let sum = match helpers.get(&s.file) {
                Some(h) => with_helpers(&s, h),
                None => s,
            };
            Session { sum, side_cost: 0.0 }
        })
        .collect();
    out.sort_by(|a, b| b.last().cmp(&a.last()).then_with(|| a.id().cmp(b.id())));
    out
}

/// The session's totals with its helpers' spend added, each message once. The same count as the opened trace.
fn with_helpers(main: &Summary, helpers: &[Arc<Summary>]) -> Arc<Summary> {
    let mut seen: std::collections::HashSet<u64> = main.paid.iter().copied().collect();
    let mut sum = main.clone();
    for m in helpers.iter().flat_map(|h| &h.helper_spend) {
        if seen.insert(m.id) {
            sum.charge(m);
        }
    }
    Arc::new(sum)
}

fn counts(s: &Summary) -> bool {
    if s.agent.is_empty() || s.agent == "Claude" {
        s.is_session()
    } else {
        s.first.is_some()
    }
}

fn parse_many(todo: Vec<(PathBuf, Kind, String)>) -> Vec<(String, String, Arc<Summary>)> {
    if todo.is_empty() {
        return vec![];
    }
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<(String, String, Arc<Summary>)>> = Mutex::new(Vec::with_capacity(todo.len()));
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8).min(todo.len());
    std::thread::scope(|sc| {
        for _ in 0..n {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((p, kind, sig)) = todo.get(i) else { break };
                let sum = match kind {
                    Kind::Claude => parse_file(p),
                    Kind::Codex => parse_codex(p),
                    Kind::Pi => parse_pi(p),
                };
                out.lock().unwrap().push((p.to_string_lossy().to_string(), sig.clone(), Arc::new(sum)));
            });
        }
    });
    out.into_inner().unwrap()
}

/// Parse one log right now, through the cache. Used when a single session is opened.
pub fn summary_of(path: &Path) -> Arc<Summary> {
    restore();
    let key = path.to_string_lossy().to_string();
    let sig = signature(path);
    if let Some((s, sum)) = cache().lock().unwrap().get(&key) {
        if *s == sig {
            return sum.clone();
        }
    }
    let sum = Arc::new(parse_file(path));
    cache().lock().unwrap().insert(key, (sig, sum.clone()));
    sum
}

// MARK: other agents

fn ts(v: &Value) -> Option<DateTime<Utc>> {
    v.get("timestamp").and_then(Value::as_str).and_then(|t| t.parse().ok())
}

fn lines_of(path: &Path, mut f: impl FnMut(&Value, &[u8])) {
    let Ok(file) = File::open(path) else { return };
    let mut rd = BufReader::with_capacity(1 << 20, file);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match rd.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if let Ok(v) = serde_json::from_slice::<Value>(&buf) {
            f(&v, &buf)
        }
    }
}

fn base(path: &Path, agent: &str) -> Summary {
    Summary {
        file: path.to_string_lossy().to_string(),
        agent: agent.into(),
        bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        ..Default::default()
    }
}

/// Codex rollout logs: a cumulative `token_count` record per turn, a `session_meta` line, a `turn_context` with the model.
pub fn parse_codex(path: &Path) -> Summary {
    let mut s = base(path, "Codex");
    let mut model = "gpt-5".to_string();
    let (mut inp, mut cached, mut out) = (0u64, 0u64, 0u64);
    lines_of(path, |o, _| {
        let Some(p) = o.get("payload") else { return };
        let t = ts(o);
        match o.get("type").and_then(Value::as_str) {
            Some("session_meta") => {
                if s.cwd.is_empty() {
                    s.cwd = p.get("cwd").and_then(Value::as_str).unwrap_or("").into();
                    s.session_id = p.get("id").and_then(Value::as_str).unwrap_or("").into()
                }
            }
            Some("turn_context") => {
                if let Some(m) = p.get("model").and_then(Value::as_str) {
                    model = m.into()
                }
            }
            _ => {}
        }
        if s.title.is_empty()
            && p.get("type").and_then(Value::as_str) == Some("message")
            && p.get("role").and_then(Value::as_str) == Some("user")
        {
            if let Some(tx) = p.pointer("/content/0/text").and_then(Value::as_str) {
                let tx = tx.trim();
                if !tx.starts_with('<') && !tx.starts_with('#') && !tx.is_empty() {
                    s.title = tx.replace('\n', " ").chars().take(100).collect()
                }
            }
        }
        if p.get("type").and_then(Value::as_str) == Some("token_count") {
            if let Some(t) = t {
                s.first = Some(s.first.map_or(t, |f| f.min(t)));
                s.last = Some(s.last.map_or(t, |f| f.max(t)));
            }
            if let Some(tot) = p.pointer("/info/total_token_usage") {
                let g = |k: &str| tot.get(k).and_then(Value::as_u64).unwrap_or(0);
                if g("input_tokens") >= inp {
                    inp = g("input_tokens");
                    cached = g("cached_input_tokens");
                    out = g("output_tokens");
                }
            }
        }
    });
    if s.session_id.is_empty() {
        s.session_id = path.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()
    }
    finish_basic(&mut s, &model, inp.saturating_sub(cached), out, cached, 0, None);
    s
}

/// Pi logs: one `message` line per turn; assistant turns carry usage and a USD cost Pi worked out itself.
pub fn parse_pi(path: &Path) -> Summary {
    let mut s = base(path, "Pi");
    let (mut i, mut o_, mut cr, mut cw, mut cost, mut model) = (0u64, 0u64, 0u64, 0u64, 0.0f64, String::from("pi"));
    s.session_id = path.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    lines_of(path, |v, _| {
        if v.get("type").and_then(Value::as_str) == Some("session") {
            if s.cwd.is_empty() {
                s.cwd = v.get("cwd").and_then(Value::as_str).unwrap_or("").into()
            }
            if let Some(id) = v.get("id").and_then(Value::as_str) {
                s.session_id = id.into()
            }
        }
        let Some(m) = v.get("message") else { return };
        if s.title.is_empty() && m.get("role").and_then(Value::as_str) == Some("user") {
            let tx = match m.get("content") {
                Some(Value::String(t)) => Some(t.clone()),
                Some(Value::Array(a)) => a
                    .iter()
                    .find(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                    .and_then(|b| b.get("text"))
                    .and_then(Value::as_str)
                    .map(String::from),
                _ => None,
            };
            if let Some(t) = tx.and_then(|t| clean_title(&t)) {
                s.title = t
            }
        }
        if m.get("role").and_then(Value::as_str) == Some("assistant") {
            if let (Some(u), Some(ms)) = (m.get("usage"), m.get("timestamp").and_then(Value::as_f64)) {
                if let Some(t) = DateTime::<Utc>::from_timestamp_millis(ms as i64) {
                    s.first = Some(s.first.map_or(t, |f| f.min(t)));
                    s.last = Some(s.last.map_or(t, |f| f.max(t)));
                }
                let g = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                i += g("input");
                o_ += g("output");
                cr += g("cacheRead");
                cw += g("cacheWrite");
                cost += u.pointer("/cost/total").and_then(Value::as_f64).unwrap_or(0.0);
                if let Some(mm) = m.get("model").and_then(Value::as_str) {
                    model = mm.into()
                }
            }
        }
    });
    finish_basic(&mut s, &model, i, o_, cr, cw, Some(cost));
    s
}

fn finish_basic(s: &mut Summary, model: &str, i: u64, o: u64, cr: u64, cw: u64, reported: Option<f64>) {
    s.input = i;
    s.output = o;
    s.cache_read = cr;
    s.cache_write = cw;
    s.cost = reported.unwrap_or_else(|| pricing::cost(model, i, o, cr, cw));
    if s.first.is_some() {
        s.models.insert(model.to_string(), s.cost);
        if let Some(l) = s.last {
            s.daily.insert(local_day(l), [s.cost, i as f64, o as f64, cr as f64, cw as f64]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn roots(dir: &Path) -> Roots {
        Roots { claude: Some(dir.join("claude")), codex: Some(dir.join("codex")), pi: Some(dir.join("pi")), opencode: None }
    }
    fn put(p: &Path, lines: &[String]) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let mut f = File::create(p).unwrap();
        for l in lines {
            writeln!(f, "{l}").unwrap()
        }
    }

    #[test]
    fn loads_and_assembles_three_agents() {
        let d = tempfile::tempdir().unwrap();
        let now = Utc::now().to_rfc3339();
        put(
            &d.path().join("claude/-p/A.jsonl"),
            &[
                format!(r#"{{"type":"user","sessionId":"A","cwd":"/x/app","timestamp":"{now}","message":{{"content":"hello world"}}}}"#),
                format!(
                    r#"{{"type":"assistant","timestamp":"{now}","message":{{"id":"m","model":"claude-sonnet-5","usage":{{"input_tokens":1000,"output_tokens":1000}},"content":[{{"type":"text","text":"hi"}}]}}}}"#
                ),
            ],
        );
        put(
            &d.path().join("claude/-p/agent-1.jsonl"),
            &[format!(
                r#"{{"type":"assistant","isSidechain":true,"sessionId":"A","timestamp":"{now}","message":{{"id":"s","model":"claude-sonnet-5","usage":{{"input_tokens":1000,"output_tokens":0}},"content":[]}}}}"#
            )],
        );
        put(
            &d.path().join("codex/2026/01/01/r.jsonl"),
            &[
                format!(r#"{{"timestamp":"{now}","type":"session_meta","payload":{{"id":"C1","cwd":"/x/web"}}}}"#),
                format!(
                    r#"{{"timestamp":"{now}","type":"response_item","payload":{{"type":"message","role":"user","content":[{{"text":"port it"}}]}}}}"#
                ),
                format!(
                    r#"{{"timestamp":"{now}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":2000,"cached_input_tokens":500,"output_tokens":300}}}}}}}}"#
                ),
            ],
        );
        put(&d.path().join("pi/s/p.jsonl"), &[
            r#"{"type":"session","id":"P1","cwd":"/x/pi"}"#.to_string(),
            r#"{"message":{"role":"user","content":"do pi thing"}}"#.to_string(),
            r#"{"message":{"role":"assistant","timestamp":1800000000000,"model":"m","usage":{"input":10,"output":5,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.5}}}}"#.to_string(),
        ]);
        std::env::set_var("GLEAN_DATA", d.path().join("data"));
        let sessions = load(&roots(d.path()), 3650);
        assert_eq!(sessions.len(), 3, "agent-1.jsonl folds into A");
        let a = sessions.iter().find(|s| s.agent() == "Claude").unwrap();
        assert_eq!(a.title(), "hello world");
        assert_eq!(a.project(), "app");
        let own = pricing::cost("claude-sonnet-5", 1000, 1000, 0, 0);
        let side = pricing::cost("claude-sonnet-5", 1000, 0, 0, 0);
        assert!((a.cost() - (own + side)).abs() < 1e-9);
        let c = sessions.iter().find(|s| s.agent() == "Codex").unwrap();
        assert_eq!((c.title().as_str(), c.project().as_str()), ("port it", "web"));
        assert_eq!((c.sum.input, c.sum.cache_read, c.sum.output), (1500, 500, 300));
        let p = sessions.iter().find(|s| s.agent() == "Pi").unwrap();
        assert_eq!(p.title(), "do pi thing");
        assert!((p.cost() - 0.5).abs() < 1e-9);
        // second load comes from the cache and gives the same answer
        assert_eq!(load(&roots(d.path()), 3650).len(), 3);
    }

    #[test]
    fn a_session_costs_the_same_in_the_list_and_when_opened() {
        let d = tempfile::tempdir().unwrap();
        let now = Utc::now().to_rfc3339();
        let said = |id: &str, side: bool| {
            format!(
                r#"{{"type":"assistant","isSidechain":{side},"sessionId":"b","timestamp":"{now}","message":{{"id":"{id}","model":"claude-sonnet-5","usage":{{"input_tokens":1000,"output_tokens":100}},"content":[]}}}}"#
            )
        };
        let main = d.path().join("claude/-p/b.jsonl");
        put(
            &main,
            &[
                format!(r#"{{"type":"user","sessionId":"b","cwd":"/x/app","timestamp":"{now}","message":{{"content":"go"}}}}"#),
                said("m1", false),
            ],
        );
        // One helper, one nested under a workflow; "m1" is a copy of the session's own message.
        put(&d.path().join("claude/-p/b/subagents/agent-1.jsonl"), &[said("m1", true), said("h1", true)]);
        put(&d.path().join("claude/-p/b/subagents/workflows/w/agent-2.jsonl"), &[said("h2", true)]);
        std::env::set_var("GLEAN_DATA", d.path().join("data"));
        let sessions = load(&roots(d.path()), 3650);
        assert_eq!(sessions.len(), 1);
        let each = pricing::cost("claude-sonnet-5", 1000, 100, 0, 0);
        assert!((sessions[0].cost() - 3.0 * each).abs() < 1e-9, "{}", sessions[0].cost());
        assert_eq!(sessions[0].sum.tokens(), 3300);
        let opened: f64 = super::super::detail::load(&main).models.iter().map(|m| m.cost).sum();
        assert!((opened - sessions[0].cost()).abs() < 1e-9, "{opened}");
    }

    #[test]
    fn old_logs_are_left_out() {
        let d = tempfile::tempdir().unwrap();
        put(
            &d.path().join("claude/-p/a.jsonl"),
            &[r#"{"type":"user","timestamp":"2026-01-01T00:00:00Z","message":{"content":"x"}}"#.to_string()],
        );
        assert_eq!(discover(&roots(d.path()), 0).len(), 0);
        assert_eq!(discover(&roots(d.path()), 5).len(), 1);
    }
}
