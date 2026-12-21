//! Agents running right now: process table, working or waiting state, session title and cost, git state of each folder.
//! Port of Core/{Processes,ProcTable}.swift, Agents/Agents.swift `AgentScanner` and Traces/Sessions.swift `SessionPeek`.
//! The process list comes from `sysinfo`, so it works on every platform; folders and state need the logs agents write.
use super::{clean, detail, index, memlog};
use crate::base::project::project_from;
use chrono::{DateTime, Utc};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Working,
    NeedsInput,
    Idle,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Claude,
    Codex,
    Gemini,
    Aider,
    Cursor,
    OpenCode,
    Pi,
    Goose,
    ZCode,
    Mcp,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Claude => "Claude Code",
            Kind::Codex => "Codex",
            Kind::Gemini => "Gemini CLI",
            Kind::Aider => "Aider",
            Kind::Cursor => "Cursor Agent",
            Kind::OpenCode => "OpenCode",
            Kind::Pi => "Pi",
            Kind::Goose => "Goose",
            Kind::ZCode => "ZCode",
            Kind::Mcp => "MCP server",
        }
    }
}

fn exe_re(name: &str) -> Regex {
    Regex::new(&format!("(^|/){}( |$)", regex::escape(name))).unwrap()
}

/// Which agent a command line belongs to. Port of `AgentScanner.classify`.
pub fn classify(command: &str) -> Option<Kind> {
    let c = command.to_lowercase();
    if c.contains("helper") || c.starts_with("ps ") || c.contains("afterward") || c.contains("glean") {
        return None;
    }
    static RES: OnceLock<HashMap<&'static str, Regex>> = OnceLock::new();
    let res = RES.get_or_init(|| {
        ["claude", "codex", "gemini", "aider", "opencode", "pi", "goose", "zcode"].iter().map(|n| (*n, exe_re(n))).collect()
    });
    let exe = |n: &str| res[n].is_match(&c);
    if c.contains("claude-code") || exe("claude") {
        // The desktop app's main binary is not an agent; the CLI bundled under claude-code is.
        if c.contains(".app/contents/macos/claude") && !c.contains("claude-code") {
            return None;
        }
        return Some(Kind::Claude);
    }
    if exe("codex") || c.contains("@openai/codex") {
        return Some(Kind::Codex);
    }
    if exe("gemini") || c.contains("gemini-cli") {
        return Some(Kind::Gemini);
    }
    if exe("aider") {
        return Some(Kind::Aider);
    }
    if c.contains("cursor-agent") {
        return Some(Kind::Cursor);
    }
    if exe("opencode") {
        return Some(Kind::OpenCode);
    }
    if exe("pi") || c.contains("pi-coding-agent") {
        return Some(Kind::Pi);
    }
    if exe("goose") {
        return Some(Kind::Goose);
    }
    if exe("zcode") || c.contains("zcode-cli") || c.contains("/.zcode/runtime") {
        return Some(Kind::ZCode);
    }
    if c.contains("mcp") && !c.contains(".app/") {
        return Some(Kind::Mcp);
    }
    None
}

/// "/Applications/Cursor.app/Contents/..." -> "Cursor"; plain binaries -> basename.
pub fn group_name(cmd: &str) -> String {
    if let Some(i) = cmd.find(".app/") {
        return cmd[..i].split('/').filter(|s| !s.is_empty()).next_back().unwrap_or("app").replace(" Helper", "");
    }
    let first = cmd.split(' ').next().unwrap_or(cmd);
    Path::new(first).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| first.to_string())
}

const DEV_NAMES: [&str; 18] = [
    "rust-analyzer",
    "rustc",
    "cargo",
    "node",
    "tsserver",
    "esbuild",
    "cursor",
    "code",
    "docker",
    "orbstack",
    "claude",
    "codex",
    "java",
    "gradle",
    "xcode",
    "sourcekit",
    "lldb",
    "python",
];

// MARK: process scan

#[derive(Debug, Clone)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub started: i64,
    pub rss: u64,
    pub cpu: f64,
    pub command: String,
    pub cwd: Option<String>,
}

fn sys() -> &'static Mutex<Option<System>> {
    static S: OnceLock<Mutex<Option<System>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

