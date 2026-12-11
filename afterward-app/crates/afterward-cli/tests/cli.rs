//! The commands against a fixed set of answers, so the output and the arguments sent to the core are both checked.
use aw::{run, Fail, Source};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;

struct Fake {
    answers: HashMap<String, Result<Value, String>>,
    calls: RefCell<Vec<(String, Value)>>,
}

impl Fake {
    fn new() -> Self {
        Fake { answers: HashMap::new(), calls: RefCell::new(vec![]) }
    }
    fn with(mut self, call: &str, v: Value) -> Self {
        self.answers.insert(call.into(), Ok(v));
        self
    }
    fn failing(mut self, call: &str, why: &str) -> Self {
        self.answers.insert(call.into(), Err(why.into()));
        self
    }
    fn sent(&self, call: &str) -> Vec<Value> {
        self.calls.borrow().iter().filter(|(c, _)| c == call).map(|(_, a)| a.clone()).collect()
    }
}

impl Source for Fake {
    fn call(&self, module: &str, method: &str, args: Value) -> Result<Value, String> {
        let key = format!("{module}.{method}");
        self.calls.borrow_mut().push((key.clone(), args));
        self.answers.get(&key).cloned().unwrap_or_else(|| Err(format!("no answer for {key}")))
    }
}

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-11T12:00:00Z").unwrap().with_timezone(&Utc)
}
fn go(args: &[&str], src: &Fake) -> Result<String, Fail> {
    run(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), src, now())
}

fn scan() -> Value {
    json!({ "safe_bytes": 103e9, "total_bytes": 612e9, "scanned_at": "2026-12-11T11:56:00Z", "items": [
        { "id": "build", "tier": "rebuildable", "title": "Build folders · 13 projects", "regret": "Rebuilds in a few minutes", "bytes": 99.2e9, "entries": [{ "id": "ws:/a" }, { "id": "ws:/b" }] },
        { "id": "mine", "tier": "only_here", "title": "Only on this Mac", "regret": "Lost for good", "bytes": 16.7e9, "entries": [{ "id": "ws:/c" }] },
    ]})
}
fn live() -> Value {
    json!({ "working": 1, "needs_input": 1, "agents": [{ "pid": 1 }, { "pid": 2 }, { "pid": 3 }] })
}
fn cost() -> Value {
    json!({ "today": 12.4, "yesterday": 30.0, "month_to_date": 96.0, "projected_month": 310.0, "total": 443.14, "tokens": 37.6e6, "sessions": 14, "cache_saved": 50.0,
        "agents": [{ "id": "claude", "name": "Claude" }, { "id": "codex", "name": "Codex" }],
        "daily": [
            { "date": "2026-12-10", "cost": 10.0, "tokens": 1000000.0, "by_agent": { "claude": 8.0, "codex": 2.0 } },
            { "date": "2026-12-11", "cost": 5.0, "tokens": 2000000.0, "by_agent": { "claude": 5.0 } } ],
        "projects": [{ "name": "api", "cost": 3.0, "tokens": 10.0 }, { "name": "web", "cost": 12.0, "tokens": 20.0 }],
        "models": [{ "label": "Opus", "agent_name": "Claude", "cost": 13.0, "tokens": 30.0 }] })
}
fn rows() -> Value {
    json!({ "total": 3, "agents": ["Claude"], "rows": [
        { "id": "/h/.claude/projects/p/aaaa1111-0000.jsonl", "session_id": "aaaa1111-0000", "agent": "Claude", "title": "Add retry with backoff", "project": "api", "branch": "main", "cwd": "/h/api", "first": "2026-12-11T10:00:00Z", "last": "2026-12-11T11:56:00Z", "cost": 1.6, "tokens": 1000 },
        { "id": "/h/.claude/projects/p/aaaa2222-0000.jsonl", "session_id": "aaaa2222-0000", "agent": "Claude", "title": "Fix the flaky test", "project": "web", "branch": "", "cwd": "/h/web", "first": "2026-12-09T10:00:00Z", "last": "2026-12-09T12:00:00Z", "cost": 0.4, "tokens": 500 },
        { "id": "/h/.claude/projects/p/bbbb3333-0000.jsonl", "session_id": "bbbb3333-0000", "agent": "Codex", "title": "Rename things", "project": "api", "branch": "x", "cwd": "/h/api", "first": "2026-12-01T10:00:00Z", "last": "2026-12-01T12:00:00Z", "cost": 0.1, "tokens": 10 } ] })
}
fn detail() -> Value {
    json!({ "agent": "Claude", "readable": true, "title": "Add retry with backoff", "project": "api", "branch": "main", "first": "2026-12-11T10:00:00Z", "last": "2026-12-11T11:56:00Z",
        "cost": 1.6, "tokens": 1_000_000.0,
        "facts": { "last_text": "Opened PR 4521.", "wait_seconds": 660.0, "peak_context": 168000.0 },
        "detail": { "seconds": 1080.0, "turns": [{ "id": 0, "spans": [
            { "title": "Read the file", "kind": "read", "ms": 400.0, "failed": false, "output": "" },
            { "title": "Run the billing tests", "kind": "shell", "ms": 42000.0, "failed": true, "output": "Exit code 1\ntest billing::retry ... FAILED\nmore" } ] }] } })
}

