//! OpenCode keeps every session in one SQLite database, which is only ever opened read-only here.
//! A session's id in the app is "<database>#<session id>", so nothing that moves or deletes log files can act on it.
use super::clean::{clean_prompt, clean_title, clip, clip_head, clip_tail, short_path};
use super::detail::{self, Detail, FileEdit, Helper, HelperStep, ModelCost, Request, Span, Turn};
use super::index::Session;
use super::live::Tail;
use super::outcome::{self, PrRef};
use super::parse::{local_day, Event, Prompt, Summary};
use crate::base::command::command_key;
use crate::insights::usage::{open_ro, Agent, UsageRow};
use chrono::{DateTime, Utc};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

pub const NAME: &str = "OpenCode";

pub fn db_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| crate::insights::usage::opencode::db_path(&h)).filter(|p| p.exists())
}

/// The session a file argument names, when it is a session of `db` and nothing else.
pub fn session_in(file: &str, db: &Path) -> Option<String> {
    let id = file.strip_prefix(&*db.to_string_lossy())?.strip_prefix('#')?;
    (!id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')).then(|| id.to_string())
}

fn file_id(db: &Path, id: &str) -> String {
    format!("{}#{id}", db.display())
}

struct Head {
    id: String,
    parent: Option<String>,
    directory: String,
    title: String,
    agent: String,
    stamp: (i64, i64),
    bytes: u64,
}

fn heads(con: &Connection, since_ms: i64) -> Vec<Head> {
    let sql = "SELECT s.id, s.parent_id, s.directory, COALESCE(s.title, ''), COALESCE(s.agent, ''), COUNT(m.id), MAX(m.time_updated), SUM(LENGTH(m.data))
        FROM session_v2 s JOIN session_message m ON m.session_id = s.id GROUP BY s.id HAVING MAX(m.time_updated) >= ?1";
    let Ok(mut st) = con.prepare(sql) else { return vec![] };
    let found = st.query_map([since_ms], |r| {
        Ok(Head {
            id: r.get(0)?,
            parent: r.get(1)?,
            directory: r.get(2)?,
            title: r.get(3)?,
            agent: r.get(4)?,
            stamp: (r.get(5)?, r.get(6)?),
            bytes: r.get::<_, i64>(7)?.max(0) as u64,
        })
    });
    let mut all: Vec<Head> = found.map(|rows| rows.flatten().collect()).unwrap_or_default();
    // A reply still being written changes its parts before its message.
    if let Ok(mut st) = con.prepare("SELECT session_id, COUNT(*), MAX(time_updated) FROM session_part GROUP BY session_id") {
        let parts: HashMap<String, (i64, i64)> =
            st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?)))).map(|rows| rows.flatten().collect()).unwrap_or_default();
        for h in &mut all {
            if let Some((n, at)) = parts.get(&h.id) {
                h.stamp = (h.stamp.0 + n, h.stamp.1.max(*at))
            }
        }
    }
    all
}

struct Message {
    kind: String,
    at: DateTime<Utc>,
    data: Value,
}

fn messages(con: &Connection, id: &str) -> Vec<Message> {
    let Ok(mut st) = con.prepare_cached("SELECT id, type, time_created, data FROM session_message WHERE session_id = ?1 AND type IN ('user', 'assistant', 'compaction') ORDER BY seq") else { return vec![] };
    let found = st.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?)));
    let Ok(rows) = found else { return vec![] };
    let mut parts = parts(con, id);
    rows.flatten()
        .filter_map(|(message, kind, ms, data)| {
            let mut data: Value = serde_json::from_str(&data).ok()?;
            // Newer versions leave the reply's content empty and keep each piece of it in its own row.
            if let Some(found) = parts.remove(&message) {
                if data.get("content").and_then(Value::as_array).is_none_or(Vec::is_empty) {
                    data.as_object_mut()?.insert("content".into(), Value::Array(found));
                }
            }
            Some(Message { kind, at: DateTime::from_timestamp_millis(ms)?, data })
        })
        .collect()
}

