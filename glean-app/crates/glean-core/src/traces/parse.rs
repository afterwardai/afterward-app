//! One Claude Code session log -> one summary (port of Traces/TraceIndex.swift `parse`).
//! The summary is small and cached, so the list pages never re-read a log that has not changed.
use super::clean::{clean_prompt, clean_title, clip, short_path};
use crate::base::command::command_key;
use crate::base::pricing;
use chrono::{DateTime, Utc};
use regex::bytes::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
    sync::OnceLock,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Prompt {
    pub at: DateTime<Utc>,
    pub text: String,
    pub words: u32,
    /// Model replies before your next prompt.
    pub turns: u32,
    /// From the prompt to the agent's last message, counting gaps up to 5 minutes.
    pub seconds: f64,
    /// How long the agent sat finished before you sent this.
    pub wait_before: f64,
    pub names_file: bool,
    pub out_tokens: u64,
    /// Tokens read by the model across this prompt's replies (uncached input plus cache reads and writes).
    pub in_tokens: u64,
    /// Largest request the model saw during this prompt.
    pub peak_context: u64,
    pub cost: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Step {
    pub at: DateTime<Utc>,
    /// prompt, tool, text
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub ms: f64,
    pub failed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Event {
    pub id: String,
    pub at: DateTime<Utc>,
    /// info, warn, error
    pub level: String,
    pub message: String,
    /// The tool that failed or was declined; empty for other events.
    #[serde(default)]
    pub tool: String,
    /// What it ran, short enough to count repeats by (a command such as "cargo test").
    #[serde(default)]
    pub what: String,
    /// The line of its output that says why.
    #[serde(default)]
    pub why: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Loop {
    pub what: String,
    pub detail: String,
    pub count: u32,
}

/// Money and tokens for one local calendar day (days since 1970): [cost, input, output, cache_read, cache_write].
pub type Daily = [f64; 5];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Summary {
    pub file: String,
    /// Which agent wrote the log. Empty means Claude Code.
    pub agent: String,
    pub session_id: String,
    pub cwd: String,
    pub branch: String,
    pub title: String,
    pub first: Option<DateTime<Utc>>,
    pub last: Option<DateTime<Utc>>,
    /// Stretches of activity as [start, end] in seconds since 1970; a pause over five minutes starts another.
    #[serde(default)]
    pub spans: Vec<[i64; 2]>,
    pub bytes: u64,
    /// True when every line is a subagent's (those logs belong to a parent session).
    pub sidechain_only: bool,
    pub prompts: Vec<Prompt>,
    pub steps: Vec<Step>,
    pub events: Vec<Event>,
    pub last_text: String,
    /// Pull requests, commits and pushes this session made.
    pub made: super::outcome::Made,
    pub tool_calls: u32,
    pub tool_errors: u32,
    pub bash_calls: u32,
    pub bash_errors: u32,
    pub denials: u32,
    pub edits: u32,
    pub hook_runs: u32,
    pub hook_errors: u32,
    pub api_errors: u32,
    pub compactions: u32,
    pub model_switches: u32,
    pub idle_breaks: u32,
    pub tools: HashMap<String, u32>,
    pub cmd_runs: HashMap<String, u32>,
    pub cmd_fails: HashMap<String, u32>,
    pub mcp: HashMap<String, u32>,
    pub skills: HashMap<String, u32>,
    pub hooks: HashMap<String, u32>,
    pub hook_fails: HashMap<String, u32>,
    pub files: HashMap<String, u32>,
    pub loops: Vec<Loop>,
    pub thinking_ms: f64,
    pub tool_ms: f64,
    pub wait_seconds: f64,
    pub first_edit_seconds: Option<f64>,
    pub output_tokens: u64,
    pub replies: u32,
    /// Prompt size at each model reply, at most 60 points.
    pub context: Vec<u64>,
    pub peak_context: u64,
    /// Failures per day: [shell commands, other tools, declined by you, API errors]. Key is days since 1970 (UTC).
    pub error_days: HashMap<i64, [u32; 4]>,
    // Money and tokens, estimated at list prices.
    pub cost: f64,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub models: HashMap<String, f64>,
    pub daily: HashMap<i64, Daily>,
    /// Which model messages this log has paid for, so a copy of one in a helper's log is not charged twice.
    #[serde(default)]
    pub paid: Vec<u64>,
    /// A helper's log only: each message's price parts, to be added to the session that sent the helper.
    #[serde(default)]
    pub helper_spend: Vec<Spend>,
}

/// One model message: what it was and what it used.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Spend {
    pub id: u64,
    pub model: String,
    pub day: i64,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

/// A short, stable name for a message id (FNV-1a).
fn message_key(id: &str) -> u64 {
    id.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

impl Summary {
    /// Add one message's money and tokens to the totals. Returns what it cost.
    pub fn charge(&mut self, m: &Spend) -> f64 {
        let c = pricing::cost(&m.model, m.input, m.output, m.cache_read, m.cache_write);
        self.cost += c;
        self.input += m.input;
        self.output += m.output;
        self.cache_read += m.cache_read;
        self.cache_write += m.cache_write;
        *self.models.entry(m.model.clone()).or_insert(0.0) += c;
        let d = self.daily.entry(m.day).or_insert([0.0; 5]);
        d[0] += c;
        d[1] += m.input as f64;
        d[2] += m.output as f64;
        d[3] += m.cache_read as f64;
        d[4] += m.cache_write as f64;
        c
    }
    pub fn project(&self) -> String {
        crate::base::project::project_from(&self.cwd)
    }
    pub fn active_seconds(&self) -> f64 {
        self.prompts.iter().map(|p| p.seconds).sum()
    }
    pub fn tokens(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
    pub fn is_session(&self) -> bool {
        !self.sidechain_only && (!self.prompts.is_empty() || self.tool_calls > 0)
    }
}

struct Re {
    wanted: Regex,
    blob: Regex,
}
fn re() -> &'static Re {
    static R: OnceLock<Re> = OnceLock::new();
    R.get_or_init(|| Re {
        wanted: Regex::new(r#""type":\s*"(?:assistant|user|system)""#).unwrap(),
        blob: Regex::new(r#""type":\s*"api-request-blob""#).unwrap(),
    })
}

/// Local calendar day index (days since 1970) for a timestamp.
pub fn local_day(t: DateTime<Utc>) -> i64 {
    let off = chrono::Local::now().offset().local_minus_utc() as i64;
    (t.timestamp() + off).div_euclid(86_400)
}

struct Pending {
    name: String,
    at: DateTime<Utc>,
    detail: String,
    key: String,
    command: String,
}
struct Msg {
    turn: Option<usize>,
    model: String,
    i: u64,
    o: u64,
    cr: u64,
    cw: u64,
    at: DateTime<Utc>,
}

/// Seconds of silence after which the agent counts as paused.
const PAUSE: i64 = 300;

#[derive(Default)]
struct P {
    s: Summary,
    pending: HashMap<String, Pending>,
    seen: HashSet<String>,
    reply_out: HashMap<String, u64>,
    msgs: HashMap<String, Msg>,
    last_assistant: Option<DateTime<Utc>>,
    last_model: String,
    first_prompt: Option<DateTime<Utc>>,
    replies_in_turn: HashSet<String>,
    fail_run: (String, u32),
    last_edit: (String, u32),
    contexts: Vec<u64>,
    event_n: u32,
    turn_active: f64,
    last_event: Option<DateTime<Utc>>,
    side_first: Option<DateTime<Utc>>,
    side_last: Option<DateTime<Utc>>,
    non_side_lines: u32,
    home: String,
}

impl P {
    fn tick(&mut self, ts: DateTime<Utc>) {
        if let Some(le) = self.last_event {
            self.turn_active += ((ts - le).num_milliseconds() as f64 / 1000.0).clamp(0.0, 300.0)
        }
        self.last_event = Some(ts);
        self.touch(ts);
    }
    fn touch(&mut self, ts: DateTime<Utc>) {
        let t = ts.timestamp();
        match self.s.spans.last_mut() {
            Some(last) if t - last[1] <= PAUSE => last[1] = last[1].max(t),
            _ => self.s.spans.push([t, t]),
        }
        // A session of many weeks keeps its newest stretches.
        if self.s.spans.len() > 300 {
            self.s.spans.drain(0..100);
        }
    }
    fn event(&mut self, at: DateTime<Utc>, level: &str, msg: &str) {
        self.event_n += 1;
        self.s.events.push(Event {
            id: format!("{}-{}", self.s.session_id, self.event_n),
            at,
            level: level.into(),
            message: clip(msg, 220),
            ..Default::default()
        });
        if self.s.events.len() > 90 {
            self.s.events.drain(0..30);
        }
    }
    /// An event about a tool call, so repeats of one problem can be counted together.
    fn tool_event(&mut self, at: DateTime<Utc>, level: &str, msg: &str, tool: &str, what: &str, why: String) {
        self.event(at, level, msg);
        if let Some(e) = self.s.events.last_mut() {
            e.tool = tool.into();
            e.what = clip(what, 90);
            e.why = why
        }
    }
    fn step(&mut self, st: Step) {
        self.s.steps.push(st);
        if self.s.steps.len() > 160 {
            self.s.steps.drain(0..60);
        }
    }
    fn bump(&mut self, day: DateTime<Utc>, kind: usize) {
        self.s.error_days.entry(day.timestamp().div_euclid(86_400)).or_insert([0; 4])[kind] += 1;
    }
    fn close_turn(&mut self) {
        if self.s.prompts.is_empty() {
            return;
        }
        let i = self.s.prompts.len() - 1;
        self.s.prompts[i].turns = self.replies_in_turn.len() as u32;
        self.s.prompts[i].seconds = self.turn_active;
        if !self.s.last_text.is_empty() {
            let at = self.last_assistant.unwrap_or(self.s.prompts[i].at);
            let d = clip(&self.s.last_text.clone(), 320);
            self.step(Step { at, kind: "text".into(), title: "Agent".into(), detail: d, ..Default::default() });
        }
        self.replies_in_turn.clear();
        self.turn_active = 0.0;
    }
}

fn ts_of(o: &Value) -> Option<DateTime<Utc>> {
    o.get("timestamp").and_then(Value::as_str).and_then(|t| t.parse::<DateTime<Utc>>().ok())
}
fn u(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}
fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

pub fn parse_file(path: &Path) -> Summary {
    let mut p = P {
        s: Summary { file: path.to_string_lossy().to_string(), agent: "Claude".into(), ..Default::default() },
        pending: HashMap::new(),
        seen: HashSet::new(),
        reply_out: HashMap::new(),
        msgs: HashMap::new(),
        last_assistant: None,
        last_model: String::new(),
        first_prompt: None,
        replies_in_turn: HashSet::new(),
        fail_run: (String::new(), 0),
        last_edit: (String::new(), 0),
        contexts: vec![],
        event_n: 0,
        turn_active: 0.0,
        last_event: None,
        side_first: None,
        side_last: None,
        non_side_lines: 0,
        home: dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_default(),
    };
    p.s.bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let Ok(f) = File::open(path) else { return p.s };
    let mut rd = BufReader::with_capacity(1 << 20, f);
    let mut buf: Vec<u8> = Vec::with_capacity(1 << 16);
    let r = re();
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
        line(&mut p, &o);
    }
    finish(p)
}

fn line(p: &mut P, o: &Value) {
    let Some(ty) = s(o, "type") else { return };
    let Some(ts) = ts_of(o) else { return };
    let side = o.get("isSidechain").and_then(Value::as_bool) == Some(true);
    if p.s.session_id.is_empty() {
        if let Some(id) = s(o, "sessionId") {
            p.s.session_id = id.to_string()
        }
    }
    if p.s.cwd.is_empty() {
        if let Some(c) = s(o, "cwd") {
            p.s.cwd = c.to_string()
        }
    }
    if side {
        // A subagent's messages still cost money; nothing else about them is traced.
        if ty == "assistant" {
            record_usage(p, o, ts, None, true)
        }
        // A pull request a helper opened is still this session's.
        if ty == "user" {
            super::outcome::note(&mut p.s.made, o, None, true)
        }
        p.side_first = Some(p.side_first.map_or(ts, |f| f.min(ts)));
        p.side_last = Some(p.side_last.map_or(ts, |f| f.max(ts)));
        return;
    }
    p.non_side_lines += 1;
    if let Some(b) = s(o, "gitBranch") {
        if !b.is_empty() {
            p.s.branch = b.to_string()
        }
    }
    p.s.first = Some(p.s.first.map_or(ts, |f| f.min(ts)));
    p.s.last = Some(p.s.last.map_or(ts, |f| f.max(ts)));
    match ty {
        "assistant" => assistant(p, o, ts),
        "user" => user(p, o, ts),
        "system" => system(p, o, ts),
        _ => {}
    }
}

fn record_usage(p: &mut P, o: &Value, ts: DateTime<Utc>, turn: Option<usize>, side: bool) {
    let Some(m) = o.get("message") else { return };
    let (Some(id), Some(us), Some(model)) = (s(m, "id"), m.get("usage"), s(m, "model")) else { return };
    if model == "<synthetic>" {
        return;
    }
    let out = u(us, "output_tokens");
    let key = if side { format!("side:{id}") } else { id.to_string() };
    match p.msgs.get_mut(&key) {
        Some(old) => {
            if out > old.o {
                old.o = out
            }
        }
        None => {
            p.msgs.insert(
                key,
                Msg {
                    turn: if side { None } else { turn },
                    model: model.to_string(),
                    i: u(us, "input_tokens"),
                    o: out,
                    cr: u(us, "cache_read_input_tokens"),
                    cw: u(us, "cache_creation_input_tokens"),
                    at: ts,
                },
            );
        }
    }
}

fn assistant(p: &mut P, o: &Value, ts: DateTime<Utc>) {
    let Some(m) = o.get("message") else { return };
    p.last_assistant = Some(ts);
    p.tick(ts);
    if o.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true) {
        p.s.api_errors += 1;
        p.bump(ts, 3);
        p.event(ts, "error", "The model API returned an error");
        return;
    }
    if let Some(ms) = o.get("thinkingDurationMs").and_then(Value::as_f64) {
        p.s.thinking_ms += ms
    }
    let turn = p.s.prompts.len().checked_sub(1);
    if let Some(id) = s(m, "id") {
        p.replies_in_turn.insert(id.to_string());
        if let Some(us) = m.get("usage") {
            let out = u(us, "output_tokens");
            if !p.seen.contains(id) {
                p.seen.insert(id.to_string());
                let ctx = u(us, "input_tokens") + u(us, "cache_read_input_tokens") + u(us, "cache_creation_input_tokens");
                if ctx > 0 {
                    p.contexts.push(ctx);
                    p.s.peak_context = p.s.peak_context.max(ctx);
                }
                if let Some(model) = s(m, "model") {
                    if model != "<synthetic>" {
                        if !p.last_model.is_empty() && model != p.last_model {
                            p.s.model_switches += 1
                        }
                        p.last_model = model.to_string();
                    }
                }
            }
            let e = p.reply_out.entry(id.to_string()).or_insert(0);
            *e = (*e).max(out);
        }
    }
    record_usage(p, o, ts, turn, false);
    let Some(blocks) = m.get("content").and_then(Value::as_array) else { return };
    for b in blocks {
        match s(b, "type") {
            Some("text") => {
                if let Some(t) = s(b, "text") {
                    if !t.is_empty() {
                        p.s.last_text = t.to_string()
                    }
                }
            }
            Some("tool_use") => tool_use(p, b, ts),
            _ => {}
        }
    }
}

fn tool_use(p: &mut P, b: &Value, ts: DateTime<Utc>) {
    let (Some(id), Some(name)) = (s(b, "id"), s(b, "name")) else { return };
    let empty = Value::Object(Default::default());
    let input = b.get("input").unwrap_or(&empty);
    p.s.tool_calls += 1;
    *p.s.tools.entry(name.to_string()).or_insert(0) += 1;
    let (mut detail, mut key) = (String::new(), name.to_string());
    if name.eq_ignore_ascii_case("bash") && s(input, "command").is_some() {
        let c = s(input, "command").unwrap();
        detail = clip(c, 140);
        key = command_key(c);
        p.s.bash_calls += 1;
        *p.s.cmd_runs.entry(key.clone()).or_insert(0) += 1;
    } else if let Some(fp) = s(input, "file_path") {
        detail = short_path(fp, &p.s.cwd);
        if ["Edit", "Write", "MultiEdit", "NotebookEdit"].contains(&name) {
            p.s.edits += 1;
            *p.s.files.entry(detail.clone()).or_insert(0) += 1;
            if p.s.first_edit_seconds.is_none() {
                if let Some(fpt) = p.first_prompt {
                    p.s.first_edit_seconds = Some((ts - fpt).num_milliseconds() as f64 / 1000.0)
                }
            }
            if p.last_edit.0 == detail {
                p.last_edit.1 += 1
            } else {
                if p.last_edit.1 >= 6 {
                    let (f, n) = p.last_edit.clone();
                    p.s.loops.push(Loop { what: format!("Edited the same file {n} times in a row"), detail: f, count: n })
                }
                p.last_edit = (detail.clone(), 1);
            }
        }
    } else if name.starts_with("mcp__") {
        let parts: Vec<&str> = name.split("__").collect();
        if parts.len() > 1 {
            *p.s.mcp.entry(parts[1].to_string()).or_insert(0) += 1
        }
        detail = parts.iter().skip(2).cloned().collect::<Vec<_>>().join(" ");
    } else if name == "Skill" && s(input, "skill").is_some() {
        let sk = s(input, "skill").unwrap().to_string();
        *p.s.skills.entry(sk.clone()).or_insert(0) += 1;
        detail = sk;
    } else if let Some(q) = ["pattern", "query", "description", "url"].iter().find_map(|k| s(input, k)) {
        detail = clip(q, 120)
    }
    // Whole, because `detail` is cut short and the commit is often at the end of a long command.
    let command = s(input, "command").unwrap_or_default().to_string();
    p.pending.insert(id.to_string(), Pending { name: name.to_string(), at: ts, detail, key, command });
}

fn text_of_user(m: &Value) -> Option<String> {
    match m.get("content") {
        Some(Value::String(t)) => Some(t.clone()),
        Some(Value::Array(a)) => a.iter().find(|b| s(b, "type") == Some("text")).and_then(|b| s(b, "text")).map(String::from),
        _ => None,
    }
}

fn user(p: &mut P, o: &Value, ts: DateTime<Utc>) {
    let Some(m) = o.get("message") else { return };
    let mut saw_result = false;
    if let Some(blocks) = m.get("content").and_then(Value::as_array) {
        for b in blocks {
            if s(b, "type") != Some("tool_result") {
                continue;
            }
            let Some(id) = s(b, "tool_use_id") else { continue };
            saw_result = true;
            p.tick(ts);
            let Some(pd) = p.pending.remove(id) else { continue };
            let ms = o
                .pointer("/toolUseResult/durationMs")
                .and_then(Value::as_f64)
                .unwrap_or_else(|| ((ts - pd.at).num_milliseconds() as f64).max(0.0));
            p.s.tool_ms += ms.min(3_600_000.0);
            let denied = o.get("toolDenialKind").is_some_and(|v| !v.is_null());
            let failed = b.get("is_error").and_then(Value::as_bool) == Some(true);
            let is_bash = pd.name.eq_ignore_ascii_case("bash");
            super::outcome::note(&mut p.s.made, o, is_bash.then_some(pd.command.as_str()), !failed && !denied);
            if denied {
                p.s.denials += 1;
                p.bump(ts, 2);
                p.tool_event(
                    ts,
                    "warn",
                    &format!("You declined {}: {}", pd.name, pd.detail),
                    &pd.name,
                    if is_bash { &pd.key } else { &pd.detail },
                    String::new(),
                );
            } else if failed {
                p.s.tool_errors += 1;
                p.bump(ts, if is_bash { 0 } else { 1 });
                if is_bash {
                    p.s.bash_errors += 1;
                    *p.s.cmd_fails.entry(pd.key.clone()).or_insert(0) += 1
                }
                p.tool_event(
                    ts,
                    "error",
                    &format!("{} failed: {}", pd.name, pd.detail),
                    &pd.name,
                    if is_bash { &pd.key } else { &pd.detail },
                    why(b),
                );
            }
            if is_bash {
                if failed && pd.detail == p.fail_run.0 {
                    p.fail_run.1 += 1
                } else {
                    if p.fail_run.1 >= 3 {
                        let (c, n) = p.fail_run.clone();
                        p.s.loops.push(Loop { what: format!("Re-ran the same failing command {n} times"), detail: c, count: n })
                    }
                    p.fail_run = if failed { (pd.detail.clone(), 1) } else { (String::new(), 0) };
                }
            }
            p.step(Step {
                at: pd.at,
                kind: "tool".into(),
                title: if is_bash { pd.key.clone() } else { pd.name.clone() },
                detail: pd.detail.clone(),
                ms,
                failed: failed || denied,
            });
        }
    }
    if saw_result {
        return;
    }
    if o.get("isMeta").and_then(Value::as_bool) == Some(true) || o.get("isCompactSummary").and_then(Value::as_bool) == Some(true) {
        return;
    }
    let Some(text) = text_of_user(m) else { return };
    if p.s.title.is_empty() {
        if let Some(t) = clean_title(&text) {
            p.s.title = t
        }
    }
    let Some(cleaned) = clean_prompt(&text, 400) else { return };
    p.close_turn();
    p.last_event = Some(ts);
    p.touch(ts);
    let words = cleaned.split([' ', '\n']).filter(|w| !w.is_empty()).count() as u32;
    let mut pr = Prompt { at: ts, text: cleaned.clone(), words, ..Default::default() };
    pr.names_file = names_file(&cleaned);
    if let Some(la) = p.last_assistant {
        if ts > la {
            let gap = (ts - la).num_milliseconds() as f64 / 1000.0;
            pr.wait_before = gap;
            p.s.wait_seconds += gap.min(1800.0);
            if gap > 300.0 {
                p.s.idle_breaks += 1
            }
        }
    }
    if p.first_prompt.is_none() {
        p.first_prompt = Some(ts)
    }
    let detail = pr.text.clone();
    p.s.prompts.push(pr);
    p.s.last_text.clear();
    p.step(Step { at: ts, kind: "prompt".into(), title: "You".into(), detail, ..Default::default() });
}

/// The most telling line of a failed tool's output: one shaped like an error message, else one that mentions
/// trouble, else the last. Output often echoes source code, so a bare word like "error" is weak evidence.
fn why(result: &Value) -> String {
    let text = match result.get("content") {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Array(parts)) => parts.iter().filter_map(|x| s(x, "text")).collect::<Vec<_>>().join("\n"),
        _ => return String::new(),
    };
    static SHAPED: OnceLock<regex::Regex> = OnceLock::new();
    let shaped = SHAPED.get_or_init(|| regex::Regex::new(r"^(?i:error|fatal|panic|blocked|traceback)\b|^<tool_use_error>|\b\w*(?:Error|Exception):|^error\[|command not found|no matches found|No such file or directory|(?i:permission denied)|panicked at").unwrap());
    static SAYS: OnceLock<regex::Regex> = OnceLock::new();
    let says = SAYS.get_or_init(|| {
        regex::Regex::new(
            r"(?i)\b(error|errors|failed|failure|fatal|panicked|exception|not found|denied|cannot|can't|no such|has not been|timed out)\b",
        )
        .unwrap()
    });
    let lines: Vec<&str> = text
        .lines()
        .take(400)
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("Exit code ") && !l.starts_with("Node.js v") && !l.starts_with("Traceback "))
        .collect();
    let line = lines
        .iter()
        .find(|l| shaped.is_match(l))
        .or_else(|| lines.iter().find(|l| says.is_match(l)))
        .or_else(|| lines.last())
        .copied()
        .unwrap_or("");
    clip(line.trim_start_matches("<tool_use_error>").trim_end_matches("</tool_use_error>"), 200)
}

fn names_file(t: &str) -> bool {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"[\w\-/]+\.[a-zA-Z]{1,5}\b|[\w\-]+/[\w\-]+").unwrap()).is_match(t)
}

