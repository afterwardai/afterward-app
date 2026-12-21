//! The app's background work in one place: which calls are tasks, what is worth telling the person, and the watcher
//! that keeps an eye on agents and disk space. The list itself lives in `afterward-task`, the inbox in
//! `afterward-notify`; this module is what connects them to Afterward's own modules.
use crate::disk::fmt_bytes;
use crate::traces::live;
use afterward_notify::{Center, Deliver, Kind, Message, Policy};
use afterward_task::{Flights, Registry, Spec, Status, Task};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Work that ends sooner than this never shows in the sidebar.
const QUIET_MS: u64 = 600;
/// A task that ran longer than this is worth a notification: the person has likely moved on.
const NOTIFY_AFTER_MS: u64 = 15_000;
const WATCH_EVERY: Duration = Duration::from_secs(8);
/// Disk space is checked once in this many watcher rounds (about five minutes).
const DISK_EVERY: u32 = 38;
/// Limits and budgets move slowly, and reading spend opens log files.
const SPEND_EVERY: u32 = 20;

pub static TASKS: LazyLock<Arc<Registry>> = LazyLock::new(|| Registry::new(QUIET_MS));
pub static NOTES: LazyLock<Center> = LazyLock::new(Center::default);
static FLIGHTS: LazyLock<Flights<Result<Value, String>>> = LazyLock::new(Default::default);
static AGENTS: Mutex<Option<Agents>> = Mutex::new(None);

// MARK: which calls are tasks

struct Plan {
    spec: Spec,
    /// A read: a second caller waits for the first instead of doing it again.
    shared: bool,
}

fn plan(module: &str, method: &str, args: &Value) -> Option<Plan> {
    let confirmed = args.get("confirm").and_then(Value::as_bool).unwrap_or(false);
    let read = |title: &str, route: &str| Some((title.to_string(), route.to_string(), true, false));
    // A change only counts once confirmed. Without that it is a dry run, which is quick and changes nothing.
    let change = |title: &str, route: &str| confirmed.then(|| (title.to_string(), route.to_string(), false, true));
    let (title, route, shared, keep) = match (module, method) {
        ("disk", "sources") => read("Measuring agent data", "cleanup/clean"),
        ("disk", "clean") => change(
            if args.get("permanent").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
                "Cleaning up"
            } else {
                "Moving to the Trash"
            },
            "cleanup/clean",
        ),
        ("disk", "archive") => change("Archiving transcripts", "cleanup/clean"),
        ("disk", "maintenance_run") => change("Running maintenance", "cleanup/optimize"),
        ("disk", "rule_run") => change("Running a cleanup rule", "cleanup/automate"),
        ("library", "apps_scan") => read("Scanning apps", "cleanup/apps"),
        ("library", "files_large") => read("Looking for large files", "cleanup/files"),
        ("library", "folders") => read("Measuring folders", "cleanup/files"),
        ("library", "dups_scan") => read("Comparing files for duplicates", "cleanup/files"),
        ("library", "docker_scan") => read("Reading Docker", "cleanup/containers"),
        ("library", "models_scan") => read("Scanning AI models", "cleanup/models"),
        ("library", "apps_remove") => change("Removing apps", "cleanup/apps"),
        ("library", "files_remove") | ("library", "dups_remove") => change("Removing files", "cleanup/files"),
        ("library", "docker_remove") => change("Removing from Docker", "cleanup/containers"),
        ("library", "models_remove") => change("Removing models", "cleanup/models"),
        ("library", "models_move") => change("Moving a model to a drive", "cleanup/models"),
        ("wrapped", "months") => read("Adding up your months", "today/briefing"),
        ("agents", "safety") => read("Checking what your agents can run", "agents/safety"),
        ("agents", "skill_scan") => Some(("Scanning skills".into(), "agents/skills".into(), false, false)),
        ("agents", "install_scanner") => change("Installing SkillSpector", "agents/skills"),
        _ => None,
    }?;
    let spec = Spec { key: format!("{module}.{method}"), title, route, cancellable: method == "skill_scan", keep };
    Some(Plan { spec, shared })
}

