//! JSON shapes for each Insights page. Every function reads the real logs, never fails on a missing agent, and returns
//! plain numbers; the UI owns formatting.
use super::advice::{self, Advice};
use super::trace::{self, median, percentile, TraceAgg, TraceSummary};
use super::usage::{self, today, Agent, CostParts, LoadOpts, SessionRec, UsageData, UsageRow};
use super::{config, csv, machine};
use chrono::{Datelike, Duration, Local, NaiveDate, Utc};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
};

fn arg_i64(a: &Value, k: &str, d: i64) -> i64 {
    a.get(k).and_then(Value::as_i64).unwrap_or(d)
}
fn arg_str<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str).filter(|s| !s.is_empty() && *s != "all")
}
fn arg_bool(a: &Value, k: &str) -> bool {
    a.get(k).and_then(Value::as_bool).unwrap_or(false)
}
fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}

fn agent_arg(a: &Value) -> Option<Agent> {
    arg_str(a, "agent").and_then(Agent::from_id)
}
fn load_usage() -> UsageData {
    usage::load(&LoadOpts::default())
}
fn load_traces() -> Vec<TraceSummary> {
    trace::load(&home())
}
/// Usage logs and session traces are independent reads, so do them side by side.
fn load_both() -> (UsageData, Vec<TraceSummary>) {
    std::thread::scope(|s| {
        let t = s.spawn(load_traces);
        (load_usage(), t.join().unwrap_or_default())
    })
}

/// "-14%" and whether that is good, for a number where lower is better (or higher, with `higher_is_better`).
/// `None` when there is too little history to compare.
pub fn change(now: f64, prev: f64, higher_is_better: bool, enough: bool) -> (Option<f64>, Option<bool>) {
    if !enough || prev <= 0.0 || now <= 0.0 {
        return (None, None);
    }
    let d = (now - prev) / prev * 100.0;
    if d.abs() < 1.0 {
        return (Some(0.0), None);
    }
    (Some(d.round()), Some(if higher_is_better { d > 0.0 } else { d < 0.0 }))
}

fn r4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
fn parts_json(p: &CostParts) -> Value {
    json!({"input": r4(p.input), "output": r4(p.output), "cache_read": r4(p.cache_read), "cache_write": r4(p.cache_write)})
}

/// "claude-sonnet-5-5" reads better as "Claude Sonnet 5.5".
pub fn model_name(id: &str) -> String {
    let id = id.rsplit('/').next().unwrap_or(id);
    let mut parts: Vec<&str> = id.split('-').filter(|p| !p.is_empty()).collect();
    parts.retain(|p| !(p.len() == 8 && p.chars().all(|c| c.is_ascii_digit())));
    let gpt = id.to_lowercase().starts_with("gpt");
    let (mut words, mut nums): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for p in parts {
        // GPT names keep their order ("GPT-5 Codex"); the number belongs to the name.
        if gpt && p.chars().all(|c| c.is_ascii_digit()) {
            words.push(p.into());
            continue;
        }
        if p.chars().all(|c| c.is_ascii_digit()) {
            nums.push(p.into());
        } else if p.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            words.push(p.into());
        } else if p.eq_ignore_ascii_case("gpt") {
            words.push("GPT".into());
        } else {
            let mut c = p.chars();
            words.push(c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default());
        }
    }
    if gpt && words.len() >= 2 {
        return format!("{}-{}", words[0], words[1..].join(" "));
    }
    let mut all = words;
    if !nums.is_empty() {
        all.push(nums.join("."));
    }
    all.join(" ")
}

// ---------------------------------------------------------------------------------------------------------------------
// Which agents have data at all

pub fn agents(_a: &Value) -> Result<Value, String> {
    let d = load_usage();
    Ok(agents_json(&d))
}
fn agents_json(d: &UsageData) -> Value {
    let list: Vec<Value> = Agent::ALL
        .iter()
        .filter_map(|a| {
            let (rows, sessions) = (d.rows.iter().filter(|r| r.agent == *a).count(), d.sessions.iter().filter(|s| s.agent == *a).count());
            (rows + sessions > 0).then(|| json!({"id": a.id(), "name": a.name(), "rows": rows, "sessions": sessions}))
        })
        .collect();
    json!(list)
}

// ---------------------------------------------------------------------------------------------------------------------
// Cost

pub fn cost(a: &Value) -> Result<Value, String> {
    let days = arg_i64(a, "days", 30).clamp(1, 365);
    let data = load_usage();
    Ok(summarize_cost(&data, days, agent_arg(a), today()))
}

