//! Agents: which coding agents are on this Mac, their skills, MCP servers, hooks and budgets.
//! Port of Agents/{Agents,AgentsExtras,AgentsPage,FleetView}.swift, Skills/*.swift and Core/ToolCatalog.swift.
//! Reading is always free. Anything that changes a file takes `confirm`; without it the call is a dry run that returns
//! what would happen. Removal only moves things (into the quarantine) or is deleted or goes to the Trash via `crate::safety`.
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

pub mod catalog;
pub mod config;
pub mod procs;
pub mod quarantine;
pub mod safety;
pub mod scanner;
pub mod skills;
pub mod usage;

use crate::settings::{self, prefs};
use skills::SkillInfo;

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}
fn confirm(args: &Value) -> bool {
    args.get("confirm").and_then(Value::as_bool).unwrap_or(false)
}
fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    match method {
        "tools" => crate::json(tools(args.get("refresh").and_then(Value::as_bool).unwrap_or(false))),
        "running" => crate::json(running()),
        "versions" => crate::json(versions()),
        "tool_detail" => tool_detail(args.get("id").and_then(Value::as_str).ok_or("id is required")?),
        "stop" => stop(args),
        "skills" => crate::json(skills_page()),
        "skill_scan" => skill_scan(args),
        "skill_scan_stop" => {
            scanner::request_stop();
            Ok(json!({ "ok": true }))
        }
        "skill_remove" => skill_remove(args),
        "skill_restore" => skill_restore(args),
        "skill_forget" => skill_forget(args),
        "install_scanner" => install_scanner(args),
        "safety" => safety_page(),
        "mcp" => crate::json(mcp_page()),
        "hooks" => crate::json(hooks_page()),
        "budgets" => crate::json(budgets()),
        "set_budget" => set_budget(args),
        _ => Err(format!("agents.{method} is not implemented")),
    }
}

// MARK: Tools (Agents, FleetView)

#[derive(Serialize, Clone)]
struct ToolRow {
    #[serde(flatten)]
    det: catalog::Detection,
    running: usize,
    rss: u64,
    mcp_servers: usize,
    hooks: usize,
    daily_budget: Option<f64>,
    /// Today's spend. `None` until the cost module exposes it (see `budgets`).
    spend_today: Option<f64>,
}

static VERSIONS: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

/// Cheap detection only (no process is started). Versions already looked up this session are filled in.
fn detect() -> Vec<catalog::Detection> {
    let h = home();
    let bins = catalog::bin_dirs(&h, &std::env::var("PATH").unwrap_or_default());
    let mut d = catalog::detect_in(&h, &bins, &catalog::app_dirs(&h));
    let p = settings::load();
    let known = VERSIONS.lock().unwrap_or_else(|e| e.into_inner());
    for x in d.iter_mut() {
        x.enabled = p.tool_enabled(&x.id);
        x.version = known.as_ref().and_then(|m| m.get(&x.id).cloned().flatten());
    }
    d
}