fn summary(v: &Value) -> String {
    let count = |k: &str| v.get(k).and_then(Value::as_array).map(Vec::len);
    // A removal: say how much went, and from how many things.
    if let Some(freed) = v.get("freed").and_then(Value::as_u64) {
        let n = v.get("removed").and_then(Value::as_u64).or_else(|| count("moved").map(|n| n as u64)).unwrap_or(0);
        let failed = count("failures").or_else(|| count("failed")).unwrap_or(0);
        let mut line = format!("{} cleared from {n} item{}", fmt_bytes(freed), if n == 1 { "" } else { "s" });
        if failed > 0 {
            line.push_str(&format!(", {failed} did not move"))
        }
        return line;
    }
    if let Some(n) = count("results") {
        return format!("{n} skill{} scanned", if n == 1 { "" } else { "s" });
    }
    if let Some(m) = v.get("message").and_then(Value::as_str) {
        return m.to_string();
    }
    if let Some(n) = count("apps") {
        return format!("{n} apps");
    }
    for (key, words) in [("reclaim", "in duplicates"), ("reclaimable_bytes", "reclaimable"), ("total_bytes", "found"), ("bytes", "")] {
        if let Some(b) = v.get(key).and_then(Value::as_u64).filter(|b| *b > 0) {
            return format!("{} {words}", fmt_bytes(b)).trim_end().to_string();
        }
    }
    "Done".into()
}

/// Run one dispatched call, as a task when it is slow work.
pub fn track(module: &str, method: &str, args: &Value, work: impl FnOnce() -> Result<Value, String>) -> Result<Value, String> {
    let Some(p) = plan(module, method, args) else { return work() };
    let flight = format!("{module}.{method}:{args}");
    let run = move || {
        // A call can answer `ok: false` instead of an error. The screen still gets that answer; the task has failed.
        let mut refused = None;
        let out = TASKS.run(
            p.spec,
            || match work() {
                Ok(v) if v.get("ok") == Some(&Value::Bool(false)) => {
                    let why = summary(&v);
                    refused = Some(v);
                    Err(why)
                }
                other => other,
            },
            summary,
        );
        refused.map_or(out, Ok)
    };
    if p.shared {
        FLIGHTS.join(&flight, run)
    } else {
        run()
    }
}

/// For slow work that is reached from inside the core as well as from a screen, such as the Smart scan.
pub fn task<T>(key: &str, title: &str, route: &str, work: impl FnOnce() -> T, summary: impl FnOnce(&T) -> String) -> T {
    let spec = Spec { key: key.into(), title: title.into(), route: route.into(), ..Spec::default() };
    TASKS.run(spec, || Ok::<_, String>(work()), summary).expect("the work cannot fail")
}

// MARK: what is worth telling

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn policy() -> Policy {
    let p = crate::settings::prefs::load();
    Policy { alerts: p.notify, agents: p.notify_agents, rules: p.rules_notify, paused_until_ms: (p.alerts_paused_until * 1000.0) as u64 }
}

pub(crate) fn say(m: Message) {
    NOTES.push(m, &policy(), now_ms());
}

fn finished(t: &Task, ran_ms: u64) -> Option<Message> {
    // A scan nobody asked for has its own, more useful message.
    if t.key == "disk.scan" && crate::background::is_quiet() {
        return None;
    }
    let end = match t.status {
        Status::Failed => "failed",
        Status::Done if ran_ms >= NOTIFY_AFTER_MS => "finished",
        _ => return None,
    };
    let kind = if t.key == "disk.rule_run" { Kind::Rule } else { Kind::Task };
    Some(Message {
        kind,
        key: format!("task:{}", t.key),
        quiet_for_ms: 60_000,
        title: format!("{} {end}", t.title),
        body: t.note.clone(),
        route: t.route.clone(),
    })
}

// MARK: agents running

