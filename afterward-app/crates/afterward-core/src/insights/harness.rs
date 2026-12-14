//! The same context measures as Claude Code's traces, for the other agents that record the input size of each request
//! and the text each tool returned: Codex, Pi, OpenCode and Goose. Read-only.
use super::trace::{self, TraceSummary};
use super::usage::{cached, file_sig, from_ms, from_secs, goose, open_ro, opencode, parse_ts, recent_jsonl, Agent};
use crate::base::command::command_key;
use crate::base::parallel::{cores, par_map};
use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// One session or subagent run.
#[derive(Debug, Clone)]
pub struct Run {
    pub t: TraceSummary,
    pub subagent: bool,
}

#[derive(Default)]
struct Builder {
    t: TraceSummary,
    subagent: bool,
    contexts: Vec<u64>,
    /// Call id to (tool, shell command).
    pending: HashMap<String, (String, Option<String>)>,
}

fn len(s: &str) -> u64 {
    s.chars().count() as u64
}

/// Characters in a tool's answer: a string, or a list of blocks of which only the text counts.
fn text_len(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::String(s)) => len(s),
        Some(Value::Array(a)) => a.iter().filter_map(|b| b.get("text")?.as_str()).map(len).sum(),
        _ => 0,
    }
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn is_shell(name: &str) -> bool {
    let name = name.rsplit("__").next().unwrap_or(name);
    matches!(name.to_ascii_lowercase().as_str(), "bash" | "shell" | "shell_command" | "exec_command" | "local_shell")
}

/// The command in a shell tool's arguments, which may be `"ls -l"` or `["bash", "-lc", "ls -l"]`.
fn command_in(args: &Value) -> Option<String> {
    match args.get("command").or_else(|| args.get("cmd"))? {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => {
            let words: Vec<&str> = a.iter().filter_map(Value::as_str).collect();
            match words.as_slice() {
                [shell, flag, script] if shell.ends_with("sh") && flag.starts_with('-') => Some((*script).into()),
                _ => Some(words.join(" ")),
            }
        }
        _ => None,
    }
}

/// Codex runs shell commands from a small script: `tools.exec_command({cmd:"ls"})`. The first command names the call.
fn scripted_command(script: &str) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r#"exec_command\(\s*\{\s*"?cmd"?\s*:\s*["'`]"#).unwrap());
    let rest = &script[r.find(script)?.end()..];
    Some(rest.split(['"', '\'', '`', '\n', '\\']).next().unwrap_or("").to_string())
}

/// Skills these agents use by reading their `SKILL.md`.
fn skills_read(input: &str) -> impl Iterator<Item = &str> {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([A-Za-z0-9._-]+)/SKILL\.md").unwrap()).captures_iter(input).map(|c| c.get(1).unwrap().as_str())
}

impl Builder {
    fn seen(&mut self, at: DateTime<Utc>) {
        self.t.last = Some(self.t.last.map_or(at, |l| l.max(at)));
    }
    fn request(&mut self, input_tokens: u64) {
        if input_tokens > 0 {
            self.contexts.push(input_tokens);
        }
    }
    /// `args` is the tool's input as an object; `script` is input that is code rather than an object.
    fn call(&mut self, id: &str, name: &str, args: &Value, script: &str) {
        let command = scripted_command(script).or_else(|| if is_shell(name) { command_in(args) } else { None });
        let tool = if command.is_some() {
            "Shell"
        } else if name.starts_with("mcp__") {
            "MCP tools"
        } else {
            name
        };
        if name.eq_ignore_ascii_case("skill") {
            if let Some(s) = ["name", "id", "skill"].iter().find_map(|k| str_of(args, k)) {
                *self.t.skills.entry(s.into()).or_default() += 1;
            }
        }
        let written = if args.is_null() { script.to_string() } else { args.to_string() };
        for s in skills_read(&written) {
            *self.t.skills.entry(s.into()).or_default() += 1;
        }
        self.pending.insert(id.into(), (tool.into(), command.map(|c| command_key(&c))));
    }
    fn result(&mut self, id: &str, chars: u64) {
        let Some((tool, command)) = self.pending.remove(id) else { return };
        *self.t.result_chars.entry(tool).or_default() += chars;
        self.t.big_results += usize::from(chars > trace::BIG_RESULT);
        if let Some(c) = command {
            *self.t.bash_chars.entry(c).or_default() += chars;
        }
    }
    fn finish(mut self) -> Option<Run> {
        trace::set_context_sizes(&mut self.t, &self.contexts);
        self.t.peak_context = self.contexts.iter().copied().max().unwrap_or(0);
        self.t.context = trace::sample_context(&self.contexts);
        (self.t.first_context > 0).then_some(Run { t: self.t, subagent: self.subagent })
    }
}