/// One day of the cost chart: money, tokens, money by agent, money by model.
type DayBucket = (f64, u64, BTreeMap<&'static str, f64>, BTreeMap<&'static str, f64>);

pub fn summarize_cost(data: &UsageData, days: i64, agent: Option<Agent>, today: NaiveDate) -> Value {
    let from = today - Duration::days((days - 1).max(0));
    let yesterday = today - Duration::days(1);
    let scoped: Vec<&UsageRow> = data.rows.iter().filter(|r| agent.is_none_or(|a| r.agent == a)).collect();
    let rows: Vec<&UsageRow> = scoped.iter().copied().filter(|r| r.day >= from && r.day <= today).collect();

    let (mut t_today, mut t_yday, mut total, mut tokens) = (0.0, 0.0, 0.0, 0u64);
    let (mut parts, mut tp) = (CostParts::default(), [0u64; 4]);
    let (mut cache_read, mut prompt, mut saved) = (0u64, 0u64, 0.0);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut daily: Vec<DayBucket> = (0..days).map(|_| (0.0, 0, BTreeMap::new(), BTreeMap::new())).collect();
    struct M {
        agent: Agent,
        model: String,
        sessions: HashSet<String>,
        tokens: u64,
        cost: f64,
        parts: CostParts,
    }
    let mut by_model: HashMap<(Agent, String), M> = HashMap::new();
    let mut by_project: HashMap<&str, (f64, u64)> = HashMap::new();
    let mut by_family: HashMap<&'static str, (f64, u64)> = HashMap::new();
    for r in &rows {
        let (cp, c) = (r.cost_parts(), r.cost());
        if r.day == today {
            t_today += c;
        } else if r.day == yesterday {
            t_yday += c;
        }
        total += c;
        tokens += r.tokens();
        seen.insert(&r.session);
        parts += cp;
        tp[0] += r.input;
        tp[1] += r.output;
        tp[2] += r.cache_read;
        tp[3] += r.cache_write;
        cache_read += r.cache_read;
        prompt += r.input + r.cache_read + r.cache_write;
        saved += r.cache_saved();
        let i = (r.day - from).num_days();
        if i >= 0 && (i as usize) < daily.len() {
            let d = &mut daily[i as usize];
            d.0 += c;
            d.1 += r.tokens();
            *d.2.entry(r.agent.id()).or_default() += c;
            *d.3.entry(r.family()).or_default() += c;
        }
        let m = by_model.entry((r.agent, r.model.clone())).or_insert_with(|| M {
            agent: r.agent,
            model: r.model.clone(),
            sessions: HashSet::new(),
            tokens: 0,
            cost: 0.0,
            parts: CostParts::default(),
        });
        m.sessions.insert(r.session.clone());
        m.tokens += r.tokens();
        m.cost += c;
        m.parts += cp;
        let p = by_project.entry(&r.project).or_default();
        p.0 += c;
        p.1 += r.tokens();
        let f = by_family.entry(r.family()).or_default();
        f.0 += c;
        f.1 += r.tokens();
    }
    let mut models: Vec<&M> = by_model.values().collect();
    models.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal).then(a.model.cmp(&b.model)));
    let mut projects: Vec<(&&str, &(f64, u64))> = by_project.iter().collect();
    projects.sort_by(|a, b| b.1 .0.partial_cmp(&a.1 .0).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(b.0)));
    let mut families: Vec<(&&str, &(f64, u64))> = by_family.iter().collect();
    families.sort_by(|a, b| b.1 .0.partial_cmp(&a.1 .0).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(b.0)));

    let cut = from
        .and_hms_opt(0, 0, 0)
        .and_then(|d| d.and_local_timezone(Local).earliest())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(Utc::now);
    let mut top: Vec<&SessionRec> = data.sessions.iter().filter(|s| s.last >= cut && agent.is_none_or(|a| s.agent == a)).collect();
    top.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal));

    // Month-to-date, projected at the pace so far. Uses the whole month even when the range is shorter.
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    let mtd: f64 = scoped.iter().filter(|r| r.day >= month_start && r.day <= today).map(|r| r.cost()).sum();
    let dim = (if today.month() == 12 {
        NaiveDate::from_ymd_opt(today.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(today.year(), today.month() + 1, 1)
    })
    .map(|n| (n - month_start).num_days())
    .unwrap_or(30);
    let projected = mtd / today.day() as f64 * dim as f64;

    json!({
        "days": days, "agent": agent.map(|a| a.id()),
        "has_usage": !data.rows.is_empty() || !data.sessions.is_empty(),
        "agents": agents_json(data),
        "today": r4(t_today), "yesterday": r4(t_yday), "total": r4(total), "tokens": tokens, "sessions": seen.len(),
        "cache_rate": if prompt > 0 { json!(cache_read * 100 / prompt) } else { Value::Null },
        "cache_saved": r4(saved), "month_to_date": r4(mtd), "projected_month": r4(projected),
        "daily": daily.iter().enumerate().map(|(i, d)| json!({"date": (from + Duration::days(i as i64)).to_string(), "cost": r4(d.0), "tokens": d.1, "by_agent": d.2, "by_family": d.3})).collect::<Vec<_>>(),
        "parts": parts_json(&parts),
        "token_parts": {"input": tp[0], "output": tp[1], "cache_read": tp[2], "cache_write": tp[3]},
        "models": models.iter().map(|m| json!({"id": format!("{}|{}", m.agent.id(), m.model), "model": m.model, "label": model_name(&m.model), "agent": m.agent.id(), "agent_name": m.agent.name(), "sessions": m.sessions.len(), "tokens": m.tokens, "cost": r4(m.cost), "parts": parts_json(&m.parts)})).collect::<Vec<_>>(),
        "projects": projects.iter().take(12).map(|(n, v)| json!({"name": n, "cost": r4(v.0), "tokens": v.1})).collect::<Vec<_>>(),
        "families": families.iter().map(|(n, v)| json!({"name": n, "cost": r4(v.0), "tokens": v.1})).collect::<Vec<_>>(),
        "top_sessions": top.iter().take(5).map(|s| json!({"file": s.file, "title": s.title, "agent": s.agent.id(), "agent_name": s.agent.name(), "project": s.project, "cost": r4(s.cost), "tokens": s.tokens, "last": s.last})).collect::<Vec<_>>(),
        "codex": data.codex,
    })
}

