//! Safety net for refactoring: what screens receive and what is saved to disk, recorded from made-up data in a temporary
//! home folder. A change here means a screen or an existing user's files would see something different.
//!
//! `UPDATE_WIRE=1 cargo test -p afterward-core --test wire` records the new answers; read the diff before keeping it.
use chrono::{Duration, NaiveTime, TimeZone, Utc};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

const SNAPSHOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/wire.json");

fn put(path: &Path, lines: &[Value]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(path, text).unwrap();
}

/// Noon yesterday (UTC, which the test sets as its time zone) plus `seconds`: always inside every period, never
/// across midnight, and on the same day whatever zone the machine running it is in.
fn at(seconds: i64) -> String {
    let day = Utc::now().date_naive() - Duration::days(1);
    let noon = Utc.from_utc_datetime(&day.and_time(NaiveTime::from_hms_opt(12, 0, 0).unwrap()));
    (noon + Duration::seconds(seconds)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// One session for each agent that writes plain files, one Claude helper, and a project with something to rebuild.
fn fixture(home: &Path) -> PathBuf {
    let cwd = home.join("Developer/sample-app");
    std::fs::create_dir_all(cwd.join("node_modules/dep")).unwrap();
    std::fs::write(cwd.join("package.json"), "{}").unwrap();
    std::fs::write(cwd.join("node_modules/dep/index.js"), "x".repeat(4096)).unwrap();
    let c = cwd.to_string_lossy().to_string();

    let log = home.join(".claude/projects/-sample-app/aaaa.jsonl");
    let usage = |i, o| json!({ "input_tokens": i, "output_tokens": o, "cache_read_input_tokens": 500, "cache_creation_input_tokens": 50 });
    let user = |t: i64, content: Value| json!({ "type": "user", "sessionId": "aaaa", "cwd": c, "gitBranch": "main", "timestamp": at(t), "message": { "role": "user", "content": content } });
    let reply = |t: i64, id: &str, side: bool, content: Value| json!({ "type": "assistant", "isSidechain": side, "sessionId": "aaaa", "cwd": c, "timestamp": at(t), "message": { "id": id, "model": "claude-sonnet-5", "usage": usage(1000, 200), "content": content } });
    put(
        &log,
        &[
            user(0, json!("fix the retry loop in src/billing.rs")),
            reply(5, "m1", false, json!([{ "type": "tool_use", "id": "t1", "name": "Bash", "input": { "command": "cargo test" } }])),
            user(20, json!([{ "type": "tool_result", "tool_use_id": "t1", "is_error": true, "content": "error: test failed" }])),
            reply(
                30,
                "m2",
                false,
                json!([{ "type": "tool_use", "id": "t2", "name": "Edit", "input": { "file_path": format!("{c}/src/billing.rs"), "old_string": "a", "new_string": "b" } }]),
            ),
            user(31, json!([{ "type": "tool_result", "tool_use_id": "t2", "content": "ok" }])),
            reply(40, "m3", false, json!([{ "type": "text", "text": "Fixed the loop." }])),
        ],
    );
    put(
        &home.join(".claude/projects/-sample-app/aaaa/subagents/agent-1.jsonl"),
        &[reply(
            10,
            "h1",
            true,
            json!([{ "type": "tool_use", "id": "h1t", "name": "Read", "input": { "file_path": format!("{c}/package.json") } }]),
        )],
    );

    put(
        &home.join(".codex/sessions/2026/01/01/rollout-b.jsonl"),
        &[
            json!({ "timestamp": at(100), "type": "session_meta", "payload": { "id": "bbbb", "cwd": c } }),
            json!({ "timestamp": at(101), "type": "response_item", "payload": { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "port the parser" }] } }),
            json!({ "timestamp": at(130), "type": "event_msg", "payload": { "type": "token_count", "info": { "total_token_usage": { "input_tokens": 2000, "cached_input_tokens": 500, "output_tokens": 300 } } } }),
        ],
    );
    put(
        &home.join(".pi/agent/sessions/s/p.jsonl"),
        &[
            json!({ "type": "session", "id": "cccc", "cwd": c, "timestamp": at(200) }),
            json!({ "type": "message", "timestamp": at(201), "message": { "role": "user", "content": "tidy the readme" } }),
            json!({ "type": "message", "timestamp": at(220), "message": { "role": "assistant", "timestamp": 1_800_000_000_000_i64, "model": "m", "usage": { "input": 10, "output": 5, "cacheRead": 0, "cacheWrite": 0, "cost": { "total": 0.5 } } } }),
        ],
    );

    put(&home.join(".claude/skills/sample-skill/SKILL.md"), &[json!("---\nname: sample-skill\ndescription: Does a sample thing.\n---")]);
    put(
        &home.join(".claude/settings.json"),
        &[
            json!({ "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "echo done" }] }] }, "mcpServers": { "sample": { "command": "sample-mcp" } } }),
        ],
    );
    log
}

/// Dates, times and the temporary folder differ on every run; everything else must not.
fn stable(v: &Value, home: &str) -> Value {
    let when = regex::Regex::new(r"\d{4}-\d{2}-\d{2}([T ][0-9:.]+(Z|[+-]\d{2}:\d{2})?)?|\d{8}-\d{6}").unwrap();
    let words = regex::Regex::new(
        r"\b(Mon|Tue|Wed|Thu|Fri|Sat|Sun)[a-z]*\b|\b(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) +\d{1,2}(, \d{4})?( \d{2}:\d{2})?",
    )
    .unwrap();
    let text = |s: &str| words.replace_all(&when.replace_all(&s.replace(home, "<home>"), "<time>"), "<day>").into_owned();
    match v {
        Value::String(s) => Value::String(text(s)),
        Value::Number(n) => match n.as_f64() {
            Some(x) if x.abs() > 1e9 => json!("<epoch or size>"),
            Some(x) if x.fract() != 0.0 => json!((x * 1e6).round() / 1e6),
            _ => v.clone(),
        },
        Value::Array(a) => Value::Array(a.iter().map(|x| stable(x, home)).collect()),
        // Key order carries no meaning, and some maps are keyed by a day number.
        Value::Object(o) => {
            let mut all: Vec<(String, Value)> = o
                .iter()
                .map(|(k, x)| {
                    (if k.len() > 3 && k.bytes().all(|b| b.is_ascii_digit()) { "<number>".into() } else { text(k) }, stable(x, home))
                })
                .collect();
            all.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(all.into_iter().collect())
        }
        _ => v.clone(),
    }
}

/// Only names and kinds, for answers that depend on the machine (free space, installed tools, measured sizes).
fn shape(v: &Value) -> Value {
    fn merge(a: Value, b: Value) -> Value {
        match (a, b) {
            (a, b) if a == b => a,
            (Value::Object(mut a), Value::Object(b)) => {
                for (k, v) in b {
                    let joined = match a.remove(&k) {
                        Some(old) => merge(old, v),
                        None => v,
                    };
                    a.insert(k, joined);
                }
                Value::Object(a)
            }
            (Value::Array(a), Value::Array(b)) => Value::Array(a.into_iter().chain(b).reduce(merge).into_iter().collect()),
            (a, _) if a == json!("null") => json!("optional"),
            (_, b) if b == json!("null") => json!("optional"),
            (a, _) => a,
        }
    }
    match v {
        Value::Null => json!("null"),
        Value::Bool(_) => json!("bool"),
        Value::Number(_) => json!("number"),
        Value::String(_) => json!("text"),
        Value::Array(a) => Value::Array(a.iter().map(shape).reduce(merge).into_iter().collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), shape(x))).collect()),
    }
}