pub fn codex_log(text: &str) -> Option<Run> {
    let mut b = Builder::default();
    // Newer versions log one usage record per response; older ones only a running count.
    let (mut records, mut counts): (Vec<u64>, Vec<u64>) = (Vec::new(), Vec::new());
    let mut responses: HashSet<String> = HashSet::new();
    let mut total = 0u64;
    for line in text.lines() {
        let Ok(o) = serde_json::from_str::<Value>(line) else { continue };
        let Some(p) = o.get("payload") else { continue };
        if let Some(at) = str_of(&o, "timestamp").and_then(parse_ts) {
            b.seen(at);
        }
        let kind = str_of(p, "type").unwrap_or("");
        match str_of(&o, "type").unwrap_or("") {
            "session_meta" => {
                if b.t.cwd.is_empty() {
                    b.t.cwd = str_of(p, "cwd").unwrap_or("").into();
                    b.subagent = p.pointer("/source/subagent").is_some();
                }
            }
            "compacted" => b.t.compactions += 1,
            "token_usage_record" => {
                let new = str_of(p, "response_id").is_none_or(|id| responses.insert(id.into()));
                if new {
                    records.extend(p.pointer("/usage/input_tokens").and_then(Value::as_u64));
                }
            }
            "event_msg" if kind == "token_count" => {
                let now = p.pointer("/info/total_token_usage/total_tokens").and_then(Value::as_u64).unwrap_or(0);
                if now != total {
                    total = now;
                    counts.extend(p.pointer("/info/last_token_usage/input_tokens").and_then(Value::as_u64));
                }
            }
            "response_item" => {
                let id = str_of(p, "call_id").unwrap_or("");
                match kind {
                    "function_call" => {
                        let args: Value = str_of(p, "arguments").and_then(|a| serde_json::from_str(a).ok()).unwrap_or_default();
                        b.call(id, str_of(p, "name").unwrap_or("tool"), &args, "");
                    }
                    "custom_tool_call" => b.call(id, str_of(p, "name").unwrap_or("tool"), &Value::Null, str_of(p, "input").unwrap_or("")),
                    "local_shell_call" => b.call(id, "shell", p.get("action").unwrap_or(&Value::Null), ""),
                    "function_call_output" | "custom_tool_call_output" | "local_shell_call_output" => {
                        b.result(id, text_len(p.get("output")))
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    for n in if records.is_empty() { counts } else { records } {
        b.request(n);
    }
    b.finish()
}

pub fn pi_log(text: &str) -> Option<Run> {
    let mut b = Builder::default();
    for line in text.lines() {
        let Ok(o) = serde_json::from_str::<Value>(line) else { continue };
        if let Some(at) = str_of(&o, "timestamp").and_then(parse_ts) {
            b.seen(at);
        }
        match str_of(&o, "type").unwrap_or("") {
            "session" => b.t.cwd = str_of(&o, "cwd").unwrap_or("").into(),
            "compaction" => b.t.compactions += 1,
            _ => {}
        }
        let Some(m) = o.get("message") else { continue };
        let blocks = || m.get("content").and_then(Value::as_array).into_iter().flatten();
        match str_of(m, "role").unwrap_or("") {
            "assistant" => {
                if let Some(u) = m.get("usage") {
                    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    b.request(n("input") + n("cacheRead") + n("cacheWrite"));
                }
                for c in blocks().filter(|c| str_of(c, "type") == Some("toolCall")) {
                    let args = c.get("arguments").unwrap_or(&Value::Null);
                    b.call(str_of(c, "id").unwrap_or(""), str_of(c, "name").unwrap_or("tool"), args, "");
                }
            }
            "toolResult" => b.result(str_of(m, "toolCallId").unwrap_or(""), text_len(m.get("content"))),
            // A skill you asked for by name is pasted into your message.
            "user" => {
                let pasted = blocks().filter_map(|c| str_of(c, "text")).chain(str_of(m, "content"));
                for name in pasted.filter_map(|t| t.strip_prefix("<skill name=\"")?.split('"').next()) {
                    *b.t.skills.entry(name.into()).or_default() += 1;
                }
            }
            _ => {}
        }
    }
    b.finish()
}

fn jsonl_runs(kind: &'static str, roots: &[PathBuf], days: i64, parse: fn(&str) -> Option<Run>) -> Vec<Run> {
    let files: Vec<PathBuf> = roots.iter().flat_map(|r| recent_jsonl(r, days)).collect();
    let parsed = par_map(&files, cores(), |p| {
        cached(kind, p, file_sig(p), || {
            let mut run = parse(&String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()));
            if let Some(r) = &mut run {
                r.t.file = p.to_string_lossy().into();
            }
            run
        })
    });
    parsed.into_iter().filter_map(|r| (*r).clone()).collect()
}

/// A database and its write-ahead log, which changes on its own.
fn db_sig(p: &Path) -> String {
    format!("{}|{}", file_sig(p), file_sig(Path::new(&format!("{}-wal", p.display()))))
}

pub fn opencode_db(path: &Path, since_ms: i64) -> Vec<Run> {
    let Some(db) = open_ro(path) else { return vec![] };
    let mut runs: HashMap<String, Builder> = HashMap::new();
    let sql = "SELECT id, COALESCE(directory, ''), parent_id FROM session_v2";
    let Ok(mut st) = db.prepare(sql) else { return vec![] };
    let heads = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)));
    for (id, cwd, parent) in heads.into_iter().flatten().flatten() {
        let mut b = Builder { subagent: parent.is_some(), ..Default::default() };
        b.t.cwd = cwd;
        b.t.file = format!("{}#{id}", path.display());
        runs.insert(id, b);
    }
    let sql = "SELECT session_id, type, time_created, data FROM session_message
        WHERE type IN ('assistant', 'compaction') AND session_id IN (SELECT session_id FROM session_message WHERE time_created >= ?1)
        ORDER BY session_id, seq";
    let Ok(mut st) = db.prepare(sql) else { return vec![] };
    let Ok(mut rows) = st.query([since_ms]) else { return vec![] };
    while let Ok(Some(r)) = rows.next() {
        let (Ok(sid), Ok(kind), Ok(ms), Ok(data)) =
            (r.get::<_, String>(0), r.get::<_, String>(1), r.get::<_, i64>(2), r.get::<_, String>(3))
        else {
            continue;
        };
        let Some(b) = runs.get_mut(&sid) else { continue };
        if let Some(at) = from_ms(ms as f64) {
            b.seen(at);
        }
        if kind == "compaction" {
            b.t.compactions += 1;
            continue;
        }
        let Ok(m) = serde_json::from_str::<Value>(&data) else { continue };
        let n = |k: &str| m.pointer(k).and_then(Value::as_u64).unwrap_or(0);
        b.request(n("/tokens/input") + n("/tokens/cache/read") + n("/tokens/cache/write"));
        opencode_tools(b, m.get("content"));
    }
    // Replies still being written keep their tool calls in parts.
    if let Ok(mut st) = db.prepare("SELECT session_id, data FROM session_part") {
        let parts = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)));
        for (sid, data) in parts.into_iter().flatten().flatten() {
            if let (Some(b), Ok(v)) = (runs.get_mut(&sid), serde_json::from_str::<Value>(&data)) {
                opencode_tools(b, Some(&Value::Array(vec![v])));
            }
        }
    }
    runs.into_values().filter_map(Builder::finish).collect()
}