/// Runs each found command's `--version` (in parallel, 5 s at most each) and remembers the answers for this session.
/// Separate from `tools` so the page can draw first and fill versions in a moment later.
fn versions() -> HashMap<String, Option<String>> {
    let d: Vec<catalog::Detection> = detect().into_iter().filter(|x| x.found && (x.binary.is_some() || x.app.is_some())).collect();
    let out: HashMap<String, Option<String>> = std::thread::scope(|s| {
        let hs: Vec<_> = d.iter().map(|x| s.spawn(move || (x.id.clone(), catalog::version_of(x, Duration::from_secs(5))))).collect();
        hs.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    VERSIONS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).extend(out.clone());
    out
}

#[derive(Serialize)]
struct ToolsPage {
    tools: Vec<ToolRow>,
    not_found: Vec<catalog::Detection>,
    running: Vec<procs::AgentProc>,
    onboarded: bool,
}

fn tools(refresh: bool) -> ToolsPage {
    if refresh {
        *VERSIONS.lock().unwrap_or_else(|e| e.into_inner()) = None
    }
    let det = detect();
    let procs = procs::scan();
    let h = home();
    let mcp = config::mcp_servers(&h);
    let hooks = config::hooks(&h);
    let p = settings::load();
    let (found, not_found): (Vec<_>, Vec<_>) = det.into_iter().partition(|d| d.found);
    let mut rows: Vec<ToolRow> = found
        .into_iter()
        .map(|d| {
            let mine: Vec<&procs::AgentProc> = procs.iter().filter(|x| x.kind == d.id).collect();
            ToolRow {
                running: mine.len(),
                rss: mine.iter().map(|x| x.rss).sum(),
                mcp_servers: mcp.iter().filter(|m| m.agent_id == d.id).count(),
                hooks: hooks.iter().filter(|x| x.agent_id == d.id).count(),
                daily_budget: p.agent_budgets.get(&d.id).copied(),
                spend_today: None,
                det: d,
            }
        })
        .collect();
    // Busiest first, as in FleetView.
    rows.sort_by(|a, b| b.running.cmp(&a.running).then(a.det.name.cmp(&b.det.name)));
    ToolsPage { tools: rows, not_found, running: procs, onboarded: p.onboarded }
}

fn running() -> Vec<procs::AgentProc> {
    procs::scan()
}

fn tool_detail(id: &str) -> Result<Value, String> {
    let spec = catalog::spec(id).ok_or("unknown agent")?;
    let h = home();
    let p = settings::load();
    let all = discover_skills(&p);
    let mine: Vec<&SkillInfo> = all.iter().filter(|s| s.tools.iter().any(|t| t == spec.name || t == "Shared")).collect();
    let cache = scanner::load_cache(&crate::base::paths::data_dir());
    let skills: Vec<Value> = mine.iter().map(|s| json!({ "name": s.name, "description": s.description, "real_path": s.real_path, "verdict": scanner::current(s, &cache).map(|c| c.verdict()).unwrap_or("unscanned") })).collect();
    Ok(json!({
        "id": id, "skills": skills,
        "mcp": config::mcp_servers(&h).into_iter().filter(|m| m.agent_id == id).collect::<Vec<_>>(),
        "hooks": config::hooks(&h).into_iter().filter(|x| x.agent_id == id).collect::<Vec<_>>(),
        "budget": p.agent_budgets.get(id),
    }))
}

fn stop(args: &Value) -> Result<Value, String> {
    let pid = args.get("pid").and_then(Value::as_u64).ok_or("pid is required")? as u32;
    let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
    let target = procs::scan().into_iter().find(|p| p.pid == pid).ok_or("That agent has already ended.")?;
    if !confirm(args) {
        return Ok(
            json!({ "dry_run": true, "would_stop": target, "signal": if force { "kill" } else { "terminate" }, "warning": "Unsaved agent work in this session will be lost." }),
        );
    }
    procs::stop(pid, force)?;
    Ok(json!({ "dry_run": false, "stopped": pid }))
}

// MARK: Skills

pub(crate) fn discover_skills(p: &prefs::Prefs) -> Vec<SkillInfo> {
    let h = home();
    let enabled = |id: &str| p.tool_enabled(id);
    let projects = skills::local_repos(&p.roots(&h));
    skills::discover(&skills::Sources {
        home: &h,
        roots: skills::roots(&h),
        plugins_file: Some(h.join(".claude/plugins/installed_plugins.json")),
        projects,
        enabled: &enabled,
    })
}

#[derive(Serialize)]
struct SkillRow<'a> {
    #[serde(flatten)]
    info: &'a SkillInfo,
    /// safe | caution | danger | unscanned
    verdict: &'static str,
    verdict_label: &'static str,
    scan: Option<&'a scanner::SkillScan>,
}