/// The whole process table. CPU is a percent of one core since the previous call (the first call waits a moment to have one).
pub fn process_table() -> Vec<Proc> {
    let kind = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_cwd(UpdateKind::OnlyIfNotSet)
        .with_cmd(UpdateKind::OnlyIfNotSet)
        .with_exe(UpdateKind::OnlyIfNotSet);
    let mut g = sys().lock().unwrap();
    let first = g.is_none();
    let s = g.get_or_insert_with(System::new);
    s.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    if first {
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL + Duration::from_millis(60));
        s.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    }
    s.processes()
        .values()
        .map(|p| {
            let mut command = p.cmd().iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ");
            if command.is_empty() {
                command = p.exe().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| p.name().to_string_lossy().to_string())
            }
            Proc {
                pid: p.pid().as_u32(),
                ppid: p.parent().map(Pid::as_u32).unwrap_or(0),
                started: p.start_time() as i64,
                rss: p.memory(),
                cpu: p.cpu_usage() as f64,
                command,
                cwd: p.cwd().map(|c| c.to_string_lossy().to_string()),
            }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct Git {
    pub branch: String,
    pub dirty: u32,
    pub ahead: u32,
    pub has_upstream: bool,
    pub summary: String,
    pub tone: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Agent {
    pub pid: u32,
    pub ppid: u32,
    pub kind: String,
    pub is_mcp: bool,
    pub elapsed: f64,
    pub cpu: f64,
    pub rss: u64,
    pub cwd: Option<String>,
    pub project: String,
    pub command: String,
    pub busy_children: bool,
    pub state: State,
    pub title: Option<String>,
    pub cost: Option<f64>,
    pub session_file: Option<String>,
    pub last_event: Option<DateTime<Utc>>,
    pub orphaned: bool,
    pub git: Option<Git>,
    pub memory: Vec<(i64, u64)>,
    /// What to call an MCP server. Empty for agents.
    pub name: String,
    /// What the agent is doing, read from the end of its session log. None when it writes no log Afterward reads.
    pub activity: Option<Activity>,
}

/// One step an agent took, in words.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Step {
    pub kind: &'static str,
    pub title: String,
    pub target: String,
    pub failed: bool,
}

/// What an agent is doing now and what it was asked, from the end of its log.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Activity {
    /// The step in progress or the last one taken, such as "Edit live.rs" or "Run the tests".
    pub doing: String,
    /// Its kind: shell, read, edit, search, web, agent, mcp, plan, ask, other; "reply" for text, "think" while thinking.
    pub kind: &'static str,
    pub target: String,
    /// The question it put to you, when it stopped on AskUserQuestion or a plan to approve.
    pub ask: Option<String>,
    /// The last request a person typed.
    pub prompt: Option<String>,
    /// The start of its last written reply.
    pub reply: Option<String>,
    /// Helper agents sent and not back yet.
    pub helpers: u32,
    /// Tool calls and failed ones since the last request.
    pub tools: u32,
    pub errors: u32,
    /// The last few steps, newest last.
    pub recent: Vec<Step>,
}

/// Agent processes, newest work first (MCP servers last). Port of `AgentScanner.scan`.
pub fn scan_agents(procs: &[Proc], me: u32, now_epoch: i64) -> Vec<Agent> {
    let mut table: HashMap<u32, (u32, f64)> = HashMap::new();
    let mut found: Vec<(&Proc, Kind)> = vec![];
    for p in procs.iter().filter(|p| p.pid != me) {
        table.insert(p.pid, (p.ppid, p.cpu));
        if let Some(k) = classify(&p.command) {
            found.push((p, k))
        }
    }
    let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, (ppid, _)) in &table {
        kids.entry(*ppid).or_default().push(*pid)
    }
    fn desc(p: u32, depth: u32, kids: &HashMap<u32, Vec<u32>>, table: &HashMap<u32, (u32, f64)>) -> f64 {
        if depth >= 6 {
            return 0.0;
        }
        kids.get(&p)
            .map(|v| v.iter().map(|c| table.get(c).map(|t| t.1).unwrap_or(0.0) + desc(*c, depth + 1, kids, table)).sum())
            .unwrap_or(0.0)
    }
    let mut out: Vec<Agent> = found
        .into_iter()
        .map(|(p, k)| Agent {
            pid: p.pid,
            ppid: p.ppid,
            kind: k.label().into(),
            is_mcp: k == Kind::Mcp,
            elapsed: (now_epoch - p.started).max(0) as f64,
            cpu: p.cpu,
            rss: p.rss,
            project: p.cwd.as_deref().map(project_from).unwrap_or_default(),
            cwd: p.cwd.clone(),
            command: short_command(&p.command),
            busy_children: desc(p.pid, 0, &kids, &table) >= 5.0,
            state: State::Unknown,
            title: None,
            cost: None,
            session_file: None,
            last_event: None,
            orphaned: k == Kind::Mcp && p.ppid == 1,
            git: None,
            memory: vec![],
            name: if k == Kind::Mcp { mcp_name(&p.command) } else { String::new() },
            activity: None,
        })
        .collect();
    out.sort_by(|a, b| (a.is_mcp as u8).cmp(&(b.is_mcp as u8)).then(b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal)));
    out
}

