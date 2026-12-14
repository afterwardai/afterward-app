use crate::args::{days, parse};
use crate::fmt::{ago, arr, bytes, clip, count, duration, f, money, s, table};
use crate::{Fail, Source};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

fn usage(e: String) -> Fail {
    Fail::Usage(e)
}
fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default() + "\n"
}
/// A read that may fail on its own without taking the whole command down: the error is kept and shown.
fn soft(r: Result<Value, String>, errors: &mut Vec<String>, what: &str) -> Option<Value> {
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            errors.push(format!("{what}: {e}"));
            None
        }
    }
}

// MARK: status

pub fn status(argv: &[String], src: &dyn Source, now: DateTime<Utc>) -> Result<String, Fail> {
    let p = parse(argv, &[], &["json", "scan"]).map_err(usage)?;
    if !p.words.is_empty() {
        return Err(usage("status takes no arguments".into()));
    }
    let mut errors = vec![];
    // Reading the whole disk takes about a minute, so it only happens when asked for.
    let scan = if p.on("scan") {
        eprintln!("aw: scanning your disk, this takes about a minute…");
        soft(src.call("disk", "scan", json!({ "force": false })), &mut errors, "disk scan")
    } else {
        None
    };
    let live = soft(src.call("traces", "live", json!({ "record": false })), &mut errors, "agents");
    let cost = soft(src.call("insights", "cost", json!({ "days": 30, "agent": Value::Null })), &mut errors, "cost");

    if p.on("json") {
        return Ok(pretty(&json!({
            "disk": scan.as_ref().map(|v| json!({ "safe_bytes": f(v, "safe_bytes"), "found_bytes": f(v, "total_bytes"), "scanned_at": s(v, "scanned_at") })),
            "agents": live.as_ref().map(|v| json!({ "running": arr(v, "agents").len(), "working": f(v, "working"), "needs_input": f(v, "needs_input") })),
            "cost": cost.as_ref().map(|v| json!({ "today": f(v, "today"), "yesterday": f(v, "yesterday"), "month_to_date": f(v, "month_to_date"), "projected_month": f(v, "projected_month") })),
            "errors": errors,
        })));
    }
    let mut out = String::from("Afterward\n\n");
    let row = |k: &str, v: String| format!("  {k:<15}{v}\n");
    out += &match &scan {
        Some(v) => row(
            "Safe to clear",
            format!("{} of {} found, scanned {}", bytes(f(v, "safe_bytes")), bytes(f(v, "total_bytes")), ago(s(v, "scanned_at"), now)),
        ),
        None if !p.on("scan") => row("Safe to clear", "not scanned. aw status --scan reads the disk (about a minute)".into()),
        None => row("Safe to clear", "unavailable".into()),
    };
    out += &match &live {
        Some(v) => {
            let (run, work, need) = (arr(v, "agents").len(), f(v, "working") as u32, f(v, "needs_input") as u32);
            row("Agents", if run == 0 { "none running".into() } else { format!("{run} running, {work} working, {need} need you") })
        }
        None => row("Agents", "unavailable".into()),
    };
    out += &match &cost {
        Some(v) => row(
            "Spend today",
            format!("{}, yesterday {}, this month {}", money(f(v, "today")), money(f(v, "yesterday")), money(f(v, "month_to_date"))),
        ),
        None => row("Spend today", "unavailable".into()),
    };
    for e in &errors {
        out += &format!("\n  ! {e}");
    }
    if !errors.is_empty() {
        out.push('\n');
    }
    Ok(out)
}

// MARK: sessions

/// Session logs name agents in short form; people type them in any case.
fn log_name(a: &str) -> String {
    match a.to_lowercase().as_str() {
        "claude" => "Claude".into(),
        "codex" => "Codex".into(),
        "pi" => "Pi".into(),
        "opencode" => "OpenCode".into(),
        _ => a.to_string(),
    }
}