fn opencode_tools(b: &mut Builder, content: Option<&Value>) {
    for c in content.and_then(Value::as_array).into_iter().flatten().filter(|c| str_of(c, "type") == Some("tool")) {
        let id = str_of(c, "id").unwrap_or("");
        let args = c.pointer("/state/input").unwrap_or(&Value::Null);
        b.call(id, str_of(c, "name").unwrap_or("tool"), args, "");
        b.result(id, text_len(c.pointer("/state/content")));
    }
}

pub fn goose_db(path: &Path, since: i64) -> Vec<Run> {
    let Some(db) = open_ro(path) else { return vec![] };
    let mut runs: HashMap<String, Builder> = HashMap::new();
    let Ok(mut st) = db.prepare("SELECT id, COALESCE(working_dir, ''), parent_session_id, session_type FROM sessions") else {
        return vec![];
    };
    let heads = st.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?))
    });
    for (id, cwd, parent, kind) in heads.into_iter().flatten().flatten() {
        let mut b = Builder { subagent: parent.is_some() || kind.as_deref() == Some("sub_agent"), ..Default::default() };
        b.t.cwd = cwd;
        b.t.file = format!("{}#{id}", path.display());
        runs.insert(id, b);
    }
    let ledger = "SELECT session_id, created_timestamp, COALESCE(input_tokens, 0) + COALESCE(cache_read_tokens, 0)
        + COALESCE(cache_write_tokens, 0), COALESCE(is_compaction, 0) FROM usage_ledger ORDER BY id";
    if let Ok(mut st) = db.prepare(ledger) {
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)));
        for (sid, at, tokens, compaction) in rows.into_iter().flatten().flatten() {
            let Some(b) = runs.get_mut(&sid) else { continue };
            if let Some(at) = from_secs(at) {
                b.seen(at);
            }
            if compaction != 0 {
                b.t.compactions += 1;
            } else {
                b.request(tokens.max(0) as u64);
            }
        }
    }
    let sql = "SELECT session_id, content_json FROM messages WHERE created_timestamp >= ?1 ORDER BY id";
    if let Ok(mut st) = db.prepare(sql) {
        let rows = st.query_map([since], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)));
        for (sid, data) in rows.into_iter().flatten().flatten() {
            let (Some(b), Ok(Value::Array(blocks))) = (runs.get_mut(&sid), serde_json::from_str::<Value>(&data)) else { continue };
            for c in &blocks {
                let id = str_of(c, "id").unwrap_or("");
                match str_of(c, "type") {
                    Some("toolRequest") => {
                        let call = c.pointer("/toolCall/value").unwrap_or(&Value::Null);
                        let args = call.get("arguments").unwrap_or(&Value::Null);
                        b.call(id, str_of(call, "name").unwrap_or("tool"), args, "");
                    }
                    Some("toolResponse") => b.result(id, text_len(c.pointer("/toolResult/value/content"))),
                    _ => {}
                }
            }
        }
    }
    runs.into_values().filter_map(Builder::finish).collect()
}