struct Record {
    home: String,
    out: Map<String, Value>,
}

impl Record {
    fn call(&mut self, label: &str, module: &str, method: &str, args: Value) -> Value {
        match afterward_core::dispatch(module, method, args) {
            Ok(v) => v,
            Err(e) => json!({ "error": e, "from": label }),
        }
    }
    /// Keep the whole answer.
    fn exact(&mut self, module: &str, method: &str, args: Value) {
        self.exact_with(module, method, args, |_| {});
    }
    /// Keep the whole answer after the caller has blanked out what depends on the hour it was asked.
    fn exact_with(&mut self, module: &str, method: &str, args: Value, tidy: impl Fn(&mut Value)) {
        let label = format!("{module}.{method} {args}");
        let mut v = self.call(&label, module, method, args);
        tidy(&mut v);
        self.out.insert(stable(&json!(label), &self.home).as_str().unwrap().to_string(), stable(&v, &self.home));
    }
    /// Keep only its shape.
    fn shaped(&mut self, module: &str, method: &str, args: Value) {
        self.shaped_without(module, method, args, &[]);
    }
    /// Keep only its shape, leaving out fields that depend on how fast this machine is.
    fn shaped_without(&mut self, module: &str, method: &str, args: Value, skip: &[&str]) {
        self.shaped_with(module, method, args, skip, |_| {});
    }
    /// Like `shaped_without`, then lets the caller blank out values that depend on this machine.
    fn shaped_with(&mut self, module: &str, method: &str, args: Value, skip: &[&str], tidy: impl Fn(&mut Value)) {
        let label = format!("{module}.{method} {args} (shape)");
        let mut v = self.call(&label, module, method, args);
        if let Value::Object(o) = &mut v {
            for k in skip {
                o.remove(*k);
            }
        }
        tidy(&mut v);
        self.out.insert(stable(&json!(label), &self.home).as_str().unwrap().to_string(), stable(&shape(&v), &self.home));
    }
}