// MARK: command line

#[test]
fn help_version_and_unknown_commands() {
    let f = Fake::new();
    assert!(go(&[], &f).unwrap().contains("Usage: aw <command>"));
    assert!(go(&["--help"], &f).unwrap().contains("Read-only"));
    assert!(go(&["--version"], &f).unwrap().starts_with("aw "));
    let e = go(&["nope"], &f).unwrap_err();
    assert_eq!((e.code(), e.message().contains("unknown command \"nope\"")), (2, true));
}

// MARK: status

#[test]
fn status_is_quick_by_default_and_reads_the_disk_only_when_asked() {
    let f = Fake::new().with("disk.scan", scan()).with("traces.live", live()).with("insights.cost", cost());
    let quick = go(&["status"], &f).unwrap();
    assert!(quick.contains("not scanned. aw status --scan"), "{quick}");
    assert!(f.sent("disk.scan").is_empty(), "no disk walk without --scan");
    let t = go(&["status", "--scan"], &f).unwrap();
    assert_eq!(f.sent("disk.scan").len(), 1);
    assert!(t.contains("103 GB of 612 GB found, scanned 4 min ago"), "{t}");
    assert!(t.contains("3 running, 1 working, 1 need you"), "{t}");
    assert!(t.contains("$12.40, yesterday $30.00, this month $96.00"), "{t}");
}

#[test]
fn status_keeps_going_when_one_read_fails() {
    let f = Fake::new().with("disk.scan", scan()).failing("traces.live", "no process list").with("insights.cost", cost());
    let t = go(&["status"], &f).unwrap();
    assert!(t.contains("Agents         unavailable"), "{t}");
    assert!(t.contains("! agents: no process list"), "{t}");
    let j: Value = serde_json::from_str(&go(&["status", "--json", "--scan"], &f).unwrap()).unwrap();
    assert_eq!(j["agents"], Value::Null);
    assert_eq!(j["disk"]["safe_bytes"], 103e9);
    assert_eq!(j["errors"][0], "agents: no process list");
}

// MARK: sessions

#[test]
fn sessions_pass_the_filters_to_the_core_and_print_a_table() {
    let f = Fake::new().with("traces.history", rows());
    let t = go(&["sessions", "--agent", "claude", "--since", "2w", "--search", "retry", "--limit", "5"], &f).unwrap();
    let a = &f.sent("traces.history")[0];
    assert_eq!(
        (a["agent"].as_str(), a["period"].as_u64(), a["limit"].as_u64(), a["query"].as_str()),
        (Some("Claude"), Some(14), Some(5), Some("retry"))
    );
    assert!(t.starts_with("ID"), "{t}");
    assert!(t.contains("aaaa1111  4 min ago"), "{t}");
    assert!(t.contains("Add retry with backoff"), "{t}");
    assert!(!t.contains("sessions. Use --limit"), "all were shown, so no hint to narrow: {t}");
}