fn history(src: &dyn Source, agent: &str, query: &str, period: u32, limit: u32) -> Result<Value, Fail> {
    let args = json!({ "agent": agent, "query": query, "mark": "any", "folder_deleted": false, "day": Value::Null, "period": period, "limit": limit, "project": "" });
    src.call("traces", "history", args).map_err(Fail::Run)
}

fn row_json(r: &Value) -> Value {
    json!({
        "id": s(r, "session_id"), "file": s(r, "id"), "agent": s(r, "agent"), "title": s(r, "title"), "project": s(r, "project"),
        "branch": s(r, "branch"), "cwd": s(r, "cwd"), "first": s(r, "first"), "last": s(r, "last"), "cost": f(r, "cost"), "tokens": f(r, "tokens"),
    })
}

pub fn sessions(argv: &[String], src: &dyn Source, now: DateTime<Utc>) -> Result<String, Fail> {
    let p = parse(argv, &["agent", "since", "search", "limit"], &["json"]).map_err(usage)?;
    if !p.words.is_empty() {
        return Err(usage("sessions takes options, not words. Use --search TEXT".into()));
    }
    let period = days(p.value("since").unwrap_or("7d")).map_err(usage)?;
    let limit: u32 = match p.value("limit") {
        Some(l) => {
            l.parse().ok().filter(|n| (1..=500).contains(n)).ok_or_else(|| usage("--limit must be a number from 1 to 500".into()))?
        }
        None => 20,
    };
    let h = history(src, &p.value("agent").map(log_name).unwrap_or_default(), p.value("search").unwrap_or(""), period, limit)?;
    let rows = arr(&h, "rows");
    if p.on("json") {
        return Ok(pretty(
            &json!({ "total": f(&h, "total"), "shown": rows.len(), "sessions": rows.iter().map(row_json).collect::<Vec<_>>() }),
        ));
    }
    if rows.is_empty() {
        return Ok(format!("No sessions in the last {period} day{}.\n", if period == 1 { "" } else { "s" }));
    }
    let body: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            vec![
                s(r, "session_id").chars().take(8).collect(),
                ago(s(r, "last"), now),
                s(r, "agent").to_string(),
                money(f(r, "cost")),
                clip(s(r, "title"), 56),
                clip(s(r, "project"), 24),
            ]
        })
        .collect();
    let mut out = table(&["ID", "WHEN", "AGENT", "COST", "TITLE", "PROJECT"], &body, &[3]);
    let shown = rows.len() as f64;
    if f(&h, "total") > shown {
        out += &format!("\n{} of {} sessions. Use --limit or --search to narrow.\n", shown, f(&h, "total"));
    }
    Ok(out)
}

// MARK: trace

fn resolve(src: &dyn Source, key: &str) -> Result<Value, Fail> {
    if key.len() < 4 {
        return Err(usage("give at least 4 characters of the session id (see aw sessions)".into()));
    }
    let h = history(src, "", "", 3650, 2000)?;
    let hits: Vec<&Value> =
        arr(&h, "rows").iter().filter(|r| s(r, "session_id").starts_with(key) || s(r, "id") == key || s(r, "id").ends_with(key)).collect();
    match hits.as_slice() {
        [] => Err(Fail::Run(format!("no session starts with \"{key}\". Try aw sessions --since 90d"))),
        [one] => Ok((*one).clone()),
        many => {
            let list: Vec<String> = many
                .iter()
                .take(5)
                .map(|r| format!("{} {}", s(r, "session_id").chars().take(12).collect::<String>(), clip(s(r, "title"), 40)))
                .collect();
            Err(Fail::Run(format!("\"{key}\" matches {} sessions: {}. Give more of the id", many.len(), list.join("; "))))
        }
    }
}

/// The first line that says something, from a failed step's output.
fn error_line(output: &str) -> String {
    let mut lines = output.lines().map(str::trim).filter(|l| !l.is_empty());
    // "Exit code 1" alone says nothing; the line after it does.
    let first =
        lines.find(|l| !l.to_lowercase().starts_with("exit code")).or_else(|| output.lines().map(str::trim).find(|l| !l.is_empty()));
    clip(first.unwrap_or("no message"), 110)
}