/// The word of a command line that names the server: `npx -y @scope/server-x` is "server-x".
pub fn mcp_name(command: &str) -> String {
    let words: Vec<&str> = command.split_whitespace().filter(|w| !w.starts_with('-')).collect();
    let named = |w: &&&str| {
        let w = w.to_lowercase();
        w.contains("mcp") || w.contains("modelcontextprotocol")
    };
    let word = words.iter().rev().find(named).or_else(|| words.first()).copied().unwrap_or(command);
    let plain = |w: &str| {
        let b = w.trim_end_matches('/').rsplit('/').next().unwrap_or(w);
        b.split('@').next().filter(|s| !s.is_empty()).unwrap_or(b).to_string()
    };
    let mut name = plain(word);
    // "node …/some-mcp/dist/index.js": the folder says more than the script.
    if ["index.js", "main.js", "cli.js", "server.js", "index.mjs"].contains(&name.as_str()) {
        if let Some(part) = word.split('/').rev().skip(1).find(|p| p.to_lowercase().contains("mcp")) {
            name = part.to_string()
        }
    }
    // "railway mcp": the subcommand alone names nothing.
    match words.first().map(|w| plain(w)) {
        Some(program) if name.eq_ignore_ascii_case("mcp") && program != name => format!("{program} mcp"),
        _ => name,
    }
}

fn short_command(c: &str) -> String {
    let one: String = c.chars().take(160).collect();
    one
}

// MARK: session peek (working, waiting on you, or done)

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tail {
    ToolPending,
    TextDone,
    Thinking,
    ToolResult,
    Prompt,
    Unknown,
}

pub fn project_dir(root: &Path, cwd: &str) -> PathBuf {
    root.join(cwd.replace(['/', '.'], "-"))
}

pub fn state_of(tail: Tail, age_secs: f64, busy: bool) -> State {
    if age_secs < 20.0 {
        return State::Working;
    }
    match tail {
        Tail::ToolPending => {
            if busy {
                State::Working
            } else {
                State::NeedsInput
            }
        }
        Tail::TextDone => State::Idle,
        Tail::Thinking | Tail::ToolResult | Tail::Prompt => {
            if busy {
                State::Working
            } else if age_secs > 180.0 {
                State::Idle
            } else {
                State::Working
            }
        }
        Tail::Unknown => {
            if busy {
                State::Working
            } else {
                State::Idle
            }
        }
    }
}

/// The last 192 KB of a session log: enough to tell what the agent did last.
fn tail_bytes(path: &Path) -> Vec<u8> {
    let Ok(mut f) = std::fs::File::open(path) else { return vec![] };
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    let window = 192 * 1024u64;
    if f.seek(SeekFrom::Start(size.saturating_sub(window))).is_err() {
        return vec![];
    }
    let mut data = Vec::new();
    if f.read_to_end(&mut data).is_err() {
        return vec![];
    }
    data
}

/// Reads the end of a session log to tell what the agent did last.
pub fn tail_of(path: &Path) -> Tail {
    tail_in(&tail_bytes(path))
}

/// How many steps `Activity::recent` keeps.
const RECENT: usize = 6;