pub fn cost_csv(a: &Value) -> Result<Value, String> {
    let days = arg_i64(a, "days", 30).clamp(1, 365);
    let data = load_usage();
    Ok(csv_for(&data, days, agent_arg(a), today()))
}
pub fn csv_for(data: &UsageData, days: i64, agent: Option<Agent>, today: NaiveDate) -> Value {
    let from = today - Duration::days((days - 1).max(0));
    let rows: Vec<&UsageRow> = data.rows.iter().filter(|r| agent.is_none_or(|a| r.agent == a) && r.day >= from && r.day <= today).collect();
    json!({"filename": format!("glean-cost-{days}d-{today}.csv"), "csv": csv::export(&rows), "rows": rows.len()})
}

// ---------------------------------------------------------------------------------------------------------------------
// Windows of traces: this period and the one before it

struct Windows {
    now: TraceAgg,
    prev: TraceAgg,
    days: i64,
}
fn windows(traces: &[TraceSummary], days: i64) -> Windows {
    let end = Utc::now() + Duration::hours(1);
    let mid = Utc::now() - Duration::days(days);
    let start = mid - Duration::days(days);
    Windows { now: TraceAgg::compute(traces, mid, end), prev: TraceAgg::compute(traces, start, mid), days }
}

fn kpi(id: &str, label: &str, value: f64, prev: f64, enough: bool, higher: bool, series: Option<Vec<f64>>) -> Value {
    let (c, good) = change(value, prev, higher, enough);
    json!({"id": id, "label": label, "value": value, "prev": if enough && prev > 0.0 { json!(prev) } else { Value::Null }, "change": c, "good": good, "series": series})
}

/// One value per day across the range; days without a value repeat the last one so a line never drops to zero.
fn series(a: &TraceAgg, days: i64, pick: impl Fn(&trace::DayAgg) -> Option<f64>) -> Vec<f64> {
    let today = trace::today_key();
    let mut last = 0.0;
    ((today - days as i32 + 1)..=today)
        .map(|d| {
            if let Some(v) = a.per_day.get(&d).and_then(&pick) {
                last = v;
            }
            last
        })
        .collect()
}

