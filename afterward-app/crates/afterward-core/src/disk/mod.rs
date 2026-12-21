//! Cleanup: the storage map, Smart scan, optimize and automations. Port of Cleanup/* from the Swift app.
//! Every method that removes anything takes `confirm` (default false = a dry run that lists exactly what would go).
//! Removal goes through `crate::safety`: for good when the request asks for it, else to the Trash. Emptying the Trash itself
//! (`trash` / `empty_trash`) is always for good.
use crate::json;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub mod archive;
pub mod automate;
pub mod clean;
pub mod docker;
pub mod log;
pub mod memo;
pub mod optimize;
pub mod scan;
pub mod settings;
pub mod storage;
pub mod trash;
pub mod util;
pub mod vault;

use scan::{Entry, Safety, Scan, Tier, Verdict};
use util::*;

pub fn fmt_bytes(n: u64) -> String {
    let u = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1000.0 && i < u.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if v >= 100.0 || i < 2 {
        format!("{:.0} {}", v, u[i])
    } else {
        format!("{:.2} {}", v, u[i])
    }
}

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(|v| v.as_str())
}
fn flag(a: &Value, k: &str) -> bool {
    a.get(k).and_then(|v| v.as_bool()).unwrap_or(false)
}
fn strings(a: &Value, k: &str) -> Vec<String> {
    a.get(k).and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}
fn now_ts() -> i64 {
    chrono::Utc::now().timestamp()
}

// ---- The scan, kept for a while so a confirmed clean acts on what the person reviewed -----------------------------------

static SCAN: Mutex<Option<(i64, Scan)>> = Mutex::new(None);
const SCAN_TTL: i64 = 30 * 60;

pub fn current_scan(force: bool) -> Scan {
    let fresh = || SCAN.lock().unwrap().as_ref().filter(|(t, _)| now_ts() - t < SCAN_TTL).map(|(_, sc)| sc.clone());
    if !force {
        if let Some(sc) = fresh() {
            return sc;
        }
    }
    // Two screens asking at once share one scan.
    static RUNNING: std::sync::LazyLock<afterward_task::Flights<Scan>> = std::sync::LazyLock::new(Default::default);
    RUNNING.join("scan", || {
        crate::activity::task("disk.scan", "Scanning for things to clear", "cleanup/clean", measure, |sc| {
            format!("{} safe to clear", fmt_bytes(sc.safe_bytes))
        })
    })
}

fn measure() -> Scan {
    let sc = scan::scan(&scan::Opts::real());
    // Remember how big each build folder is, so growth can be shown tomorrow.
    let sizes =
        sc.items.iter().flat_map(|i| i.entries.iter()).flat_map(|e| e.artifacts.iter().map(|a| (a.path.clone(), a.bytes))).collect();
    if !sc.items.is_empty() {
        storage::record_snapshot(sizes, now_ts());
    }
    *SCAN.lock().unwrap() = Some((now_ts(), sc.clone()));
    crate::background::remember(&sc);
    sc
}

// ---- Agent data sources ----------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub id: &'static str,
    pub name: &'static str,
    pub detail: &'static str,
    pub tier: Tier,
    pub archivable: bool,
    pub paths: Vec<String>,
    pub bytes: u64,
    pub keep_days: Option<u32>,
}

