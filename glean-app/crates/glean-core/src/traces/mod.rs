//! Traces: every agent session on this Mac, what happened inside each one, the prompts, the running agents and the failures.
//! The window calls `traces.<method>` through `glean_core::dispatch`; everything below is worked out here, not in the UI.
//!
//! Methods: history, detail, prompts, logs, live, notes, note_set, share_scan, share_save, export_markdown, export_good_runs,
//! resume, reveal, trash_log.
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub mod clean;
pub mod detail;
pub mod history;
pub mod index;
pub mod lists;
pub mod live;
pub mod memlog;
pub mod notes;
pub mod parse;
pub mod pricing;
pub mod share;

/// How far back sessions are listed. The longest period the Sessions page can show is 90 days.
const SESSION_DAYS: u64 = 90;

fn sessions() -> Vec<index::Session> { index::load(&index::Roots::real(), SESSION_DAYS) }

fn args<T: for<'de> Deserialize<'de> + Default>(v: &Value) -> Result<T, String> {
    if v.is_null() { return Ok(T::default()) }
    serde_json::from_value(v.clone()).map_err(|e| format!("bad arguments: {e}"))
}

fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> { v.get(k).and_then(Value::as_str).ok_or_else(|| format!("missing {k}")) }

/// A session log the UI named, checked to be a real session log in an agent's folder before anything reads or acts on it.
fn log_file(v: &Value) -> Result<PathBuf, String> { share::trash_plan(text(v, "file")?, &share::session_roots()) }

pub fn call(method: &str, a: &Value) -> Result<Value, String> {
    match method {
        "history" => {
            let q: history::Query = args(a)?;
            let all = sessions();
            let (map, tags) = notes::with(|n| (n.notes.clone(), n.all_tags()));
            crate::json(history::run(&all, &q, &map, tags))
        }
        "detail" => detail_call(&log_file(a)?),
        "prompts" => crate::json(lists::prompts(&sessions(), &args(a)?)),
        "logs" => crate::json(lists::logs(&sessions(), &args(a)?)),
        "live" => crate::json(live::live(a.get("record").and_then(Value::as_bool).unwrap_or(false))),
        "notes" => Ok(notes::with(|n| json!({ "notes": n.notes, "tags": n.all_tags() }))),
        "note_set" => {
            let id = text(a, "id")?.to_string();
            let n = notes::with(|s| s.update(&id, |n| {
                if let Some(b) = a.get("starred").and_then(Value::as_bool) { n.starred = b }
                if let Some(v) = a.get("verdict").and_then(Value::as_i64) { n.verdict = v as i32 }
                if let Some(t) = a.get("tags").and_then(Value::as_array) { n.tags = t.iter().filter_map(Value::as_str).map(|s| s.trim().to_string()).collect() }
                if let Some(t) = a.get("text").and_then(Value::as_str) { n.text = t.to_string() }
            }))?;
            crate::json(n)
        }
        "share_scan" => {
            let f = log_file(a)?;
            let t = share::transcript(&f);
            Ok(json!({ "empty": t.is_empty(), "found": share::scan(&t) }))
        }
        "share_save" => {
            let f = log_file(a)?;
            let on: Vec<String> = a.get("kinds").and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
            let sum = index::summary_of(&f);
            let t = share::transcript(&f);
            if t.is_empty() { return Err("Sharing is built for Claude Code sessions so far, and this log has no conversation in it.".into()) }
            let head = format!("# {}\n\n{} · {} · {}\n", if sum.title.is_empty() { "Session" } else { &sum.title }, sum.agent, sum.project(), sum.first.map(|d| d.format("%b %e, %Y %H:%M").to_string()).unwrap_or_default());
            let body = format!("{head}{}", share::apply(&t, &on));
            let p = share::save_download(&share::downloads_dir(), &format!("session-{}.md", sum.session_id.chars().take(8).collect::<String>()), &body)?;
            Ok(json!({ "path": p }))
        }
        "export_markdown" => {
            let f = log_file(a)?;
            let sum = index::summary_of(&f);
            let det = detail::load(&f);
            let note = notes::with(|n| n.get(&f.to_string_lossy()));
            let md = share::session_markdown(if sum.title.is_empty() { &sum.cwd } else { &sum.title }, &sum.agent, &sum.project(), "", &det, &note);
            let p = share::save_download(&share::downloads_dir(), &format!("trace-{}.md", sum.session_id.chars().take(8).collect::<String>()), &md)?;
            Ok(json!({ "path": p }))
        }
        "export_good_runs" => {
            let all = sessions();
            let map = notes::with(|n| n.notes.clone());
            let good: Vec<&index::Session> = all.iter().filter(|s| map.get(s.id()).is_some_and(|n| n.verdict == 1)).collect();
            if good.is_empty() { return Err("No runs are marked good yet. Press the thumbs-up on a trace first.".into()) }
            let lines: Vec<String> = good.iter().map(|s| {
                let det = if s.agent() == "Claude" { detail::load(Path::new(s.id())) } else { Default::default() };
                let n = map.get(s.id()).cloned().unwrap_or_default();
                json!({ "session": s.sum.session_id, "agent": s.agent(), "project": s.project(), "title": s.title(),
                    "turns": det.turns.iter().map(|t| json!({ "prompt": t.prompt, "reply": t.reply, "tools": t.spans.iter().map(|x| x.name.clone()).collect::<Vec<_>>(), "failed_steps": t.spans.iter().filter(|x| x.failed).count() })).collect::<Vec<_>>(),
                    "cost_usd": s.cost(), "tags": n.tags, "note": n.text }).to_string()
            }).collect();
            let p = share::save_download(&share::downloads_dir(), "good-runs.jsonl", &(lines.join("\n") + "\n"))?;
            Ok(json!({ "path": p, "count": good.len() }))
        }
        "resume" => {
            let f = log_file(a)?;
            let sum = index::summary_of(&f);
            let script = share::resume_script(&sum.agent, &sum.session_id, &f.to_string_lossy(), &sum.cwd).ok_or("This session cannot be resumed from here.")?;
            if !history::folder_exists(&sum.cwd) { return Err("The session's folder is gone, so there is nothing to resume in.".into()) }
            share::open_resume(&script, &sum.session_id)?;
            Ok(json!({ "ok": true }))
        }
        "reveal" => { share::reveal(&log_file(a)?)?; Ok(json!({ "ok": true })) }
        "trash_log" => {
            let f = log_file(a)?;
            let bytes = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
            if a.get("confirm").and_then(Value::as_bool) != Some(true) {
                return Ok(json!({ "dry_run": true, "path": f, "bytes": bytes, "note": "Pass confirm: true to move this log to the Trash." }));
            }
            crate::safety::trash(&f)?;
            Ok(json!({ "dry_run": false, "trashed": f, "bytes": bytes }))
        }
        _ => Err(format!("traces.{method} is not implemented")),
    }
}

