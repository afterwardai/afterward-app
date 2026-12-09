//! One session in full: every turn and every tool call, read from the log when it is opened.
//! Port of Traces/TraceDetail.swift `TraceDetailLoader`, with per-prompt token use added.
use super::clean::{clean_prompt, clip, clip_head, clip_tail, short_path};
use crate::base::command::command_key;
use crate::base::pricing;
use chrono::{DateTime, Utc};
use regex::bytes::Regex;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Debug, Clone, Serialize, Default)]
pub struct Span {
    pub id: u32,
    pub turn: usize,
    pub name: String,
    pub title: String,
    pub input: String,
    pub output: String,
    pub at: DateTime<Utc>,
    pub ms: f64,
    pub offset: f64,
    pub failed: bool,
    pub denied: bool,
    /// What sort of action: shell, read, search, edit, web, agent, mcp, plan, ask or other.
    pub kind: &'static str,
    /// What it acted on, in one line: the command, path, pattern or address.
    pub target: String,
    /// Groups the same action across a session ("cargo test", "Read").
    pub key: String,
    /// What the agent said just before doing it. Empty when it said nothing new.
    pub say: String,
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Turn {
    pub id: usize,
    pub at: DateTime<Utc>,
    pub prompt: String,
    pub reply: String,
    pub seconds: f64,
    pub offset: f64,
    pub cost: f64,
    pub replies: u32,
    pub out_tokens: u64,
    pub in_tokens: u64,
    pub peak_context: u64,
    /// Largest memory an agent process held while this prompt ran, when the live sampler saw it.
    pub rss_peak: Option<u64>,
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct FileEdit {
    pub path: String,
    pub edits: u32,
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ModelCost {
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cost: f64,
}

/// One trip to the model: what went in, what came out, how long it took.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Request {
    pub turn: usize,
    /// When the agent had what it needed to ask, and when the last of the answer arrived.
    pub from: DateTime<Utc>,
    pub at: DateTime<Utc>,
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cost: f64,
    pub cost_input: f64,
    pub cost_output: f64,
    pub cost_read: f64,
    pub cost_write: f64,
    /// What the cached part would have cost on top at the full input price.
    pub saved: f64,
    pub tools: u32,
    /// Which helper made it; `None` is the agent you were talking to.
    pub helper: Option<usize>,
}

/// One tool call a helper made. The whole record stays in the helper's own log.
#[derive(Debug, Clone, Serialize, Default)]
pub struct HelperStep {
    pub at: DateTime<Utc>,
    pub ms: f64,
    pub kind: &'static str,
    pub name: String,
    pub title: String,
    pub target: String,
    pub failed: bool,
    pub denied: bool,
}

/// An agent the session sent off to do part of the work, read from its own log.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Helper {
    pub turn: usize,
    /// The call that started it, when the log says which one.
    pub span: Option<u32>,
    pub label: String,
    pub role: String,
    pub model: String,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub requests: u32,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cost: f64,
    pub steps: Vec<HelperStep>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Detail {
    pub turns: Vec<Turn>,
    pub files: Vec<FileEdit>,
    pub models: Vec<ModelCost>,
    pub seconds: f64,
    pub cost: f64,
    pub tool_calls: usize,
    pub failed: usize,
    pub model_calls: u32,
    pub requests: Vec<Request>,
    /// When the conversation was summarized to make room.
    pub compactions: Vec<DateTime<Utc>>,
    pub helpers: Vec<Helper>,
}

struct Rx {
    wanted: Regex,
    blob: Regex,
}
fn rx() -> &'static Rx {
    static R: OnceLock<Rx> = OnceLock::new();
    R.get_or_init(|| Rx {
        wanted: Regex::new(r#""type":\s*"(?:assistant|user)""#).unwrap(),
        blob: Regex::new(r#""type":\s*"api-request-blob""#).unwrap(),
    })
}

fn text_of(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a.iter().filter_map(|b| b.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// A step in words a person would use, and what it acted on.
pub(super) struct Act {
    pub kind: &'static str,
    pub title: String,
    pub target: String,
    pub key: String,
}

/// A command as one reads it in a list: without the trip to its folder, and with short paths.
/// The full command stays in the step's input.
fn bare_command(c: &str, cwd: &str) -> String {
    static TREE: OnceLock<regex::Regex> = OnceLock::new();
    static HOME: OnceLock<regex::Regex> = OnceLock::new();
    let tree = TREE.get_or_init(|| regex::Regex::new(r#"[^\s"'=;]*/\.claude/worktrees/[^/\s"';&|]+(/|\b)"#).unwrap());
    let home = HOME.get_or_init(|| regex::Regex::new(r#"/(?:Users|home)/[^/\s"';&|]+"#).unwrap());
    let mut rest = c.trim();
    while let Some(after) = rest.strip_prefix("cd ") {
        let Some(at) = after.find(['&', ';', '\n']) else { break };
        let next = after[at..].trim_start_matches(['&', ';', '\n', ' ']);
        if next.is_empty() {
            break;
        }
        rest = next;
    }
    let mut out = rest.to_string();
    if cwd.len() > 1 {
        out = out.replace(&format!("{cwd}/"), "");
    }
    let out = tree.replace_all(&out, |m: &regex::Captures| if &m[1] == "/" { "" } else { "." });
    home.replace_all(&out, "~").into_owned()
}

pub(super) fn describe(name: &str, input: &Value, cwd: &str) -> Act {
    let text = |k: &str| input.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let act =
        |kind: &'static str, title: String, target: &str, key: &str| Act { kind, title, target: target.to_string(), key: key.to_string() };
    let file = text("file_path").or_else(|| text("notebook_path")).map(|p| short_path(p, cwd));
    let base = file.as_deref().and_then(|p| Path::new(p).file_name()).map(|n| n.to_string_lossy().to_string());
    if name.eq_ignore_ascii_case("bash") {
        let c = text("command").unwrap_or_default();
        let key = command_key(c);
        // The agent usually says what a command is for; the command itself is the target.
        let title = text("description").map(String::from).unwrap_or_else(|| key.clone());
        return act("shell", title, &bare_command(c, cwd), &key);
    }
    match (name, base) {
        ("Read", Some(b)) => act("read", format!("Read {b}"), file.as_deref().unwrap_or(""), "Reading files"),
        ("Edit" | "MultiEdit" | "NotebookEdit", Some(b)) => {
            act("edit", format!("{name} {b}"), file.as_deref().unwrap_or(""), "Editing files")
        }
        ("Write", Some(b)) => act("edit", format!("Write {b}"), file.as_deref().unwrap_or(""), "Editing files"),
        ("Grep", _) => {
            let p = text("pattern").unwrap_or_default();
            act("search", format!("Search for “{}”", clip(p, 60)), text("path").unwrap_or(p), "Searching")
        }
        ("Glob", _) => {
            let p = text("pattern").unwrap_or_default();
            act("search", format!("Find files {}", clip(p, 60)), p, "Searching")
        }
        ("WebFetch", _) => {
            let u = text("url").unwrap_or_default();
            let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
            act("web", format!("Fetch {host}"), u, "Web")
        }
        ("WebSearch", _) => {
            let q = text("query").unwrap_or_default();
            act("web", format!("Search the web for “{}”", clip(q, 60)), q, "Web")
        }
        ("Task" | "Agent", _) => act(
            "agent",
            text("description").unwrap_or("Sent a helper agent").to_string(),
            text("subagent_type").unwrap_or(""),
            "Helper agents",
        ),
        ("Skill", _) => {
            let s = text("skill").unwrap_or_default();
            act("other", format!("Use the {s} skill"), s, "Skills")
        }
        ("TodoWrite" | "TaskCreate" | "TaskUpdate", _) => act("plan", "Update the plan".into(), "", "Planning"),
        ("AskUserQuestion", _) => act("ask", "Ask you a question".into(), "", "Questions"),
        _ if name.starts_with("mcp__") => {
            let mut parts = name.split("__").skip(1);
            let server = parts.next().unwrap_or_default();
            let tool = parts.collect::<Vec<_>>().join(" ").replace('_', " ");
            if tool.contains("update plan") {
                return act("plan", "Update the plan".into(), "", "Planning");
            }
            // A long id is not a name anyone knows.
            let server = if server.len() > 30 { "connector" } else { server };
            act("mcp", format!("{server}: {tool}"), "", &format!("{server} tools"))
        }
        _ => act("other", name.to_string(), file.as_deref().unwrap_or(""), name),
    }
}

/// One log as it was read, before prices and totals.
#[derive(Default)]
struct Log {
    d: Detail,
    files: HashMap<String, FileEdit>,
    /// Tool call id to the turn and span number it became.
    calls: HashMap<String, (usize, u32)>,
}

/// Reads one log. A helper's log is all "sidechain" lines. `seen` holds the ids already counted from other logs,
/// because a forked helper starts with a copy of the conversation it came from.
fn read(path: &Path, helper: bool, seen: &mut HashSet<String>) -> Log {
    let mut d = Detail::default();
    let mut calls: HashMap<String, (usize, u32)> = HashMap::new();
    let Ok(f) = File::open(path) else { return Log::default() };
    let mut rd = BufReader::with_capacity(1 << 20, f);
    let mut buf = Vec::with_capacity(1 << 16);
    let r = rx();
    let mut pending: HashMap<String, (usize, usize)> = HashMap::new();
    // A reply is written as several lines with one id.
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut files: HashMap<String, FileEdit> = HashMap::new();
    let (mut span_id, mut active, mut last_event) = (0u32, 0.0f64, None::<DateTime<Utc>>);
    let mut cwd = String::new();
    let mut say: Option<String> = None;

    macro_rules! tick {
        ($ts:expr) => {{
            if let Some(le) = last_event {
                active += (($ts - le).num_milliseconds() as f64 / 1000.0).clamp(0.0, 300.0)
            }
            last_event = Some($ts);
        }};
    }

    loop {
        buf.clear();
        match rd.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if !r.wanted.is_match(&buf) || r.blob.is_match(&buf) {
            continue;
        }
        let Ok(o) = serde_json::from_slice::<Value>(&buf) else { continue };
        if !helper && o.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(ts) = o.get("timestamp").and_then(Value::as_str).and_then(|t| t.parse::<DateTime<Utc>>().ok()) else { continue };
        let Some(m) = o.get("message") else { continue };
        if cwd.is_empty() {
            if let Some(c) = o.get("cwd").and_then(Value::as_str) {
                cwd = c.to_string()
            }
        }
        if o.get("type").and_then(Value::as_str) == Some("assistant") {
            if d.turns.is_empty() {
                d.turns.push(Turn { id: 0, at: ts, prompt: "Session start".into(), ..Default::default() })
            }
            let before = last_event.unwrap_or(ts);
            tick!(ts);
            let t = d.turns.len() - 1;
            let mut request = None;
            if let (Some(id), Some(u), Some(model)) =
                (m.get("id").and_then(Value::as_str), m.get("usage"), m.get("model").and_then(Value::as_str))
            {
                if model != "<synthetic>" && !seen.contains(id) {
                    let g = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    let out = g("output_tokens");
                    let at = *by_id.entry(id.to_string()).or_insert_with(|| {
                        let (input, cache_read, cache_write) =
                            (g("input_tokens"), g("cache_read_input_tokens"), g("cache_creation_input_tokens"));
                        d.turns[t].replies += 1;
                        d.turns[t].peak_context = d.turns[t].peak_context.max(input + cache_read + cache_write);
                        d.requests.push(Request {
                            turn: t,
                            from: before,
                            at: ts,
                            model: model.to_string(),
                            input,
                            cache_read,
                            cache_write,
                            ..Default::default()
                        });
                        d.requests.len() - 1
                    });
                    let q = &mut d.requests[at];
                    q.output = q.output.max(out);
                    q.at = q.at.max(ts);
                    request = Some(at);
                }
            }
            for b in m.get("content").and_then(Value::as_array).into_iter().flatten() {
                match b.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(tx) = b.get("text").and_then(Value::as_str) {
                            if !tx.trim().is_empty() {
                                d.turns[t].reply = clip_head(tx, 6000);
                                say = Some(clip_head(tx.trim(), 600))
                            }
                        }
                    }
                    Some("tool_use") => {
                        let (Some(id), Some(name)) = (b.get("id").and_then(Value::as_str), b.get("name").and_then(Value::as_str)) else {
                            continue;
                        };
                        if seen.contains(id) {
                            continue;
                        }
                        let empty = Value::Object(Default::default());
                        let input = b.get("input").unwrap_or(&empty);
                        let mut body = String::new();
                        let a = describe(name, input, &cwd);
                        if name.eq_ignore_ascii_case("bash") {
                            body = input.get("command").and_then(Value::as_str).unwrap_or_default().to_string();
                        } else if let Some(p) = input.get("file_path").and_then(Value::as_str) {
                            let short = short_path(p, &cwd);
                            body = short.clone();
                            if ["Edit", "Write", "MultiEdit", "NotebookEdit"].contains(&name) {
                                files
                                    .entry(short.clone())
                                    .or_insert_with(|| FileEdit { path: short.clone(), ..Default::default() })
                                    .edits += 1
                            }
                            if let (Some(old), Some(new)) =
                                (input.get("old_string").and_then(Value::as_str), input.get("new_string").and_then(Value::as_str))
                            {
                                body = format!("{body}\n\n− {}\n\n+ {}", clip_head(old, 700), clip_head(new, 700));
                            }
                        }
                        if body.is_empty() {
                            body = serde_json::to_string_pretty(input).unwrap_or_default()
                        }
                        span_id += 1;
                        d.turns[t].spans.push(Span {
                            id: span_id,
                            turn: t,
                            name: name.to_string(),
                            title: clip_head(&a.title, 100),
                            input: clip_head(&body, 2500),
                            at: ts,
                            kind: a.kind,
                            target: clip(&a.target, 200),
                            key: a.key,
                            say: say.take().unwrap_or_default(),
                            ..Default::default()
                        });
                        pending.insert(id.to_string(), (t, d.turns[t].spans.len() - 1));
                        calls.insert(id.to_string(), (t, span_id));
                        if let Some(q) = request {
                            d.requests[q].tools += 1
                        }
                    }
                    _ => {}
                }
            }
        } else {
            // A message can carry several text blocks; the first is often an injected reminder, not what was typed.
            let mut texts: Vec<String> = match m.get("content") {
                Some(Value::String(s)) => vec![s.clone()],
                _ => Vec::new(),
            };
            let mut saw_result = false;
            for b in m.get("content").and_then(Value::as_array).into_iter().flatten() {
                if b.get("type").and_then(Value::as_str) == Some("text") {
                    texts.extend(b.get("text").and_then(Value::as_str).map(String::from))
                }
                if b.get("type").and_then(Value::as_str) != Some("tool_result") {
                    continue;
                }
                let Some(id) = b.get("tool_use_id").and_then(Value::as_str) else { continue };
                saw_result = true;
                tick!(ts);
                let Some((pt, ps)) = pending.remove(id) else { continue };
                let res = o.get("toolUseResult");
                let sp = &mut d.turns[pt].spans[ps];
                sp.ms = res
                    .and_then(|r| r.get("durationMs"))
                    .and_then(Value::as_f64)
                    .unwrap_or_else(|| ((ts - sp.at).num_milliseconds() as f64).max(0.0));
                sp.denied = o.get("toolDenialKind").is_some_and(|v| !v.is_null());
                sp.failed = b.get("is_error").and_then(Value::as_bool) == Some(true) || sp.denied;
                sp.output = clip_tail(&text_of(b.get("content")), 2500);
                if let Some(r) = res {
                    if let (Some(path), Some(patch)) =
                        (r.get("filePath").and_then(Value::as_str), r.get("structuredPatch").and_then(Value::as_array))
                    {
                        let short = short_path(path, &cwd);
                        let fe = files.entry(short.clone()).or_insert_with(|| FileEdit { path: short, ..Default::default() });
                        for h in patch {
                            for l in h.get("lines").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                                if l.starts_with('+') {
                                    fe.added += 1;
                                    sp.added += 1
                                } else if l.starts_with('-') {
                                    fe.removed += 1;
                                    sp.removed += 1
                                }
                            }
                        }
                    }
                }
            }
            if o.get("isCompactSummary").and_then(Value::as_bool) == Some(true) {
                d.compactions.push(ts)
            }
            if saw_result
                || o.get("isMeta").and_then(Value::as_bool) == Some(true)
                || o.get("isCompactSummary").and_then(Value::as_bool) == Some(true)
            {
                continue;
            }
            let Some(cleaned) = texts.iter().find_map(|t| clean_prompt(t, 6000)) else { continue };
            if let Some(i) = d.turns.len().checked_sub(1) {
                d.turns[i].seconds = active
            }
            active = 0.0;
            last_event = Some(ts);
            say = None;
            let id = d.turns.len();
            d.turns.push(Turn { id, at: ts, prompt: cleaned, ..Default::default() });
        }
    }
    if let Some(i) = d.turns.len().checked_sub(1) {
        d.turns[i].seconds = active
    }
    seen.extend(by_id.into_keys());
    seen.extend(calls.keys().cloned());
    Log { d, files, calls }
}

/// The logs of the helpers a session started: in its own folder, or (older versions) beside it.
fn helper_logs(session: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                walk(&p, out)
            } else if name.starts_with("agent-") && name.ends_with(".jsonl") {
                out.push(p)
            }
        }
    }
    let mut out = Vec::new();
    walk(&session.with_extension("").join("subagents"), &mut out);
    let id = session.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let of_this = format!("\"sessionId\":\"{id}\"");
    for e in session.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !(name.starts_with("agent-") && name.ends_with(".jsonl")) || e.path() == session {
            continue;
        }
        let mut first = String::new();
        if File::open(e.path()).and_then(|f| BufReader::new(f).read_line(&mut first)).is_ok() && first.contains(&of_this) {
            out.push(e.path())
        }
    }
    out.sort();
    out
}

/// Adds one helper's work to the session, under the prompt that was running when it was sent.
fn add_helper(main: &mut Log, path: &Path, seen: &mut HashSet<String>) {
    let log = read(path, true, seen);
    let steps: Vec<HelperStep> = log
        .d
        .turns
        .iter()
        .flat_map(|t| &t.spans)
        .map(|s| HelperStep {
            at: s.at,
            ms: s.ms,
            kind: s.kind,
            name: s.name.clone(),
            title: s.title.clone(),
            target: s.target.clone(),
            failed: s.failed,
            denied: s.denied,
        })
        .collect();
    if log.d.requests.is_empty() && steps.is_empty() {
        return;
    }
    let from = log.d.requests.iter().map(|q| q.from).chain(steps.iter().map(|s| s.at)).min().unwrap_or_default();
    let to = log
        .d
        .requests
        .iter()
        .map(|q| q.at)
        .chain(steps.iter().map(|s| s.at + chrono::Duration::milliseconds(s.ms as i64)))
        .max()
        .unwrap_or(from);
    let meta: Value =
        std::fs::read(path.with_extension("meta.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let text = |k: &str| meta.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let call = meta.get("toolUseId").and_then(Value::as_str).and_then(|id| main.calls.get(id)).copied();
    let turn = call.map(|c| c.0).unwrap_or_else(|| main.d.turns.iter().rposition(|t| t.at <= from).unwrap_or(0));
    if main.d.turns.is_empty() {
        return;
    }
    let index = main.d.helpers.len();
    let asked = log.d.turns.first().map(|t| t.prompt.clone()).unwrap_or_default();
    let label = Some(text("description")).filter(|l| !l.is_empty()).unwrap_or(asked);
    main.d.helpers.push(Helper {
        turn,
        span: call.map(|c| c.1),
        label: clip(&label, 120),
        role: text("agentType"),
        from,
        to,
        steps,
        ..Default::default()
    });
    main.d.requests.extend(log.d.requests.into_iter().map(|q| Request { turn, helper: Some(index), ..q }));
    for (path, f) in log.files {
        let into = main.files.entry(path.clone()).or_insert_with(|| FileEdit { path, ..Default::default() });
        into.edits += f.edits;
        into.added += f.added;
        into.removed += f.removed;
    }
}

pub fn load(path: &Path) -> Detail {
    let mut seen = HashSet::new();
    let mut main = read(path, false, &mut seen);
    for f in helper_logs(path) {
        add_helper(&mut main, &f, &mut seen)
    }
    let Log { mut d, files, .. } = main;
    d.requests.sort_by_key(|q| q.at);
    let mut models: HashMap<String, ModelCost> = HashMap::new();
    for q in &mut d.requests {
        let part = |i, o, r, w| pricing::cost(&q.model, i, o, r, w);
        (q.cost_input, q.cost_output) = (part(q.input, 0, 0, 0), part(0, q.output, 0, 0));
        (q.cost_read, q.cost_write) = (part(0, 0, q.cache_read, 0), part(0, 0, 0, q.cache_write));
        q.cost = q.cost_input + q.cost_output + q.cost_read + q.cost_write;
        q.saved = (part(q.cache_read, 0, 0, 0) - q.cost_read).max(0.0);
        let t = &mut d.turns[q.turn];
        t.cost += q.cost;
        t.out_tokens += q.output;
        t.in_tokens += q.input + q.cache_read + q.cache_write;
        if let Some(h) = q.helper.and_then(|i| d.helpers.get_mut(i)) {
            h.requests += 1;
            h.input += q.input;
            h.output += q.output;
            h.cache_read += q.cache_read;
            h.cache_write += q.cache_write;
            h.cost += q.cost;
            h.model = q.model.clone();
        }
        let mc = models.entry(q.model.clone()).or_insert_with(|| ModelCost { model: q.model.clone(), ..Default::default() });
        mc.input += q.input;
        mc.output += q.output;
        mc.cache_read += q.cache_read;
        mc.cache_write += q.cache_write;
        mc.cost += q.cost;
    }
    finish(&mut d, files.into_values().collect(), models.into_values().collect());
    d
}

/// Puts every turn and tool call on one working-time axis (time you were away is left out), and totals the rest.
pub(super) fn finish(d: &mut Detail, mut files: Vec<FileEdit>, mut models: Vec<ModelCost>) {
    let empty_start = |t: &Turn| t.replies == 0 && t.spans.is_empty() && t.prompt == "Session start";
    if d.turns.first().is_some_and(empty_start) {
        d.turns.remove(0);
        for q in &mut d.requests {
            q.turn = q.turn.saturating_sub(1)
        }
        for h in &mut d.helpers {
            h.turn = h.turn.saturating_sub(1)
        }
    }
    for (i, t) in d.turns.iter_mut().enumerate() {
        t.id = i;
        for s in &mut t.spans {
            s.turn = i
        }
    }
    let mut offset = 0.0;
    for t in &mut d.turns {
        t.offset = offset;
        let wall = t.spans.last().map(|s| (s.at - t.at).num_milliseconds() as f64 / 1000.0 * 1.05).unwrap_or(0.0).max(1.0);
        for s in &mut t.spans {
            let frac = (((s.at - t.at).num_milliseconds() as f64 / 1000.0).max(0.0) / wall).min(1.0);
            s.offset = offset + frac * t.seconds;
        }
        offset += t.seconds;
    }
    d.seconds = offset.max(1.0);
    d.cost = d.turns.iter().map(|t| t.cost).sum();
    d.tool_calls = d.turns.iter().map(|t| t.spans.len()).sum::<usize>() + d.helpers.iter().map(|h| h.steps.len()).sum::<usize>();
    d.failed = d.turns.iter().map(|t| t.spans.iter().filter(|s| s.failed).count()).sum();
    d.model_calls = d.requests.len() as u32;
    files.sort_by(|a, b| (b.edits, b.added).cmp(&(a.edits, a.added)).then(a.path.cmp(&b.path)));
    models.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal));
    d.files = files;
    d.models = models;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn t(sec: i64) -> String {
        DateTime::<Utc>::from_timestamp(1_800_000_000 + sec, 0).unwrap().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }

    fn fixture(dir: &Path) -> std::path::PathBuf {
        let p = dir.join("s.jsonl");
        let mut f = File::create(&p).unwrap();
        let lines = vec![
            format!(r#"{{"type":"user","cwd":"/w/app","timestamp":"{}","message":{{"content":"add retry"}}}}"#, t(0)),
            format!(
                r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m1","model":"claude-sonnet-5","usage":{{"input_tokens":10,"output_tokens":4,"cache_read_input_tokens":90,"cache_creation_input_tokens":0}},"content":[{{"type":"tool_use","id":"u1","name":"Edit","input":{{"file_path":"/w/app/src/a.rs","old_string":"x","new_string":"y"}}}}]}}}}"#,
                t(10)
            ),
            format!(
                r#"{{"type":"user","timestamp":"{}","toolUseResult":{{"durationMs":900,"filePath":"/w/app/src/a.rs","structuredPatch":[{{"lines":["+a","+b","-c"," ctx"]}}]}},"message":{{"content":[{{"type":"tool_result","tool_use_id":"u1","content":[{{"type":"text","text":"edited"}}]}}]}}}}"#,
                t(12)
            ),
            format!(
                r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m2","model":"claude-sonnet-5","usage":{{"input_tokens":5,"output_tokens":11,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}},"content":[{{"type":"tool_use","id":"u2","name":"Bash","input":{{"command":"cargo test"}}}},{{"type":"text","text":"All done"}}]}}}}"#,
                t(20)
            ),
            format!(
                r#"{{"type":"user","timestamp":"{}","message":{{"content":[{{"type":"tool_result","tool_use_id":"u2","is_error":true,"content":"boom"}}]}}}}"#,
                t(25)
            ),
            format!(r#"{{"type":"user","timestamp":"{}","message":{{"content":"and docs"}}}}"#, t(2000)),
            format!(
                r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m3","model":"claude-sonnet-5","usage":{{"input_tokens":1,"output_tokens":2}},"content":[{{"type":"text","text":"ok"}}]}}}}"#,
                t(2003)
            ),
        ];
        for l in lines {
            writeln!(f, "{l}").unwrap()
        }
        p
    }

    #[test]
    fn helpers_are_counted_under_the_prompt_that_sent_them_and_copies_only_once() {
        let d = tempfile::tempdir().unwrap();
        let session = fixture(d.path());
        let dir = d.path().join("s/subagents/workflows/w1");
        std::fs::create_dir_all(&dir).unwrap();
        let line = |id: &str, tool: &str, sec: i64| {
            format!(
                r#"{{"type":"assistant","isSidechain":true,"sessionId":"s","timestamp":"{}","message":{{"id":"{id}","model":"claude-haiku-4","usage":{{"input_tokens":100,"output_tokens":10}},"content":[{{"type":"tool_use","id":"{tool}","name":"Read","input":{{"file_path":"/w/app/b.rs"}}}}]}}}}"#,
                t(sec)
            )
        };
        // The first line is a copy of the session's own request.
        std::fs::write(dir.join("agent-a.jsonl"), format!("{}\n{}\n", line("m1", "u1", 10), line("h1", "hu1", 15))).unwrap();
        std::fs::write(dir.join("agent-a.meta.json"), r#"{"agentType":"Explore","description":"Look around","toolUseId":"u2"}"#).unwrap();
        std::fs::write(d.path().join("agent-old.jsonl"), line("h2", "hu2", 2001) + "\n").unwrap();
        let det = load(&session);
        assert_eq!(det.helpers.len(), 2);
        let h = det.helpers.iter().find(|h| h.label == "Look around").unwrap();
        assert_eq!((h.turn, h.span, h.requests, h.input, h.steps.len(), h.role.as_str()), (0, Some(2), 1, 100, 1, "Explore"));
        assert_eq!(det.helpers.iter().find(|h| h.label != "Look around").unwrap().turn, 1);
        assert_eq!((det.model_calls, det.tool_calls), (5, 4));
        assert_eq!(det.turns[0].spans.len(), 2, "helper steps stay with the helper");
        assert!(det.cost > det.requests.iter().filter(|q| q.helper.is_none()).map(|q| q.cost).sum::<f64>());
    }

    #[test]
    fn builds_turns_spans_files_and_costs() {
        let d = tempfile::tempdir().unwrap();
        let det = load(&fixture(d.path()));
        assert_eq!(det.turns.len(), 2);
        assert_eq!(det.requests.len(), 3);
        let q = &det.requests[0];
        assert_eq!((q.turn, q.input, q.cache_read, q.output, q.tools), (0, 10, 90, 4, 1));
        assert_eq!((q.at - q.from).num_seconds(), 10);
        assert!(q.saved > 0.0 && (q.cost - (q.cost_input + q.cost_output + q.cost_read)).abs() < 1e-12);
        assert_eq!((det.requests[1].turn, det.requests[2].turn), (0, 1));
        let t0 = &det.turns[0];
        assert_eq!(t0.prompt, "add retry");
        assert_eq!(t0.spans.len(), 2);
        assert_eq!(t0.spans[0].title, "Edit a.rs");
        assert_eq!(t0.spans[0].ms, 900.0);
        assert!(t0.spans[0].input.contains("− x") && t0.spans[0].input.contains("+ y"));
        assert_eq!(t0.spans[0].output, "edited");
        assert!(t0.spans[1].failed);
        assert_eq!(t0.spans[1].title, "cargo test");
        assert_eq!(t0.reply, "All done");
        assert_eq!(t0.out_tokens, 15);
        assert_eq!(t0.in_tokens, 100 + 5);
        assert_eq!(t0.peak_context, 100);
        assert_eq!(det.files.len(), 1);
        assert_eq!((det.files[0].added, det.files[0].removed, det.files[0].edits), (2, 1, 1));
        assert_eq!(det.tool_calls, 2);
        assert_eq!(det.failed, 1);
        assert_eq!(det.model_calls, 3);
        let expect = pricing::cost("claude-sonnet-5", 10, 4, 90, 0) + pricing::cost("claude-sonnet-5", 5, 11, 0, 0);
        assert!((t0.cost - expect).abs() < 1e-12);
        // working time axis: 25 s for turn 1 (the idle gap is capped away), turn 2 starts right after it
        assert!((t0.seconds - 25.0).abs() < 0.01);
        assert!((det.turns[1].offset - 25.0).abs() < 0.01);
        assert_eq!(det.models.len(), 1);
    }

    #[test]
    fn steps_say_what_they_were_for_and_what_they_touched() {
        let d = tempfile::tempdir().unwrap();
        let det = load(&fixture(d.path()));
        let s = &det.turns[0].spans;
        assert_eq!((s[0].kind, s[0].target.as_str(), s[0].added, s[0].removed), ("edit", "src/a.rs", 2, 1));
        assert_eq!((s[1].kind, s[1].key.as_str(), s[1].target.as_str()), ("shell", "cargo test", "cargo test"));
        let a = describe("Bash", &serde_json::json!({ "command": "cd x && cargo test -q", "description": "Run the tests" }), "");
        assert_eq!((a.title.as_str(), a.target.as_str(), a.key.as_str()), ("Run the tests", "cargo test -q", "cargo test"));
        assert_eq!(describe("Grep", &serde_json::json!({ "pattern": "retry" }), "").title, "Search for “retry”");
        assert_eq!(
            bare_command("cd /Users/you/app/.claude/worktrees/calm-otter; cat /Users/you/app/.claude/worktrees/calm-otter/src/a.rs", ""),
            "cat src/a.rs"
        );
        assert_eq!(bare_command("cd /w\ncd sub && ls /w/app/x /Users/you/notes", "/w/app"), "ls x ~/notes");
        assert_eq!(describe("mcp__ccd_turn__update_plan", &serde_json::json!({}), "").kind, "plan");
    }

    #[test]
    fn what_the_agent_said_goes_with_the_next_action_only() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        std::fs::write(&p, concat!(
            r#"{"type":"user","timestamp":"2026-12-01T10:00:00Z","message":{"content":"go"}}"#, "\n",
            r#"{"type":"assistant","timestamp":"2026-12-01T10:00:01Z","message":{"content":[{"type":"text","text":"Reading first."}]}}"#, "\n",
            r#"{"type":"assistant","timestamp":"2026-12-01T10:00:02Z","message":{"content":[{"type":"tool_use","id":"a","name":"Read","input":{"file_path":"x.rs"}},{"type":"tool_use","id":"b","name":"Read","input":{"file_path":"y.rs"}}]}}"#, "\n")).unwrap();
        let s = load(&p).turns.remove(0).spans;
        assert_eq!((s[0].say.as_str(), s[1].say.as_str()), ("Reading first.", ""));
    }

    #[test]
    fn unreadable_log_is_empty_not_fatal() {
        assert!(load(Path::new("/no/such/file.jsonl")).turns.is_empty());
    }
}

#[cfg(test)]
mod prompt_tests {
    use super::*;

    #[test]
    fn typed_prompt_after_an_injected_block_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        std::fs::write(&p, concat!(
            r#"{"type":"user","timestamp":"2026-12-01T10:00:00Z","message":{"content":[{"type":"text","text":"<system-reminder>rules</system-reminder>"},{"type":"text","text":"speed up the router"}]}}"#, "\n",
            r#"{"type":"assistant","timestamp":"2026-12-01T10:00:05Z","message":{"content":[{"type":"text","text":"On it"}]}}"#, "\n")).unwrap();
        let d = load(&p);
        assert_eq!(d.turns.len(), 1);
        assert_eq!(d.turns[0].prompt, "speed up the router");
    }
}
