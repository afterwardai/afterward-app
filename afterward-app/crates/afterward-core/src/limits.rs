//! How close you are to your plan's limits, and the warnings about limits and budgets.
//!
//! Codex writes its limits into its session logs. Claude Code only hands them to a status line command, so Afterward
//! can add one: a short script that saves a copy and then runs whatever status line was there before. It is added only
//! when asked, and `disconnect` puts the old one back.
use crate::disk::util;
use crate::insights::{usage, Spend};
use crate::settings::prefs::Prefs;
use afterward_notify::{Kind, Message};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const SCRIPT: &str = "claude-statusline.sh";
const OWN_LINE: &str = "claude-statusline.own.sh";
const PREVIOUS: &str = "claude-statusline.previous.json";
const BACKUP: &str = "claude-settings.backup.json";
const SEEN: &str = "claude-limits.json";
const FIVE_HOURS: i64 = 5 * 3600;
const WEEK: i64 = 7 * 86_400;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Window {
    /// "five_hour" | "weekly"
    pub id: &'static str,
    pub label: &'static str,
    pub used_pct: f64,
    /// Unix seconds.
    pub resets_at: i64,
    /// At the rate so far the limit is reached this many seconds from now, before it resets.
    pub runs_out_in: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub agent: &'static str,
    pub windows: Vec<Window>,
    /// When the agent last said so, if that is known.
    pub as_of: Option<i64>,
}

fn pace(used: f64, resets_at: i64, length: i64, now: i64) -> Option<i64> {
    let left = resets_at - now;
    let gone = length - left;
    // Too early in the window, a single large request would predict anything.
    if used <= 0.0 || used >= 100.0 || gone < length / 10 || left <= 0 {
        return None;
    }
    let until = ((100.0 - used) * gone as f64 / used) as i64;
    (until < left).then_some(until)
}

/// A window that has already reset says nothing about the current one.
fn window(id: &'static str, used: f64, resets_at: i64, now: i64) -> Option<Window> {
    let (label, length) = if id == "five_hour" { ("5 hours", FIVE_HOURS) } else { ("Week", WEEK) };
    (resets_at > now).then(|| Window {
        id,
        label,
        used_pct: used.clamp(0.0, 100.0),
        resets_at,
        runs_out_in: pace(used, resets_at, length, now),
    })
}

fn claude_windows(payload: &Value, now: i64) -> Vec<Window> {
    [("five_hour", "five_hour"), ("weekly", "seven_day")]
        .into_iter()
        .filter_map(|(id, key)| {
            let w = payload.get("rate_limits")?.get(key)?;
            window(id, w.get("used_percentage")?.as_f64()?, w.get("resets_at")?.as_f64()? as i64, now)
        })
        .collect()
}

fn claude_plan(dir: &Path, now: i64) -> Option<Plan> {
    let path = dir.join(SEEN);
    let payload: Value = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    let windows = claude_windows(&payload, now);
    let as_of = util::mtime(&path).map(|t| t.timestamp());
    (!windows.is_empty()).then_some(Plan { agent: "Claude", windows, as_of })
}

fn codex_plan(now: i64) -> Option<Plan> {
    static CACHE: Mutex<Option<(i64, Option<usage::CodexLimits>)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if c.as_ref().is_none_or(|(at, _)| now - at >= 60) {
        let data = usage::load(&usage::LoadOpts { days: 8, only: Some(vec![usage::Agent::Codex]), ..Default::default() });
        *c = Some((now, data.codex));
    }
    let l = c.as_ref()?.1?;
    let windows: Vec<Window> = [
        window("five_hour", l.primary_pct, l.primary_resets.timestamp(), now),
        window("weekly", l.weekly_pct, l.weekly_resets.timestamp(), now),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!windows.is_empty()).then_some(Plan { agent: "Codex", windows, as_of: None })
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn plans() -> Vec<Plan> {
    let now = now();
    [claude_plan(&crate::base::paths::cleanup_dir(), now), codex_plan(now)].into_iter().flatten().collect()
}

// MARK: the Claude Code status line

pub struct Paths {
    /// `~/.claude/settings.json`
    pub settings: PathBuf,
    /// Where Afterward keeps its own files.
    pub dir: PathBuf,
}

impl Paths {
    fn real() -> Paths {
        Paths { settings: dirs::home_dir().unwrap_or_default().join(".claude/settings.json"), dir: crate::base::paths::cleanup_dir() }
    }
}

fn quoted(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"))
}

fn command(p: &Paths) -> String {
    quoted(&p.dir.join(SCRIPT))
}

fn read_settings(p: &Paths) -> Result<Map<String, Value>, String> {
    match std::fs::read(&p.settings) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(format!("Could not read Claude Code's settings: {e}")),
        Ok(b) => match serde_json::from_slice(&b) {
            Ok(Value::Object(o)) => Ok(o),
            _ => Err("Claude Code's settings.json is not valid JSON, so nothing was changed.".into()),
        },
    }
}

