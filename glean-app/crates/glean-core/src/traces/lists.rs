//! The Prompts and Logs pages. Port of Traces/SessionsExtras.swift (the numbers are worked out here, not in the window).
use super::index::Session;
use super::parse::Prompt;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const DAYS: i64 = 30;
pub const MAX_PROMPTS: usize = 20_000;
pub const MAX_LOGS: usize = 5000;

pub fn median(a: &[f64]) -> f64 { percentile(a, 0.5) }
pub fn percentile(a: &[f64], p: f64) -> f64 {
    if a.is_empty() { return 0.0 }
    let mut s = a.to_vec(); s.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    s[(((s.len() - 1) as f64 * p + 0.5) as usize).min(s.len() - 1)]
}

fn recent<'a>(all: &'a [Session]) -> impl Iterator<Item = &'a Session> {
    let cutoff = Utc::now() - chrono::Duration::days(DAYS);
    all.iter().filter(move |s| s.agent() == "Claude" && s.last() >= cutoff)
}

// MARK: prompts

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct PromptQuery { pub query: String, /// newest, longest, replies, tokens, cost
    pub sort: String, pub offset: usize, pub limit: usize }

#[derive(Debug, Clone, Serialize)]
pub struct PromptRow {
    pub id: String, pub file: String, pub index: usize, pub text: String, pub project: String, pub session: String,
    pub at: DateTime<Utc>, pub words: u32, pub turns: u32, pub seconds: f64, pub wait_before: f64,
    pub out_tokens: u64, pub in_tokens: u64, pub peak_context: u64, pub cost: f64,
    #[serde(skip)] pub names_file: bool,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Pattern {
    pub file_turns: f64, pub plain_turns: f64, pub file_n: usize, pub plain_n: usize, pub median_words: f64,
    pub short_turns: f64, pub long_turns: f64, pub short_n: usize, pub long_n: usize,
}

fn row_of(s: &Session, i: usize, p: &Prompt) -> PromptRow {
    PromptRow { id: format!("{}#{i}", s.id()), file: s.id().into(), index: i, text: p.text.clone(), project: s.project(), session: s.title(), at: p.at, words: p.words, turns: p.turns, seconds: p.seconds, wait_before: p.wait_before,
        out_tokens: p.out_tokens, in_tokens: p.in_tokens, peak_context: p.peak_context, cost: p.cost, names_file: p.names_file }
}

pub fn patterns(rows: &[PromptRow]) -> Pattern {
    let done: Vec<&PromptRow> = rows.iter().filter(|r| r.turns > 0).collect();
    let turns = |f: &dyn Fn(&&PromptRow) -> bool| -> Vec<f64> { done.iter().filter(|r| f(r)).map(|r| r.turns as f64).collect() };
    let file = turns(&|r| r.names_file); let plain = turns(&|r| !r.names_file);
    let short = turns(&|r| r.words < 15); let long = turns(&|r| r.words > 40);
    Pattern { file_turns: median(&file), plain_turns: median(&plain), file_n: file.len(), plain_n: plain.len(), median_words: median(&rows.iter().map(|r| r.words as f64).collect::<Vec<_>>()),
        short_turns: median(&short), long_turns: median(&long), short_n: short.len(), long_n: long.len() }
}

pub fn prompts(all: &[Session], q: &PromptQuery) -> Value {
    let mut rows: Vec<PromptRow> = recent(all).flat_map(|s| s.sum.prompts.iter().enumerate().map(move |(i, p)| row_of(s, i, p))).collect();
    rows.sort_by(|a, b| b.at.cmp(&a.at));
    rows.truncate(MAX_PROMPTS);
    let pat = patterns(&rows);
    let ql = q.query.to_lowercase();
    let mut shown: Vec<&PromptRow> = rows.iter().filter(|r| ql.is_empty() || r.text.to_lowercase().contains(&ql) || r.project.to_lowercase().contains(&ql)).collect();
    match q.sort.as_str() {
        "longest" => shown.sort_by(|a, b| b.seconds.partial_cmp(&a.seconds).unwrap_or(std::cmp::Ordering::Equal)),
        "replies" => shown.sort_by(|a, b| b.turns.cmp(&a.turns)),
        "tokens" => shown.sort_by(|a, b| (b.out_tokens + b.in_tokens).cmp(&(a.out_tokens + a.in_tokens))),
        "cost" => shown.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal)),
        _ => {}
    }
    let limit = if q.limit == 0 { 200 } else { q.limit.min(1000) };
    let total_cost: f64 = rows.iter().map(|r| r.cost).sum();
    json!({
        "total": rows.len(), "shown": shown.len(), "days": DAYS, "pattern": pat, "total_cost": total_cost,
        "has_more": q.offset + limit < shown.len(),
        "rows": shown.iter().skip(q.offset).take(limit).collect::<Vec<_>>(),
    })
}

// MARK: logs

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct LogQuery { /// all, warn, error
    pub level: String, pub query: String, pub offset: usize, pub limit: usize }

#[derive(Debug, Clone, Serialize)]
pub struct LogLine { pub id: String, pub file: String, pub at: DateTime<Utc>, pub level: String, pub project: String, pub session: String, pub message: String }