/// What the agent is doing and was asked, from the end of its log. Helper lines (sidechains) are left out:
/// a helper's steps belong to the helper, and the agent waits on it as one step.
pub fn activity_in(data: &[u8], cwd: &str) -> Activity {
    let mut a = Activity::default();
    let mut steps: Vec<(String, Step)> = vec![];
    let mut helpers: HashSet<String> = HashSet::new();
    let mut last: Option<(&'static str, String, String)> = None;
    for raw in data.split(|b| *b == b'\n') {
        let Ok(o) = serde_json::from_slice::<Value>(raw) else { continue };
        let ty = o.get("type").and_then(Value::as_str).unwrap_or_default();
        if (ty != "assistant" && ty != "user") || o.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(msg) = o.get("message") else { continue };
        let content = msg.get("content");
        if ty == "user" {
            if o.get("isMeta").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(t) = content.and_then(Value::as_str) {
                if let Some(p) = clean::clean_prompt(t, 280) {
                    a.prompt = Some(p);
                    a.ask = None;
                    a.reply = None;
                    a.tools = 0;
                    a.errors = 0;
                    last = Some(("prompt", "Read your message".into(), String::new()));
                }
                continue;
            }
            for b in content.and_then(Value::as_array).into_iter().flatten() {
                match b.get("type").and_then(Value::as_str) {
                    Some("tool_result") => {
                        let id = b.get("tool_use_id").and_then(Value::as_str).unwrap_or_default();
                        helpers.remove(id);
                        a.ask = None;
                        if b.get("is_error").and_then(Value::as_bool) == Some(true) {
                            a.errors += 1;
                            if let Some((_, s)) = steps.iter_mut().rev().find(|(i, _)| i == id) {
                                s.failed = true
                            }
                        }
                    }
                    Some("text") => {
                        if let Some(p) = b.get("text").and_then(Value::as_str).and_then(|t| clean::clean_prompt(t, 280)) {
                            a.prompt = Some(p);
                            a.ask = None;
                            a.reply = None;
                            a.tools = 0;
                            a.errors = 0;
                            last = Some(("prompt", "Read your message".into(), String::new()));
                        }
                    }
                    _ => {}
                }
            }
            continue;
        }
        for b in content.and_then(Value::as_array).into_iter().flatten() {
            match b.get("type").and_then(Value::as_str) {
                Some("tool_use") => {
                    let name = b.get("name").and_then(Value::as_str).unwrap_or_default();
                    let id = b.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
                    let input = b.get("input").cloned().unwrap_or(Value::Null);
                    let act = detail::describe(name, &input, cwd);
                    a.tools += 1;
                    if act.kind == "agent" {
                        helpers.insert(id.clone());
                    }
                    a.ask = match name {
                        "AskUserQuestion" => input
                            .pointer("/questions/0/question")
                            .or_else(|| input.get("question"))
                            .and_then(Value::as_str)
                            .map(|q| clean::clip(q, 240)),
                        "ExitPlanMode" => Some("Approve the plan it wrote".into()),
                        _ => None,
                    };
                    let target = if act.target == act.title { String::new() } else { clean::clip(&act.target, 160) };
                    last = Some((act.kind, clean::clip(&act.title, 120), target.clone()));
                    steps.push((id, Step { kind: act.kind, title: clean::clip(&act.title, 120), target, failed: false }));
                    if steps.len() > RECENT * 4 {
                        steps.drain(..steps.len() - RECENT);
                    }
                }
                Some("text") => {
                    if let Some(t) = b.get("text").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) {
                        a.reply = Some(clean::clip(t, 240));
                        last = Some(("reply", "Wrote a reply".into(), String::new()));
                    }
                }
                Some("thinking") => last = Some(("think", "Thinking".into(), String::new())),
                _ => {}
            }
        }
    }
    let start = steps.len().saturating_sub(RECENT);
    a.recent = steps.drain(start..).map(|(_, s)| s).collect();
    a.helpers = helpers.len() as u32;
    let (kind, doing, target) = last.unwrap_or(("other", String::new(), String::new()));
    (a.kind, a.doing, a.target) = (kind, doing, target);
    a
}

pub fn tail_in(data: &[u8]) -> Tail {
    for raw in data.split(|b| *b == b'\n').rev() {
        let Ok(o) = serde_json::from_slice::<Value>(raw) else { continue };
        let Some(ty) = o.get("type").and_then(Value::as_str) else { continue };
        if ty != "assistant" && ty != "user" {
            continue;
        }
        let Some(msg) = o.get("message") else { continue };
        let kinds: HashSet<&str> = msg
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|b| b.get("type").and_then(Value::as_str))
            .collect();
        if ty == "assistant" {
            if kinds.contains("tool_use") {
                return Tail::ToolPending;
            }
            return if kinds.contains("text") { Tail::TextDone } else { Tail::Thinking };
        }
        return if kinds.contains("tool_result") { Tail::ToolResult } else { Tail::Prompt };
    }
    Tail::Unknown
}

type PeekCache = HashMap<String, (Instant, SystemTime, u64, String, f64)>;
fn peek_cache() -> &'static Mutex<PeekCache> {
    static C: OnceLock<Mutex<PeekCache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Title and cost of a live session. A live log grows every few seconds, so it is re-read at most every 30 seconds.
fn peek_summary(path: &Path, mtime: SystemTime, size: u64) -> (String, f64) {
    let key = path.to_string_lossy().to_string();
    if let Some((at, m, sz, t, c)) = peek_cache().lock().unwrap().get(&key) {
        if (*m == mtime && *sz == size) || at.elapsed().as_secs() < 30 {
            return (t.clone(), *c);
        }
    }
    let s = index::summary_of(path);
    let r = (s.title.clone(), s.cost);
    peek_cache().lock().unwrap().insert(key, (Instant::now(), mtime, size, r.0.clone(), r.1));
    r
}