pub fn trace(argv: &[String], src: &dyn Source, now: DateTime<Utc>) -> Result<String, Fail> {
    let p = parse(argv, &[], &["json", "steps", "all"]).map_err(usage)?;
    let [key] = p.words.as_slice() else { return Err(usage("usage: aw trace <id>. Find ids with aw sessions".into())) };
    let row = resolve(src, key)?;
    let d = src.call("traces", "detail", json!({ "file": s(&row, "id") })).map_err(Fail::Run)?;
    if d.get("readable").and_then(Value::as_bool) == Some(false) {
        return Err(Fail::Run(format!(
            "{} keeps no step log, so only the totals are known: {} and {} tokens",
            s(&d, "agent"),
            money(f(&d, "cost")),
            count(f(&d, "tokens"))
        )));
    }
    let body = d.get("detail").cloned().unwrap_or(Value::Null);
    let mut steps = vec![];
    for t in arr(&body, "turns") {
        for sp in arr(t, "spans") {
            steps.push(json!({ "prompt": f(t, "id") + 1.0, "title": s(sp, "title"), "kind": s(sp, "kind"), "ms": f(sp, "ms"), "failed": sp.get("failed").and_then(Value::as_bool).unwrap_or(false), "error": if sp.get("failed").and_then(Value::as_bool) == Some(true) { error_line(s(sp, "output")) } else { String::new() } }));
        }
    }
    let failed: Vec<&Value> = steps.iter().filter(|x| x["failed"] == true).collect();
    let facts = d.get("facts").cloned().unwrap_or(Value::Null);
    if p.on("json") {
        let mut o = json!({
            "id": s(&row, "session_id"), "file": s(&row, "id"), "agent": s(&d, "agent"), "title": s(&d, "title"), "project": s(&d, "project"), "branch": s(&d, "branch"),
            "first": s(&d, "first"), "last": s(&d, "last"), "cost": f(&d, "cost"), "tokens": f(&d, "tokens"), "working_seconds": f(&body, "seconds"), "waiting_seconds": f(&facts, "wait_seconds"),
            "prompts": arr(&body, "turns").len(), "steps": steps.len(), "failed": failed.len(), "peak_context": f(&facts, "peak_context"), "last_text": s(&facts, "last_text"),
            "failures": failed,
        });
        if p.on("steps") {
            o["all_steps"] = json!(steps);
        }
        return Ok(pretty(&o));
    }
    let mut out = format!("{}\n", s(&d, "title"));
    out += &format!(
        "{} · {} · {}\n\n",
        s(&d, "agent"),
        s(&d, "project"),
        if s(&d, "branch").is_empty() { "no branch" } else { s(&d, "branch") }
    );
    let r = |k: &str, v: String| format!("  {k:<13}{v}\n");
    out += &r("When", ago(s(&d, "last"), now));
    out += &r("Working", format!("{}, {} waiting on you", duration(f(&body, "seconds")), duration(f(&facts, "wait_seconds"))));
    out += &r("Cost", format!("{}, {} tokens", money(f(&d, "cost")), count(f(&d, "tokens"))));
    out += &r("Steps", format!("{} across {} prompts, {} failed", steps.len(), arr(&body, "turns").len(), failed.len()));
    out += &r("Peak context", count(f(&facts, "peak_context")));
    if !s(&facts, "last_text").is_empty() {
        out += &format!("\n  Ended with: {}\n", clip(s(&facts, "last_text"), 100));
    }
    if p.on("steps") {
        let rows: Vec<Vec<String>> = steps
            .iter()
            .map(|x| {
                vec![
                    format!("{}", x["prompt"].as_f64().unwrap_or(0.0)),
                    clip(x["title"].as_str().unwrap_or(""), 60),
                    duration(x["ms"].as_f64().unwrap_or(0.0) / 1000.0),
                    if x["failed"] == true { "failed".into() } else { String::new() },
                ]
            })
            .collect();
        out += &format!("\n{}", table(&["PROMPT", "STEP", "TIME", ""], &rows, &[0, 2]));
    } else if !failed.is_empty() {
        let cap = if p.on("all") { failed.len() } else { 8 };
        out += "\n  What failed\n";
        for x in failed.iter().take(cap) {
            out += &format!(
                "    {}  {}\n      {}\n",
                format_args!("p{}", x["prompt"].as_f64().unwrap_or(0.0)),
                clip(x["title"].as_str().unwrap_or(""), 70),
                x["error"].as_str().unwrap_or("")
            );
        }
        if failed.len() > cap {
            out += &format!("    …and {} more. Use --all\n", failed.len() - cap);
        }
    }
    Ok(out)
}