fn skills_page() -> Value {
    let p = settings::load();
    let all = discover_skills(&p);
    let dir = crate::base::paths::data_dir();
    let cache = scanner::load_cache(&dir);
    let h = home();
    let rows: Vec<SkillRow> = all
        .iter()
        .map(|s| {
            let scan = scanner::current(s, &cache);
            let v = scan.map(|c| c.verdict()).unwrap_or("unscanned");
            SkillRow { info: s, verdict: v, verdict_label: scanner::verdict_label(v), scan }
        })
        .collect();
    let binary = scanner::locate(&h);
    json!({
        "skills": rows,
        "quarantined": quarantine::list(&quarantine::directory(&dir)),
        "scanner": { "path": binary, "installed": binary.is_some(), "uv": scanner::uv(&h).is_some(), "pinned_ref": scanner::PINNED_REF, "install_command": scanner::install_command(), "project_url": scanner::PROJECT_URL },
        "roots": skills::roots(&h).into_iter().map(|r| json!({ "tool": r.tool, "path": r.path, "exists": r.path.exists() })).collect::<Vec<_>>(),
    })
}

fn find_skills(paths: &[String], p: &prefs::Prefs) -> Vec<SkillInfo> {
    discover_skills(p).into_iter().filter(|s| paths.contains(&s.real_path)).collect()
}

/// Scans the skills named by `paths` (real paths). The page calls this a few at a time so it can show progress and stop.
/// `engine`: "auto" (SkillSpector when installed, else the quick check), "skillspector", "quick".
fn skill_scan(args: &Value) -> Result<Value, String> {
    let paths = strings(args.get("paths"));
    let engine = args.get("engine").and_then(Value::as_str).unwrap_or("auto");
    let p = settings::load();
    let targets = find_skills(&paths, &p);
    let h = home();
    let dir = crate::base::paths::data_dir();
    let binary = scanner::locate(&h);
    let use_ss = match engine {
        "quick" => false,
        "skillspector" => true,
        _ => binary.is_some(),
    };
    if use_ss && binary.is_none() {
        return Err("SkillSpector is not installed. Install it first, or use the quick check.".into());
    }
    // Starting a new scan clears an earlier stop.
    scanner::clear_stop();
    let mut results = vec![];
    for (i, s) in targets.iter().enumerate() {
        if afterward_task::cancelled() {
            break;
        }
        afterward_task::progress(i as u32, targets.len() as u32, &s.name);
        let r = if use_ss { scanner::scan_with_skillspector(s, binary.as_ref().unwrap(), &h) } else { Ok(scanner::quick_scan(s)) };
        match r {
            Ok(scan) => {
                let mut cache = scanner::load_cache(&dir);
                cache.insert(s.real_path.clone(), scan.clone());
                scanner::save_cache(&dir, &cache)?;
                results.push(json!({ "path": s.real_path, "name": s.name, "ok": true, "scan": scan }));
            }
            Err(e) => results.push(json!({ "path": s.real_path, "name": s.name, "ok": false, "error": e })),
        }
    }
    Ok(json!({ "results": results, "engine": if use_ss { "skillspector" } else { "quick" }, "missing": paths.len() - targets.len() }))
}

fn install_scanner(args: &Value) -> Result<Value, String> {
    let h = home();
    if !confirm(args) {
        return Ok(json!({ "dry_run": true, "command": scanner::install_command(), "needs_uv": scanner::uv(&h).is_none(),
            "downloads": format!("SkillSpector {} and its dependencies from the internet, and Python 3.12 if you don't have it. Afterward does not bundle it.", scanner::PINNED_REF) }));
    }
    let (ok, message) = scanner::install(&h);
    Ok(json!({ "dry_run": false, "ok": ok, "message": message }))
}