/// Written beside the file and renamed over it, through a link if the settings live elsewhere (dotfiles).
fn write_settings(p: &Paths, o: &Map<String, Value>) -> Result<(), String> {
    let target = std::fs::canonicalize(&p.settings).unwrap_or_else(|_| p.settings.clone());
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?
    }
    let tmp = target.with_extension("json.afterward");
    let text = serde_json::to_string_pretty(o).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    if let Ok(m) = std::fs::metadata(&target) {
        let _ = std::fs::set_permissions(&tmp, m.permissions());
    }
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())
}

fn current_command(o: &Map<String, Value>) -> Option<&str> {
    o.get("statusLine")?.get("command")?.as_str()
}

pub fn connected(p: &Paths) -> bool {
    read_settings(p).is_ok_and(|o| current_command(&o) == Some(command(p).as_str()))
}

fn script(p: &Paths, has_own: bool) -> String {
    let own = if has_own { format!("printf '%s\\n' \"$input\" | /bin/sh \"$dir/{OWN_LINE}\"\n") } else { String::new() };
    format!("#!/bin/sh\n# Added by Afterward: keeps a copy of your plan limits for its menu bar, then runs your own status line.\n\
        # Remove it from Afterward (Agents, Budgets) to put things back as they were.\n\
        dir={dir}\ninput=$(cat)\ncase $input in\n  *'\"rate_limits\"'*) printf '%s' \"$input\" > \"$dir/{SEEN}.$$\" && mv -f \"$dir/{SEEN}.$$\" \"$dir/{SEEN}\" ;;\nesac\n{own}",
        dir = quoted(&p.dir))
}

/// Without `confirm` nothing is written: the answer says what would change.
pub fn connect(p: &Paths, confirm: bool) -> Result<Value, String> {
    let mut o = read_settings(p)?;
    let mine = command(p);
    if current_command(&o) == Some(mine.as_str()) {
        return Ok(json!({ "connected": true }));
    }
    let previous = o.get("statusLine").cloned();
    let own = current_command(&o).map(String::from);
    if previous.is_some() && own.is_none() {
        return Err("Your status line is not a command, so Afterward will not replace it.".into());
    }
    if !confirm {
        return Ok(json!({ "dry_run": true, "settings": p.settings, "command": mine, "keeps": own }));
    }

    std::fs::create_dir_all(&p.dir).map_err(|e| e.to_string())?;
    if p.settings.exists() {
        std::fs::copy(&p.settings, p.dir.join(BACKUP)).map_err(|e| e.to_string())?;
    }
    std::fs::write(p.dir.join(PREVIOUS), json!({ "statusLine": previous }).to_string()).map_err(|e| e.to_string())?;
    if let Some(own) = &own {
        std::fs::write(p.dir.join(OWN_LINE), format!("{own}\n")).map_err(|e| e.to_string())?;
    }
    let path = p.dir.join(SCRIPT);
    std::fs::write(&path, script(p, own.is_some())).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }

    // Padding, refresh interval and the like stay as they were.
    let mut line = previous.and_then(|v| v.as_object().cloned()).unwrap_or_default();
    line.insert("type".into(), json!("command"));
    line.insert("command".into(), json!(mine));
    o.insert("statusLine".into(), Value::Object(line));
    write_settings(p, &o)?;
    Ok(json!({ "connected": true }))
}