// MARK: cost

pub fn cost(argv: &[String], src: &dyn Source) -> Result<String, Fail> {
    let p = parse(argv, &["since", "by", "agent"], &["json"]).map_err(usage)?;
    if !p.words.is_empty() {
        return Err(usage("cost takes options, not words. Try --by project".into()));
    }
    let period = days(p.value("since").unwrap_or("30d")).map_err(usage)?;
    let by = p.value("by").unwrap_or("day");
    if !["day", "agent", "project", "model"].contains(&by) {
        return Err(usage(format!("--by must be day, agent, project or model, not \"{by}\"")));
    }
    let agent = p.value("agent").map(|a| Value::String(a.to_lowercase())).unwrap_or(Value::Null);
    let c = src.call("insights", "cost", json!({ "days": period, "agent": agent })).map_err(Fail::Run)?;

    // (name, cost, tokens) for the chosen grouping, biggest first for everything but days (which stay in date order).
    let mut rows: Vec<(String, f64, f64)> = match by {
        "day" => arr(&c, "daily").iter().map(|d| (s(d, "date").to_string(), f(d, "cost"), f(d, "tokens"))).collect(),
        "agent" => {
            let names: HashMap<&str, &str> = arr(&c, "agents").iter().map(|a| (s(a, "id"), s(a, "name"))).collect();
            let mut sum: HashMap<String, f64> = HashMap::new();
            for d in arr(&c, "daily") {
                if let Some(m) = d.get("by_agent").and_then(Value::as_object) {
                    for (k, v) in m {
                        *sum.entry(names.get(k.as_str()).copied().unwrap_or(k).to_string()).or_default() += v.as_f64().unwrap_or(0.0);
                    }
                }
            }
            sum.into_iter().map(|(k, v)| (k, v, 0.0)).collect()
        }
        "project" => arr(&c, "projects").iter().map(|d| (s(d, "name").to_string(), f(d, "cost"), f(d, "tokens"))).collect(),
        _ => arr(&c, "models")
            .iter()
            .map(|d| (format!("{} ({})", s(d, "label"), s(d, "agent_name")), f(d, "cost"), f(d, "tokens")))
            .collect(),
    };
    if by != "day" {
        rows.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    }
    if p.on("json") {
        return Ok(pretty(&json!({
            "days": period, "total": f(&c, "total"), "today": f(&c, "today"), "yesterday": f(&c, "yesterday"), "month_to_date": f(&c, "month_to_date"),
            "projected_month": f(&c, "projected_month"), "tokens": f(&c, "tokens"), "sessions": f(&c, "sessions"), "cache_saved": f(&c, "cache_saved"),
            "by": by, "rows": rows.iter().map(|(n, c, t)| json!({ "name": n, "cost": c, "tokens": t })).collect::<Vec<_>>(),
        })));
    }
    let mut out = format!(
        "Last {period} day{}: {} across {} sessions, {} tokens\n",
        if period == 1 { "" } else { "s" },
        money(f(&c, "total")),
        count(f(&c, "sessions")),
        count(f(&c, "tokens"))
    );
    out += &format!(
        "Today {}, yesterday {}, this month {} (on track for {})\n",
        money(f(&c, "today")),
        money(f(&c, "yesterday")),
        money(f(&c, "month_to_date")),
        money(f(&c, "projected_month"))
    );
    if f(&c, "cache_saved") > 0.0 {
        out += &format!("Caching saved about {}\n", money(f(&c, "cache_saved")));
    }
    if rows.is_empty() {
        return Ok(out + "\nNo usage in this window.\n");
    }
    let body: Vec<Vec<String>> =
        rows.iter().map(|(n, c, t)| vec![n.clone(), money(*c), if *t > 0.0 { count(*t) } else { String::new() }]).collect();
    out += &format!("\n{}", table(&[&by.to_uppercase(), "COST", "TOKENS"], &body, &[1, 2]));
    Ok(out)
}