/// Remove skills. Without `confirm`, returns the plan. `mode`: "delete" (for good, what the app preselects), "quarantine"
/// (reversible, and what a request with no mode means) or "trash".
/// Project skills are only touched with `include_project: true`; they are deleted or go to the Trash, so git shows the change.
fn skill_remove(args: &Value) -> Result<Value, String> {
    let paths = strings(args.get("paths"));
    let mode = args.get("mode").and_then(Value::as_str).unwrap_or("quarantine");
    let include_project = args.get("include_project").and_then(Value::as_bool).unwrap_or(false);
    let p = settings::load();
    let chosen = find_skills(&paths, &p);
    let h = home();
    let dir = crate::base::paths::data_dir();
    let roots: Vec<PathBuf> = skills::roots(&h).into_iter().map(|r| r.path).collect();
    let plan = quarantine::plan(&chosen, &h, &roots);
    let names = |idx: &[usize]| idx.iter().map(|i| chosen[*i].name.clone()).collect::<Vec<_>>();
    let project: Vec<usize> = plan.skipped.iter().filter(|s| s.scope == "project").map(|s| s.index).collect();
    let skipped_json: Vec<Value> = plan.skipped.iter().map(|s| {
        let sk = &chosen[s.index];
        json!({ "name": s.name, "scope": s.scope, "reason": s.reason, "uninstall_command": (s.scope == "plugin").then(|| format!("claude plugin uninstall {}", sk.plugin.clone().unwrap_or_default())) })
    }).collect();
    if !confirm(args) {
        return Ok(
            json!({ "dry_run": true, "mode": mode, "would_remove": names(&plan.removable), "would_trash_project": names(&project), "skipped": skipped_json,
            "reversible": mode == "quarantine", "note": "Scanner findings are heuristics, so check the ones you are unsure about first." }),
        );
    }
    let (mut done, mut failed) = (vec![], vec![]);
    let cache = scanner::load_cache(&dir);
    let qdir = quarantine::directory(&dir);
    let trash = |p: &Path| crate::safety::trash(p);
    let discard = |p: &Path| if mode == "delete" { crate::safety::erase(&[p.to_path_buf()]) } else { trash(p) };
    for i in &plan.removable {
        let s = &chosen[*i];
        let res = if mode == "trash" || mode == "delete" {
            let links: Vec<PathBuf> = s
                .locations
                .iter()
                .filter(|l| **l != s.real_path)
                .map(PathBuf::from)
                .filter(|l| std::fs::symlink_metadata(l).map(|m| m.file_type().is_symlink()).unwrap_or(false))
                .collect();
            discard(Path::new(&s.real_path)).map(|_| {
                for l in links {
                    let _ = discard(&l);
                }
            })
        } else {
            let sc = scanner::current(s, &cache).map(|c| {
                (
                    c.verdict().to_string(),
                    c.score,
                    c.issues.first().map(|i| if i.finding.is_empty() { i.category.clone() } else { i.finding.clone() }),
                )
            });
            quarantine::remove(s, sc.as_ref().map(|(v, sc, f)| (v.as_str(), *sc, f.clone())), &qdir, &trash).map(|_| ())
        };
        match res {
            Ok(()) => done.push(s.name.clone()),
            Err(e) => failed.push(json!({ "name": s.name, "error": e })),
        }
    }
    let mut trashed_projects = vec![];
    if include_project {
        for i in &project {
            let s = &chosen[*i];
            match discard(Path::new(&s.real_path)) {
                Ok(()) => trashed_projects.push(s.name.clone()),
                Err(e) => failed.push(json!({ "name": s.name, "error": e })),
            }
        }
    }
    Ok(json!({ "dry_run": false, "removed": done, "trashed_project": trashed_projects, "failed": failed, "skipped": skipped_json }))
}

fn quarantined(id: &str) -> Result<(quarantine::Quarantined, PathBuf), String> {
    let qdir = quarantine::directory(&crate::base::paths::data_dir());
    let q = quarantine::list(&qdir).into_iter().find(|q| q.id == id).ok_or("That removed skill is no longer in the quarantine.")?;
    Ok((q, qdir))
}