#[test]
fn sessions_json_is_stable_and_trimmed() {
    let f = Fake::new().with("traces.history", rows());
    let j: Value = serde_json::from_str(&go(&["sessions", "--json"], &f).unwrap()).unwrap();
    assert_eq!(j["shown"], 3);
    assert_eq!(j["sessions"][0]["id"], "aaaa1111-0000");
    assert_eq!(j["sessions"][0]["file"], "/h/.claude/projects/p/aaaa1111-0000.jsonl");
    assert_eq!(j["sessions"][2]["agent"], "Codex");
}

#[test]
fn sessions_refuse_bad_input() {
    let f = Fake::new().with("traces.history", rows());
    for bad in [
        &["sessions", "--limit", "0"][..],
        &["sessions", "--limit", "9999"],
        &["sessions", "--since", "soon"],
        &["sessions", "retry"],
        &["sessions", "--bogus"],
    ] {
        assert_eq!(go(bad, &f).unwrap_err().code(), 2, "{bad:?}");
    }
    assert!(f.sent("traces.history").is_empty(), "nothing is asked of the core when the command is wrong");
}

// MARK: trace

#[test]
fn trace_finds_a_session_by_prefix_and_lists_what_failed() {
    let f = Fake::new().with("traces.history", rows()).with("traces.detail", detail());
    let t = go(&["trace", "aaaa1111"], &f).unwrap();
    assert_eq!(f.sent("traces.detail")[0]["file"], "/h/.claude/projects/p/aaaa1111-0000.jsonl");
    assert!(t.contains("Add retry with backoff"), "{t}");
    assert!(t.contains("18 min, 11 min waiting on you"), "{t}");
    assert!(t.contains("2 across 1 prompts, 1 failed"), "{t}");
    assert!(t.contains("test billing::retry ... FAILED"), "the line after \"Exit code 1\" is the useful one: {t}");
    assert!(t.contains("Ended with: Opened PR 4521."), "{t}");
}

#[test]
fn trace_steps_and_json() {
    let f = Fake::new().with("traces.history", rows()).with("traces.detail", detail());
    let t = go(&["trace", "aaaa1111", "--steps"], &f).unwrap();
    assert!(t.contains("Read the file") && t.contains("Run the billing tests") && t.contains("failed"), "{t}");
    let j: Value = serde_json::from_str(&go(&["trace", "aaaa1111", "--json", "--steps"], &f).unwrap()).unwrap();
    assert_eq!((j["steps"].as_u64(), j["failed"].as_u64()), (Some(2), Some(1)));
    assert_eq!(j["failures"][0]["error"], "test billing::retry ... FAILED");
    assert_eq!(j["all_steps"].as_array().unwrap().len(), 2);
}

#[test]
fn trace_says_when_the_id_is_missing_short_or_ambiguous() {
    let f = Fake::new().with("traces.history", rows()).with("traces.detail", detail());
    assert_eq!(go(&["trace", "abc"], &f).unwrap_err().code(), 2);
    assert_eq!(go(&["trace"], &f).unwrap_err().code(), 2);
    let none = go(&["trace", "zzzz9999"], &f).unwrap_err();
    assert!(none.message().contains("no session starts with"), "{}", none.message());
    let many = go(&["trace", "aaaa"], &f).unwrap_err();
    assert!(many.message().contains("matches 2 sessions"), "{}", many.message());
    assert!(f.sent("traces.detail").is_empty());
}

#[test]
fn trace_of_an_agent_without_step_logs_explains_itself() {
    let mut d = detail();
    d["readable"] = json!(false);
    let f = Fake::new().with("traces.history", rows()).with("traces.detail", d);
    assert!(go(&["trace", "aaaa1111"], &f).unwrap_err().message().contains("keeps no step log"));
}