const BUCKETS: [(&str, f64, f64); 7] = [
    ("under 30 s", 0.0, 30.0),
    ("30 s to 1 min", 30.0, 60.0),
    ("1 to 2 min", 60.0, 120.0),
    ("2 to 5 min", 120.0, 300.0),
    ("5 to 10 min", 300.0, 600.0),
    ("10 to 20 min", 600.0, 1200.0),
    ("over 20 min", 1200.0, f64::MAX),
];
fn histogram(v: &[f64]) -> Value {
    json!(BUCKETS
        .iter()
        .map(|(l, lo, hi)| json!({"label": l, "lo": lo, "count": v.iter().filter(|x| **x >= *lo && **x < *hi).count()}))
        .collect::<Vec<_>>())
}
fn day_labels(days: i64) -> Vec<String> {
    let t = today();
    (0..days).map(|i| (t - Duration::days(days - 1 - i)).to_string()).collect()
}

pub fn speed(a: &Value) -> Result<Value, String> {
    let days = arg_i64(a, "days", 7).clamp(1, 14);
    let traces = load_traces();
    Ok(speed_json(&windows(&traces, days)))
}

fn speed_json(w: &Windows) -> Value {
    let (a, b, days) = (&w.now, &w.prev, w.days);
    let enough = b.sessions >= 3;
    let sess = median(&a.session_seconds);
    let sess_prev = median(&b.session_seconds);
    let thinking = a.thinking_seconds;
    let tools = a.tool_seconds;
    let writing = (a.active_seconds - thinking - tools).max(0.0);
    let total = (thinking + tools + writing + a.wait_seconds).max(1.0);
    let cmp = |label: &str, now: f64, prev: f64, n: usize, pn: usize| {
        let (c, g) = change(now, prev, false, enough);
        json!({"label": label, "now": now, "prev": if enough { json!(prev) } else { Value::Null }, "n": n, "prev_n": pn, "change": c, "good": g})
    };
    json!({
        "days": days, "sessions": a.sessions, "prev_sessions": b.sessions, "enough": enough,
        "session_median": sess, "session_prev": sess_prev,
        "total_seconds": a.active_seconds + a.wait_seconds,
        "phases": [
            {"id": "thinking", "label": "Thinking", "seconds": thinking, "share": thinking / total},
            {"id": "writing", "label": "Writing", "seconds": writing, "share": writing / total},
            {"id": "tools", "label": "Running tools", "seconds": tools, "share": tools / total},
            {"id": "waiting", "label": "Waiting on you", "seconds": a.wait_seconds, "share": a.wait_seconds / total},
        ],
        "compare": [
            cmp("First edit", median(&a.first_edit), median(&b.first_edit), a.first_edit.len(), b.first_edit.len()),
            cmp("Typical turn", median(&a.turn_seconds), median(&b.turn_seconds), a.turn_seconds.len(), b.turn_seconds.len()),
            cmp("Slowest 5% of turns", percentile(&a.turn_seconds, 0.95), percentile(&b.turn_seconds, 0.95), a.turn_seconds.len(), b.turn_seconds.len()),
            cmp("Session time", sess, sess_prev, a.session_seconds.len(), b.session_seconds.len()),
        ],
        "kpis": [
            kpi("first_edit", "First edit", median(&a.first_edit), median(&b.first_edit), enough, false, Some(series(a, days, |d| (!d.first_edit.is_empty()).then(|| median(&d.first_edit))))),
            kpi("turn", "Turn time", median(&a.turn_seconds), median(&b.turn_seconds), enough, false, Some(series(a, days, |d| (!d.turn.is_empty()).then(|| median(&d.turn))))),
            kpi("session", "Session", sess, sess_prev, enough, false, Some(series(a, days, |d| (!d.session.is_empty()).then(|| median(&d.session))))),
            kpi("speed", "Output speed", a.output_speed(), b.output_speed(), enough, true, None),
            kpi("prompts", "Prompts a day", a.prompts as f64 / days as f64, b.prompts as f64 / days as f64, enough, true, Some(series(a, days, |d| Some(d.prompts as f64)))),
        ],
        "slowest": a.slowest.iter().map(|s| json!({"file": s.file, "text": trace::clean_prompt(&s.prompt.text), "project": s.project, "turns": s.prompt.turns, "seconds": s.prompt.seconds, "at": s.prompt.at})).collect::<Vec<_>>(),
        "histogram": histogram(&a.turn_seconds),
        "turn_p50": median(&a.turn_seconds), "turn_p95": percentile(&a.turn_seconds, 0.95), "turns": a.turn_seconds.len(),
        "wait_seconds": a.wait_seconds, "dates": day_labels(days),
    })
}

pub fn reliability(a: &Value) -> Result<Value, String> {
    let days = arg_i64(a, "days", 7).clamp(1, 14);
    let traces = load_traces();
    Ok(reliability_json(&windows(&traces, days)))
}