#[derive(Debug, Clone, Serialize)]
pub struct Waiting {
    pid: u32,
    kind: String,
    project: String,
    title: String,
    route: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Agents {
    running: usize,
    working: usize,
    needs_input: usize,
    waiting: Vec<Waiting>,
}

fn session_route(file: Option<&str>) -> String {
    match file {
        // The only characters that would change the meaning of the query.
        Some(f) => {
            format!("sessions/history?session={}", f.replace('%', "%25").replace('&', "%26").replace('#', "%23").replace('+', "%2B"))
        }
        None => "sessions/live".into(),
    }
}

/// The summary for the sidebar, and a message for each agent that has just stopped to wait for the person.
fn watch(agents: &[live::Agent], before: &mut HashMap<u32, live::State>) -> (Agents, Vec<Message>) {
    let mut out = Agents::default();
    let mut messages = vec![];
    let mut now = HashMap::new();
    for a in agents.iter().filter(|a| !a.is_mcp) {
        out.running += 1;
        if a.state == live::State::Working {
            out.working += 1
        }
        if a.state == live::State::NeedsInput {
            out.needs_input += 1;
            let title = a.title.as_deref().map(|t| crate::traces::clean::drop_preamble(t).to_string()).unwrap_or_else(|| a.project.clone());
            let route = session_route(a.session_file.as_deref());
            // Only the change is news. One that was already waiting when Afterward opened is in the sidebar.
            if before.get(&a.pid).is_some_and(|s| *s != live::State::NeedsInput) {
                messages.push(Message {
                    kind: Kind::Agent,
                    key: format!("agent:{}", a.pid),
                    quiet_for_ms: 60_000,
                    title: format!("{} needs you in {}", a.kind, a.project),
                    body: title.clone(),
                    route: route.clone(),
                });
            }
            out.waiting.push(Waiting { pid: a.pid, kind: a.kind.clone(), project: a.project.clone(), title, route });
        }
        now.insert(a.pid, a.state);
    }
    *before = now;
    (out, messages)
}

fn check_spend() {
    let p = crate::settings::prefs::load();
    if !p.onboarded {
        return;
    }
    crate::limits::limit_warnings(&crate::limits::plans()).into_iter().for_each(say);
    if p.budget_daily > 0.0 || p.budget_weekly > 0.0 || !p.agent_budgets.is_empty() {
        let today = crate::insights::usage::today().to_string();
        crate::limits::budget_warnings(&crate::background::spend(), &p, &today).into_iter().for_each(say);
    }
}

fn check_disk() {
    let d = crate::disk::storage::disk_info();
    let floor = (crate::disk::settings::get().floor_gb * 1e9) as u64;
    if d.total > 0 && d.free < floor {
        say(Message {
            kind: Kind::Disk,
            key: "disk:low".into(),
            quiet_for_ms: 6 * 3_600_000,
            title: "Low disk space".into(),
            body: format!("Only {} free.", fmt_bytes(d.free)),
            route: "cleanup/clean".into(),
        });
    }
}

/// Starts the watcher once. `out` draws the system banner; the shell supplies it.
///
/// The watcher only looks. It never runs a cleanup rule or removes anything.
pub fn start(out: Arc<dyn Deliver>) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        NOTES.set_delivery(out);
        TASKS.on_finish(|t, ran| {
            if let Some(m) = finished(t, ran) {
                say(m)
            }
        });
        std::thread::spawn(|| {
            let mut before = HashMap::new();
            for round in 0u32.. {
                // A failure in one round must not end the watching.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let (agents, messages) = watch(&live::agents(&live::process_table()), &mut before);
                    *AGENTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(agents);
                    messages.into_iter().for_each(say);
                    if round % DISK_EVERY == 0 {
                        check_disk()
                    }
                    if round % SPEND_EVERY == 0 {
                        check_spend()
                    }
                    crate::background::tick();
                }));
                std::thread::sleep(WATCH_EVERY);
            }
        });
    });
}

// MARK: what the screens call

pub(crate) fn running(key: &str) -> bool {
    TASKS.snapshot().iter().any(|t| t.key == key && t.status == Status::Running)
}