// MARK: clean

/// Shows what Cleanup would do. It never sends `confirm`, so the core can only answer with a plan.
pub fn clean(argv: &[String], src: &dyn Source) -> Result<String, Fail> {
    if let Some(bad) = argv.iter().find(|a| ["--yes", "-y", "--confirm", "--permanent", "--force"].contains(&a.as_str())) {
        return Err(usage(format!(
            "{bad}: aw never clears anything. Review the list in the app (Cleanup), where you choose what is deleted"
        )));
    }
    let p = parse(argv, &[], &["json"]).map_err(usage)?;
    if !p.words.is_empty() {
        return Err(usage("clean takes no arguments. It only shows what would go".into()));
    }
    eprintln!("aw: scanning your disk, this takes about a minute…");
    let scan = src.call("disk", "scan", json!({ "force": false })).map_err(Fail::Run)?;
    let items = arr(&scan, "items");
    // "Only here" means nothing else has a copy. Those are never part of a safe list.
    let entries: Vec<String> = items
        .iter()
        .filter(|i| s(i, "tier") != "only_here")
        .flat_map(|i| arr(i, "entries").iter().map(|e| s(e, "id").to_string()))
        .collect();
    let out = if entries.is_empty() { Value::Null } else { src.call("disk", "clean", json!({ "entries": entries })).map_err(Fail::Run)? };
    if !entries.is_empty() && out.get("dry_run").and_then(Value::as_bool) != Some(true) {
        return Err(Fail::Run("the core did not answer with a dry run, so nothing is shown. Nothing was changed".into()));
    }
    let plan = out.get("plan").cloned().unwrap_or(Value::Null);
    let (bytes_total, n) = (f(&plan, "bytes"), f(&plan, "count") as u32);
    if p.on("json") {
        return Ok(pretty(&json!({
            "dry_run": true, "would_free_bytes": bytes_total, "items_to_move": n, "refused": f(&plan, "refused"),
            "groups": items.iter().map(|i| json!({ "title": s(i, "title"), "tier": s(i, "tier"), "bytes": f(i, "bytes"), "note": s(i, "regret") })).collect::<Vec<_>>(),
            "rows": arr(&plan, "rows").iter().map(|r| json!({ "name": s(r, "name"), "action": s(r, "action"), "bytes": f(r, "bytes"), "tier": s(r, "tier"), "refused": r.get("refused").cloned().unwrap_or(Value::Null) })).collect::<Vec<_>>(),
        })));
    }
    if items.is_empty() {
        return Ok("Nothing to clear. Run a scan in the app if this looks wrong.\n".into());
    }
    let tier = |t: &str| match t {
        "rebuildable" => "Rebuilds itself",
        "on_remote" => "On a remote",
        _ => "Only here",
    };
    let body: Vec<Vec<String>> = items
        .iter()
        .map(|i| vec![clip(s(i, "title"), 40), tier(s(i, "tier")).to_string(), bytes(f(i, "bytes")), clip(s(i, "regret"), 50)])
        .collect();
    let mut o = table(&["WHAT", "TIER", "SIZE", "IF YOU LOSE IT"], &body, &[2]);
    o += &format!(
        "\nDry run: {n} item{} ({}) would be cleared. The app deletes for good unless you pick the Trash.",
        if n == 1 { "" } else { "s" },
        bytes(bytes_total)
    );
    if f(&plan, "refused") > 0.0 {
        o += &format!(" {} refused (an agent is running there, or the path is protected).", f(&plan, "refused"));
    }
    o += "\nNothing was changed. Review and clear in the app: Cleanup.\n";
    Ok(o)
}