// MARK: cost

#[test]
fn cost_groups_by_day_agent_project_and_model() {
    let f = Fake::new().with("insights.cost", cost());
    let by = |b: &str| go(&["cost", "--by", b], &f).unwrap();
    let day = by("day");
    assert!(day.contains("Last 30 days: $443 across 14 sessions"), "{day}");
    assert!(day.find("2026-12-10").unwrap() < day.find("2026-12-11").unwrap(), "days stay in date order: {day}");
    let agent = by("agent");
    assert!(agent.find("Claude").unwrap() < agent.find("Codex").unwrap() && agent.contains("$13.00"), "{agent}");
    let project = by("project");
    assert!(project.find("web").unwrap() < project.find("api").unwrap(), "biggest first: {project}");
    assert!(by("model").contains("Opus (Claude)"));
    assert_eq!(f.sent("insights.cost")[0]["days"], 30);
}

#[test]
fn cost_passes_the_window_and_agent_and_checks_its_options() {
    let f = Fake::new().with("insights.cost", cost());
    go(&["cost", "--since", "7d", "--agent", "Claude"], &f).unwrap();
    assert_eq!(f.sent("insights.cost")[0], json!({ "days": 7, "agent": "claude" }));
    assert_eq!(go(&["cost", "--by", "colour"], &f).unwrap_err().code(), 2);
    let j: Value = serde_json::from_str(&go(&["cost", "--json", "--by", "project"], &f).unwrap()).unwrap();
    assert_eq!((j["by"].as_str(), j["rows"][0]["name"].as_str()), (Some("project"), Some("web")));
}

// MARK: clean

fn plan(dry: bool) -> Value {
    json!({ "dry_run": dry, "plan": { "bytes": 99.2e9, "count": 2, "refused": 0, "rows": [{ "name": "api", "action": "purge", "bytes": 99.2e9, "tier": "rebuildable", "refused": null }] } })
}

#[test]
fn clean_is_a_dry_run_that_leaves_out_what_exists_only_here() {
    let f = Fake::new().with("disk.scan", scan()).with("disk.clean", plan(true));
    let t = go(&["clean"], &f).unwrap();
    let sent = &f.sent("disk.clean")[0];
    assert_eq!(sent["entries"], json!(["ws:/a", "ws:/b"]), "the entry that exists only here is not offered");
    assert!(sent.get("confirm").is_none() && sent.get("permanent").is_none(), "never asks the core to delete: {sent}");
    assert!(t.contains("Dry run: 2 items (99.2 GB) would go to the Trash."), "{t}");
    assert!(t.contains("Nothing was changed."), "{t}");
}

#[test]
fn clean_stops_if_the_core_does_not_answer_with_a_dry_run() {
    let f = Fake::new().with("disk.scan", scan()).with("disk.clean", plan(false));
    let e = go(&["clean"], &f).unwrap_err();
    assert!(e.message().contains("did not answer with a dry run"), "{}", e.message());
}

#[test]
fn clean_refuses_every_flag_that_would_delete() {
    let f = Fake::new().with("disk.scan", scan()).with("disk.clean", plan(true));
    for flag in ["--yes", "-y", "--confirm", "--permanent", "--force"] {
        let e = go(&["clean", flag], &f).unwrap_err();
        assert_eq!(e.code(), 2, "{flag}");
        assert!(e.message().contains("never clears anything"), "{flag}");
    }
    assert!(f.calls.borrow().is_empty(), "the core is not even asked");
}

#[test]
fn clean_with_nothing_found_asks_for_nothing() {
    let f = Fake::new().with("disk.scan", json!({ "items": [], "safe_bytes": 0, "total_bytes": 0 }));
    assert!(go(&["clean"], &f).unwrap().contains("Nothing to clear"));
    assert!(f.sent("disk.clean").is_empty());
}