/// Fills state, title and cost on Claude agents. Agents sharing a folder are paired with that folder's session files,
/// youngest process to newest file. That is a heuristic, not a guarantee.
pub fn assign(agents: &mut [Agent], projects_root: &Path) {
    let mut by_cwd: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, a) in agents.iter().enumerate() {
        if a.kind == "Claude Code" {
            if let Some(c) = &a.cwd {
                by_cwd.entry(c.clone()).or_default().push(i)
            }
        }
    }
    for (cwd, mut idxs) in by_cwd {
        let dir = project_dir(projects_root, &cwd);
        let mut files: Vec<(PathBuf, SystemTime, SystemTime, u64)> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) != Some("jsonl") {
                    return None;
                }
                let m = e.metadata().ok()?;
                let modified = m.modified().ok()?;
                Some((p, m.created().unwrap_or(modified), modified, m.len()))
            })
            .collect();
        files.sort_by(|a, b| b.1.cmp(&a.1));
        idxs.sort_by(|a, b| agents[*a].elapsed.partial_cmp(&agents[*b].elapsed).unwrap_or(std::cmp::Ordering::Equal));
        for (n, i) in idxs.into_iter().enumerate() {
            let Some((path, _, mtime, size)) = files.get(n) else { continue };
            let (title, cost) = peek_summary(path, *mtime, *size);
            let age = SystemTime::now().duration_since(*mtime).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            let a = &mut agents[i];
            a.session_file = Some(path.to_string_lossy().to_string());
            a.last_event = Some((*mtime).into());
            a.title = (!title.is_empty()).then_some(title);
            a.cost = Some(cost);
            let data = tail_bytes(path);
            a.state = state_of(tail_in(&data), age, a.busy_children || a.cpu > 3.0);
            a.activity = Some(activity_in(&data, &cwd));
        }
    }
    let keep: HashSet<String> = agents.iter().filter_map(|a| a.session_file.clone()).collect();
    peek_cache().lock().unwrap().retain(|k, v| keep.contains(k) || v.0.elapsed().as_secs() < 600);
}

/// The same for OpenCode, from its database. Only a session written to since the process started can be that process's.
pub fn assign_opencode(agents: &mut [Agent], db: &Path) {
    let mut by_cwd: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, a) in agents.iter().enumerate() {
        if a.kind == "OpenCode" {
            if let Some(c) = &a.cwd {
                by_cwd.entry(c.clone()).or_default().push(i)
            }
        }
    }
    for (cwd, mut idxs) in by_cwd {
        idxs.sort_by(|a, b| agents[*a].elapsed.partial_cmp(&agents[*b].elapsed).unwrap_or(std::cmp::Ordering::Equal));
        let oldest = idxs.last().map_or(0.0, |i| agents[*i].elapsed);
        let open = super::opencode::open_in(db, &cwd, Utc::now() - chrono::Duration::seconds(oldest as i64 + 5));
        for (i, s) in idxs.into_iter().zip(open) {
            let a = &mut agents[i];
            let age = (Utc::now() - s.last).num_milliseconds().max(0) as f64 / 1000.0;
            a.state = state_of(s.tail, age, a.busy_children || a.cpu > 3.0);
            a.session_file = Some(s.file);
            a.last_event = Some(s.last);
            a.title = (!s.title.is_empty()).then_some(s.title);
            a.cost = Some(s.cost);
        }
    }
}

// MARK: git state of a folder

fn run_git(cwd: &str, args: &[&str], limit: Duration) -> Option<String> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                if !st.success() {
                    return None;
                }
                let mut s = String::new();
                child.stdout.take()?.read_to_string(&mut s).ok()?;
                return Some(s);
            }
            Ok(None) => {
                if start.elapsed() > limit {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(15))
            }
            Err(_) => return None,
        }
    }
}

pub fn git_summary(dirty: u32, ahead: u32, has_upstream: bool) -> (String, String) {
    if dirty > 0 {
        (format!("{dirty} uncommitted"), "amber".into())
    } else if ahead > 0 {
        (format!("{ahead} unpushed"), "amber".into())
    } else if !has_upstream {
        ("No upstream branch".into(), "gray".into())
    } else {
        ("Clean and pushed".into(), "green".into())
    }
}

/// Each folder's git state and when it was read.
type GitCache = HashMap<String, (Instant, Option<Git>)>;

fn git_cache() -> &'static Mutex<GitCache> {
    static C: OnceLock<Mutex<GitCache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn git_state(cwd: &str) -> Option<Git> {
    if let Some((at, g)) = git_cache().lock().unwrap().get(cwd) {
        if at.elapsed().as_secs() < 20 {
            return g.clone();
        }
    }
    let t = Duration::from_secs(3);
    let g = (|| {
        let branch = run_git(cwd, &["symbolic-ref", "--short", "-q", "HEAD"], t)
            .or_else(|| run_git(cwd, &["rev-parse", "--short", "HEAD"], t).map(|s| format!("detached {}", s.trim())))?
            .trim()
            .to_string();
        let dirty = run_git(cwd, &["status", "--porcelain"], t).map(|s| s.lines().count() as u32).unwrap_or(0);
        let up = run_git(cwd, &["rev-list", "--count", "@{u}..HEAD"], t);
        let (ahead, has_upstream) = match up {
            Some(s) => (s.trim().parse().unwrap_or(0), true),
            None => (0, false),
        };
        let (summary, tone) = git_summary(dirty, ahead, has_upstream);
        Some(Git { branch, dirty, ahead, has_upstream, summary, tone })
    })();
    git_cache().lock().unwrap().insert(cwd.to_string(), (Instant::now(), g.clone()));
    g
}