pub fn all_lines(all: &[Session]) -> Vec<LogLine> {
    let mut lines: Vec<LogLine> = recent(all).flat_map(|s| s.sum.events.iter().map(move |e| LogLine {
        id: format!("{}{}", s.id(), e.id), file: s.id().into(), at: e.at, level: e.level.clone(), project: s.project(), session: s.title(), message: e.message.clone() })).collect();
    lines.sort_by(|a, b| b.at.cmp(&a.at));
    lines.truncate(MAX_LOGS);
    lines
}

/// Events per half hour for the last 24 hours: [errors, everything else], oldest slot first.
pub fn slots(lines: &[LogLine], now: DateTime<Utc>) -> (Vec<[u32; 2]>, u32) {
    let mut s = vec![[0u32; 2]; 48]; let mut errs = 0;
    for l in lines {
        let ago = (now - l.at).num_seconds();
        if !(0..86_400).contains(&ago) { continue }
        let i = 47 - (ago / 1800) as usize;
        if l.level == "error" { s[i][0] += 1; errs += 1 } else { s[i][1] += 1 }
    }
    (s, errs)
}

pub fn logs(all: &[Session], q: &LogQuery) -> Value {
    let lines = all_lines(all);
    let (slot, errors24) = slots(&lines, Utc::now());
    let ql = q.query.to_lowercase();
    let shown: Vec<&LogLine> = lines.iter().filter(|l| {
        (q.level.is_empty() || q.level == "all" || l.level == q.level) && (ql.is_empty() || l.message.to_lowercase().contains(&ql) || l.project.to_lowercase().contains(&ql))
    }).collect();
    let limit = if q.limit == 0 { 300 } else { q.limit.min(1000) };
    json!({
        "total": lines.len(), "shown": shown.len(), "days": DAYS, "errors24": errors24, "slots": slot,
        "has_more": q.offset + limit < shown.len(),
        "lines": shown.iter().skip(q.offset).take(limit).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traces::parse::{Event, Summary};
    use std::sync::Arc;

    fn session(file: &str, prompts: Vec<Prompt>, events: Vec<Event>) -> Session {
        let mut s = Summary { file: file.into(), agent: "Claude".into(), title: "T".into(), cwd: "/w/app".into(), first: Some(Utc::now()), last: Some(Utc::now()), prompts, events, ..Default::default() };
        s.tool_calls = 1;
        Session { sum: Arc::new(s), side_cost: 0.0 }
    }
    fn prompt(text: &str, words: u32, turns: u32, secs: f64, file: bool) -> Prompt { Prompt { at: Utc::now(), text: text.into(), words, turns, seconds: secs, names_file: file, ..Default::default() } }

    #[test]
    fn median_matches_the_swift_rounding() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[5.0]), 5.0);
        assert_eq!(median(&[1.0, 2.0, 3.0, 4.0]), 3.0); // index (3*0.5+0.5) = 2
        assert_eq!(median(&[9.0, 1.0, 5.0]), 5.0);
    }

    #[test]
    fn prompt_patterns_compare_file_naming_and_length() {
        let mut ps = vec![];
        for _ in 0..5 { ps.push(prompt("fix src/a.rs", 3, 4, 10.0, true)) }
        for _ in 0..5 { ps.push(prompt("make it better please now", 5, 10, 10.0, false)) }
        let rows = prompts(&[session("/a", ps, vec![])], &PromptQuery::default());
        assert_eq!(rows["total"], 10);
        assert_eq!(rows["pattern"]["file_turns"], 4.0);
        assert_eq!(rows["pattern"]["plain_turns"], 10.0);
        assert_eq!(rows["pattern"]["short_n"], 10);
    }

    #[test]
    fn prompt_sort_and_search() {
        let ps = vec![prompt("alpha task", 2, 3, 100.0, false), prompt("beta task", 2, 9, 5.0, false)];
        let s = [session("/a", ps, vec![])];
        let by_replies = prompts(&s, &PromptQuery { sort: "replies".into(), ..Default::default() });
        assert_eq!(by_replies["rows"][0]["text"], "beta task");
        let by_long = prompts(&s, &PromptQuery { sort: "longest".into(), ..Default::default() });
        assert_eq!(by_long["rows"][0]["text"], "alpha task");
        let found = prompts(&s, &PromptQuery { query: "ALPHA".into(), ..Default::default() });
        assert_eq!(found["shown"], 1);
    }

    #[test]
    fn logs_filter_by_level_and_bucket_last_day() {
        let now = Utc::now();
        let ev = |id: &str, level: &str, mins: i64| Event { id: id.into(), at: now - chrono::Duration::minutes(mins), level: level.into(), message: format!("{level} thing {id}") };
        let s = [session("/a", vec![], vec![ev("1", "error", 1), ev("2", "warn", 45), ev("3", "info", 60 * 30)])];
        let v = logs(&s, &LogQuery { level: "error".into(), ..Default::default() });
        assert_eq!(v["total"], 3);
        assert_eq!(v["shown"], 1);
        assert_eq!(v["errors24"], 1);
        let lines = all_lines(&s);
        let (sl, errs) = slots(&lines, now);
        assert_eq!(sl.len(), 48);
        assert_eq!(errs, 1);
        assert_eq!(sl[47][0], 1);
        assert_eq!(sl[46][1], 1, "45 minutes ago falls one slot back");
        assert_eq!(sl.iter().map(|x| x[0] + x[1]).sum::<u32>(), 2, "the 30 hour old event is outside the window");
        let q = logs(&s, &LogQuery { query: "THING 2".into(), ..Default::default() });
        assert_eq!(q["shown"], 1);
    }
}