/// What the watcher last saw. `None` in the first seconds after the app starts.
pub(crate) fn agents() -> Option<Agents> {
    AGENTS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    let id = || args.get("id").and_then(Value::as_u64).ok_or("id is required");
    match method {
        "get" => Ok(json!({
            "tasks": TASKS.snapshot(), "notes": NOTES.list(), "unread": NOTES.unread(),
            "agents": *AGENTS.lock().unwrap_or_else(|e| e.into_inner()),
        })),
        "cancel" => {
            let id = id()?;
            let skills = TASKS.snapshot().iter().any(|t| t.id == id && t.key == "agents.skill_scan");
            let asked = TASKS.cancel(id);
            // The scanner runs as a separate program, so it has its own stop signal.
            if asked && skills {
                crate::agents::scanner::request_stop()
            }
            Ok(json!({ "ok": asked }))
        }
        "dismiss" => {
            TASKS.dismiss(id()?);
            Ok(json!({ "ok": true }))
        }
        "dismiss_note" => {
            NOTES.dismiss(id()?);
            Ok(json!({ "ok": true }))
        }
        "clear" => {
            TASKS.clear_finished();
            NOTES.clear();
            Ok(json!({ "ok": true }))
        }
        "read" => {
            NOTES.mark_all_read();
            Ok(json!({ "ok": true }))
        }
        _ => Err(format!("activity.{method} is not implemented")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(pid: u32, state: live::State) -> live::Agent {
        live::Agent {
            pid,
            ppid: 1,
            kind: "Claude Code".into(),
            is_mcp: false,
            elapsed: 60.0,
            cpu: 1.0,
            rss: 1,
            cwd: None,
            project: "api-server".into(),
            command: "claude".into(),
            busy_children: false,
            state,
            title: Some("Add retry".into()),
            cost: None,
            session_file: Some("/tmp/a&b.jsonl".into()),
            last_event: None,
            orphaned: false,
            git: None,
            memory: vec![],
            name: String::new(),
            activity: None,
        }
    }

    #[test]
    fn only_a_confirmed_change_is_a_task() {
        assert!(plan("disk", "clean", &json!({ "confirm": false })).is_none());
        let p = plan("disk", "clean", &json!({ "confirm": true })).unwrap();
        assert!(p.spec.keep && !p.shared);
        assert!(plan("library", "apps_scan", &json!({})).unwrap().shared);
        assert!(plan("traces", "history", &json!({})).is_none());
    }

    #[test]
    fn a_refusal_reaches_the_screen_and_marks_the_task_failed() {
        let out =
            track("agents", "install_scanner", &json!({ "confirm": true }), || Ok(json!({ "ok": false, "message": "uv is missing" })));
        assert_eq!(out.unwrap()["message"], "uv is missing");
        let t = TASKS.snapshot().into_iter().find(|t| t.key == "agents.install_scanner").unwrap();
        assert_eq!((t.status, t.note.as_str()), (Status::Failed, "uv is missing"));
    }

    #[test]
    fn a_removal_says_how_much_went_and_what_did_not() {
        assert_eq!(summary(&json!({ "freed": 0, "removed": 1, "failures": [] })), format!("{} cleared from 1 item", fmt_bytes(0)));
        assert!(summary(&json!({ "freed": 5, "moved": ["a", "b"], "failed": [{}] })).ends_with("from 2 items, 1 did not move"));
    }

    #[test]
    fn an_agent_is_announced_when_it_starts_waiting_not_while_it_waits() {
        let mut before = HashMap::new();
        assert!(watch(&[agent(1, live::State::NeedsInput)], &mut before).1.is_empty());
        before.clear();
        watch(&[agent(1, live::State::Working)], &mut before);
        let (summary, messages) = watch(&[agent(1, live::State::NeedsInput)], &mut before);
        assert_eq!((summary.running, summary.needs_input), (1, 1));
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].route, "sessions/history?session=/tmp/a%26b.jsonl");
        assert!(watch(&[agent(1, live::State::NeedsInput)], &mut before).1.is_empty());
    }
}