/// Pieces of replies by message, in order. Older databases have no such table.
fn parts(con: &Connection, id: &str) -> HashMap<String, Vec<Value>> {
    let mut out: HashMap<String, Vec<Value>> = HashMap::new();
    let Ok(mut st) = con.prepare_cached("SELECT message_id, data FROM session_part WHERE session_id = ?1 ORDER BY message_id, ordinal")
    else {
        return out;
    };
    let Ok(rows) = st.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) else { return out };
    for (message, data) in rows.flatten() {
        if let Ok(v) = serde_json::from_str(&data) {
            out.entry(message).or_default().push(v)
        }
    }
    out
}

// MARK: one log, from messages

/// A tool call in the words the Claude reader uses, so both are described the same way.
fn call_of(name: &str, input: &Value) -> (String, Value) {
    let name = match name {
        "bash" | "shell" => "Bash",
        "read" => "Read",
        "edit" | "patch" => "Edit",
        "write" => "Write",
        "grep" => "Grep",
        "glob" => "Glob",
        "task" | "subagent" => "Task",
        "skill" => "Skill",
        "todowrite" => "TodoWrite",
        "question" => "AskUserQuestion",
        "webfetch" => "WebFetch",
        "websearch" => "WebSearch",
        other => other,
    };
    let mut input = input.clone();
    if let Some(o) = input.as_object_mut() {
        for (from, to) in [("filePath", "file_path"), ("oldString", "old_string"), ("newString", "new_string")] {
            if let Some(v) = o.remove(from) {
                o.insert(to.into(), v);
            }
        }
        // `path` is the file for these; for a search it is only where to look.
        if matches!(name, "Read" | "Edit" | "Write") && !o.contains_key("file_path") {
            if let Some(v) = o.remove("path") {
                o.insert("file_path".into(), v);
            }
        }
        if name == "Task" {
            if let Some(v) = o.remove("agent") {
                o.insert("subagent_type".into(), v);
            }
        }
        if name == "Skill" {
            if let Some(v) = o.remove("name") {
                o.insert("skill".into(), v);
            }
        }
    }
    (name.to_string(), input)
}

/// Lines added and removed by a replacement, not counting the unchanged lines around it.
fn changed(old: &str, new: &str) -> (u32, u32) {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    ((b.len() - head - tail) as u32, (a.len() - head - tail) as u32)
}

fn num(v: &Value, path: &str) -> u64 {
    v.pointer(path).and_then(|n| n.as_f64()).unwrap_or(0.0).max(0.0) as u64
}

fn request(turn: usize, m: &Message, to: DateTime<Utc>) -> Option<Request> {
    let (input, output) = (num(&m.data, "/tokens/input"), num(&m.data, "/tokens/output"));
    let (read, write) = (num(&m.data, "/tokens/cache/read"), num(&m.data, "/tokens/cache/write"));
    if input + output + read + write == 0 {
        return None;
    }
    let text = |p: &str| m.data.pointer(p).and_then(Value::as_str).unwrap_or_default();
    let model = match text("/model/providerID") {
        "" => text("/model/id").to_string(),
        provider => format!("{provider}/{}", text("/model/id")),
    };
    // Priced the way Budgets prices it: what the provider charged when it said, else list prices.
    let mut row = UsageRow::new(Agent::OpenCode, crate::insights::usage::local_day(m.at), &model, "", "", input, output, read, write);
    row.cost_override = m.data.get("cost").and_then(Value::as_f64).filter(|c| *c > 0.0);
    let p = row.cost_parts();
    Some(Request {
        turn,
        from: m.at,
        at: to,
        model,
        input,
        output,
        cache_read: read,
        cache_write: write,
        cost: p.total(),
        cost_input: p.input,
        cost_output: p.output,
        cost_read: p.cache_read,
        cost_write: p.cache_write,
        ..Default::default()
    })
}

#[derive(Default)]
struct Log {
    d: Detail,
    files: HashMap<String, FileEdit>,
}