pub fn disconnect(p: &Paths, confirm: bool) -> Result<Value, String> {
    let mut o = read_settings(p)?;
    // Someone changed the status line since: it is theirs now.
    if current_command(&o) != Some(command(p).as_str()) {
        return Ok(json!({ "connected": false }));
    }
    let previous = std::fs::read(p.dir.join(PREVIOUS))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("statusLine").filter(|s| !s.is_null()).cloned());
    if !confirm {
        return Ok(json!({ "dry_run": true, "settings": p.settings, "restores": previous }));
    }
    match previous {
        Some(v) => {
            o.insert("statusLine".into(), v);
        }
        None => {
            o.remove("statusLine");
        }
    }
    write_settings(p, &o)?;
    // Afterward's own files; a stale limit would otherwise linger on screen.
    for f in [SCRIPT, OWN_LINE, PREVIOUS, SEEN] {
        let _ = std::fs::remove_file(p.dir.join(f));
    }
    Ok(json!({ "connected": false }))
}

pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    let confirm = args.get("confirm").and_then(Value::as_bool) == Some(true);
    let p = Paths::real();
    match method {
        "status" => Ok(json!({ "plans": plans(), "claude_connected": connected(&p) })),
        "connect" => connect(&p, confirm),
        "disconnect" => disconnect(&p, confirm),
        _ => Err(format!("limits.{method} is not implemented")),
    }
}

// MARK: warnings

const QUIET: u64 = 8 * 86_400_000;

fn money(n: f64) -> String {
    format!("${n:.2}")
}

/// One warning per window per level: the key carries the reset time, so the next window warns again.
pub fn limit_warnings(plans: &[Plan]) -> Vec<Message> {
    plans
        .iter()
        .flat_map(|p| {
            p.windows.iter().filter_map(move |w| {
                let level = [95.0, 80.0].into_iter().find(|l| w.used_pct >= *l)?;
                let name = if w.id == "five_hour" { "5-hour" } else { "weekly" };
                let resets = chrono::DateTime::from_timestamp(w.resets_at, 0)?.with_timezone(&chrono::Local);
                Some(Message {
                    kind: Kind::Spend,
                    key: format!("limit:{}:{}:{level}:{}", p.agent, w.id, w.resets_at),
                    quiet_for_ms: QUIET,
                    title: format!("{} {name} limit at {:.0}%", p.agent, w.used_pct),
                    body: format!("Resets {}.", resets.format("%a %H:%M")),
                    route: "agents/budgets".into(),
                })
            })
        })
        .collect()
}