/// Git state for several folders at once.
pub fn attach_git(agents: &mut [Agent]) {
    let mut dirs: Vec<String> = agents.iter().filter(|a| !a.is_mcp).filter_map(|a| a.cwd.clone()).collect();
    dirs.sort();
    dirs.dedup();
    dirs.truncate(12);
    let results: Mutex<HashMap<String, Option<Git>>> = Mutex::new(HashMap::new());
    std::thread::scope(|sc| {
        for d in &dirs {
            let r = &results;
            sc.spawn(move || {
                let g = git_state(d);
                r.lock().unwrap().insert(d.clone(), g);
            });
        }
    });
    let r = results.into_inner().unwrap();
    for a in agents.iter_mut() {
        if let Some(c) = &a.cwd {
            a.git = r.get(c).cloned().flatten()
        }
    }
}

// MARK: the Live page

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub name: String,
    pub processes: usize,
    pub rss: u64,
    pub cpu: f64,
    pub dev: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Machine {
    pub memory_total: u64,
    pub memory_used: u64,
    pub swap_used: u64,
}

/// Groups processes by app and keeps the ones developers care about, biggest first.
pub fn groups(procs: &[Proc]) -> Vec<Group> {
    let mut map: HashMap<String, Group> = HashMap::new();
    for p in procs {
        let name = group_name(&p.command);
        let lower = name.to_lowercase();
        let g = map.entry(name.clone()).or_insert_with(|| Group {
            name,
            processes: 0,
            rss: 0,
            cpu: 0.0,
            dev: DEV_NAMES.iter().any(|d| lower.contains(d)),
        });
        g.processes += 1;
        g.rss += p.rss;
        g.cpu += p.cpu;
    }
    let mut v: Vec<Group> = map.into_values().filter(|g| g.dev).collect();
    v.sort_by(|a, b| b.rss.cmp(&a.rss));
    v.truncate(10);
    v
}

/// Who is running and in what state: the cheap part of the live view, for the watcher.
pub fn agents(procs: &[Proc]) -> Vec<Agent> {
    let mut agents = scan_agents(procs, std::process::id(), Utc::now().timestamp());
    if let Some(root) = dirs::home_dir().map(|h| h.join(".claude/projects")) {
        assign(&mut agents, &root)
    }
    if let Some(db) = super::opencode::db_path() {
        assign_opencode(&mut agents, &db)
    }
    agents
}

