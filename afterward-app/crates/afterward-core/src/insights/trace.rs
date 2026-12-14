//! What happened inside each Claude Code session, read from `~/.claude/projects/**/*.jsonl`. One summary per log,
//! cached by file size and date. Port of Traces/TraceIndex.swift (TraceIndexer.parse and TraceAgg), without the step and
//! event lists, which only the session inspector needs.
//!
//! Days in per-day tables are local calendar days, keyed by `num_days_from_ce`.
use super::usage::{cached, clean_title, file_sig};
use crate::base::command::command_key;
use crate::base::parallel::par_map;
use crate::base::project::project_from;
use chrono::{DateTime, Datelike, Local, Utc};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Debug, Clone, Serialize)]
pub struct TracePrompt {
    pub at: DateTime<Utc>,
    pub text: String,
    pub words: usize,
    /// Model replies before your next prompt.
    pub turns: usize,
    /// From the prompt to the agent's last message, counting gaps up to 5 minutes each.
    pub seconds: f64,
    /// How long the agent sat finished before you sent this.
    pub wait_before: f64,
    pub names_file: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TraceLoop {
    pub what: String,
    pub detail: String,
    pub count: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TraceSummary {
    pub file: String,
    pub session_id: String,
    pub cwd: String,
    pub branch: String,
    pub first: Option<DateTime<Utc>>,
    pub last: Option<DateTime<Utc>>,
    pub prompts: Vec<TracePrompt>,
    pub tool_calls: usize,
    pub tool_errors: usize,
    pub bash_calls: usize,
    pub bash_errors: usize,
    pub denials: usize,
    pub edits: usize,
    pub hook_runs: usize,
    pub hook_errors: usize,
    pub api_errors: usize,
    pub compactions: usize,
    pub model_switches: usize,
    pub idle_breaks: usize,
    pub tools: HashMap<String, usize>,
    pub cmd_runs: HashMap<String, usize>,
    pub cmd_fails: HashMap<String, usize>,
    pub mcp: HashMap<String, usize>,
    pub skills: HashMap<String, usize>,
    pub hooks: HashMap<String, usize>,
    pub hook_fails: HashMap<String, usize>,
    pub files: HashMap<String, usize>,
    pub loops: Vec<TraceLoop>,
    pub thinking_ms: f64,
    pub tool_ms: f64,
    pub wait_seconds: f64,
    pub first_edit_seconds: Option<f64>,
    pub output_tokens: u64,
    pub replies: usize,
    /// Prompt size at each model reply, sampled to at most 60 points.
    pub context: Vec<u64>,
    pub peak_context: u64,
    /// Prompt size at the first model reply: everything sent before real work.
    pub first_context: u64,
    /// Prompt sizes added up over every reply.
    pub sent_context: u64,
    /// Of `sent_context`, how much is the first request's size sent again by later replies (an estimate).
    pub resent_start: u64,
    /// Slash commands you typed, without the slash.
    pub slash: HashMap<String, usize>,
    /// Characters of tool result text, by tool.
    pub result_chars: HashMap<String, u64>,
    /// Tool results longer than `BIG_RESULT` characters.
    pub big_results: usize,
    /// Characters of shell output, by the command that was run.
    pub bash_chars: HashMap<String, u64>,
    /// Failures per day: [shell commands, other tools, declined by you, API errors].
    pub error_days: BTreeMap<i32, [u32; 4]>,
}

impl TraceSummary {
    pub fn project(&self) -> String {
        project_from(&self.cwd)
    }
    pub fn title(&self) -> String {
        self.prompts.first().map(|p| p.text.clone()).unwrap_or_else(|| self.project())
    }
    pub fn active_seconds(&self) -> f64 {
        self.prompts.iter().map(|p| p.seconds).sum()
    }
}

pub fn day_key(dt: DateTime<Utc>) -> i32 {
    dt.with_timezone(&Local).date_naive().num_days_from_ce()
}
pub fn today_key() -> i32 {
    Local::now().date_naive().num_days_from_ce()
}

fn clip(s: &str, n: usize) -> String {
    let one = s.replace('\n', " ");
    if one.chars().count() > n {
        format!("{}…", one.chars().take(n).collect::<String>())
    } else {
        one
    }
}

fn names_file(s: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[\w\-/]+\.[a-zA-Z]{1,5}\b|[\w\-]+/[\w\-]+").unwrap()).is_match(s)
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

pub const BIG_RESULT: u64 = 20_000;

/// Text in a tool result. Images are left out: their size in characters says nothing about tokens.
fn result_len(content: Option<&Value>) -> u64 {
    let len = |x: &str| x.chars().count() as u64;
    match content {
        Some(Value::String(x)) => len(x),
        Some(Value::Array(a)) => a.iter().filter_map(|b| s(b, "text")).map(len).sum(),
        _ => 0,
    }
}

/// MCP tools are many and their server names are often ids, so they count as one.
fn tool_group(name: &str) -> &str {
    if name.starts_with("mcp__") {
        "MCP tools"
    } else {
        name
    }
}

fn slash_command(text: &str) -> Option<&str> {
    if !text.starts_with("<command-") {
        return None;
    }
    let rest = &text[text.find("<command-name>")? + "<command-name>".len()..];
    Some(rest[..rest.find("</command-name>")?].trim().trim_start_matches('/'))
}

pub fn parse_text(text: &str, file: &str, home: &str) -> TraceSummary {
    parse_log(text, file, home, false)
}

/// At most 60 points, evenly spread.
pub fn sample_context(sizes: &[u64]) -> Vec<u64> {
    if sizes.len() > 60 {
        let stride = sizes.len() as f64 / 60.0;
        (0..60).map(|i| sizes[((i as f64 * stride) as usize).min(sizes.len() - 1)]).collect()
    } else {
        sizes.to_vec()
    }
}

/// What the first request held, what every request added up to, and how much of that was the first one again.
pub fn set_context_sizes(t: &mut TraceSummary, sizes: &[u64]) {
    t.first_context = sizes.first().copied().unwrap_or(0);
    t.sent_context = sizes.iter().sum();
    t.resent_start = sizes.iter().skip(1).map(|c| (*c).min(t.first_context)).sum();
}

/// `subagent` reads a subagent's own log, where every line is marked as a sidechain.
#[allow(unused_assignments)]
pub fn parse_log(text: &str, file: &str, home: &str, subagent: bool) -> TraceSummary {
    let mut t = TraceSummary { file: file.into(), ..Default::default() };
    // name, at, detail, key
    let mut pending: HashMap<String, (String, DateTime<Utc>, String, String)> = HashMap::new();
    let mut seen_replies: HashSet<String> = HashSet::new();
    let mut reply_out: HashMap<String, u64> = HashMap::new();
    let (mut last_assistant, mut first_prompt): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = (None, None);
    let mut last_model = String::new();
    let mut replies_in_turn: HashSet<String> = HashSet::new();
    let mut fail_run: (String, usize) = (String::new(), 0);
    let mut last_edit: (String, usize) = (String::new(), 0);
    let mut contexts: Vec<u64> = Vec::new();
    // Working time inside a turn: the gaps between log lines, each counted up to 5 minutes, so a turn left open overnight
    // is not 12 hours long.
    let mut turn_active = 0.0f64;
    let mut last_event: Option<DateTime<Utc>> = None;

    let gap = |a: DateTime<Utc>, b: DateTime<Utc>| ((b - a).num_milliseconds() as f64 / 1000.0).clamp(0.0, 300.0);
    macro_rules! tick2 {
        ($ts:expr) => {{
            if let Some(le) = last_event {
                turn_active += gap(le, $ts);
            }
            last_event = Some($ts);
        }};
    }

    macro_rules! close_turn {
        () => {{
            if let Some(p) = t.prompts.last_mut() {
                p.turns = replies_in_turn.len();
                p.seconds = turn_active;
            }
            if !t.prompts.is_empty() {
                replies_in_turn.clear();
                turn_active = 0.0;
            }
        }};
    }
    let bump = |t: &mut TraceSummary, ts: DateTime<Utc>, kind: usize| {
        t.error_days.entry(day_key(ts)).or_insert([0; 4])[kind] += 1;
    };

    for line in text.lines() {
        if line.contains("\"type\":\"api-request-blob\"") {
            continue;
        }
        if !(line.contains("\"type\":\"assistant\"") || line.contains("\"type\":\"user\"") || line.contains("\"type\":\"system\"")) {
            continue;
        }
        let Ok(o) = serde_json::from_str::<Value>(line) else { continue };
        let Some(kind) = s(&o, "type") else { continue };
        if !subagent && o.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(ts) = s(&o, "timestamp").and_then(super::usage::parse_ts) else { continue };
        if t.session_id.is_empty() {
            if let Some(id) = s(&o, "sessionId") {
                t.session_id = id.into();
            }
        }
        if t.cwd.is_empty() {
            if let Some(c) = s(&o, "cwd") {
                t.cwd = c.into();
            }
        }
        if let Some(b) = s(&o, "gitBranch") {
            if !b.is_empty() {
                t.branch = b.into();
            }
        }
        t.first = Some(t.first.map_or(ts, |f| f.min(ts)));
        t.last = Some(t.last.map_or(ts, |f| f.max(ts)));

        match kind {
            "assistant" => {
                let Some(m) = o.get("message").filter(|m| m.is_object()) else { continue };
                last_assistant = Some(ts);
                tick2!(ts);
                if o.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true) {
                    t.api_errors += 1;
                    bump(&mut t, ts, 3);
                    continue;
                }
                if let Some(ms) = o.get("thinkingDurationMs").and_then(Value::as_f64) {
                    t.thinking_ms += ms;
                }
                if let Some(id) = s(m, "id") {
                    replies_in_turn.insert(id.into());
                    if let Some(u) = m.get("usage") {
                        let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                        if seen_replies.insert(id.into()) {
                            let ctx = n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens");
                            if ctx > 0 {
                                contexts.push(ctx);
                                t.peak_context = t.peak_context.max(ctx);
                            }
                            if let Some(model) = s(m, "model") {
                                if model != "<synthetic>" {
                                    if !last_model.is_empty() && model != last_model {
                                        t.model_switches += 1;
                                    }
                                    last_model = model.into();
                                }
                            }
                        }
                        let e = reply_out.entry(id.into()).or_insert(0);
                        *e = (*e).max(n("output_tokens"));
                    }
                }
                for b in m.get("content").and_then(Value::as_array).into_iter().flatten() {
                    if let Some("tool_use") = s(b, "type") {
                        let (Some(id), Some(name)) = (s(b, "id"), s(b, "name")) else { continue };
                        let empty = Value::Null;
                        let input = b.get("input").filter(|i| i.is_object()).unwrap_or(&empty);
                        t.tool_calls += 1;
                        *t.tools.entry(name.into()).or_default() += 1;
                        let (mut detail, mut key) = (String::new(), name.to_string());
                        if let (true, Some(c)) = (name.eq_ignore_ascii_case("bash"), s(input, "command")) {
                            detail = clip(c, 140);
                            key = command_key(c);
                            t.bash_calls += 1;
                            *t.cmd_runs.entry(key.clone()).or_default() += 1;
                        } else if let Some(p) = s(input, "file_path") {
                            detail = p.replace(&format!("{}/", t.cwd), "").replace(home, "~");
                            if ["Edit", "Write", "MultiEdit", "NotebookEdit"].contains(&name) {
                                t.edits += 1;
                                *t.files.entry(detail.clone()).or_default() += 1;
                                if t.first_edit_seconds.is_none() {
                                    if let Some(fp) = first_prompt {
                                        t.first_edit_seconds = Some((ts - fp).num_milliseconds() as f64 / 1000.0);
                                    }
                                }
                                if last_edit.0 == detail {
                                    last_edit.1 += 1;
                                } else {
                                    if last_edit.1 >= 6 {
                                        t.loops.push(TraceLoop {
                                            what: format!("Edited the same file {} times in a row", last_edit.1),
                                            detail: last_edit.0.clone(),
                                            count: last_edit.1,
                                        });
                                    }
                                    last_edit = (detail.clone(), 1);
                                }
                            }
                        } else if name.starts_with("mcp__") {
                            let parts: Vec<&str> = name.split("__").collect();
                            if parts.len() > 1 {
                                *t.mcp.entry(parts[1].into()).or_default() += 1;
                            }
                            detail = parts.iter().skip(2).copied().collect::<Vec<_>>().join(" ");
                        } else if let (true, Some(sk)) = (name == "Skill", s(input, "skill")) {
                            *t.skills.entry(sk.into()).or_default() += 1;
                            detail = sk.into();
                        } else if let Some(q) = ["pattern", "query", "description", "url"].iter().find_map(|k| s(input, k)) {
                            detail = clip(q, 120);
                        }
                        pending.insert(id.into(), (name.into(), ts, detail, key));
                    }
                }
            }
            "user" => {
                let Some(m) = o.get("message").filter(|m| m.is_object()) else { continue };
                let mut text = m.get("content").and_then(Value::as_str).map(String::from);
                let mut saw_result = false;
                for b in m.get("content").and_then(Value::as_array).into_iter().flatten() {
                    if s(b, "type") == Some("text") && text.is_none() {
                        text = s(b, "text").map(String::from);
                    }
                    if s(b, "type") != Some("tool_result") {
                        continue;
                    }
                    let Some(id) = s(b, "tool_use_id") else { continue };
                    saw_result = true;
                    tick2!(ts);
                    let Some(p) = pending.remove(id) else { continue };
                    let chars = result_len(b.get("content"));
                    *t.result_chars.entry(tool_group(&p.0).into()).or_default() += chars;
                    t.big_results += usize::from(chars > BIG_RESULT);
                    if p.0.eq_ignore_ascii_case("bash") {
                        *t.bash_chars.entry(p.3.clone()).or_default() += chars;
                    }
                    let ms = o
                        .pointer("/toolUseResult/durationMs")
                        .and_then(Value::as_f64)
                        .unwrap_or_else(|| ((ts - p.1).num_milliseconds() as f64).max(0.0));
                    t.tool_ms += ms.min(3_600_000.0);
                    let denied = o.get("toolDenialKind").is_some_and(|v| !v.is_null());
                    let failed = b.get("is_error").and_then(Value::as_bool) == Some(true);
                    let is_bash = p.0.eq_ignore_ascii_case("bash");
                    if denied {
                        t.denials += 1;
                        bump(&mut t, ts, 2);
                    } else if failed {
                        t.tool_errors += 1;
                        bump(&mut t, ts, if is_bash { 0 } else { 1 });
                        if is_bash {
                            t.bash_errors += 1;
                            *t.cmd_fails.entry(p.3.clone()).or_default() += 1;
                        }
                    }
                    if is_bash {
                        if failed && p.2 == fail_run.0 {
                            fail_run.1 += 1;
                        } else {
                            if fail_run.1 >= 3 {
                                t.loops.push(TraceLoop {
                                    what: format!("Re-ran the same failing command {} times", fail_run.1),
                                    detail: fail_run.0.clone(),
                                    count: fail_run.1,
                                });
                            }
                            fail_run = if failed { (p.2.clone(), 1) } else { (String::new(), 0) };
                        }
                    }
                }
                if saw_result
                    || o.get("isMeta").and_then(Value::as_bool) == Some(true)
                    || o.get("isCompactSummary").and_then(Value::as_bool) == Some(true)
                {
                    continue;
                }
                let Some(raw) = text.filter(|x| !x.is_empty()) else { continue };
                if let Some(c) = slash_command(&raw) {
                    *t.slash.entry(c.into()).or_default() += 1;
                }
                let Some(cleaned) = clean_title(&raw) else { continue };
                close_turn!();
                last_event = Some(ts);
                let mut p = TracePrompt {
                    at: ts,
                    text: clip(&cleaned, 400),
                    words: cleaned.split([' ', '\n']).filter(|w| !w.is_empty()).count(),
                    turns: 0,
                    seconds: 0.0,
                    wait_before: 0.0,
                    names_file: names_file(&cleaned),
                };
                if let Some(la) = last_assistant {
                    if ts > la {
                        let g = (ts - la).num_milliseconds() as f64 / 1000.0;
                        p.wait_before = g;
                        t.wait_seconds += g.min(1800.0);
                        if g > 300.0 {
                            t.idle_breaks += 1;
                        }
                    }
                }
                if first_prompt.is_none() {
                    first_prompt = Some(ts);
                }
                t.prompts.push(p);
            }
            "system" => match s(&o, "subtype") {
                Some("compact_boundary") => t.compactions += 1,
                Some("api_error") => {
                    t.api_errors += 1;
                    bump(&mut t, ts, 3);
                }
                Some("stop_hook_summary") => {
                    for h in o.get("hookInfos").and_then(Value::as_array).into_iter().flatten() {
                        if let Some(c) = s(h, "command") {
                            *t.hooks.entry(clip(c, 90)).or_default() += 1;
                            t.hook_runs += 1;
                        }
                    }
                    let errs = o.get("hookErrors").and_then(Value::as_array).cloned().unwrap_or_default();
                    t.hook_errors += errs.len();
                    for e in &errs {
                        let msg = e.as_str().or_else(|| e.get("command").and_then(Value::as_str)).unwrap_or("hook");
                        *t.hook_fails.entry(clip(msg, 90)).or_default() += 1;
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    close_turn!();
    if fail_run.1 >= 3 {
        t.loops.push(TraceLoop {
            what: format!("Re-ran the same failing command {} times", fail_run.1),
            detail: fail_run.0.clone(),
            count: fail_run.1,
        });
    }
    if last_edit.1 >= 6 {
        t.loops.push(TraceLoop {
            what: format!("Edited the same file {} times in a row", last_edit.1),
            detail: last_edit.0.clone(),
            count: last_edit.1,
        });
    }
    t.replies = seen_replies.len();
    t.output_tokens = reply_out.values().sum();
    set_context_sizes(&mut t, &contexts);
    t.context = sample_context(&contexts);
    if t.files.len() > 40 {
        let mut v: Vec<_> = t.files.drain().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        t.files = v.into_iter().take(40).collect();
    }
    t
}

pub fn parse_file(path: &Path, home: &str) -> TraceSummary {
    let Ok(bytes) = std::fs::read(path) else { return TraceSummary { file: path.to_string_lossy().into(), ..Default::default() } };
    parse_text(&String::from_utf8_lossy(&bytes), &path.to_string_lossy(), home)
}

pub const DAYS: i64 = 30;
pub const MAX_FILES: usize = 800;

/// Session logs touched in the last 30 days, newest first.
pub fn files(root: &Path) -> Vec<PathBuf> {
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(DAYS as u64 * 86_400);
    let mut v: Vec<(PathBuf, std::time::SystemTime)> = walkdir::WalkDir::new(root)
        .min_depth(2)
        .max_depth(2)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().and_then(|x| x.to_str()) == Some("jsonl"))
        .filter_map(|e| Some((e.path().to_path_buf(), e.metadata().ok()?.modified().ok()?)))
        .filter(|(_, m)| *m >= cutoff)
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.into_iter().take(MAX_FILES).map(|x| x.0).collect()
}

/// Every recent log, reusing cached summaries. Logs with neither prompts nor tool calls are dropped.
pub fn load(home: &Path) -> Vec<TraceSummary> {
    let list = files(&home.join(".claude").join("projects"));
    let h = home.to_string_lossy().to_string();
    let parsed = par_map(&list, crate::base::parallel::cores(), |p| cached("trace", p, file_sig(p), || parse_file(p, &h)));
    parsed.into_iter().map(|a| (*a).clone()).filter(|t| t.first.is_some() && (!t.prompts.is_empty() || t.tool_calls > 0)).collect()
}

pub const MAX_SUBAGENT_FILES: usize = 4000;

/// Subagent logs of the last 30 days, newest first. They sit under `<project>/<session>/subagents/`.
pub fn subagent_files(root: &Path) -> Vec<PathBuf> {
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(DAYS as u64 * 86_400);
    let mut v: Vec<(PathBuf, std::time::SystemTime)> = walkdir::WalkDir::new(root)
        .min_depth(4)
        .max_depth(6)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().and_then(|x| x.to_str()) == Some("jsonl"))
        .filter(|e| e.path().components().any(|c| c.as_os_str() == "subagents"))
        .filter_map(|e| Some((e.path().to_path_buf(), e.metadata().ok()?.modified().ok()?)))
        .filter(|(_, m)| *m >= cutoff)
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.into_iter().take(MAX_SUBAGENT_FILES).map(|x| x.0).collect()
}

/// Every recent subagent run that reached the model.
pub fn load_subagents(home: &Path) -> Vec<TraceSummary> {
    let list = subagent_files(&home.join(".claude").join("projects"));
    let h = home.to_string_lossy().to_string();
    let parsed = par_map(&list, crate::base::parallel::cores(), |p| {
        cached("trace-subagent", p, file_sig(p), || {
            let text = std::fs::read(p).unwrap_or_default();
            parse_log(&String::from_utf8_lossy(&text), &p.to_string_lossy(), &h, true)
        })
    });
    parsed.into_iter().map(|a| (*a).clone()).filter(|t| t.first_context > 0).collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// Numbers for the Insights pages, for one stretch of days

#[derive(Debug, Default, Clone)]
pub struct DayAgg {
    pub turn: Vec<f64>,
    pub first_edit: Vec<f64>,
    pub session: Vec<f64>,
    pub prompts: usize,
}

#[derive(Debug, Clone)]
pub struct Slow {
    pub prompt: TracePrompt,
    pub project: String,
    pub session_id: String,
    pub file: String,
}

#[derive(Debug, Default, Clone)]
pub struct TraceAgg {
    pub sessions: usize,
    pub prompts: usize,
    pub tool_calls: usize,
    pub tool_errors: usize,
    pub denials: usize,
    pub edits: usize,
    pub hook_runs: usize,
    pub hook_errors: usize,
    pub api_errors: usize,
    pub loops: Vec<(TraceLoop, String, String)>,
    pub compactions: usize,
    pub idle_breaks: usize,
    pub model_switches: usize,
    pub big_context: usize,
    pub cmd_runs: HashMap<String, usize>,
    pub cmd_fails: HashMap<String, usize>,
    pub mcp: HashMap<String, usize>,
    pub skills: HashMap<String, usize>,
    pub hooks: HashMap<String, usize>,
    pub hook_fails: HashMap<String, usize>,
    pub files: HashMap<String, usize>,
    pub error_days: BTreeMap<i32, [u32; 4]>,
    pub session_seconds: Vec<f64>,
    pub first_edit: Vec<f64>,
    pub turn_seconds: Vec<f64>,
    pub peak: Vec<u64>,
    pub thinking_seconds: f64,
    pub tool_seconds: f64,
    pub wait_seconds: f64,
    pub active_seconds: f64,
    pub output_tokens: u64,
    pub per_day: BTreeMap<i32, DayAgg>,
    pub slowest: Vec<Slow>,
}

impl TraceAgg {
    pub fn fail_rate(&self) -> f64 {
        if self.tool_calls > 0 {
            self.tool_errors as f64 / self.tool_calls as f64
        } else {
            0.0
        }
    }
    pub fn hook_fail_rate(&self) -> f64 {
        if self.hook_runs > 0 {
            self.hook_errors as f64 / self.hook_runs as f64
        } else {
            0.0
        }
    }
    pub fn output_speed(&self) -> f64 {
        self.output_tokens as f64 / (self.active_seconds - self.tool_seconds).max(1.0)
    }

    /// Sessions that were last active inside `from..to`.
    pub fn compute(traces: &[TraceSummary], from: DateTime<Utc>, to: DateTime<Utc>) -> TraceAgg {
        let mut a = TraceAgg::default();
        let mut slow: Vec<(f64, usize, usize)> = Vec::new();
        for (ti, t) in traces.iter().enumerate() {
            let Some(last) = t.last else { continue };
            if !(last >= from && last < to) {
                continue;
            }
            a.sessions += 1;
            a.prompts += t.prompts.len();
            a.tool_calls += t.tool_calls;
            a.tool_errors += t.tool_errors;
            a.denials += t.denials;
            a.edits += t.edits;
            a.hook_runs += t.hook_runs;
            a.hook_errors += t.hook_errors;
            a.api_errors += t.api_errors;
            a.compactions += t.compactions;
            a.idle_breaks += t.idle_breaks;
            a.model_switches += t.model_switches;
            if t.peak_context > 150_000 {
                a.big_context += 1;
            }
            for l in &t.loops {
                a.loops.push((l.clone(), t.title(), t.file.clone()));
            }
            let proj = t.project();
            for (k, v) in &t.cmd_runs {
                *a.cmd_runs.entry(k.clone()).or_default() += v;
            }
            for (k, v) in &t.cmd_fails {
                *a.cmd_fails.entry(k.clone()).or_default() += v;
            }
            for (k, v) in &t.mcp {
                *a.mcp.entry(k.clone()).or_default() += v;
            }
            for (k, v) in &t.skills {
                *a.skills.entry(k.clone()).or_default() += v;
            }
            for (k, v) in &t.hooks {
                *a.hooks.entry(k.clone()).or_default() += v;
            }
            for (k, v) in &t.hook_fails {
                *a.hook_fails.entry(k.clone()).or_default() += v;
            }
            for (k, v) in &t.files {
                *a.files.entry(format!("{proj}/{k}")).or_default() += v;
            }
            for (k, v) in &t.error_days {
                let x = a.error_days.entry(*k).or_insert([0; 4]);
                for i in 0..4 {
                    x[i] += v[i];
                }
            }
            let active = t.active_seconds();
            if active > 0.0 {
                a.session_seconds.push(active);
            }
            let fe = t.first_edit_seconds.filter(|f| *f > 0.0 && *f < 7200.0);
            if let Some(f) = fe {
                a.first_edit.push(f);
            }
            if t.peak_context > 0 {
                a.peak.push(t.peak_context);
            }
            a.thinking_seconds += t.thinking_ms / 1000.0;
            a.tool_seconds += t.tool_ms / 1000.0;
            a.wait_seconds += t.wait_seconds;
            a.active_seconds += active;
            a.output_tokens += t.output_tokens;
            let d = a.per_day.entry(day_key(last)).or_default();
            for (pi, p) in t.prompts.iter().enumerate() {
                if p.seconds > 0.0 {
                    a.turn_seconds.push(p.seconds);
                    d.turn.push(p.seconds);
                    slow.push((p.seconds, ti, pi));
                }
            }
            if let Some(f) = fe {
                d.first_edit.push(f);
            }
            if active > 0.0 {
                d.session.push(active);
            }
            d.prompts += t.prompts.len();
        }
        a.loops.sort_by(|x, y| y.0.count.cmp(&x.0.count));
        slow.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
        a.slowest = slow
            .into_iter()
            .take(6)
            .map(|(_, ti, pi)| Slow {
                prompt: traces[ti].prompts[pi].clone(),
                project: traces[ti].project(),
                session_id: traces[ti].session_id.clone(),
                file: traces[ti].file.clone(),
            })
            .collect();
        a
    }
}

/// Prompts sometimes start with a tag the app added (`<system-reminder>`); show the words that follow.
pub fn clean_prompt(t: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let plain = R.get_or_init(|| Regex::new(r"<[^>]+>").unwrap()).replace_all(t, "");
    let one = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.is_empty() {
        "Automated message".into()
    } else {
        one
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::stats::{median, percentile};

    #[test]
    fn prompts_lose_added_tags() {
        assert_eq!(clean_prompt("<system-reminder> keep   going </system-reminder>"), "keep going");
        assert_eq!(clean_prompt("<a></a>"), "Automated message");
    }

    fn j(v: Value) -> String {
        v.to_string()
    }

    #[test]
    fn parses_turns_failures_loops_and_context() {
        use serde_json::json;
        let mut lines = vec![
            j(
                json!({"type":"user","timestamp":"2026-12-01T10:00:00Z","sessionId":"s1","cwd":"/Users/x/Developer/api","gitBranch":"main","message":{"content":"fix src/billing/retry.rs"}}),
            ),
            j(
                json!({"type":"assistant","timestamp":"2026-12-01T10:00:20Z","message":{"id":"a1","model":"claude-sonnet-5-5","usage":{"input_tokens":10,"output_tokens":50,"cache_read_input_tokens":1000,"cache_creation_input_tokens":0},"content":[{"type":"tool_use","id":"t1","name":"Edit","input":{"file_path":"/Users/x/Developer/api/src/billing/retry.rs"}}]}}),
            ),
            j(
                json!({"type":"user","timestamp":"2026-12-01T10:00:25Z","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]},"toolUseResult":{"durationMs":4000}}),
            ),
        ];
        // Three failing runs of the same command make a loop.
        for i in 0..3 {
            let (a, u) = (format!("b{i}"), format!("u{i}"));
            lines.push(j(json!({"type":"assistant","timestamp":format!("2026-12-01T10:01:{:02}Z", i * 10),"message":{"id":a,"model":"claude-opus-5","usage":{"input_tokens":5,"output_tokens":10,"cache_read_input_tokens":2000},"content":[{"type":"tool_use","id":u,"name":"Bash","input":{"command":"cargo test --all"}}]}})));
            lines.push(j(json!({"type":"user","timestamp":format!("2026-12-01T10:01:{:02}Z", i * 10 + 5),"message":{"content":[{"type":"tool_result","tool_use_id":u,"is_error":true}]}})));
        }
        lines.push(j(json!({"type":"system","subtype":"compact_boundary","timestamp":"2026-12-01T10:02:00Z"})));
        lines.push(j(json!({"type":"system","subtype":"stop_hook_summary","timestamp":"2026-12-01T10:02:01Z","hookInfos":[{"command":"prettier --check"}],"hookErrors":["prettier --check"]})));
        lines.push(j(json!({"type":"user","timestamp":"2026-12-01T10:30:00Z","message":{"content":"thanks, open a PR"}})));
        lines.push("garbage".into());
        let t = parse_text(&lines.join("\n"), "/f.jsonl", "/Users/x");
        assert_eq!((t.session_id.as_str(), t.branch.as_str(), t.project().as_str()), ("s1", "main", "api"));
        assert_eq!(t.prompts.len(), 2);
        assert!(t.prompts[0].names_file && !t.prompts[1].names_file);
        assert_eq!(t.prompts[0].turns, 4);
        // Working time is the gaps between log lines, so the 28 idle minutes before the next prompt are not in it.
        assert!(t.prompts[0].seconds > 60.0 && t.prompts[0].seconds < 130.0, "{}", t.prompts[0].seconds);
        assert!((t.prompts[1].wait_before - 28.0 * 60.0).abs() < 130.0);
        assert_eq!(t.idle_breaks, 1);
        assert_eq!((t.tool_calls, t.tool_errors, t.bash_errors, t.edits), (4, 3, 3, 1));
        assert_eq!(t.cmd_fails.get("cargo test"), Some(&3));
        assert_eq!(t.loops.len(), 1);
        assert_eq!(t.loops[0].count, 3);
        assert_eq!(t.first_edit_seconds, Some(20.0));
        assert_eq!((t.model_switches, t.compactions, t.hook_runs, t.hook_errors), (1, 1, 1, 1));
        assert_eq!(t.peak_context, 2005);
        assert_eq!(t.context, vec![1010, 2005, 2005, 2005]);
        assert_eq!(t.output_tokens, 80);
        assert_eq!(t.files.get("src/billing/retry.rs"), Some(&1));
        let days: u32 = t.error_days.values().map(|d| d[0]).sum();
        assert_eq!(days, 3);
    }

    #[test]
    fn denials_are_not_failures_and_sidechains_are_skipped() {
        use serde_json::json;
        let lines = [
            j(json!({"type":"user","timestamp":"2026-12-01T10:00:00Z","message":{"content":"run it"}})),
            j(
                json!({"type":"assistant","timestamp":"2026-12-01T10:00:05Z","message":{"id":"a","usage":{"input_tokens":1},"content":[{"type":"tool_use","id":"t","name":"Bash","input":{"command":"rm -rf x"}}]}}),
            ),
            j(
                json!({"type":"user","timestamp":"2026-12-01T10:00:06Z","toolDenialKind":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t","is_error":true}]}}),
            ),
            j(
                json!({"type":"assistant","isSidechain":true,"timestamp":"2026-12-01T10:00:07Z","message":{"id":"z","usage":{"input_tokens":999999}}}),
            ),
        ];
        let t = parse_text(&lines.join("\n"), "/f", "/h");
        assert_eq!((t.denials, t.tool_errors), (1, 0));
        assert_eq!(t.peak_context, 1);
    }

    fn mk(last: &str, prompts: &[f64], peak: u64) -> TraceSummary {
        let at = super::super::usage::parse_ts(last).unwrap();
        TraceSummary {
            first: Some(at),
            last: Some(at),
            peak_context: peak,
            tool_calls: 10,
            tool_errors: 2,
            cwd: "/x/proj".into(),
            prompts: prompts
                .iter()
                .map(|s| TracePrompt { at, text: "p".into(), words: 1, turns: 1, seconds: *s, wait_before: 0.0, names_file: false })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn aggregates_a_window_and_percentiles() {
        let a = |s: &str| super::super::usage::parse_ts(s).unwrap();
        let traces = vec![
            mk("2026-12-02T10:00:00Z", &[10.0, 30.0, 50.0], 200_000),
            mk("2026-12-05T10:00:00Z", &[100.0], 1000),
            mk("2026-11-01T10:00:00Z", &[999.0], 1),
        ];
        let g = TraceAgg::compute(&traces, a("2026-12-01T00:00:00Z"), a("2026-12-08T00:00:00Z"));
        assert_eq!((g.sessions, g.prompts, g.tool_calls, g.big_context), (2, 4, 20, 1));
        assert_eq!(g.turn_seconds.len(), 4);
        assert_eq!(median(&g.turn_seconds), 50.0);
        assert_eq!(percentile(&g.turn_seconds, 0.95), 100.0);
        assert_eq!(g.slowest[0].prompt.seconds, 100.0);
        assert!((g.fail_rate() - 0.2).abs() < 1e-9);
        assert_eq!(median(&[]), 0.0);
    }
}