fn reliability_json(w: &Windows) -> Value {
    let (a, b, days) = (&w.now, &w.prev, w.days);
    let enough = b.sessions >= 3;
    let today = trace::today_key();
    let per_day: Vec<[u32; 4]> = ((today - days as i32 + 1)..=today).map(|d| a.error_days.get(&d).copied().unwrap_or([0; 4])).collect();
    let totals: Vec<u32> = (0..4).map(|k| a.error_days.values().map(|v| v[k]).sum()).collect();
    let kind = |id: &str, label: &str, v: f64, p: f64, note: String, ratio: Option<f64>| {
        let (c, g) = change(v, p, false, enough);
        json!({"id": id, "label": label, "value": v, "ratio": ratio, "note": note, "change": c, "good": g})
    };
    let mut failing: Vec<(&String, usize, usize)> = a
        .cmd_fails
        .iter()
        .filter_map(|(k, f)| {
            let r = *a.cmd_runs.get(k)?;
            (r >= 5).then(|| (k, r, f * 100 / r))
        })
        .collect();
    failing.sort_by(|x, y| (y.2, y.1, x.0).cmp(&(x.2, x.1, y.0)));
    json!({
        "days": days, "sessions": a.sessions, "enough": enough, "dates": day_labels(days),
        "kpis": [
            kind("failed", "Failed tool calls", a.fail_rate(), b.fail_rate(), format!("{} of {}", a.tool_errors, a.tool_calls), Some(a.fail_rate())),
            kind("loops", "Loops caught", a.loops.len() as f64, b.loops.len() as f64, "same failure repeated".into(), None),
            kind("denied", "Declined by you", a.denials as f64, b.denials as f64, "commands and edits".into(), None),
            kind("hooks", "Hook failures", a.hook_errors as f64, b.hook_errors as f64, format!("of {} runs", a.hook_runs), None),
            kind("api", "API errors", a.api_errors as f64, b.api_errors as f64, "including retries".into(), None),
            kind("commands", "Commands that failed", a.cmd_fails.len() as f64, b.cmd_fails.len() as f64, "different commands".into(), None),
        ],
        "kinds": ["Shell commands", "Other tools", "Declined by you", "API errors"],
        "per_day": per_day, "totals": totals,
        "loops": a.loops.iter().take(12).map(|(l, s, file)| json!({"file": file, "what": l.what, "detail": l.detail, "count": l.count, "session": trace::clean_prompt(s)})).collect::<Vec<_>>(),
        "commands": failing.iter().take(8).map(|(k, r, p)| json!({"command": k, "runs": r, "fail_pct": p})).collect::<Vec<_>>(),
    })
}

pub fn context(a: &Value) -> Result<Value, String> {
    let days = arg_i64(a, "days", 7).clamp(1, 14);
    let (data, traces) = load_both();
    let w = windows(&traces, days);
    Ok(context_json(&w, &traces, &data.rows, today()))
}

/// Cached share of prompt tokens per agent, and what those tokens would have cost uncached.
pub fn cache_stats(rows: &[UsageRow], days: i64, today: NaiveDate) -> Vec<Value> {
    let from = today - Duration::days((days - 1).max(0));
    let mut acc: BTreeMap<Agent, (u64, u64, f64)> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.day >= from) {
        let x = acc.entry(r.agent).or_default();
        x.0 += r.cache_read;
        x.1 += r.input + r.cache_read + r.cache_write;
        x.2 += r.cache_saved();
    }
    let mut v: Vec<(Agent, u64, f64, u64)> =
        acc.into_iter().filter(|(_, x)| x.1 > 0).map(|(a, x)| (a, x.0 * 100 / x.1, x.2, x.1)).collect();
    v.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    v.into_iter().map(|(a, pct, saved, prompt)| json!({"agent": a.id(), "name": a.name(), "hit_pct": pct, "saved": r4(saved), "prompt_tokens": prompt})).collect()
}