pub fn budget_warnings(spend: &Spend, prefs: &Prefs, today: &str) -> Vec<Message> {
    let mut budgets = vec![
        ("daily".to_string(), "today's".to_string(), spend.today, prefs.budget_daily),
        ("weekly".to_string(), "this week's".to_string(), spend.week, prefs.budget_weekly),
    ];
    budgets.extend(prefs.agent_budgets.iter().map(|(id, limit)| {
        let name = crate::agents::catalog::spec(id).map_or_else(|| id.clone(), |s| s.name.to_string());
        (format!("agent:{id}"), format!("{name}'s daily"), spend.by_agent.get(id).copied().unwrap_or(0.0), *limit)
    }));
    budgets
        .into_iter()
        .filter(|b| b.3 > 0.0)
        .filter_map(|(scope, whose, spent, limit)| {
            let level = [1.0, 0.8].into_iter().find(|l| spent >= limit * l)?;
            let title = if level >= 1.0 { format!("Over {whose} budget") } else { format!("Close to {whose} budget") };
            Some(Message {
                kind: Kind::Spend,
                key: format!("budget:{scope}:{level}:{today}"),
                quiet_for_ms: 86_400_000,
                title,
                body: format!("{} of {}, at list prices.", money(spent), money(limit)),
                route: "agents/budgets".into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn paths(dir: &Path) -> Paths {
        Paths { settings: dir.join("claude/settings.json"), dir: dir.join("it's data") }
    }
    fn put(p: &Paths, text: &str) {
        std::fs::create_dir_all(p.settings.parent().unwrap()).unwrap();
        std::fs::write(&p.settings, text).unwrap();
    }
    fn get(p: &Paths) -> String {
        std::fs::read_to_string(&p.settings).unwrap()
    }
    fn run(p: &Paths, input: &str) -> String {
        use std::io::Write;
        let line = read_settings(p).unwrap();
        let mut c = Command::new("/bin/sh")
            .args(["-c", current_command(&line).unwrap()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap()
    }

    #[test]
    fn asking_without_confirming_writes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        put(&p, r#"{"model":"x"}"#);
        assert_eq!(connect(&p, false).unwrap()["dry_run"], true);
        assert_eq!(get(&p), r#"{"model":"x"}"#);
        assert!(!p.dir.exists());
    }

    #[test]
    fn the_old_status_line_keeps_working_and_comes_back() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        put(&p, r#"{"zeta":1,"statusLine":{"type":"command","command":"read -r x; echo \"mine $x\" | cut -c1-8","padding":2},"alpha":2}"#);
        connect(&p, true).unwrap();
        assert!(connected(&p));
        let o = read_settings(&p).unwrap();
        assert_eq!(o["statusLine"]["padding"], 2);
        assert_eq!(o.keys().collect::<Vec<_>>(), ["zeta", "statusLine", "alpha"], "the person's order is kept");

        let payload = r#"{"rate_limits":{"five_hour":{"used_percentage":42,"resets_at":2000000000}}}"#;
        assert_eq!(run(&p, payload), "mine {\"r\n");
        assert_eq!(claude_plan(&p.dir, 1_999_990_000).unwrap().windows[0].used_pct, 42.0);
        // A payload without limits (before the first reply) must not erase them.
        run(&p, r#"{"cwd":"/x"}"#);
        assert!(claude_plan(&p.dir, 1_999_990_000).is_some());

        disconnect(&p, true).unwrap();
        let o = read_settings(&p).unwrap();
        assert!(o["statusLine"]["command"].as_str().unwrap().starts_with("read -r x"));
        assert!(!p.dir.join(SCRIPT).exists());
    }

    #[test]
    fn with_no_status_line_before_there_is_none_after() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        connect(&p, true).unwrap();
        assert_eq!(run(&p, "{}"), "");
        disconnect(&p, true).unwrap();
        assert!(!read_settings(&p).unwrap().contains_key("statusLine"));
    }

    #[test]
    fn broken_settings_are_left_alone_and_a_changed_line_is_not_undone() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        put(&p, "{ not json");
        assert!(connect(&p, true).is_err());
        assert_eq!(get(&p), "{ not json");
        put(&p, "{}");
        connect(&p, true).unwrap();
        put(&p, r#"{"statusLine":{"type":"command","command":"other"}}"#);
        disconnect(&p, true).unwrap();
        assert!(get(&p).contains("other"));
    }

    #[test]
    fn pace_warns_only_when_the_limit_comes_before_the_reset() {
        // Half the 5 hours gone, 80% used: the rest goes in 37.5 minutes.
        assert_eq!(pace(80.0, 9000, FIVE_HOURS, 0), Some(2250));
        assert_eq!(pace(40.0, 9000, FIVE_HOURS, 0), None);
        assert_eq!(pace(50.0, FIVE_HOURS - 60, FIVE_HOURS, 0), None, "too early to say");
        assert!(window("weekly", 10.0, 5, 10).is_none(), "already reset");
    }

    #[test]
    fn each_level_warns_once_per_window() {
        let plan = |used| Plan {
            agent: "Claude",
            as_of: None,
            windows: vec![Window { id: "five_hour", label: "5 hours", used_pct: used, resets_at: 2_000_000_000, runs_out_in: None }],
        };
        assert!(limit_warnings(&[plan(79.0)]).is_empty());
        assert_eq!(limit_warnings(&[plan(85.0)])[0].key, "limit:Claude:five_hour:80:2000000000");
        assert_eq!(limit_warnings(&[plan(97.0)])[0].key, "limit:Claude:five_hour:95:2000000000");
    }

    #[test]
    fn budgets_warn_when_close_and_when_over() {
        let mut p = Prefs { budget_daily: 10.0, budget_weekly: 0.0, ..Default::default() };
        p.agent_budgets.insert("codex".into(), 2.0);
        let mut s = Spend { today: 8.5, week: 900.0, ..Default::default() };
        s.by_agent.insert("codex".into(), 3.0);
        let titles: Vec<String> = budget_warnings(&s, &p, "d").into_iter().map(|m| m.title).collect();
        assert_eq!(titles, ["Close to today's budget", "Over Codex's daily budget"]);
    }
}