fn skill_restore(args: &Value) -> Result<Value, String> {
    let (q, qdir) = quarantined(args.get("id").and_then(Value::as_str).ok_or("id is required")?)?;
    if !confirm(args) {
        return Ok(json!({ "dry_run": true, "would_restore_to": q.original_path, "links": q.links }));
    }
    quarantine::restore(&q, &qdir, &home())?;
    Ok(json!({ "dry_run": false, "restored": q.name }))
}

/// Forget a quarantined skill: its folder is deleted for good when `permanent`, else goes to the Trash.
fn skill_forget(args: &Value) -> Result<Value, String> {
    let (q, qdir) = quarantined(args.get("id").and_then(Value::as_str).ok_or("id is required")?)?;
    if !confirm(args) {
        return Ok(
            json!({ "dry_run": true, "would_trash": q.name, "note": "Pass permanent: true to delete it for good, otherwise it moves to the Trash." }),
        );
    }
    let permanent = args.get("permanent").and_then(Value::as_bool).unwrap_or(false);
    quarantine::delete(&q, &qdir, &|p| if permanent { crate::safety::erase(&[p.to_path_buf()]) } else { crate::safety::trash(p) })?;
    Ok(json!({ "dry_run": false, "trashed": q.name }))
}

// MARK: Safety check

/// Skills not scanned since they last changed get the quick check now, so the verdict covers everything.
fn safety_page() -> Result<Value, String> {
    let p = settings::load();
    let h = home();
    let dir = crate::base::paths::data_dir();
    let all = discover_skills(&p);
    let mut cache = scanner::load_cache(&dir);
    let roots: Vec<PathBuf> = skills::roots(&h).into_iter().map(|r| r.path).collect();
    let removable = quarantine::plan(&all, &h, &roots).removable;
    let mut findings = vec![];
    let mut scanned = false;
    for (i, s) in all.iter().enumerate() {
        afterward_task::progress(i as u32, all.len() as u32, &s.name);
        if scanner::current(s, &cache).is_none() {
            cache.insert(s.real_path.clone(), scanner::quick_scan(s));
            scanned = true;
        }
        if let Some(scan) = scanner::current(s, &cache) {
            findings.extend(safety::skill(s, scan, removable.contains(&i)))
        }
    }
    if scanned {
        scanner::save_cache(&dir, &cache)?
    }
    Ok(
        json!({ "checked_at": chrono::Utc::now().timestamp(), "skills": safety::skill_group(all.len(), findings), "mcp": safety::servers(&config::mcp_servers(&h)), "hooks": safety::hooks(&h) }),
    )
}

// MARK: MCP servers, hooks (AgentsExtras)

fn usage_now() -> usage::Usage {
    let root = crate::sessions::claude_root().unwrap_or_default();
    usage::collect(&root, 30, Some(&crate::base::paths::data_dir().join("usage-cache.json")))
}