/// id, name, what it is, how safe it is to clear, whether it can be archived, and where it lives.
type SourceDef = (&'static str, &'static str, &'static str, Tier, bool, Vec<PathBuf>);

fn source_defs(home: &Path) -> Vec<SourceDef> {
    let h = |p: &str| home.join(p);
    let mut v = vec![
        (
            "claude",
            "Claude Code transcripts",
            "Every session you ran, in ~/.claude/projects",
            Tier::OnlyHere,
            true,
            vec![h(".claude/projects")],
        ),
        ("codex", "Codex sessions", "~/.codex/sessions", Tier::OnlyHere, true, vec![h(".codex/sessions")]),
    ];
    if cfg!(target_os = "macos") {
        v.push((
            "xcode",
            "Xcode",
            "DerivedData and device support",
            Tier::Rebuildable,
            false,
            vec![h("Library/Developer/Xcode/DerivedData"), h("Library/Developer/Xcode/iOS DeviceSupport")],
        ));
    }
    let pkg: Vec<PathBuf> = if cfg!(target_os = "macos") {
        vec![h(".npm/_cacache"), h("Library/pnpm/store"), h(".cargo/registry"), h("Library/Caches/pip")]
    } else if cfg!(target_os = "windows") {
        vec![h("AppData/Local/npm-cache"), h("AppData/Local/pnpm/store"), h(".cargo/registry"), h("AppData/Local/pip/Cache")]
    } else {
        vec![h(".npm/_cacache"), h(".local/share/pnpm/store"), h(".cargo/registry"), h(".cache/pip")]
    };
    v.push(("pkg", "Package caches", "npm, pnpm, cargo registry, pip", Tier::Rebuildable, false, pkg));
    if cfg!(target_os = "macos") {
        v.push((
            "brew",
            "Homebrew downloads",
            "Installers Homebrew already used",
            Tier::Rebuildable,
            false,
            vec![h("Library/Caches/Homebrew")],
        ));
    }
    let br: Vec<PathBuf> = if cfg!(target_os = "macos") {
        vec![h("Library/Caches/ms-playwright"), h(".cache/puppeteer")]
    } else if cfg!(target_os = "windows") {
        vec![h("AppData/Local/ms-playwright"), h(".cache/puppeteer")]
    } else {
        vec![h(".cache/ms-playwright"), h(".cache/puppeteer")]
    };
    v.push(("browsers", "Browser test downloads", "Playwright and Puppeteer browsers", Tier::Rebuildable, false, br));
    v
}

pub fn sources(home: &Path) -> Vec<Source> {
    let st = settings::get();
    source_defs(home)
        .into_iter()
        .map(|(id, name, detail, tier, archivable, paths)| {
            let existing: Vec<PathBuf> = paths.iter().filter(|p| p.exists()).cloned().collect();
            let bytes = du_many(&existing).iter().sum();
            Source {
                id,
                name,
                detail,
                tier,
                archivable,
                paths: paths.iter().map(|p| tilde(p, home)).collect(),
                bytes,
                keep_days: archivable.then(|| if id == "codex" { st.keep_days_codex } else { st.keep_days_claude }),
            }
        })
        .collect()
}

/// Entries for "src:<id>:<path>" selections, checked against the declared source folders so an id can not name any other path.
fn source_entries(ids: &[String], home: &Path) -> Vec<(Entry, Tier, String)> {
    let defs = source_defs(home);
    ids.iter()
        .filter_map(|id| {
            let rest = id.strip_prefix("src:")?;
            let (sid, path) = rest.split_once(':')?;
            let d = defs.iter().find(|d| d.0 == sid && !d.4)?;
            let p = d.5.iter().find(|p| p.to_string_lossy() == path)?;
            if !p.is_dir() {
                return None;
            }
            let e = Entry {
                id: id.clone(),
                kind: "source".into(),
                name: p.file_name()?.to_string_lossy().into_owned(),
                path: path.into(),
                repo: None,
                branch: None,
                note: d.2.into(),
                bytes: du(p),
                artifact_bytes: 0,
                artifacts: vec![],
                last_activity: None,
                git: None,
                pr: None,
                proofs: vec![],
                agent_running: false,
                verdict: Verdict::Deprecated,
                safety: Safety::Safe,
            };
            Some((e, d.3, "source".to_string()))
        })
        .collect()
}

fn source_entry_ids(home: &Path) -> Vec<Value> {
    source_defs(home)
        .into_iter()
        .filter(|d| !d.4)
        .flat_map(|d| {
            d.5.into_iter()
                .filter(|p| p.is_dir())
                .map(move |p| json!({ "source": d.0, "id": format!("src:{}:{}", d.0, p.display()), "path": p.display().to_string() }))
        })
        .collect()
}

// ---- Dispatch ---------------------------------------------------------------------------------------------------------

pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    let home = home();
    match method {
        // Storage map
        "storage" => {
            let d = storage::disk_info();
            let now = now_ts();
            storage::sample(&d, now);
            let st = settings::get();
            let last = SCAN.lock().unwrap().as_ref().map(|(_, sc)| sc.safe_bytes).unwrap_or(0);
            let alerts = storage::alerts(&d, &st, last, now);
            let hours = args.get("hours").and_then(|h| h.as_i64()).unwrap_or(24);
            let pts: Vec<_> = storage::samples().into_iter().filter(|p| p.t >= now - hours * 3600).collect();
            json(
                json!({ "disk": d, "samples": storage::downsample(&pts, 240), "floor_bytes": (st.floor_gb * 1e9) as u64, "alerts": alerts, "safe_bytes": last }),
            )
        }
        // Measuring the home folder takes minutes on a big disk, so results are kept for six hours unless `force`.
        "categories" => cached("categories.json", flag(args, "force"), || {
            crate::activity::task(
                "disk.categories",
                "Sorting what is on the disk",
                "cleanup/overview",
                || json(storage::categories(&home)),
                |_| "Storage map updated".into(),
            )
        }),
        "map" => cached("map.json", flag(args, "force"), || {
            crate::activity::task(
                "disk.map",
                "Mapping storage",
                "cleanup/overview",
                || json(storage::map(&home)),
                |_| "Storage map updated".into(),
            )
        }),
        "guard" => {
            let d = storage::disk_info();
            storage::sample(&d, now_ts());
            json(storage::alerts(&d, &settings::get(), 0, now_ts()))
        }

        // Smart scan
        "scan" => json(current_scan(flag(args, "force"))),
        "last_scan" => json(SCAN.lock().unwrap().as_ref().map(|(_, sc)| sc.clone())),
        "growth" => {
            let sc = current_scan(false);
            let cur = sc
                .items
                .iter()
                .flat_map(|i| i.entries.iter())
                .flat_map(|e| e.artifacts.iter().map(|a| (a.path.clone(), a.bytes)))
                .collect();
            json(storage::growers(&cur, now_ts()).into_iter().map(|(p, d)| json!({ "path": p, "delta": d })).collect::<Vec<_>>())
        }
        "sources" => json(json!({ "sources": sources(&home), "docker": docker::usage(), "clearable": source_entry_ids(&home) })),
        "clean" => {
            let sel = clean::Selection {
                entries: strings(args, "entries"),
                build_only: strings(args, "build_only"),
                snapshot: args.get("snapshot").and_then(|v| v.as_bool()),
                // Anything unreadable here means the Trash.
                permanent: args.get("permanent").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default(),
            };
            let mut env = clean::Env::real();
            env.snapshots = sel.snapshot.unwrap_or(true);
            let confirm = flag(args, "confirm");
            let sc = current_scan(false);
            let extra = source_entries(&sel.entries, &home);
            let out = clean::run(&sc, &sel, &env, &extra, confirm);
            // Take what went out of the remembered scan, so the next screen does not have to measure the disk again.
            if confirm {
                if let Some((_, sc)) = SCAN.lock().unwrap().as_mut() {
                    clean::forget(sc, &out);
                }
                crate::background::cleared(out.freed);
            }
            json(out)
        }

        // Transcripts
        "archive" => {
            let id = s(args, "id").unwrap_or("claude");
            if id != "claude" && id != "codex" {
                return Err("Unknown source.".into());
            }
            let st = settings::get();
            let days = args.get("days").and_then(|d| d.as_u64()).map(|d| d as u32).unwrap_or(if id == "codex" {
                st.keep_days_codex
            } else {
                st.keep_days_claude
            });
            let mut st2 = st.clone();
            if id == "codex" {
                st2.keep_days_codex = days
            } else {
                st2.keep_days_claude = days
            }
            settings::put(&st2);
            let plan = archive::candidates(&archive::root_for(id, &home), days, chrono::Utc::now());
            if !flag(args, "confirm") {
                return json(
                    json!({ "dry_run": true, "days": days, "count": plan.files.len(), "bytes": plan.bytes, "root": tilde(Path::new(&plan.root), &home) }),
                );
            }
            let env = clean::Env::real();
            let permanent = flag(args, "permanent");
            match archive::archive(&plan, id, None, &|ps| if permanent { env.erase(ps) } else { env.remove(ps) }) {
                Ok(f) => {
                    log::record(plan.bytes, plan.files.len(), "transcripts");
                    json(
                        json!({ "dry_run": false, "archive": f.file_name().map(|n| n.to_string_lossy().into_owned()), "count": plan.files.len(), "bytes": plan.bytes }),
                    )
                }
                Err(e) => Err(e),
            }
        }
        "archive_restore" => {
            let name = s(args, "name").ok_or("name?")?;
            if name.contains('/') || name.contains('\\') || name.contains("..") {
                return Err("That is not an archive.".into());
            }
            let path = archive::dir().join(name);
            if !flag(args, "confirm") {
                return json(json!({ "dry_run": true, "name": name }));
            }
            archive::restore(&path, &home)?;
            json(json!({ "dry_run": false, "name": name }))
        }

        // History and undo
        "history" => {
            let recs = log::records();
            let today = chrono::Local::now().date_naive();
            let weeks = args.get("weeks").and_then(|w| w.as_u64()).unwrap_or(26).clamp(4, 53) as usize;
            let restores: Vec<Value> = log::restores()
                .into_iter()
                .rev()
                .take(40)
                .map(|r| {
                    let can = r.can_restore();
                    let mut v = serde_json::to_value(&r).unwrap_or_default();
                    v["can_restore"] = json!(can);
                    v
                })
                .collect();
            json(
                json!({ "summary": log::summarize(&recs, today), "weeks": log::weeks_grid(weeks, today), "recent": recs.iter().rev().take(20).collect::<Vec<_>>(), "restores": restores, "archives": archive::list() }),
            )
        }
        "trash" => json(trash::scan(&home, chrono::Utc::now())),
        "empty_trash" => {
            let pick = trash::Pick {
                names: strings(args, "names"),
                older_than_days: args.get("older_than_days").and_then(|v| v.as_i64()).filter(|d| *d >= 0),
                all: flag(args, "all"),
            };
            let plan = trash::plan(&home, chrono::Utc::now(), &pick)?;
            if !flag(args, "confirm") {
                return json(json!({ "dry_run": true, "plan": plan }));
            }
            let done = trash::empty(&home, &plan);
            // The free space changed, so a scan from before is out of date.
            *SCAN.lock().unwrap() = None;
            json(json!({ "dry_run": false, "emptied": done }))
        }
        "show_trash" => {
            let bin = home.join(".Trash");
            std::process::Command::new("open").arg(&bin).spawn().map_err(|e| e.to_string())?;
            json(json!({ "ok": true }))
        }
        "restore" => {
            let id = s(args, "id").ok_or("id?")?;
            let r = log::restores().into_iter().find(|r| r.id == id).ok_or("That record is gone.")?;
            if !flag(args, "confirm") {
                return json(json!({ "dry_run": true, "name": r.name, "path": r.path, "from_trash": r.trash.is_some() }));
            }
            match log::restore(&r, &home, &crate::safety::keep_folders()) {
                None => {
                    *SCAN.lock().unwrap() = None;
                    json(json!({ "dry_run": false, "ok": true }))
                }
                Some(e) => Err(e),
            }
        }
        "vault" => json(vault::list()),
        "vault_restore" => {
            let id = s(args, "id").ok_or("id?")?;
            let item = vault::list().into_iter().find(|i| i.id == id).ok_or("That snapshot is gone.")?;
            if !flag(args, "confirm") {
                return json(json!({ "dry_run": true, "path": item.path }));
            }
            vault::restore(&item)?;
            *SCAN.lock().unwrap() = None;
            json(json!({ "dry_run": false, "ok": true }))
        }
        "vault_delete" => {
            let id = s(args, "id").ok_or("id?")?;
            if !flag(args, "confirm") {
                return json(json!({ "dry_run": true, "id": id }));
            }
            let permanent = flag(args, "permanent");
            vault::delete(id, &|p| if permanent { crate::safety::erase(&[p.to_path_buf()]) } else { crate::safety::trash(p) })?;
            json(json!({ "dry_run": false, "ok": true }))
        }

        // Optimize
        "startup" => json(optimize::scan()),
        "startup_set" => {
            optimize::set_enabled(s(args, "id").ok_or("id?")?, flag(args, "enabled"))?;
            json(json!({ "ok": true }))
        }
        "maintenance" => json(optimize::tasks()),
        "maintenance_run" => optimize::run_task(s(args, "id").ok_or("id?")?, flag(args, "confirm")),

        // Automations
        "rules" => json(json!({ "rules": automate::rules(), "allow_unattended": settings::get().allow_unattended })),
        "rule_set" => {
            let n = |k: &str| args.get(k).and_then(|v| v.as_u64()).map(|v| v as u32);
            json(automate::update(s(args, "id").ok_or("id?")?, args.get("enabled").and_then(|v| v.as_bool()), n("days"), n("gb"))?)
        }
        "rule_preview" | "rule_run" => {
            let id = s(args, "id").ok_or("id?")?;
            let confirm = method == "rule_run" && flag(args, "confirm");
            let sc = if id == "build" || id == "merged" {
                current_scan(false)
            } else {
                Scan { items: vec![], safe_bytes: 0, total_bytes: 0, scanned_at: now_iso(), roots: vec![], warnings: vec![] }
            };
            let r = automate::run(id, &sc, &clean::Env::real(), confirm, if confirm { "manual" } else { "dry_run" })?;
            if confirm {
                *SCAN.lock().unwrap() = None;
            }
            json(r)
        }
        "rule_history" => json(automate::history()),
        "tick" => {
            let d = storage::disk_info();
            storage::sample(&d, now_ts());
            let alerts = storage::alerts(&d, &settings::get(), 0, now_ts());
            let runs = automate::tick(|| current_scan(false), &clean::Env::real(), Some(d.free));
            json(json!({ "alerts": alerts, "runs": runs }))
        }

        // Settings
        "settings" => json(
            json!({ "settings": settings::get(), "keep": crate::safety::keep_folders().iter().map(|p| p.display().to_string()).collect::<Vec<_>>() }),
        ),
        "settings_set" => {
            // Values the Settings screen also shows are saved where it reads them, so there is one answer.
            let num = |k: &str| args.get(k).and_then(|v| v.as_f64());
            crate::settings::prefs::update(|p| {
                if let Some(v) = num("floor_gb") {
                    p.guard_floor_gb = v;
                }
                if let Some(v) = num("rate_gb") {
                    p.guard_rate_gb = v;
                }
                if let Some(v) = num("stale_days") {
                    p.stale_days = v as u32;
                }
                if let Some(v) = num("vault_days") {
                    p.vault_days = v as u32;
                }
                if args.get("roots").is_some() {
                    p.repo_roots = Some(strings(args, "roots"));
                }
            })?;
            let mut st = settings::get();
            if let Some(v) = args.get("allow_unattended").and_then(|v| v.as_bool()) {
                st.allow_unattended = v;
            }
            settings::put(&st);
            if args.get("keep").is_some() {
                crate::safety::set_keep_folders(&strings(args, "keep"))?;
            }
            forget_scan();
            json(st)
        }
        _ => Err(format!("disk.{method} is not implemented")),
    }
}