fn context_json(w: &Windows, traces: &[TraceSummary], rows: &[UsageRow], today: NaiveDate) -> Value {
    let (a, b, days) = (&w.now, &w.prev, w.days);
    let enough = b.sessions >= 3;
    let peaks: Vec<f64> = a.peak.iter().map(|p| *p as f64).collect();
    let peaks_prev: Vec<f64> = b.peak.iter().map(|p| *p as f64).collect();
    let cache = cache_stats(rows, days, today);
    let hit = if cache.is_empty() {
        Value::Null
    } else {
        json!(cache.iter().map(|c| c["hit_pct"].as_u64().unwrap_or(0)).sum::<u64>() / cache.len() as u64)
    };
    let from = Utc::now() - Duration::days(days);
    let mut long: Vec<&TraceSummary> = traces.iter().filter(|t| t.context.len() >= 8 && t.last.is_some_and(|l| l >= from)).collect();
    long.sort_by(|x, y| y.context.len().cmp(&x.context.len()).then(y.peak_context.cmp(&x.peak_context)));
    long.truncate(4);
    let top = long.iter().map(|t| t.peak_context).max().unwrap_or(1).max(1) as f64;
    let hist_edges = [25_000u64, 50_000, 100_000, 150_000, 200_000];
    let labels = ["under 25K", "25K to 50K", "50K to 100K", "100K to 150K", "150K to 200K", "over 200K"];
    let hist: Vec<Value> = labels
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let (lo, hi) = (if i == 0 { 0 } else { hist_edges[i - 1] }, if i < 5 { hist_edges[i] } else { u64::MAX });
            json!({"label": l, "lo": lo, "count": a.peak.iter().filter(|p| **p >= lo && **p < hi).count()})
        })
        .collect();
    let k = |id: &str, label: &str, v: f64, p: f64, note: &str| {
        let (c, g) = change(v, p, false, enough);
        json!({"id": id, "label": label, "value": v, "note": note, "change": c, "good": g})
    };
    json!({
        "days": days, "sessions": a.sessions, "enough": enough,
        "kpis": [
            k("peak", "Typical peak context", median(&peaks), median(&peaks_prev), "tokens in one request"),
            k("big", "Sessions over 150K", a.big_context as f64, b.big_context as f64, "of the sessions in range"),
            k("compactions", "Compactions", a.compactions as f64, b.compactions as f64, "old turns summarized"),
        ],
        "cache_hit_pct": hit, "cache_saved": r4(cache.iter().map(|c| c["saved"].as_f64().unwrap_or(0.0)).sum()),
        "big_context": a.big_context, "peak_histogram": hist,
        "curves": long.iter().map(|t| json!({"file": t.file, "title": trace::clean_prompt(&t.title()), "project": t.project(), "values": t.context.iter().map(|c| (*c as f64 / top).min(1.0)).collect::<Vec<_>>(), "peak": t.peak_context})).collect::<Vec<_>>(),
        "cache": cache,
        "habits": [
            {"id": "idle", "title": "Replying after more than 5 minutes", "why": "The prompt cache has usually expired, so the next turn pays full price.", "count": a.idle_breaks},
            {"id": "switch", "title": "Switching model inside a session", "why": "A different model starts with an empty cache.", "count": a.model_switches},
            {"id": "compact", "title": "Running until the context is compacted", "why": "The session got long enough that old turns had to be summarized.", "count": a.compactions},
        ],
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Findings and advisor

fn dismissals_path() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| home().join(".local/share")).join("Glean").join("insights-dismissed.json")
}
fn read_dismissals(p: &std::path::Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
fn write_dismissals(p: &std::path::Path, d: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(p, serde_json::to_string_pretty(d).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// A finding comes back when its wording changes, because the numbers in it did.
pub fn dismiss_in(path: &std::path::Path, id: &str, body: &str) -> Result<(), String> {
    let mut d = read_dismissals(path);
    d.insert(id.into(), body.into());
    write_dismissals(path, &d)
}
pub fn restore_in(path: &std::path::Path) -> Result<(), String> {
    write_dismissals(path, &BTreeMap::new())
}

pub fn dismiss(a: &Value) -> Result<Value, String> {
    let (id, body) = (arg_str(a, "id").ok_or("id is required")?, a.get("body").and_then(Value::as_str).unwrap_or(""));
    dismiss_in(&dismissals_path(), id, body)?;
    Ok(json!({"ok": true}))
}
pub fn restore(_a: &Value) -> Result<Value, String> {
    restore_in(&dismissals_path())?;
    Ok(json!({"ok": true}))
}

fn compute_advice(data: &UsageData, traces: &[TraceSummary]) -> (Advice, Vec<config::McpServer>) {
    let servers = config::mcp_servers(&home());
    (advice::compute(&data.sessions, traces, &servers), servers)
}

const MAX_FINDINGS: usize = 4;

pub fn findings(_a: &Value) -> Result<Value, String> {
    let (data, traces) = load_both();
    let (adv, _) = compute_advice(&data, &traces);
    Ok(findings_json(&data, &adv, &read_dismissals(&dismissals_path())))
}

pub fn findings_json(data: &UsageData, adv: &Advice, dismissed: &BTreeMap<String, String>) -> Value {
    let all = &adv.tips;
    let shown: Vec<&advice::Tip> = all.iter().filter(|t| dismissed.get(&t.title) != Some(&t.body)).take(MAX_FINDINGS).collect();
    let hidden = all.iter().filter(|t| dismissed.get(&t.title) == Some(&t.body)).count();
    let week = today() - Duration::days(6);
    let spent_week: f64 = data.rows.iter().filter(|r| r.day >= week).map(|r| r.cost()).sum();
    let turn = median(&adv.agg.turn_seconds);
    json!({
        "tips": shown, "dismissed": hidden, "sessions": adv.agg.sessions, "traces_ready": adv.agg.sessions > 0,
        "summaries": {
            "spent_week": r4(spent_week), "median_turn": turn,
            "fail_rate": if adv.agg.tool_calls > 0 { json!(adv.agg.fail_rate()) } else { Value::Null },
            "tool_calls": adv.agg.tool_calls, "big_context": adv.agg.big_context,
        },
    })
}

pub fn advisor(_a: &Value) -> Result<Value, String> {
    let (data, traces) = load_both();
    let (adv, servers) = compute_advice(&data, &traces);
    Ok(advisor_json(&adv, &servers, &config::hooks(&home())))
}

pub fn advisor_json(adv: &Advice, servers: &[config::McpServer], hooks: &[config::Hook]) -> Value {
    let agents: Vec<Value> = Agent::ALL.iter().map(|a| json!({"id": a.id(), "name": a.name()})).collect();
    json!({
        "agents": agents, "min_sessions": advice::MIN_SESSIONS, "sessions": adv.sessions, "monthly": r4(adv.monthly),
        "rows": adv.rows, "harness": advice::harness(&adv.agg, servers, hooks),
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Machine

/// Ask every process of an app to quit. Defaults to a dry run that only counts them.
pub fn machine_quit(a: &Value) -> Result<Value, String> {
    let name = arg_str(a, "name").ok_or("name is required")?;
    let s = machine::sample();
    let g = s.groups.iter().chain(s.agents.by_agent.iter()).find(|g| g.name == name).ok_or_else(|| format!("{name} is not running"))?;
    crate::json(machine::quit_pids(name, &g.pids, arg_bool(a, "confirm")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use usage::{Agent, UsageRow};

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn change_semantics() {
        assert_eq!(change(110.0, 100.0, false, true), (Some(10.0), Some(false)));
        assert_eq!(change(90.0, 100.0, false, true), (Some(-10.0), Some(true)));
        assert_eq!(change(90.0, 100.0, true, true), (Some(-10.0), Some(false)));
        assert_eq!(change(100.4, 100.0, false, true), (Some(0.0), None));
        assert_eq!(change(1.0, 0.0, false, true), (None, None));
        assert_eq!(change(1.0, 2.0, false, false), (None, None));
    }

    #[test]
    fn model_labels() {
        assert_eq!(model_name("claude-sonnet-5-5"), "Claude Sonnet 5.5");
        assert_eq!(model_name("anthropic/claude-opus-4-1-20250805"), "Claude Opus 4.1");
        assert_eq!(model_name("gpt-5-codex"), "GPT-5 Codex");
    }

    fn data() -> UsageData {
        let t = d("2026-12-06");
        let mk =
            |agent, day: &str, model: &str, session: &str, i, o, cr| UsageRow::new(agent, d(day), model, "glean", session, i, o, cr, 0);
        UsageData {
            rows: vec![
                mk(Agent::Claude, "2026-12-06", "claude-sonnet-5-5", "a", 1_000_000, 100_000, 4_000_000), // 3 + 1.5 + 1.2 = 5.7
                mk(Agent::Claude, "2026-12-05", "claude-opus-5", "b", 100_000, 10_000, 0),                // 1.5 + 0.75 = 2.25
                mk(Agent::Codex, "2026-12-06", "gpt-5", "c", 1_000_000, 0, 0),                            // 1.25
                mk(Agent::Codex, "2026-10-01", "gpt-5", "old", 1_000_000, 0, 0),                          // outside the window
            ],
            sessions: vec![],
            codex: None,
        }
        .tap(|_| {
            let _ = t;
        })
    }
    trait Tap: Sized {
        fn tap(self, f: impl FnOnce(&Self)) -> Self {
            f(&self);
            self
        }
    }
    impl Tap for UsageData {}

    #[test]
    fn cost_summary_totals_days_and_models() {
        let v = summarize_cost(&data(), 7, None, d("2026-12-06"));
        assert!((v["today"].as_f64().unwrap() - 6.95).abs() < 1e-6);
        assert!((v["yesterday"].as_f64().unwrap() - 2.25).abs() < 1e-6);
        assert!((v["total"].as_f64().unwrap() - 9.2).abs() < 1e-6);
        assert_eq!(v["sessions"], 3);
        assert_eq!(v["daily"].as_array().unwrap().len(), 7);
        assert_eq!(v["daily"][6]["date"], "2026-12-06");
        assert!((v["daily"][6]["by_agent"]["codex"].as_f64().unwrap() - 1.25).abs() < 1e-6);
        assert_eq!(v["models"][0]["label"], "Claude Sonnet 5.5");
        assert_eq!(v["cache_rate"], 65); // 4M cached of 6.1M prompt tokens
                                         // 4M cache read tokens at Sonnet's $3 input: a tenth of the price paid, 90% saved.
        assert!((v["cache_saved"].as_f64().unwrap() - 10.8).abs() < 1e-6);
        let only_codex = summarize_cost(&data(), 7, Some(Agent::Codex), d("2026-12-06"));
        assert!((only_codex["total"].as_f64().unwrap() - 1.25).abs() < 1e-6);
        // 90 days reaches the October row.
        assert!((summarize_cost(&data(), 90, None, d("2026-12-06"))["total"].as_f64().unwrap() - 10.45).abs() < 1e-6);
    }

    #[test]
    fn csv_covers_the_range_and_filters_agent() {
        let v = csv_for(&data(), 7, Some(Agent::Claude), d("2026-12-06"));
        assert_eq!(v["rows"], 2);
        assert_eq!(v["filename"], "glean-cost-7d-2026-12-06.csv");
        assert!(v["csv"].as_str().unwrap().contains("2026-12-05,Claude Code,claude-opus-5,glean,1,100000,10000,0,0,2.2500"));
    }

    #[test]
    fn dismissals_hide_until_the_wording_changes() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/dismissed.json");
        dismiss_in(&p, "T", "old body").unwrap();
        let m = read_dismissals(&p);
        assert_eq!(m.get("T").map(String::as_str), Some("old body"));
        let mut adv = Advice::default();
        let tip = |body: &str| advice::Tip {
            group: "habit",
            title: "T".into(),
            body: body.into(),
            save: None,
            action: "x",
            goto: advice::Goto { area: "insights", page: "cost" },
            value: String::new(),
            caption: String::new(),
            fraction: 0.0,
            why: String::new(),
        };
        adv.tips = vec![tip("old body")];
        let hidden = findings_json(&UsageData::default(), &adv, &m);
        assert_eq!((hidden["tips"].as_array().unwrap().len(), hidden["dismissed"].as_u64()), (0, Some(1)));
        adv.tips = vec![tip("new numbers")];
        assert_eq!(findings_json(&UsageData::default(), &adv, &m)["tips"].as_array().unwrap().len(), 1);
        restore_in(&p).unwrap();
        assert!(read_dismissals(&p).is_empty());
    }

    #[test]
    fn caches_use_each_rows_own_prices() {
        let rows = vec![UsageRow::new(Agent::Claude, d("2026-12-06"), "claude-opus-5", "p", "s", 1_000_000, 0, 1_000_000, 0)];
        let c = cache_stats(&rows, 7, d("2026-12-06"));
        assert_eq!(c[0]["hit_pct"], 50);
        assert!((c[0]["saved"].as_f64().unwrap() - 13.5).abs() < 1e-6); // $15 input, 90% saved
    }

    #[test]
    fn speed_and_reliability_shapes_with_no_history() {
        let w = windows(&[], 7);
        let s = speed_json(&w);
        assert_eq!(s["sessions"], 0);
        assert_eq!(s["histogram"].as_array().unwrap().len(), 7);
        assert_eq!(s["kpis"][0]["series"].as_array().unwrap().len(), 7);
        let r = reliability_json(&w);
        assert_eq!(r["per_day"].as_array().unwrap().len(), 7);
        let c = context_json(&w, &[], &[], d("2026-12-06"));
        assert!(c["cache_hit_pct"].is_null());
    }
}