fn detail_call(file: &Path) -> Result<Value, String> {
    let sum = index::summary_of(file);
    let claude = sum.agent.is_empty() || sum.agent == "Claude";
    let mut det = if claude { detail::load(file) } else { Default::default() };
    // Memory the live sampler saw while each prompt ran.
    let samples = memlog::read(&memlog::log_path());
    if !samples.is_empty() {
        let key = file.to_string_lossy().to_string();
        for t in det.turns.iter_mut() {
            let from = t.at.timestamp();
            t.rss_peak = memlog::peak_between(&samples, &key, from, from + t.seconds as i64 + 30);
        }
    }
    let usual = {
        let mut costs: Vec<f64> = sessions().iter().take(200).map(|s| s.cost()).filter(|c| *c > 0.0).collect();
        costs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        lists::median(&costs)
    };
    let note = notes::with(|n| n.get(&file.to_string_lossy()));
    let cache_total = det.models.iter().map(|m| m.input + m.cache_read + m.cache_write).sum::<u64>();
    let cache_read = det.models.iter().map(|m| m.cache_read).sum::<u64>();
    Ok(json!({
        "file": file, "agent": if claude { "Claude" } else { &sum.agent }, "readable": claude && !det.turns.is_empty(),
        "title": if sum.title.is_empty() { "Untitled session".to_string() } else { sum.title.clone() },
        "project": sum.project(), "cwd": sum.cwd, "branch": sum.branch, "first": sum.first, "last": sum.last,
        "folder_exists": history::folder_exists(&sum.cwd),
        "cost": sum.cost, "usual_cost": usual, "tokens": sum.tokens(),
        "outcome": history::outcome(sum.last.unwrap_or_default()),
        "facts": {
            "last_text": sum.last_text.chars().take(700).collect::<String>(), "wait_seconds": sum.wait_seconds, "peak_context": sum.peak_context,
            "compactions": sum.compactions, "loops": sum.loops, "context": sum.context, "model_switches": sum.model_switches,
            "cache_hit_rate": if cache_total > 0 { Some(cache_read as f64 / cache_total as f64) } else { None },
        },
        "detail": det,
        "note": note,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_method_is_an_error_not_a_panic() {
        assert!(call("nope", &Value::Null).unwrap_err().contains("not implemented"));
    }

    #[test]
    fn file_arguments_must_be_real_session_logs() {
        assert!(call("detail", &json!({})).is_err());
        assert!(call("detail", &json!({ "file": "/etc/passwd" })).is_err());
        assert!(call("detail", &json!({ "file": "/tmp/x.jsonl" })).is_err());
        assert!(call("trash_log", &json!({ "file": "/etc/passwd", "confirm": true })).is_err());
        assert!(call("reveal", &json!({ "file": "../../etc/hosts" })).is_err());
    }

    #[test]
    fn bad_arguments_are_reported() {
        assert!(call("history", &json!({ "limit": "many" })).unwrap_err().contains("bad arguments"));
    }
}