fn system(p: &mut P, o: &Value, ts: DateTime<Utc>) {
    match s(o, "subtype") {
        Some("compact_boundary") => {
            p.s.compactions += 1;
            let pre = o.pointer("/compactMetadata/preTokens").and_then(Value::as_u64);
            p.event(ts, "info", &format!("Context was compacted{}", pre.map(|n| format!(" at {}K tokens", n / 1000)).unwrap_or_default()));
        }
        Some("api_error") => {
            p.s.api_errors += 1;
            p.bump(ts, 3);
            p.event(ts, "error", "The model API returned an error")
        }
        Some("stop_hook_summary") => {
            if let Some(infos) = o.get("hookInfos").and_then(Value::as_array) {
                for h in infos {
                    if let Some(c) = s(h, "command") {
                        *p.s.hooks.entry(clip(c, 90)).or_insert(0) += 1;
                        p.s.hook_runs += 1
                    }
                }
            }
            if let Some(errs) = o.get("hookErrors").and_then(Value::as_array) {
                p.s.hook_errors += errs.len() as u32;
                for e in errs {
                    let msg = e.as_str().map(String::from).or_else(|| s(e, "command").map(String::from)).unwrap_or_else(|| "hook".into());
                    *p.s.hook_fails.entry(clip(&msg, 90)).or_insert(0) += 1;
                    p.tool_event(ts, "error", &format!("Hook failed: {msg}"), "Hook", &msg, String::new());
                }
            }
        }
        _ => {}
    }
}

