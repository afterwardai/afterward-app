//! One session in full: every turn and every tool call, read from the log when it is opened.
//! Port of Traces/TraceDetail.swift `TraceDetailLoader`, with per-prompt token use added.
use super::clean::{clean_prompt, clip_head, clip_tail, command_key, short_path};
use super::pricing;
use chrono::{DateTime, Utc};
use regex::bytes::Regex;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
    sync::OnceLock,
};

#[derive(Debug, Clone, Serialize, Default)]
pub struct Span {
    pub id: u32, pub turn: usize, pub name: String, pub title: String, pub input: String, pub output: String,
    pub at: DateTime<Utc>, pub ms: f64, pub offset: f64, pub failed: bool, pub denied: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Turn {
    pub id: usize, pub at: DateTime<Utc>, pub prompt: String, pub reply: String,
    pub seconds: f64, pub offset: f64, pub cost: f64,
    pub replies: u32, pub out_tokens: u64, pub in_tokens: u64, pub peak_context: u64,
    /// Largest memory an agent process held while this prompt ran, when the live sampler saw it.
    pub rss_peak: Option<u64>,
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct FileEdit { pub path: String, pub edits: u32, pub added: u32, pub removed: u32 }

#[derive(Debug, Clone, Serialize, Default)]
pub struct ModelCost { pub model: String, pub input: u64, pub output: u64, pub cache_read: u64, pub cache_write: u64, pub cost: f64 }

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
}

struct Rx { wanted: Regex, blob: Regex }
fn rx() -> &'static Rx {
    static R: OnceLock<Rx> = OnceLock::new();
    R.get_or_init(|| Rx { wanted: Regex::new(r#""type":\s*"(?:assistant|user)""#).unwrap(), blob: Regex::new(r#""type":\s*"api-request-blob""#).unwrap() })
}

fn text_of(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a.iter().filter_map(|b| b.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

struct Use { turn: usize, model: String, i: u64, o: u64, cr: u64, cw: u64 }

pub fn load(path: &Path) -> Detail {
    let mut d = Detail::default();
    let Ok(f) = File::open(path) else { return d };
    let mut rd = BufReader::with_capacity(1 << 20, f);
    let mut buf = Vec::with_capacity(1 << 16);
    let r = rx();
    let mut pending: HashMap<String, (usize, usize)> = HashMap::new();
    let mut usage: HashMap<String, Use> = HashMap::new();
    let mut files: HashMap<String, FileEdit> = HashMap::new();
    let (mut span_id, mut active, mut last_event) = (0u32, 0.0f64, None::<DateTime<Utc>>);
    let mut cwd = String::new();

    macro_rules! tick { ($ts:expr) => {{ if let Some(le) = last_event { active += (($ts - le).num_milliseconds() as f64 / 1000.0).clamp(0.0, 300.0) } last_event = Some($ts); }}; }

    loop {
        buf.clear();
        match rd.read_until(b'\n', &mut buf) { Ok(0) | Err(_) => break, Ok(_) => {} }
        if !r.wanted.is_match(&buf) || r.blob.is_match(&buf) { continue }
        let Ok(o) = serde_json::from_slice::<Value>(&buf) else { continue };
        if o.get("isSidechain").and_then(Value::as_bool) == Some(true) { continue }
        let Some(ts) = o.get("timestamp").and_then(Value::as_str).and_then(|t| t.parse::<DateTime<Utc>>().ok()) else { continue };
        let Some(m) = o.get("message") else { continue };
        if cwd.is_empty() { if let Some(c) = o.get("cwd").and_then(Value::as_str) { cwd = c.to_string() } }
        if o.get("type").and_then(Value::as_str) == Some("assistant") {
            if d.turns.is_empty() { d.turns.push(Turn { id: 0, at: ts, prompt: "Session start".into(), ..Default::default() }) }
            tick!(ts);
            let t = d.turns.len() - 1;
            if let (Some(id), Some(u), Some(model)) = (m.get("id").and_then(Value::as_str), m.get("usage"), m.get("model").and_then(Value::as_str)) {
                if model != "<synthetic>" {
                    let g = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    let out = g("output_tokens");
                    if let Some(old) = usage.get_mut(id) { if out > old.o { old.o = out } } else {
                        usage.insert(id.to_string(), Use { turn: t, model: model.to_string(), i: g("input_tokens"), o: out, cr: g("cache_read_input_tokens"), cw: g("cache_creation_input_tokens") });
                        d.turns[t].replies += 1;
                        d.turns[t].peak_context = d.turns[t].peak_context.max(g("input_tokens") + g("cache_read_input_tokens") + g("cache_creation_input_tokens"));
                    }
                }
            }
            for b in m.get("content").and_then(Value::as_array).into_iter().flatten() {
                match b.get("type").and_then(Value::as_str) {
                    Some("text") => { if let Some(tx) = b.get("text").and_then(Value::as_str) { if !tx.is_empty() { d.turns[t].reply = clip_head(tx, 6000) } } }
                    Some("tool_use") => {
                        let (Some(id), Some(name)) = (b.get("id").and_then(Value::as_str), b.get("name").and_then(Value::as_str)) else { continue };
                        let empty = Value::Object(Default::default());
                        let input = b.get("input").unwrap_or(&empty);
                        let (mut title, mut body) = (name.to_string(), String::new());
                        if name.eq_ignore_ascii_case("bash") && input.get("command").and_then(Value::as_str).is_some() {
                            let c = input["command"].as_str().unwrap();
                            title = command_key(c); body = c.to_string();
                        } else if let Some(p) = input.get("file_path").and_then(Value::as_str) {
                            let short = short_path(p, &cwd);
                            let base = Path::new(&short).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| short.clone());
                            title = format!("{name} {base}"); body = short.clone();
                            if ["Edit", "Write", "MultiEdit", "NotebookEdit"].contains(&name) { files.entry(short.clone()).or_insert_with(|| FileEdit { path: short.clone(), ..Default::default() }).edits += 1 }
                            if let (Some(old), Some(new)) = (input.get("old_string").and_then(Value::as_str), input.get("new_string").and_then(Value::as_str)) {
                                body = format!("{body}\n\n− {}\n\n+ {}", clip_head(old, 700), clip_head(new, 700));
                            }
                        } else if name.starts_with("mcp__") { title = name.split("__").skip(1).collect::<Vec<_>>().join(" ") }
                        if body.is_empty() { body = serde_json::to_string_pretty(input).unwrap_or_default() }
                        span_id += 1;
                        d.turns[t].spans.push(Span { id: span_id, turn: t, name: name.to_string(), title: clip_head(&title, 80), input: clip_head(&body, 2500), at: ts, ..Default::default() });
                        pending.insert(id.to_string(), (t, d.turns[t].spans.len() - 1));
                    }
                    _ => {}
                }
            }
        } else {
            // A message can carry several text blocks; the first is often an injected reminder, not what was typed.
            let mut texts: Vec<String> = match m.get("content") { Some(Value::String(s)) => vec![s.clone()], _ => Vec::new() };
            let mut saw_result = false;
            for b in m.get("content").and_then(Value::as_array).into_iter().flatten() {
                if b.get("type").and_then(Value::as_str) == Some("text") { texts.extend(b.get("text").and_then(Value::as_str).map(String::from)) }
                if b.get("type").and_then(Value::as_str) != Some("tool_result") { continue }
                let Some(id) = b.get("tool_use_id").and_then(Value::as_str) else { continue };
                saw_result = true; tick!(ts);
                let Some((pt, ps)) = pending.remove(id) else { continue };
                let res = o.get("toolUseResult");
                let sp = &mut d.turns[pt].spans[ps];
                sp.ms = res.and_then(|r| r.get("durationMs")).and_then(Value::as_f64).unwrap_or_else(|| ((ts - sp.at).num_milliseconds() as f64).max(0.0));
                sp.denied = o.get("toolDenialKind").is_some_and(|v| !v.is_null());
                sp.failed = b.get("is_error").and_then(Value::as_bool) == Some(true) || sp.denied;
                sp.output = clip_tail(&text_of(b.get("content")), 2500);
                if let Some(r) = res {
                    if let (Some(path), Some(patch)) = (r.get("filePath").and_then(Value::as_str), r.get("structuredPatch").and_then(Value::as_array)) {
                        let short = short_path(path, &cwd);
                        let fe = files.entry(short.clone()).or_insert_with(|| FileEdit { path: short, ..Default::default() });
                        for h in patch { for l in h.get("lines").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                            if l.starts_with('+') { fe.added += 1 } else if l.starts_with('-') { fe.removed += 1 }
                        } }
                    }
                }
            }
            if saw_result || o.get("isMeta").and_then(Value::as_bool) == Some(true) || o.get("isCompactSummary").and_then(Value::as_bool) == Some(true) { continue }
            let Some(cleaned) = texts.iter().find_map(|t| clean_prompt(t, 6000)) else { continue };
            if let Some(i) = d.turns.len().checked_sub(1) { d.turns[i].seconds = active }
            active = 0.0; last_event = Some(ts);
            let id = d.turns.len();
            d.turns.push(Turn { id, at: ts, prompt: cleaned, ..Default::default() });
        }
    }
    if let Some(i) = d.turns.len().checked_sub(1) { d.turns[i].seconds = active }
    let mut models: HashMap<String, ModelCost> = HashMap::new();
    for u in usage.values() {
        let c = pricing::cost(&u.model, u.i, u.o, u.cr, u.cw);
        let t = &mut d.turns[u.turn];
        t.cost += c; t.out_tokens += u.o; t.in_tokens += u.i + u.cr + u.cw;
        let mc = models.entry(u.model.clone()).or_insert_with(|| ModelCost { model: u.model.clone(), ..Default::default() });
        mc.input += u.i; mc.output += u.o; mc.cache_read += u.cr; mc.cache_write += u.cw; mc.cost += c;
    }
    finish(&mut d, files.into_values().collect(), models.into_values().collect());
    d
}

/// Puts every turn and tool call on one working-time axis (time you were away is left out), and totals the rest.
fn finish(d: &mut Detail, mut files: Vec<FileEdit>, mut models: Vec<ModelCost>) {
    d.turns.retain(|t| !(t.replies == 0 && t.spans.is_empty() && t.prompt == "Session start"));
    for (i, t) in d.turns.iter_mut().enumerate() { t.id = i; for s in &mut t.spans { s.turn = i } }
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
    d.tool_calls = d.turns.iter().map(|t| t.spans.len()).sum();
    d.failed = d.turns.iter().map(|t| t.spans.iter().filter(|s| s.failed).count()).sum();
    d.model_calls = d.turns.iter().map(|t| t.replies).sum();
    files.sort_by(|a, b| (b.edits, b.added).cmp(&(a.edits, a.added)).then(a.path.cmp(&b.path)));
    models.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal));
    d.files = files; d.models = models;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn t(sec: i64) -> String { DateTime::<Utc>::from_timestamp(1_800_000_000 + sec, 0).unwrap().to_rfc3339_opts(chrono::SecondsFormat::Millis, true) }

    fn fixture(dir: &Path) -> std::path::PathBuf {
        let p = dir.join("s.jsonl");
        let mut f = File::create(&p).unwrap();
        let lines = vec![
            format!(r#"{{"type":"user","cwd":"/w/app","timestamp":"{}","message":{{"content":"add retry"}}}}"#, t(0)),
            format!(r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m1","model":"claude-sonnet-5","usage":{{"input_tokens":10,"output_tokens":4,"cache_read_input_tokens":90,"cache_creation_input_tokens":0}},"content":[{{"type":"tool_use","id":"u1","name":"Edit","input":{{"file_path":"/w/app/src/a.rs","old_string":"x","new_string":"y"}}}}]}}}}"#, t(10)),
            format!(r#"{{"type":"user","timestamp":"{}","toolUseResult":{{"durationMs":900,"filePath":"/w/app/src/a.rs","structuredPatch":[{{"lines":["+a","+b","-c"," ctx"]}}]}},"message":{{"content":[{{"type":"tool_result","tool_use_id":"u1","content":[{{"type":"text","text":"edited"}}]}}]}}}}"#, t(12)),
            format!(r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m2","model":"claude-sonnet-5","usage":{{"input_tokens":5,"output_tokens":11,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}},"content":[{{"type":"tool_use","id":"u2","name":"Bash","input":{{"command":"cargo test"}}}},{{"type":"text","text":"All done"}}]}}}}"#, t(20)),
            format!(r#"{{"type":"user","timestamp":"{}","message":{{"content":[{{"type":"tool_result","tool_use_id":"u2","is_error":true,"content":"boom"}}]}}}}"#, t(25)),
            format!(r#"{{"type":"user","timestamp":"{}","message":{{"content":"and docs"}}}}"#, t(2000)),
            format!(r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m3","model":"claude-sonnet-5","usage":{{"input_tokens":1,"output_tokens":2}},"content":[{{"type":"text","text":"ok"}}]}}}}"#, t(2003)),
        ];
        for l in lines { writeln!(f, "{l}").unwrap() }
        p
    }

    #[test]
    fn builds_turns_spans_files_and_costs() {
        let d = tempfile::tempdir().unwrap();
        let det = load(&fixture(d.path()));
        assert_eq!(det.turns.len(), 2);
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