fn saved_files(data: &Path, dir: &Path, out: &mut Map<String, Value>, home: &str) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            saved_files(data, &p, out, home);
            continue;
        }
        let name = p.strip_prefix(data).unwrap().to_string_lossy().to_string();
        let name = stable(&json!(name), home).as_str().unwrap().to_string();
        // What the last scan measured, kept only where the system keeps a record of file changes: not the same everywhere.
        if name == "cleanup/scan-memo.json" {
            continue;
        }
        let value = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let kept = match value {
            // Choices a person made must read back exactly; the rest are caches, where the layout matters.
            Some(v)
                if ["prefs.json", "cleanup/rules.json", "cleanup/disk-settings.json", "cleanup/keep-folders.json"]
                    .contains(&name.as_str()) =>
            {
                stable(&v, home)
            }
            Some(v) => stable(&shape(&v), home),
            None => json!("not JSON"),
        };
        out.insert(format!("file {name}"), kept);
    }
}

#[test]
fn screens_and_saved_files_are_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let data = home.join("Library/Application Support/Afterward");
    // The only test in this binary, so nothing else sees these.
    std::env::set_var("HOME", &home);
    std::env::set_var("PATH", "/usr/bin:/bin");
    std::env::set_var("TZ", "UTC");
    std::env::set_var("AFTERWARD_NO_IMPORT", "1");
    std::env::remove_var("AFTERWARD_DATA");
    std::env::remove_var("AFTERWARD_DATA_DIR");
    std::env::remove_var("XDG_DATA_HOME");
    let log = fixture(&home);
    let file = log.to_string_lossy().to_string();
    let mut r = Record { home: home.to_string_lossy().to_string(), out: Map::new() };

    r.exact("settings", "get", Value::Null);
    r.exact("settings", "first_run", Value::Null);
    r.exact(
        "settings",
        "set_many",
        json!({ "values": { "stale_days": 21, "keep_folders": ["~/Developer/keep-me"], "budget_daily": 20.0 } }),
    );
    r.exact("settings", "set_roots", json!({ "roots": [home.join("Developer")] }));
    r.exact("settings", "set", json!({ "key": "nope", "value": 1 }));
    r.exact("settings", "pause_alerts", json!({ "until": 0 }));
    // The week number and the Friday evening digest follow the calendar; `prefs` tests both with fixed dates.
    r.exact_with("settings", "notify_state", Value::Null, |v| {
        for key in ["week_id", "digest_due"] {
            if let Some(x) = v.get_mut(key) {
                *x = json!("<calendar>");
            }
        }
    });
    r.shaped("settings", "detect_roots", Value::Null);
    r.shaped("settings", "data_info", Value::Null);

    r.exact("disk", "settings", Value::Null);
    r.exact("disk", "settings_set", json!({ "allow_unattended": false }));
    r.exact("disk", "rules", Value::Null);
    r.exact("disk", "rule_set", json!({ "id": "build", "enabled": true, "days": 30 }));
    r.exact("disk", "rule_history", Value::Null);
    r.shaped("disk", "storage", json!({ "hours": 24 }));
    r.shaped("disk", "scan", json!({ "force": true }));
    r.shaped("disk", "sources", Value::Null);
    r.shaped("disk", "clean", json!({ "entries": [], "confirm": false }));
    r.shaped("disk", "history", Value::Null);
    r.shaped("disk", "vault", Value::Null);
    r.shaped("disk", "nope", Value::Null);

    // Which slot a session falls in moves with the hour the test runs, so the slots are folded into totals.
    r.exact_with("traces", "history", Value::Null, |v| {
        let total = |a: &Value| json!(a.as_array().map_or(0.0, |x| x.iter().filter_map(Value::as_f64).sum::<f64>()));
        if let Some(Value::Object(series)) = v.pointer_mut("/stats/series") {
            for (_, a) in series.iter_mut() {
                *a = json!([total(a)]);
            }
        }
        if let Some(Value::Array(chart)) = v.get_mut("chart") {
            let width = chart.first().and_then(|d| d["counts"].as_array()).map_or(0, Vec::len);
            let mut sums = vec![0u64; width];
            for d in chart.iter() {
                for (i, n) in d["counts"].as_array().into_iter().flatten().enumerate() {
                    sums[i] += n.as_u64().unwrap_or(0);
                }
            }
            *chart = vec![json!({ "counts": sums, "day": "<time>" })];
        }
    });
    r.exact("traces", "detail", json!({ "file": file }));
    r.exact("traces", "prompts", Value::Null);
    // The log slots are counted back from the moment the test runs, so which slot a line lands in moves with the hour.
    r.exact_with("traces", "logs", Value::Null, |v| {
        if let Some(Value::Array(slots)) = v.get_mut("slots") {
            let mut sums = [0u64; 2];
            for s in slots.iter() {
                for (i, n) in s.as_array().into_iter().flatten().take(2).enumerate() {
                    sums[i] += n.as_u64().unwrap_or(0);
                }
            }
            *slots = vec![json!(sums)];
        }
    });
    r.shaped("traces", "timeline", json!({ "hours": 48 }));
    r.exact("traces", "export_markdown", json!({ "file": file }));
    r.shaped("traces", "share_scan", json!({ "file": file }));
    r.shaped("traces", "note_set", json!({ "id": file, "starred": true, "tags": ["sample"], "text": "note" }));
    r.exact("traces", "notes", Value::Null);

    for method in ["cost", "speed", "reliability", "context", "advisor", "findings", "agents", "cost_csv"] {
        r.shaped("insights", method, Value::Null);
    }
    for method in ["skills", "mcp", "hooks", "budgets", "safety"] {
        r.shaped("agents", method, Value::Null);
    }
    // Which agents are running, and which tools and apps are installed, depends on the machine. Keep each
    // tool's name, description and the fields it has, and blank the values that change from one Mac to the next.
    r.shaped_with("agents", "tools", Value::Null, &["running"], |v| {
        let stable = ["id", "name", "blurb", "capabilities"];
        for tool in v.get_mut("tools").and_then(Value::as_array_mut).into_iter().flatten() {
            for (k, x) in tool.as_object_mut().into_iter().flatten() {
                if !stable.contains(&k.as_str()) {
                    *x = Value::Null;
                }
            }
        }
    });
    r.shaped("library", "files_large", Value::Null);
    r.shaped("library", "dups_scan", Value::Null);
    r.shaped("library", "tiers", Value::Null);
    r.shaped("limits", "status", Value::Null);
    r.shaped("background", "status", Value::Null);
    // A task is listed only after it has run past its quiet time, and notes follow tasks: both depend on the machine's speed.
    r.shaped_without("activity", "get", Value::Null, &["tasks", "notes"]);

    saved_files(&data, &data, &mut r.out, &r.home);
    let mut now = Map::new();
    let mut keys: Vec<_> = r.out.keys().cloned().collect();
    keys.sort();
    for k in keys {
        now.insert(k.clone(), r.out[&k].clone());
    }
    let now = serde_json::to_string_pretty(&Value::Object(now)).unwrap() + "\n";

    if std::env::var_os("UPDATE_WIRE").is_some() {
        std::fs::write(SNAPSHOT, &now).unwrap();
        return;
    }
    let before = std::fs::read_to_string(SNAPSHOT).expect("record it first with UPDATE_WIRE=1");
    if before != now {
        let at = before.lines().zip(now.lines()).position(|(a, b)| a != b).unwrap_or(before.lines().count().min(now.lines().count()));
        let around = |s: &str| s.lines().skip(at.saturating_sub(6)).take(14).collect::<Vec<_>>().join("\n");
        let others: Vec<String> = before
            .lines()
            .zip(now.lines())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .take(12)
            .map(|(i, (a, b))| format!("line {}: recorded {} / now {}", i + 1, a.trim(), b.trim()))
            .collect();
        std::fs::write(Path::new(env!("CARGO_TARGET_TMPDIR")).join("wire.json"), &now).unwrap();
        panic!(
            "Screens or saved files changed, first at line {}.\n--- recorded\n{}\n--- now\n{}\n--- lines that differ\n{}\nFull answer: {}/wire.json",
            at + 1,
            around(&before),
            around(&now),
            others.join("\n"),
            env!("CARGO_TARGET_TMPDIR")
        );
    }
}