/// The agents measured here. Claude Code is measured from its traces.
pub const MEASURED: [Agent; 4] = [Agent::Codex, Agent::Pi, Agent::OpenCode, Agent::Goose];

/// Every run of `agent` with activity in the days the traces cover. Always the same stretch, because databases are cached
/// by their contents alone.
pub fn load(agent: Agent, home: &Path) -> Vec<Run> {
    let days = trace::DAYS;
    let since = Utc::now() - chrono::Duration::days(days);
    match agent {
        Agent::Codex => {
            jsonl_runs("context-codex", &[home.join(".codex/sessions"), home.join(".codex/archived_sessions")], days, codex_log)
        }
        Agent::Pi => jsonl_runs("context-pi", &[home.join(".pi/agent/sessions")], days, pi_log),
        Agent::OpenCode => {
            let p = opencode::db_path(home);
            if !p.exists() {
                return vec![];
            }
            (*cached("context-opencode", &p, db_sig(&p), || opencode_db(&p, since.timestamp_millis()))).clone()
        }
        Agent::Goose => {
            let p = goose::db_path(home);
            if !p.exists() {
                return vec![];
            }
            (*cached("context-goose", &p, db_sig(&p), || goose_db(&p, since.timestamp()))).clone()
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lines(v: &[Value]) -> String {
        v.iter().map(|l| format!("{l}\n")).collect()
    }

    #[test]
    fn codex_counts_each_response_once_and_names_scripted_commands() {
        let at = "2026-12-10T10:00:00Z";
        let item = |kind: &str, payload: Value| json!({"timestamp": at, "type": kind, "payload": payload});
        let usage = |id: &str, n: u64| item("token_usage_record", json!({"response_id": id, "usage": {"input_tokens": n}}));
        let run = codex_log(&lines(&[
            item("session_meta", json!({"cwd": "/w/p", "source": {"subagent": {}}})),
            usage("r1", 1000),
            usage("r1", 1000),
            item(
                "response_item",
                json!({"type": "custom_tool_call", "call_id": "a", "name": "exec",
                "input": "text(await tools.exec_command({cmd:\"cd /w && sed -n 1p skills/ship/SKILL.md\"}))"}),
            ),
            item("response_item", json!({"type": "custom_tool_call_output", "call_id": "a", "output": [{"type": "input_text", "text": "1234"}]})),
            item(
                "response_item",
                json!({"type": "function_call", "call_id": "b", "name": "shell", "arguments": "{\"command\":[\"bash\",\"-lc\",\"grep -r x .\"]}"}),
            ),
            item("response_item", json!({"type": "function_call_output", "call_id": "b", "output": "12"})),
            item("compacted", json!({})),
            usage("r2", 500),
            item("event_msg", json!({"type": "token_count", "info": {"total_token_usage": {"total_tokens": 9}, "last_token_usage": {"input_tokens": 9}}})),
        ]))
        .unwrap();
        assert!(run.subagent);
        assert_eq!((run.t.first_context, run.t.sent_context, run.t.resent_start, run.t.compactions), (1000, 1500, 500, 1));
        assert_eq!(run.t.result_chars["Shell"], 6);
        assert_eq!((run.t.bash_chars["sed"], run.t.bash_chars["grep"]), (4, 2));
        assert_eq!(run.t.skills["ship"], 1);
    }

    #[test]
    fn pi_reads_usage_results_and_skills() {
        let at = "2026-12-10T10:00:00Z";
        let msg = |m: Value| json!({"type": "message", "timestamp": at, "message": m});
        let run = pi_log(&lines(&[
            json!({"type": "session", "timestamp": at, "cwd": "/w/p"}),
            msg(json!({"role": "user", "content": [{"type": "text", "text": "<skill name=\"tidy\" location=\"x\">"}]})),
            msg(json!({"role": "assistant", "usage": {"input": 10, "cacheRead": 80, "cacheWrite": 10},
                "content": [{"type": "toolCall", "id": "a", "name": "bash", "arguments": {"command": "cat f"}}]})),
            msg(json!({"role": "toolResult", "toolCallId": "a", "content": [{"type": "text", "text": "abc"}, {"type": "image"}]})),
        ]))
        .unwrap();
        assert!(!run.subagent);
        assert_eq!((run.t.first_context, run.t.result_chars["Shell"], run.t.bash_chars["cat"]), (100, 3, 3));
        assert_eq!(run.t.skills["tidy"], 1);
    }

    #[test]
    fn opencode_reads_messages_and_tells_subagents_apart() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("opencode.db");
        let db = rusqlite::Connection::open(&p).unwrap();
        db.execute_batch(
            "CREATE TABLE session_v2 (id TEXT, directory TEXT, parent_id TEXT);
             CREATE TABLE session_message (session_id TEXT, type TEXT, seq INTEGER, time_created INTEGER, data TEXT);
             CREATE TABLE session_part (session_id TEXT, data TEXT);",
        )
        .unwrap();
        db.execute_batch("INSERT INTO session_v2 VALUES ('a', '/w', NULL), ('b', '/w', 'a');").unwrap();
        let reply = json!({"tokens": {"input": 70, "cache": {"read": 30, "write": 0}},
            "content": [{"type": "tool", "id": "t", "name": "skill", "state": {"input": {"id": "show"}, "content": [{"type": "text", "text": "hello"}]}}]});
        for sid in ["a", "b"] {
            db.execute("INSERT INTO session_message VALUES (?1, 'assistant', 1, 1000, ?2)", [sid, &reply.to_string()]).unwrap();
        }
        let mut runs = opencode_db(&p, 0);
        runs.sort_by_key(|r| r.subagent);
        assert_eq!(runs.iter().map(|r| r.subagent).collect::<Vec<_>>(), [false, true]);
        assert_eq!((runs[0].t.first_context, runs[0].t.result_chars["skill"], runs[0].t.skills["show"]), (100, 5, 1));
    }

    #[test]
    fn goose_reads_the_ledger_and_tool_blocks() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sessions.db");
        let db = rusqlite::Connection::open(&p).unwrap();
        db.execute_batch(
            "CREATE TABLE sessions (id TEXT, working_dir TEXT, parent_session_id TEXT, session_type TEXT);
             CREATE TABLE usage_ledger (id INTEGER PRIMARY KEY, session_id TEXT, created_timestamp INTEGER, input_tokens INTEGER,
                cache_read_tokens INTEGER, cache_write_tokens INTEGER, is_compaction INTEGER);
             CREATE TABLE messages (id INTEGER PRIMARY KEY, session_id TEXT, created_timestamp INTEGER, content_json TEXT);
             INSERT INTO sessions VALUES ('s', '/w', NULL, 'user');
             INSERT INTO usage_ledger VALUES (1, 's', 100, 40, 0, 0, 0), (2, 's', 101, 900, 0, 0, 1), (3, 's', 102, 60, 0, 0, 0);",
        )
        .unwrap();
        let blocks = json!([{"type": "toolRequest", "id": "t", "toolCall": {"value": {"name": "developer__shell", "arguments": {"command": "ls"}}}},
            {"type": "toolResponse", "id": "t", "toolResult": {"value": {"content": [{"type": "text", "text": "ab"}]}}}]);
        db.execute("INSERT INTO messages VALUES (1, 's', 100, ?1)", [blocks.to_string()]).unwrap();
        let runs = goose_db(&p, 0);
        assert_eq!((runs[0].t.first_context, runs[0].t.sent_context, runs[0].t.compactions), (40, 100, 1));
        assert_eq!(runs[0].t.bash_chars["ls"], 2);
    }
}