fn mcp_page() -> Value {
    let h = home();
    let servers = config::mcp_servers(&h);
    let u = usage_now();
    // Calls are counted from Claude Code's logs only; other agents show "not measured".
    let rows: Vec<Value> = servers.iter().map(|s| {
        let measured = s.agent_id == "claude";
        json!({ "server": s, "measured": measured, "calls": measured.then(|| u.calls_for(&s.name)), "tools_seen": measured.then(|| u.tools_for(&s.name)) })
    }).collect();
    let configured: std::collections::BTreeSet<String> =
        servers.iter().filter(|s| s.agent_id == "claude").map(|s| usage::normalize(&s.name)).collect();
    let never: Vec<String> = servers
        .iter()
        .filter(|s| s.agent_id == "claude" && u.calls_for(&s.name) == 0)
        .map(|s| s.name.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    json!({
        "servers": rows,
        "agents": servers.iter().map(|s| s.agent.clone()).collect::<std::collections::BTreeSet<_>>().len(),
        "calls": u.mcp_calls.values().sum::<u64>(),
        "servers_used": u.mcp_calls.len(),
        "servers_used_unconfigured": u.mcp_calls.keys().filter(|k| !configured.contains(*k)).count(),
        "never_called": never,
        "sessions": u.sessions, "days": u.days,
        // The Swift app does not measure this either: what a server adds to context depends on the tool list it reports
        // when it starts, which is not stored on disk.
        "context_note": "How much context each server adds depends on the tools it lists when a session starts. That is not written to disk, so it is not measured. Each tool a server offers costs tokens in every session, so a server you never call is the first to remove.",
    })
}

fn hooks_page() -> Value {
    let hooks = config::hooks(&home());
    let u = usage_now();
    let rows: Vec<Value> = hooks
        .iter()
        .map(|h| {
            // Only the hooks that fire when the agent stops are logged (a `stop_hook_summary` entry); others have no count.
            let measured = h.agent_id == "claude" && (h.event == "Stop" || h.event == "SubagentStop");
            let (runs, fails) = if measured { u.hook_counts(&h.command) } else { (None, 0) };
            json!({ "hook": h, "runs": runs, "failed": fails, "measured": measured })
        })
        .collect();
    let (runs, errs) = (u.hook_run_total(), u.hook_error_total());
    json!({ "hooks": rows, "runs": runs, "failures": errs, "fail_rate": if runs > 0 { errs as f64 / runs as f64 } else { 0.0 }, "sessions": u.sessions, "days": u.days })
}

// MARK: Budgets

/// From the same local logs and list prices as Cost. A budget is a warning, never a block.
fn spend() -> Value {
    if cfg!(test) {
        return json!({ "available": false, "today": null, "week": null, "by_agent": {} });
    }
    let s = crate::background::spend();
    json!({ "available": true, "today": s.today, "week": s.week, "by_agent": s.by_agent })
}

fn budgets() -> Value {
    let p = settings::load();
    let det = detect();
    let agents: Vec<Value> = det
        .iter()
        .filter(|d| d.found && (catalog::spec(&d.id).map(|s| s.usage).unwrap_or(false) || p.agent_budgets.contains_key(&d.id)))
        .map(|d| json!({ "id": d.id, "name": d.name, "limit": p.agent_budgets.get(&d.id) }))
        .collect();
    json!({
        "limits": { "daily": p.budget_daily, "weekly": p.budget_weekly },
        "agents": agents,
        "spend": spend(),
        "caps": { "daily": prefs::MAX_DAILY, "weekly": prefs::MAX_WEEKLY, "agent": prefs::MAX_DAILY },
        "note": "Budgets are a warning, not a block: Afterward never pauses or stops an agent.",
    })
}

/// scope: "daily" | "weekly" | "agent" (with `id`). amount 0 turns the limit off.
fn set_budget(args: &Value) -> Result<Value, String> {
    let scope = args.get("scope").and_then(Value::as_str).ok_or("scope is required")?;
    let amount = args.get("amount").and_then(Value::as_f64).ok_or("amount is required")?;
    if !amount.is_finite() || amount < 0.0 {
        return Err("The limit can't be negative.".into());
    }
    let id = args.get("id").and_then(Value::as_str).map(String::from);
    match scope {
        "daily" | "weekly" => {}
        "agent" => {
            let id = id.as_deref().ok_or("id is required for an agent limit")?;
            if catalog::spec(id).is_none() {
                return Err("unknown agent".into());
            }
        }
        _ => return Err("scope must be daily, weekly or agent".into()),
    }
    prefs::update(|p| match scope {
        "daily" => p.budget_daily = amount,
        "weekly" => p.budget_weekly = amount,
        _ => {
            p.agent_budgets.insert(id.clone().unwrap(), amount);
        }
    })?;
    Ok(budgets())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_method_and_missing_args_are_errors() {
        assert!(call("nope", &Value::Null).is_err());
        assert!(call("set_budget", &json!({ "scope": "agent", "amount": 5 })).is_err());
        assert!(call("set_budget", &json!({ "scope": "daily", "amount": -1 })).is_err());
        assert!(call("tool_detail", &json!({ "id": "does-not-exist" })).is_err());
    }
}