/// Drop the remembered scan, for when something it was built from has changed.
pub(crate) fn forget_scan() {
    *SCAN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Disk-backed cache for the slow measurements.
fn cached(name: &str, force: bool, f: impl FnOnce() -> Result<Value, String>) -> Result<Value, String> {
    // Leaving the page and coming back joins the measurement already running.
    static RUNNING: std::sync::LazyLock<afterward_task::Flights<Result<Value, String>>> = std::sync::LazyLock::new(Default::default);
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Saved {
        t: i64,
        v: Value,
    }
    if !force {
        if let Some(c) = load::<Saved>(name) {
            if now_ts() - c.t < 6 * 3600 {
                return Ok(c.v);
            }
        }
    }
    RUNNING.join(name, || {
        let v = f()?;
        save(name, &Saved { t: now_ts(), v: v.clone() });
        Ok(v)
    })
}

/// Apps and tests call this to get what the Today screen needs without running a scan.
pub fn waiting_bytes() -> u64 {
    SCAN.lock().unwrap().as_ref().map(|(_, s)| s.safe_bytes).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_method_and_missing_args_are_errors_not_panics() {
        assert!(call("nope", &Value::Null).is_err());
        assert!(call("restore", &json!({})).is_err());
        assert!(call("archive", &json!({ "id": "../etc" })).is_err());
        assert!(call("archive_restore", &json!({ "name": "../../x.tgz", "confirm": true })).is_err());
    }
    #[test]
    fn bytes_format_like_the_ui() {
        assert_eq!(fmt_bytes(1_500_000_000), "1.50 GB");
        assert_eq!(fmt_bytes(999), "999 B");
        assert_eq!(fmt_bytes(120_000_000), "120 MB");
    }
}