fn finish(mut p: P) -> Summary {
    p.close_turn();
    if p.fail_run.1 >= 3 {
        let (c, n) = p.fail_run.clone();
        p.s.loops.push(Loop { what: format!("Re-ran the same failing command {n} times"), detail: c, count: n })
    }
    if p.last_edit.1 >= 6 {
        let (f, n) = p.last_edit.clone();
        p.s.loops.push(Loop { what: format!("Edited the same file {n} times in a row"), detail: f, count: n })
    }
    let _ = &p.home;
    p.s.replies = p.seen.len() as u32;
    p.s.output_tokens = p.reply_out.values().sum();
    let n = p.contexts.len();
    p.s.context = if n > 60 {
        let stride = n as f64 / 60.0;
        (0..60).map(|i| p.contexts[((i as f64 * stride) as usize).min(n - 1)]).collect()
    } else {
        p.contexts.clone()
    };
    if p.s.steps.len() > 100 {
        let k = p.s.steps.len() - 100;
        p.s.steps.drain(0..k);
    }
    if p.s.events.len() > 60 {
        let k = p.s.events.len() - 60;
        p.s.events.drain(0..k);
    }
    if p.s.files.len() > 40 {
        let mut v: Vec<_> = p.s.files.drain().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.truncate(40);
        p.s.files = v.into_iter().collect();
    }
    // Money: one price per unique message, split by prompt and by day.
    let helper = p.non_side_lines == 0;
    for (key, m) in &p.msgs {
        let spend = Spend {
            id: message_key(key.strip_prefix("side:").unwrap_or(key)),
            model: m.model.clone(),
            day: local_day(m.at),
            input: m.i,
            output: m.o,
            cache_read: m.cr,
            cache_write: m.cw,
        };
        let c = p.s.charge(&spend);
        p.s.paid.push(spend.id);
        if helper {
            p.s.helper_spend.push(spend);
        }
        if let Some(t) = m.turn {
            if let Some(pr) = p.s.prompts.get_mut(t) {
                pr.cost += c;
                pr.out_tokens += m.o;
                pr.in_tokens += m.i + m.cr + m.cw;
                pr.peak_context = pr.peak_context.max(m.i + m.cr + m.cw)
            }
        }
    }
    p.s.sidechain_only = p.non_side_lines == 0;
    if p.s.first.is_none() {
        p.s.first = p.side_first
    }
    if p.s.last.is_none() {
        p.s.last = p.side_last
    }
    if p.s.session_id.is_empty() {
        p.s.session_id = Path::new(&p.s.file).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()
    }
    p.s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(lines: &[String]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sess-1.jsonl");
        let mut f = File::create(&path).unwrap();
        for l in lines {
            writeln!(f, "{l}").unwrap()
        }
        (dir, path)
    }
    fn t(sec: i64) -> String {
        (DateTime::<Utc>::from_timestamp(1_800_000_000 + sec, 0).unwrap()).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }

    fn fixture() -> Vec<String> {
        vec![
            format!(
                r#"{{"type":"user","sessionId":"sess-1","cwd":"/Users/x/app","gitBranch":"main","timestamp":"{}","message":{{"role":"user","content":"fix retry in src/billing.rs"}}}}"#,
                t(0)
            ),
            format!(
                r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m1","model":"claude-sonnet-5","usage":{{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":1000,"cache_creation_input_tokens":100}},"content":[{{"type":"tool_use","id":"t1","name":"Bash","input":{{"command":"cd app && cargo test --all"}}}}]}}}}"#,
                t(5)
            ),
            format!(
                r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m1","model":"claude-sonnet-5","usage":{{"input_tokens":10,"output_tokens":40,"cache_read_input_tokens":1000,"cache_creation_input_tokens":100}},"content":[{{"type":"text","text":"running"}}]}}}}"#,
                t(5)
            ),
            format!(
                r#"{{"type":"user","timestamp":"{}","toolUseResult":{{"durationMs":4200}},"message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"FAILED"}}]}}}}"#,
                t(10)
            ),
            format!(
                r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m2","model":"claude-sonnet-5","usage":{{"input_tokens":5,"output_tokens":20,"cache_read_input_tokens":2000,"cache_creation_input_tokens":0}},"content":[{{"type":"tool_use","id":"t2","name":"Edit","input":{{"file_path":"/Users/x/app/src/billing.rs","old_string":"a","new_string":"b"}}}}]}}}}"#,
                t(12)
            ),
            format!(
                r#"{{"type":"user","timestamp":"{}","toolDenialKind":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t2","is_error":true,"content":"no"}}]}}}}"#,
                t(14)
            ),
            format!(
                r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m3","model":"claude-sonnet-5","usage":{{"input_tokens":5,"output_tokens":9,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}},"content":[{{"type":"text","text":"Done."}}]}}}}"#,
                t(20)
            ),
            format!(r#"{{"type":"system","subtype":"compact_boundary","timestamp":"{}","compactMetadata":{{"preTokens":168000}}}}"#, t(21)),
            r#"{"type":"api-request-blob","message":{"x":"{\"type\":\"user\"}"}}"#.to_string(),
            "not json at all".to_string(),
            format!(r#"{{"type":"user","timestamp":"{}","message":{{"content":"second prompt"}}}}"#, t(400)),
            format!(
                r#"{{"type":"assistant","isSidechain":true,"timestamp":"{}","message":{{"id":"sub1","model":"claude-haiku-4","usage":{{"input_tokens":100,"output_tokens":100}},"content":[]}}}}"#,
                t(401)
            ),
        ]
    }

    #[test]
    fn a_long_pause_starts_a_new_stretch() {
        let mut p = P::default();
        let at = |s: i64| DateTime::from_timestamp(1_000_000 + s, 0).unwrap();
        for t in [0, 100, 350, 1000, 1100] {
            p.tick(at(t))
        }
        assert_eq!(p.s.spans, [[1_000_000, 1_000_350], [1_001_000, 1_001_100]]);
    }

    #[test]
    fn the_telling_line_of_an_error_is_kept() {
        let r = |c: &str| why(&serde_json::json!({ "content": c }));
        assert_eq!(r("Exit code 101\nCompiling app\nerror[E0308]: mismatched types\n  --> src/a.rs"), "error[E0308]: mismatched types");
        assert_eq!(r("Exit code 1\nsomething odd\nbye"), "bye");
        assert_eq!(r("  throw new Error(`no recipe`)\nError: no recipe for x\nNode.js v24.0.0"), "Error: no recipe for x");
        assert_eq!(r("warning: can't set that\nModuleNotFoundError: No module named 'x'"), "ModuleNotFoundError: No module named 'x'");
        assert_eq!(r("<tool_use_error>File has not been read yet.</tool_use_error>"), "File has not been read yet.");
        assert_eq!(why(&serde_json::json!({ "content": [{ "type": "text", "text": "boom" }] })), "boom");
        assert_eq!(why(&serde_json::json!({})), "");
    }

    #[test]
    fn parses_session_summary() {
        let (_d, path) = write(&fixture());
        let s = parse_file(&path);
        assert_eq!(s.session_id, "sess-1");
        assert_eq!(s.cwd, "/Users/x/app");
        assert_eq!(s.branch, "main");
        assert_eq!(s.title, "fix retry in src/billing.rs");
        assert_eq!(s.prompts.len(), 2);
        assert!(s.prompts[0].names_file);
        assert_eq!(s.prompts[0].turns, 3);
        // gaps: 0->5 (5s) 5->10 (5s) 10->12 12->14 14->20 = 20s, but the idle gap before prompt 2 is not counted
        assert!((s.prompts[0].seconds - 20.0).abs() < 0.01, "seconds {}", s.prompts[0].seconds);
        assert!((s.prompts[1].wait_before - 380.0).abs() < 0.01);
        assert_eq!(s.idle_breaks, 1);
        assert_eq!(s.tool_calls, 2);
        assert_eq!(s.tool_errors, 1);
        assert_eq!(s.bash_errors, 1);
        assert_eq!(s.denials, 1);
        assert_eq!(s.edits, 1);
        assert_eq!(s.compactions, 1);
        assert_eq!(s.cmd_fails.get("cargo test"), Some(&1));
        assert_eq!(s.files.get("src/billing.rs"), Some(&1));
        assert_eq!(s.replies, 3);
        // output tokens per message id take the max seen (40, 20, 9)
        assert_eq!(s.output_tokens, 69);
        assert_eq!(s.peak_context, 2005);
        let kinds: Vec<&str> = s.events.iter().map(|e| e.level.as_str()).collect();
        assert_eq!(kinds, vec!["error", "warn", "info"]);
        assert!(s.is_session());
    }

    #[test]
    fn costs_dedupe_messages_and_attribute_per_prompt() {
        let (_d, path) = write(&fixture());
        let s = parse_file(&path);
        // m1: 10 in, 40 out, 1000 cr, 100 cw on Sonnet; m2: 5/20/2000/0; m3: 5/9; sub1 (haiku sidechain): 100/100
        let m1 = pricing::cost("claude-sonnet-5", 10, 40, 1000, 100);
        let m2 = pricing::cost("claude-sonnet-5", 5, 20, 2000, 0);
        let m3 = pricing::cost("claude-sonnet-5", 5, 9, 0, 0);
        let sub = pricing::cost("claude-haiku-4", 100, 100, 0, 0);
        assert!((s.cost - (m1 + m2 + m3 + sub)).abs() < 1e-9);
        assert!((s.prompts[0].cost - (m1 + m2 + m3)).abs() < 1e-9);
        assert_eq!(s.prompts[0].out_tokens, 69);
        assert_eq!(s.prompts[0].in_tokens, 10 + 1000 + 100 + 5 + 2000 + 5);
        assert_eq!(s.prompts[0].peak_context, 2005);
        assert_eq!(s.models.len(), 2);
    }

    #[test]
    fn detects_loops() {
        let mut lines = vec![format!(r#"{{"type":"user","timestamp":"{}","message":{{"content":"go"}}}}"#, t(0))];
        for i in 0..4 {
            lines.push(format!(r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"a{i}","model":"claude-sonnet-5","usage":{{"input_tokens":1,"output_tokens":1}},"content":[{{"type":"tool_use","id":"b{i}","name":"Bash","input":{{"command":"make test"}}}}]}}}}"#, t(1 + i * 2)));
            lines.push(format!(r#"{{"type":"user","timestamp":"{}","message":{{"content":[{{"type":"tool_result","tool_use_id":"b{i}","is_error":true,"content":"x"}}]}}}}"#, t(2 + i * 2)));
        }
        let (_d, path) = write(&lines);
        let s = parse_file(&path);
        assert_eq!(s.loops.len(), 1);
        assert_eq!(s.loops[0].count, 4);
        assert!(s.loops[0].what.contains("same failing command"));
    }

    #[test]
    fn sidechain_only_logs_are_not_sessions() {
        let l = vec![format!(
            r#"{{"type":"assistant","isSidechain":true,"sessionId":"p","timestamp":"{}","message":{{"id":"x","model":"claude-haiku-4","usage":{{"input_tokens":10,"output_tokens":10}},"content":[]}}}}"#,
            t(0)
        )];
        let (_d, path) = write(&l);
        let s = parse_file(&path);
        assert!(s.sidechain_only);
        assert!(!s.is_session());
        assert!(s.cost > 0.0);
    }

    #[test]
    fn empty_and_missing_files_are_harmless() {
        let (_d, path) = write(&[]);
        assert!(!parse_file(&path).is_session());
        assert!(!parse_file(Path::new("/definitely/not/here.jsonl")).is_session());
    }
}