pub fn live(record: bool) -> Value {
    let procs = process_table();
    let mut agents = agents(&procs);
    attach_git(&mut agents);
    let now = Utc::now().timestamp();
    let mut m = System::new();
    m.refresh_memory();
    let log = memlog::log_path();
    if record {
        let samples: Vec<memlog::Sample> = agents
            .iter()
            .filter_map(|a| a.session_file.as_ref().map(|f| memlog::Sample { t: now, pid: a.pid, file: f.clone(), rss: a.rss }))
            .collect();
        let _ = memlog::record(&log, &samples, false);
    }
    let stored = memlog::read(&log);
    for a in agents.iter_mut() {
        if let Some(f) = &a.session_file {
            a.memory = memlog::recent(&stored, f, 40)
        }
    }
    let working = agents.iter().filter(|a| !a.is_mcp && a.state == State::Working).count();
    let needs = agents.iter().filter(|a| !a.is_mcp && a.state == State::NeedsInput).count();
    serde_json::json!({
        "agents": agents.iter().filter(|a| !a.is_mcp).collect::<Vec<_>>(),
        "mcp": agents.iter().filter(|a| a.is_mcp).collect::<Vec<_>>(),
        "groups": groups(&procs),
        "machine": Machine { memory_total: m.total_memory(), memory_used: m.used_memory(), swap_used: m.used_swap() },
        "working": working, "needs_input": needs,
        "at": Utc::now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_mcp_server_is_named_by_the_word_that_says_so() {
        assert_eq!(mcp_name("npx -y @modelcontextprotocol/server-github"), "server-github");
        assert_eq!(mcp_name("node /a/b/node_modules/.bin/playwright-mcp --headless"), "playwright-mcp");
        assert_eq!(mcp_name("/usr/local/bin/uvx mcp-server-postgres@1.2.0"), "mcp-server-postgres");
        assert_eq!(mcp_name("python3 serve.py"), "python3");
        assert_eq!(mcp_name("railway mcp"), "railway mcp");
        assert_eq!(mcp_name("/opt/bin/arc mcp serve"), "arc mcp");
        assert_eq!(mcp_name("node /w/some-mcp/dist/index.js"), "some-mcp");
    }

    #[test]
    fn classifies_agents_and_ignores_helpers() {
        assert_eq!(classify("/Users/x/.local/bin/claude --resume abc"), Some(Kind::Claude));
        assert_eq!(classify("node /usr/lib/node_modules/@anthropic-ai/claude-code/cli.js"), Some(Kind::Claude));
        assert_eq!(classify("/Applications/Claude.app/Contents/MacOS/Claude"), None);
        assert_eq!(classify("/Applications/Claude.app/Contents/Frameworks/Claude Helper (Renderer)"), None);
        assert_eq!(classify("codex exec"), Some(Kind::Codex));
        assert_eq!(classify("/usr/bin/pi"), Some(Kind::Pi));
        assert_eq!(classify("/usr/bin/pip install x"), None, "pi must match as a whole word");
        assert_eq!(classify("npx mcp-server-postgres"), Some(Kind::Mcp));
        assert_eq!(classify("/Applications/Glean.app/Contents/MacOS/afterward-app"), None);
        assert_eq!(classify("ps aux"), None);
    }

    #[test]
    fn group_names() {
        assert_eq!(group_name("/Applications/Cursor.app/Contents/Frameworks/Cursor Helper (GPU).app/Contents/MacOS/x"), "Cursor");
        assert_eq!(group_name("/Applications/Docker Helper.app/Contents/MacOS/x"), "Docker");
        assert_eq!(group_name("/Applications/Cursor.app/Contents/MacOS/Cursor"), "Cursor");
        assert_eq!(group_name("/usr/bin/python3 script.py"), "python3");
    }

    fn proc(pid: u32, ppid: u32, cpu: f64, cmd: &str) -> Proc {
        Proc { pid, ppid, started: 1000, rss: 100 << 20, cpu, command: cmd.into(), cwd: Some("/w/app".into()) }
    }

    #[test]
    fn scan_marks_busy_parents_and_orphans() {
        let procs = vec![
            proc(10, 1, 0.5, "claude"),
            proc(11, 10, 0.0, "zsh"),
            proc(12, 11, 90.0, "cargo build"),
            proc(20, 1, 0.1, "npx mcp-server-x"),
            proc(30, 99, 5.0, "claude"),
            proc(99, 1, 0.0, "launchd"),
        ];
        let a = scan_agents(&procs, 0, 1100);
        let claude10 = a.iter().find(|x| x.pid == 10).unwrap();
        assert!(claude10.busy_children, "a build under the agent means it is working");
        assert!(!a.iter().find(|x| x.pid == 30).unwrap().busy_children);
        let mcp = a.iter().find(|x| x.pid == 20).unwrap();
        assert!(mcp.is_mcp && mcp.orphaned);
        assert_eq!(claude10.elapsed, 100.0);
        assert_eq!(claude10.project, "app");
        assert!(a.last().unwrap().is_mcp, "MCP servers sort last");
        assert_eq!(a[0].pid, 30, "busiest agent first");
    }

    #[test]
    fn state_machine() {
        assert_eq!(state_of(Tail::TextDone, 5.0, false), State::Working, "log touched in the last 20 s");
        assert_eq!(state_of(Tail::ToolPending, 60.0, false), State::NeedsInput);
        assert_eq!(state_of(Tail::ToolPending, 60.0, true), State::Working);
        assert_eq!(state_of(Tail::TextDone, 60.0, true), State::Idle);
        assert_eq!(state_of(Tail::ToolResult, 100.0, false), State::Working);
        assert_eq!(state_of(Tail::ToolResult, 400.0, false), State::Idle);
        assert_eq!(state_of(Tail::Unknown, 400.0, true), State::Working);
    }

    #[test]
    fn tail_reads_the_last_meaningful_line() {
        let a = br#"{"type":"user","message":{"content":"hi"}}
{"type":"assistant","message":{"content":[{"type":"text","text":"x"},{"type":"tool_use","id":"1","name":"Bash","input":{}}]}}
{"type":"summary"}
"#;
        assert_eq!(tail_in(a), Tail::ToolPending);
        let b = br#"{"type":"assistant","message":{"content":[{"type":"text","text":"done"}]}}
"#;
        assert_eq!(tail_in(b), Tail::TextDone);
        let c = br#"{"type":"assistant","message":{"content":[{"type":"thinking"}]}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"1"}]}}
"#;
        assert_eq!(tail_in(c), Tail::ToolResult);
        assert_eq!(tail_in(b"garbage\n{\"type\":\"x\"}\n"), Tail::Unknown);
        assert_eq!(tail_in(b""), Tail::Unknown);
    }

    #[test]
    fn activity_reads_the_request_the_step_and_the_question() {
        let lines = [
            r#"{"type":"user","message":{"content":"Add retry with backoff to the webhook"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/w/src/hook.rs"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"x"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"cargo test","description":"Run the tests"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t2","is_error":true,"content":"failed"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t3","name":"Task","input":{"description":"Look for callers"}}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"tool_use","id":"s1","name":"Grep","input":{"pattern":"retry"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t4","name":"AskUserQuestion","input":{"questions":[{"question":"Keep the old handler?"}]}}]}}"#,
        ]
        .join("\n");
        let a = activity_in(lines.as_bytes(), "/w");
        assert_eq!(a.prompt.as_deref(), Some("Add retry with backoff to the webhook"));
        assert_eq!((a.kind, a.doing.as_str()), ("ask", "Ask you a question"));
        assert_eq!(a.ask.as_deref(), Some("Keep the old handler?"));
        assert_eq!((a.tools, a.errors, a.helpers), (4, 1, 1));
        assert_eq!(a.recent.iter().map(|s| s.kind).collect::<Vec<_>>(), ["read", "shell", "agent", "ask"]);
        assert!(a.recent[1].failed && a.recent[1].target == "cargo test");
    }

    #[test]
    fn activity_starts_over_at_a_new_request() {
        let lines = [
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"x"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Done, the list is empty."}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"text","text":"Now write the release notes"}]}}"#,
        ]
        .join("\n");
        let a = activity_in(lines.as_bytes(), "/w");
        assert_eq!((a.tools, a.errors, a.ask.clone(), a.reply.clone()), (0, 0, None, None));
        assert_eq!(a.prompt.as_deref(), Some("Now write the release notes"));
        assert_eq!(a.kind, "prompt");
        assert_eq!(a.recent.len(), 1);
    }

    #[test]
    fn project_dir_encodes_slashes_and_dots() {
        assert_eq!(project_dir(Path::new("/r"), "/Users/a.b/c"), PathBuf::from("/r/-Users-a-b-c"));
    }

    #[test]
    fn assigns_state_title_and_cost_from_the_folder_logs() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("-w-app");
        std::fs::create_dir_all(&dir).unwrap();
        let log = r#"{"type":"user","sessionId":"s","cwd":"/w/app","timestamp":"2026-01-01T00:00:00Z","message":{"content":"build the thing"}}
{"type":"assistant","timestamp":"2026-01-01T00:00:05Z","message":{"id":"m","model":"claude-sonnet-5","usage":{"input_tokens":10,"output_tokens":10},"content":[{"type":"tool_use","id":"t","name":"Bash","input":{"command":"ls"}}]}}
"#;
        std::fs::write(dir.join("s.jsonl"), log).unwrap();
        let _data = crate::base::paths::own_data_dir(d.path().join("data"));
        let mut agents = scan_agents(&[proc(10, 1, 0.0, "claude")], 0, 1100);
        // make the log look old so state comes from the tail, not from "touched a moment ago"
        let old = SystemTime::now() - Duration::from_secs(600);
        let f = std::fs::File::options().write(true).open(dir.join("s.jsonl")).unwrap();
        f.set_modified(old).unwrap();
        assign(&mut agents, d.path());
        assert_eq!(agents[0].title.as_deref(), Some("build the thing"));
        assert_eq!(agents[0].state, State::NeedsInput);
        assert!(agents[0].cost.unwrap() > 0.0);
        assert!(agents[0].session_file.as_deref().unwrap().ends_with("s.jsonl"));
    }

    #[test]
    fn git_summary_wording() {
        assert_eq!(git_summary(2, 0, true).0, "2 uncommitted");
        assert_eq!(git_summary(0, 3, true).0, "3 unpushed");
        assert_eq!(git_summary(0, 0, false).0, "No upstream branch");
        assert_eq!(git_summary(0, 0, true).1, "green");
    }

    #[test]
    fn git_state_of_a_temp_repo() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().to_str().unwrap();
        let ok = |args: &[&str]| Command::new("git").arg("-C").arg(p).args(args).output().map(|o| o.status.success()).unwrap_or(false);
        if !ok(&["init", "-q"]) {
            return;
        } // no git installed: nothing to check
        std::fs::write(d.path().join("a.txt"), "x").unwrap();
        let g = git_state(p).expect("repo");
        assert_eq!(g.dirty, 1);
        assert!(!g.has_upstream);
        assert!(git_state("/definitely/not/a/repo").is_none());
    }

    #[test]
    fn groups_keep_dev_tools_only() {
        let procs = vec![proc(1, 0, 1.0, "/usr/bin/node a.js"), proc(2, 0, 2.0, "/usr/bin/node b.js"), proc(3, 0, 1.0, "/usr/bin/Safari")];
        let g = groups(&procs);
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].name.as_str(), g[0].processes), ("node", 2));
    }
}