fn read_log(messages: &[Message], cwd: &str) -> Log {
    let mut log = Log::default();
    let d = &mut log.d;
    let (mut span_id, mut active, mut last_event) = (0u32, 0.0f64, None::<DateTime<Utc>>);
    let mut say: Option<String> = None;
    let mut tick = |active: &mut f64, at: DateTime<Utc>| {
        if let Some(before) = last_event {
            *active += ((at - before).num_milliseconds() as f64 / 1000.0).clamp(0.0, 300.0)
        }
        last_event = Some(at);
    };
    for m in messages {
        match m.kind.as_str() {
            "compaction" => d.compactions.push(m.at),
            "user" => {
                let shown =
                    m.data.pointer("/metadata/displayText").and_then(Value::as_str).or_else(|| m.data.get("text").and_then(Value::as_str));
                let Some(prompt) = shown.and_then(|t| clean_prompt(t, 6000)) else { continue };
                if let Some(t) = d.turns.last_mut() {
                    t.seconds = active
                }
                active = 0.0;
                tick(&mut 0.0, m.at);
                say = None;
                d.turns.push(Turn { id: d.turns.len(), at: m.at, prompt, ..Default::default() });
            }
            _ => {
                if d.turns.is_empty() {
                    d.turns.push(Turn { at: m.at, prompt: "Session start".into(), ..Default::default() })
                }
                let done =
                    m.data.pointer("/time/completed").and_then(Value::as_i64).and_then(DateTime::from_timestamp_millis).unwrap_or(m.at);
                tick(&mut active, m.at);
                tick(&mut active, done);
                let t = d.turns.len() - 1;
                let at_request = request(t, m, done).map(|q| {
                    let turn = &mut d.turns[t];
                    turn.replies += 1;
                    turn.peak_context = turn.peak_context.max(q.input + q.cache_read + q.cache_write);
                    d.requests.push(q);
                    d.requests.len() - 1
                });
                for part in m.data.get("content").and_then(Value::as_array).into_iter().flatten() {
                    match part.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            if let Some(text) = part.get("text").and_then(Value::as_str).filter(|t| !t.trim().is_empty()) {
                                d.turns[t].reply = clip_head(text, 6000);
                                say = Some(clip_head(text.trim(), 600));
                            }
                        }
                        Some("tool") => {
                            span_id += 1;
                            let span = span_of(part, cwd, span_id, t, m.at, say.take().unwrap_or_default(), &mut log.files);
                            if let Some(q) = at_request {
                                d.requests[q].tools += 1
                            }
                            d.turns[t].spans.push(span);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    if let Some(t) = d.turns.last_mut() {
        t.seconds = active
    }
    log
}

fn span_of(
    part: &Value,
    cwd: &str,
    id: u32,
    turn: usize,
    said_at: DateTime<Utc>,
    say: String,
    files: &mut HashMap<String, FileEdit>,
) -> Span {
    let empty = json!({});
    let (name, input) = call_of(part.get("name").and_then(Value::as_str).unwrap_or("tool"), part.pointer("/state/input").unwrap_or(&empty));
    let act = detail::describe(&name, &input, cwd);
    let text = |k: &str| input.get(k).and_then(Value::as_str);
    let time = |k: &str| part.pointer(&format!("/time/{k}")).and_then(Value::as_i64).and_then(DateTime::from_timestamp_millis);
    let at = time("created").unwrap_or(said_at);
    let failed = part.pointer("/state/status").and_then(Value::as_str) == Some("error");
    let (mut added, mut removed) = (0, 0);
    let mut body = String::new();
    if name == "Bash" {
        body = text("command").unwrap_or_default().to_string()
    } else if let Some(path) = text("file_path") {
        let short = short_path(path, cwd);
        body = short.clone();
        if let (Some(old), Some(new)) = (text("old_string"), text("new_string")) {
            if !failed {
                (added, removed) = changed(old, new)
            }
            body = format!("{body}\n\n− {}\n\n+ {}", clip_head(old, 700), clip_head(new, 700));
        }
        if !failed && (name == "Edit" || name == "Write") {
            let f = files.entry(short.clone()).or_insert_with(|| FileEdit { path: short, ..Default::default() });
            f.edits += 1;
            f.added += added;
            f.removed += removed;
        }
    }
    if body.is_empty() {
        body = serde_json::to_string_pretty(&input).unwrap_or_default()
    }
    let mut output = part
        .pointer("/state/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    if failed {
        let error = part.pointer("/state/error");
        let why = error.and_then(|e| e.as_str().or_else(|| e.get("message").and_then(Value::as_str))).unwrap_or_default();
        output = [why, &output].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("\n");
    }
    Span {
        id,
        turn,
        name,
        title: clip_head(&act.title, 100),
        input: clip_head(&body, 2500),
        output: clip_tail(&output, 2500),
        at,
        ms: time("completed").map(|end| (end - at).num_milliseconds().max(0) as f64).unwrap_or(0.0),
        failed,
        kind: act.kind,
        target: clip(&act.target, 200),
        key: act.key,
        say,
        added,
        removed,
        ..Default::default()
    }
}

// MARK: one session in full

/// The whole trace: the session's own prompts and tool calls, and those of the helpers it started.
pub fn detail(db: &Path, id: &str) -> Detail {
    let Some(con) = open_ro(db) else { return Detail::default() };
    let all = heads(&con, 0);
    let Some(head) = all.iter().find(|h| h.id == id) else { return Detail::default() };
    let Log { mut d, mut files } = read_log(&messages(&con, id), &head.directory);
    for child in all.iter().filter(|h| h.parent.as_deref() == Some(id)) {
        if d.turns.is_empty() {
            break;
        }
        let log = read_log(&messages(&con, &child.id), &child.directory);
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
        let Some(from) = log.d.turns.first().map(|t| t.at) else { continue };
        let to = log.d.requests.iter().map(|q| q.at).chain(steps.iter().map(|s| s.at)).max().unwrap_or(from);
        let turn = d.turns.iter().rposition(|t| t.at <= from).unwrap_or(0);
        let index = d.helpers.len();
        let mut helper = Helper { turn, label: clip(&child.title, 120), role: child.agent.clone(), from, to, steps, ..Default::default() };
        for q in log.d.requests {
            helper.requests += 1;
            helper.input += q.input;
            helper.output += q.output;
            helper.cache_read += q.cache_read;
            helper.cache_write += q.cache_write;
            helper.cost += q.cost;
            helper.model = q.model.clone();
            d.requests.push(Request { turn, helper: Some(index), ..q });
        }
        d.helpers.push(helper);
        for (path, f) in log.files {
            let into = files.entry(path.clone()).or_insert_with(|| FileEdit { path, ..Default::default() });
            into.edits += f.edits;
            into.added += f.added;
            into.removed += f.removed;
        }
    }
    d.requests.sort_by_key(|q| q.at);
    let mut models: HashMap<String, ModelCost> = HashMap::new();
    for q in &d.requests {
        let t = &mut d.turns[q.turn];
        t.cost += q.cost;
        t.out_tokens += q.output;
        t.in_tokens += q.input + q.cache_read + q.cache_write;
        let m = models.entry(q.model.clone()).or_insert_with(|| ModelCost { model: q.model.clone(), ..Default::default() });
        m.input += q.input;
        m.output += q.output;
        m.cache_read += q.cache_read;
        m.cache_write += q.cache_write;
        m.cost += q.cost;
    }
    detail::finish(&mut d, files.into_values().collect(), models.into_values().collect());
    d
}

// MARK: summaries for the lists

fn summarise(db: &Path, head: &Head, messages: &[Message]) -> Summary {
    let log = read_log(messages, &head.directory);
    let mut s = Summary {
        file: file_id(db, &head.id),
        agent: NAME.into(),
        session_id: head.id.clone(),
        cwd: head.directory.clone(),
        bytes: head.bytes,
        ..Default::default()
    };
    for m in messages {
        let done = m.data.pointer("/time/completed").and_then(Value::as_i64).and_then(DateTime::from_timestamp_millis).unwrap_or(m.at);
        s.first = Some(s.first.map_or(m.at, |f| f.min(m.at)));
        s.last = Some(s.last.map_or(done, |l| l.max(done)));
        for at in [m.at.timestamp(), done.timestamp()] {
            match s.spans.last_mut() {
                Some(span) if at - span[1] <= 300 => span[1] = span[1].max(at),
                _ => s.spans.push([at, at]),
            }
        }
        if let Some(error) = m.data.get("error").filter(|e| !e.is_null() && m.kind == "assistant") {
            let why = error.as_str().or_else(|| error.get("message").and_then(Value::as_str)).unwrap_or("The model request failed");
            s.api_errors += 1;
            s.error_days.entry(m.at.timestamp().div_euclid(86_400)).or_insert([0; 4])[3] += 1;
            s.events.push(Event {
                id: format!("{}-{}", head.id, s.events.len()),
                at: m.at,
                level: "error".into(),
                message: clip(why, 220),
                ..Default::default()
            });
        }
    }
    let mut ended: Option<DateTime<Utc>> = None;
    for t in &log.d.turns {
        let wait = ended.map_or(0.0, |e| ((t.at - e).num_milliseconds() as f64 / 1000.0).max(0.0));
        ended = Some(t.at + chrono::Duration::milliseconds((t.seconds * 1000.0) as i64));
        if t.prompt != "Session start" {
            s.wait_seconds += wait;
            s.prompts.push(Prompt {
                at: t.at,
                text: clip(&t.prompt, 600),
                words: t.prompt.split_whitespace().count() as u32,
                turns: t.replies,
                seconds: t.seconds,
                wait_before: wait,
                ..Default::default()
            });
        }
        if !t.reply.is_empty() {
            s.last_text = clip(&t.reply, 700)
        }
        for sp in &t.spans {
            s.tool_calls += 1;
            s.tool_ms += sp.ms;
            *s.tools.entry(sp.name.clone()).or_default() += 1;
            let shell = sp.kind == "shell";
            let command = if shell { sp.input.as_str() } else { "" };
            if shell {
                s.bash_calls += 1;
                *s.cmd_runs.entry(command_key(command)).or_default() += 1
            }
            if sp.kind == "edit" && !sp.failed {
                s.edits += 1
            }
            if sp.failed {
                s.tool_errors += 1;
                if shell {
                    s.bash_errors += 1;
                    *s.cmd_fails.entry(command_key(command)).or_default() += 1
                }
                s.error_days.entry(sp.at.timestamp().div_euclid(86_400)).or_insert([0; 4])[usize::from(!shell)] += 1;
                let what = if shell { command_key(command) } else { sp.name.clone() };
                let why = sp.output.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
                s.events.push(Event {
                    id: format!("{}-{}", head.id, s.events.len()),
                    at: sp.at,
                    level: "error".into(),
                    message: clip(&format!("{what} failed: {why}"), 220),
                    tool: sp.name.clone(),
                    what: clip(&what, 90),
                    why: clip(why, 220),
                });
            }
            if shell {
                outcome::note(&mut s.made, &Value::Null, Some(command), !sp.failed);
                if !sp.failed && command.contains("gh pr create") {
                    if let Some(pr) = pr_in(&sp.output) {
                        if !s.made.prs.iter().any(|p| p.url == pr.url) {
                            s.made.prs.push(pr)
                        }
                    }
                }
            }
        }
    }
    if s.events.len() > 90 {
        s.events.drain(0..s.events.len() - 90);
    }
    s.files = log.files.into_values().map(|f| (f.path, f.edits)).collect();
    s.compactions = log.d.compactions.len() as u32;
    for q in &log.d.requests {
        s.replies += 1;
        s.input += q.input;
        s.output += q.output;
        s.cache_read += q.cache_read;
        s.cache_write += q.cache_write;
        s.output_tokens += q.output;
        s.cost += q.cost;
        let context = q.input + q.cache_read + q.cache_write;
        s.peak_context = s.peak_context.max(context);
        s.context.push(context);
        *s.models.entry(q.model.clone()).or_default() += q.cost;
        let day = s.daily.entry(local_day(q.at)).or_default();
        for (into, v) in day.iter_mut().zip([q.cost, q.input as f64, q.output as f64, q.cache_read as f64, q.cache_write as f64]) {
            *into += v
        }
        if let Some(p) = log.d.turns.get(q.turn).and_then(|t| s.prompts.iter_mut().find(|p| p.at == t.at)) {
            p.cost += q.cost;
            p.out_tokens += q.output;
            p.in_tokens += context;
            p.peak_context = p.peak_context.max(context);
        }
    }
    if s.context.len() > 60 {
        let step = s.context.len().div_ceil(60);
        s.context = s.context.into_iter().step_by(step).collect()
    }
    // OpenCode names a session after a while; until then the first prompt says more than "New session".
    let named = Some(head.title.trim()).filter(|t| !t.is_empty() && !t.starts_with("New session"));
    s.title = named.map(String::from).or_else(|| s.prompts.first().and_then(|p| clean_title(&p.text))).unwrap_or_default();
    s
}

fn pr_in(output: &str) -> Option<PrRef> {
    let url = output.split_whitespace().find(|w| w.starts_with("https://github.com/") && w.contains("/pull/"))?;
    Some(PrRef { number: url.rsplit('/').next()?.parse().ok()?, url: url.to_string() })
}

type Cache = HashMap<String, ((i64, i64), Arc<Summary>)>;
fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(Default::default)
}

fn summary_cached(con: &Connection, db: &Path, head: &Head) -> Arc<Summary> {
    let key = file_id(db, &head.id);
    if let Some((stamp, s)) = cache().lock().unwrap().get(&key) {
        if *stamp == head.stamp {
            return s.clone();
        }
    }
    let s = Arc::new(summarise(db, head, &messages(con, &head.id)));
    cache().lock().unwrap().insert(key, (head.stamp, s.clone()));
    s
}

/// Sessions with a message in the last `days`. A helper's cost is counted with the session that started it.
pub fn sessions(db: &Path, days: u64) -> Vec<Session> {
    let Some(con) = open_ro(db) else { return vec![] };
    let all = heads(&con, Utc::now().timestamp_millis() - days as i64 * 86_400_000);
    let listed: HashSet<&str> = all.iter().map(|h| h.id.as_str()).collect();
    let mut helpers: HashMap<&str, f64> = HashMap::new();
    for h in &all {
        if let Some(p) = h.parent.as_deref().filter(|p| listed.contains(p)) {
            *helpers.entry(p).or_default() += summary_cached(&con, db, h).cost
        }
    }
    all.iter()
        .filter(|h| !h.parent.as_deref().is_some_and(|p| listed.contains(p)))
        .map(|h| Session { sum: summary_cached(&con, db, h), side_cost: helpers.get(h.id.as_str()).copied().unwrap_or(0.0) })
        .filter(|s| s.sum.is_session())
        .collect()
}

pub fn summary(db: &Path, id: &str) -> Option<Arc<Summary>> {
    let con = open_ro(db)?;
    let all = heads(&con, 0);
    all.iter().find(|h| h.id == id).map(|h| summary_cached(&con, db, h))
}

/// File ids of the sessions that say `text` anywhere in a prompt, reply or tool call.
pub fn search(db: &Path, text: &str) -> HashSet<String> {
    let Some(con) = open_ro(db) else { return HashSet::new() };
    let like = format!("%{}%", text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let mut out = HashSet::new();
    for table in ["session_message m", "session_part m"] {
        let only = if table.starts_with("session_message") { "m.type IN ('user', 'assistant') AND " } else { "" };
        let sql = format!("SELECT DISTINCT COALESCE(s.parent_id, s.id) FROM {table} JOIN session_v2 s ON s.id = m.session_id WHERE {only}m.data LIKE ?1 ESCAPE '\\'");
        let Ok(mut st) = con.prepare(&sql) else { continue };
        if let Ok(rows) = st.query_map([&like], |r| r.get::<_, String>(0)) {
            out.extend(rows.flatten().map(|id| file_id(db, &id)))
        };
    }
    out
}

// MARK: running processes

pub struct Open {
    pub file: String,
    pub title: String,
    pub cost: f64,
    pub last: DateTime<Utc>,
    pub tail: Tail,
}

/// The sessions of one folder written to since `since`, newest first: what a process there can be working on.
pub fn open_in(db: &Path, cwd: &str, since: DateTime<Utc>) -> Vec<Open> {
    let Some(con) = open_ro(db) else { return vec![] };
    let mut found: Vec<Head> =
        heads(&con, since.timestamp_millis()).into_iter().filter(|h| h.parent.is_none() && h.directory == cwd).collect();
    found.sort_by_key(|h| std::cmp::Reverse(h.stamp.1));
    found
        .iter()
        .map(|h| {
            let s = summary_cached(&con, db, h);
            let tail = messages(&con, &h.id).last().map_or(Tail::Unknown, tail_of);
            Open {
                file: s.file.clone(),
                title: s.title.clone(),
                cost: s.cost,
                last: DateTime::from_timestamp_millis(h.stamp.1).unwrap_or_default(),
                tail,
            }
        })
        .collect()
}

fn tail_of(m: &Message) -> Tail {
    if m.kind != "assistant" {
        return Tail::Prompt;
    }
    let running = m.data.get("content").and_then(Value::as_array).into_iter().flatten().any(|p| {
        p.get("type").and_then(Value::as_str) == Some("tool")
            && !matches!(p.pointer("/state/status").and_then(Value::as_str), Some("completed" | "error"))
    });
    if running {
        return Tail::ToolPending;
    }
    match m.data.get("finish").and_then(Value::as_str) {
        Some("tool-calls") => Tail::ToolResult,
        Some(_) => Tail::TextDone,
        None => Tail::Thinking,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(dir: &Path) -> PathBuf {
        let db = dir.join("opencode.db");
        let con = Connection::open(&db).unwrap();
        con.execute_batch("CREATE TABLE session_v2 (id TEXT PRIMARY KEY, parent_id TEXT, directory TEXT, title TEXT, agent TEXT);
            CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT, type TEXT, seq INTEGER, time_created INTEGER, time_updated INTEGER, data TEXT);").unwrap();
        let now = Utc::now().timestamp_millis() - 60_000;
        let add = |id: &str, parent: Option<&str>, title: &str| {
            con.execute(
                "INSERT INTO session_v2 VALUES (?1, ?2, '/w/app/worktree/blue-fern', ?3, 'build')",
                rusqlite::params![id, parent, title],
            )
            .unwrap();
        };
        let say = |sid: &str, seq: i64, kind: &str, data: Value| {
            con.execute(
                "INSERT INTO session_message VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
                rusqlite::params![format!("{sid}-{seq}"), sid, kind, seq, now + seq * 1000, data.to_string()],
            )
            .unwrap();
        };
        add("ses_a", None, "New session - today");
        add("ses_b", Some("ses_a"), "Look around");
        say("ses_a", 1, "user", json!({ "text": "add a retry to the uploader" }));
        say(
            "ses_a",
            2,
            "assistant",
            json!({ "model": { "id": "m", "providerID": "p" }, "cost": 0.5, "tokens": { "input": 100, "output": 20, "cache": { "read": 0, "write": 0 } }, "finish": "stop", "content": [
            { "type": "text", "text": "Done." },
            { "type": "tool", "name": "edit", "state": { "status": "completed", "input": { "filePath": "/w/app/worktree/blue-fern/src/up.rs", "oldString": "a\nb\nc", "newString": "a\nB\nB2\nc" } } },
            { "type": "tool", "name": "bash", "state": { "status": "error", "input": { "command": "cargo test" }, "error": { "message": "exit code 101" } } },
        ] }),
        );
        say(
            "ses_b",
            1,
            "assistant",
            json!({ "model": { "id": "m" }, "cost": 0.25, "tokens": { "input": 10, "output": 5 }, "content": [] }),
        );
        db
    }

    #[test]
    fn a_session_is_listed_with_its_helpers_cost_and_opens_in_full() {
        let d = tempfile::tempdir().unwrap();
        let db = fixture(d.path());
        let all = sessions(&db, 30);
        assert_eq!(all.len(), 1, "the helper is not a session of its own");
        let s = &all[0];
        assert_eq!((s.agent(), s.title().as_str()), ("OpenCode", "add a retry to the uploader"));
        assert!((s.cost() - 0.75).abs() < 1e-9);
        assert_eq!((s.sum.tool_calls, s.sum.tool_errors, s.sum.edits), (2, 1, 1));
        assert_eq!(s.sum.events[0].why, "exit code 101");
        let id = session_in(s.id(), &db).unwrap();
        let full = detail(&db, &id);
        assert_eq!(full.turns.len(), 1);
        assert_eq!(full.helpers.len(), 1);
        assert_eq!((full.files[0].path.as_str(), full.files[0].added, full.files[0].removed), ("src/up.rs", 2, 1));
        assert!((full.cost - 0.75).abs() < 1e-9);
        assert_eq!(search(&db, "retry to the"), HashSet::from([s.id().to_string()]));
        assert!(search(&db, "100%_nothing").is_empty());
        for method in ["trash_log", "reveal", "share_save"] {
            let refused = crate::traces::opencode_call(method, &db, &id).unwrap().unwrap_err();
            assert!(refused.contains("not available"), "{method}: {refused}");
        }
        assert!(db.exists());
        let open = open_in(&db, "/w/app/worktree/blue-fern", Utc::now() - chrono::Duration::hours(1));
        assert_eq!((open.len(), open[0].tail), (1, Tail::TextDone));
    }

    #[test]
    fn a_reply_kept_in_parts_shows_its_tool_calls() {
        let d = tempfile::tempdir().unwrap();
        let db = fixture(d.path());
        let con = Connection::open(&db).unwrap();
        con.execute_batch(
            "CREATE TABLE session_part (message_id TEXT, session_id TEXT, ordinal INTEGER, type TEXT, time_updated INTEGER, data TEXT);",
        )
        .unwrap();
        let now = Utc::now().timestamp_millis();
        con.execute(
            "INSERT INTO session_message VALUES ('m3', 'ses_a', 'assistant', 3, ?1, ?1, ?2)",
            rusqlite::params![now, json!({ "content": [], "finish": "stop" }).to_string()],
        )
        .unwrap();
        for (n, part) in [json!({ "type": "tool", "name": "shell", "state": { "status": "completed", "input": { "command": "ls" } } }),
            json!({ "type": "tool", "name": "write", "state": { "status": "completed", "input": { "path": "/w/app/worktree/blue-fern/notes.md", "content": "x" } } })].iter().enumerate() {
            con.execute("INSERT INTO session_part VALUES ('m3', 'ses_a', ?1, 'tool', ?2, ?3)", rusqlite::params![n as i64, now, part.to_string()]).unwrap();
        }
        let full = detail(&db, "ses_a");
        let spans = &full.turns[0].spans;
        assert_eq!(spans.iter().map(|s| (s.name.as_str(), s.kind)).collect::<Vec<_>>()[2..], [("Bash", "shell"), ("Write", "edit")]);
        assert!(full.files.iter().any(|f| f.path == "notes.md"));
        assert!(search(&db, "notes.md").contains(&file_id(&db, "ses_a")));
    }

    #[test]
    fn only_a_session_of_this_database_is_accepted() {
        let db = Path::new("/h/opencode.db");
        assert_eq!(session_in("/h/opencode.db#ses_1", db).as_deref(), Some("ses_1"));
        for bad in ["/h/opencode.db", "/h/opencode.db#", "/h/opencode.db#a b", "/h/opencode.db#../x", "/other/opencode.db#ses_1"] {
            assert_eq!(session_in(bad, db), None, "{bad}")
        }
    }
}
