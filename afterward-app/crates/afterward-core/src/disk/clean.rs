//! The basket: turn a selection from the catalog into a plan (a dry run that says exactly what would move), and run it.
//! What is removed goes to the Trash through `Env::remove` -> `safety::trash`, unless the selection names its tier under
//! `permanent`, in which case `Env::erase` -> `safety::erase` deletes it for good. Port of Cleaner.swift + Basket in Trust.swift.
use super::scan::{Entry, Scan, Tier};
use super::util::*;
use super::{log, vault};
use crate::safety;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

type Mover = Box<dyn Fn(&[PathBuf]) -> Result<(), String> + Send + Sync>;

/// What a cleanup may touch and how it removes. The real one goes through the guarded `safety` functions;
/// tests build one that works inside the tempdir.
pub struct Env {
    pub home: PathBuf,
    pub keep: Vec<PathBuf>,
    pub mover: Mover,
    pub eraser: Mover,
    pub snapshots: bool,
}
impl Env {
    pub fn real() -> Env {
        Env {
            home: home(),
            keep: safety::keep_folders(),
            snapshots: true,
            mover: Box::new(|ps| if ps.len() == 1 { safety::trash(&ps[0]) } else { safety::trash_many(ps) }),
            eraser: Box::new(safety::erase),
        }
    }
    pub fn refusal(&self, p: &Path) -> Option<String> {
        safety::refusal(p, &self.home, &self.keep)
    }
    /// Check every path, then move. A refused path stops the whole batch before anything moves.
    pub fn remove(&self, ps: &[PathBuf]) -> Result<(), String> {
        for p in ps {
            if let Some(why) = self.refusal(p) {
                return Err(format!("{} was not removed because {why}.", p.display()));
            }
        }
        (self.mover)(ps)
    }
    /// The same check, then delete for good. Also refuses a folder that holds something from the keep list.
    pub fn erase(&self, ps: &[PathBuf]) -> Result<(), String> {
        for p in ps {
            if let Some(why) = self.refusal(p) {
                return Err(format!("{} was not removed because {why}.", p.display()));
            }
            if safety::holds_kept(p, &self.keep) {
                return Err(format!("{} was not removed because {HOLDS_KEPT}", p.display()));
            }
        }
        (self.eraser)(ps)
    }
}

const HOLDS_KEPT: &str = "it holds a folder from your keep list.";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Selection {
    /// Entry ids from the last scan ("ws:/path", "ca:/path", "ss:/path", "repo:/path") or "src:<source id>".
    pub entries: Vec<String>,
    /// Workspaces where only the build folders go, not the whole folder.
    pub build_only: Vec<String>,
    /// Save a recovery snapshot before removing a workspace with unsaved work (default on).
    pub snapshot: Option<bool>,
    /// Tiers to delete for good instead of moving to the Trash. Empty, the default, means everything goes to the Trash.
    pub permanent: Vec<Tier>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub path: String,
    /// purge: only its build folders. remove: the whole folder. clear: what is inside, keeping the folder.
    pub action: String,
    pub item: String,
    pub tier: Tier,
    pub bytes: u64,
    pub paths: Vec<PathBuf>,
    pub snapshot: bool,
    /// Deleted for good, not moved to the Trash.
    pub permanent: bool,
    pub refused: Option<String>,
    /// Asked for, but the current scan does not hold it: the list the person chose from is out of date.
    pub gone: bool,
    #[serde(skip)]
    pub entry: Option<Entry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub rows: Vec<Row>,
    pub bytes: u64,
    pub count: usize,
    pub snapshots: usize,
    pub refused: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    pub id: String,
    pub name: String,
    pub why: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub dry_run: bool,
    pub plan: Plan,
    pub freed: u64,
    pub removed: usize,
    pub failures: Vec<Failure>,
    pub snapshots: Vec<String>,
    pub restores: Vec<Restorable>,
}

/// A row that can be put back from the Trash: `id` is the restore record to hand to `disk.restore`.
#[derive(Debug, Clone, Serialize)]
pub struct Restorable {
    pub row: String,
    pub id: String,
}

pub fn plan(scan: &Scan, sel: &Selection, env: &Env, extra: &[(Entry, Tier, String)]) -> Plan {
    let mut rows: Vec<Row> = vec![];
    let mut all: Vec<(&Entry, Tier, &str)> = vec![];
    for it in &scan.items {
        for e in &it.entries {
            all.push((e, it.tier, it.id.as_str()));
        }
    }
    for (e, t, i) in extra {
        all.push((e, *t, i.as_str()));
    }
    for id in &sel.entries {
        let Some((e, tier, item)) = all.iter().find(|(e, _, _)| &e.id == id) else {
            rows.push(Row {
                id: id.clone(),
                name: id.rsplit('/').next().unwrap_or(id).into(),
                path: String::new(),
                action: "remove".into(),
                item: String::new(),
                tier: Tier::OnlyHere,
                bytes: 0,
                paths: vec![],
                snapshot: false,
                permanent: false,
                refused: Some("it is no longer in the scan. Scan again.".into()),
                gone: true,
                entry: None,
            });
            continue;
        };
        let path = Path::new(&e.path);
        let build_only = *item == "build_folders" || sel.build_only.contains(id);
        let mut row = Row {
            id: e.id.clone(),
            name: e.name.clone(),
            path: e.path.clone(),
            action: String::new(),
            item: item.to_string(),
            tier: *tier,
            bytes: 0,
            paths: vec![],
            snapshot: false,
            permanent: sel.permanent.contains(tier),
            refused: None,
            gone: false,
            entry: Some((*e).clone()),
        };
        if let Some(why) = env.refusal(path) {
            row.refused = Some(why);
        }
        if build_only {
            row.action = "purge".into();
            // Only folders that sit inside the workspace, and that the guard accepts.
            for a in &e.artifacts {
                let ap = PathBuf::from(&a.path);
                if ap.starts_with(path) && ap != path && env.refusal(&ap).is_none() && ap.exists() {
                    row.bytes += a.bytes;
                    row.paths.push(ap);
                }
            }
            if row.paths.is_empty() && row.refused.is_none() {
                row.refused = Some("it has no build folders left to clear.".into());
            }
        } else if e.kind == "cache" || e.kind == "source" {
            row.action = "clear".into();
            if let Ok(rd) = std::fs::read_dir(path) {
                for c in rd.flatten() {
                    row.paths.push(c.path());
                }
            }
            row.bytes = e.bytes;
        } else {
            row.action = "remove".into();
            row.paths = vec![path.to_path_buf()];
            row.bytes = e.bytes;
            if e.kind == "workspace" {
                if path.join(".git").is_dir() {
                    row.refused = Some("it looks like a main checkout, not a worktree.".into());
                } else if e.agent_running {
                    row.refused = Some("an agent is running there.".into());
                }
                row.snapshot = env.snapshots && vault::needs_snapshot(e);
            }
        }
        if row.permanent && row.refused.is_none() && row.paths.iter().any(|p| safety::holds_kept(p, &env.keep)) {
            row.refused = Some(HOLDS_KEPT.into());
        }
        rows.push(row);
    }
    let ok = rows.iter().filter(|r| r.refused.is_none());
    let (bytes, count, snapshots) = (ok.clone().map(|r| r.bytes).sum(), ok.clone().count(), ok.filter(|r| r.snapshot).count());
    let refused = rows.iter().filter(|r| r.refused.is_some()).count();
    Plan { rows, bytes, count, snapshots, refused }
}

/// Dry run unless `confirm`. The plan inside the outcome is exactly what was (or would be) moved.
pub fn run(scan: &Scan, sel: &Selection, env: &Env, extra: &[(Entry, Tier, String)], confirm: bool) -> Outcome {
    let p = plan(scan, sel, env, extra);
    if !confirm {
        return Outcome { dry_run: true, plan: p, freed: 0, removed: 0, failures: vec![], snapshots: vec![], restores: vec![] };
    }
    let (mut freed, mut removed, mut failures, mut snaps) = (0u64, 0usize, vec![], vec![]);
    let mut restores = vec![];
    let total = p.rows.iter().filter(|r| r.refused.is_none()).count() as u32;
    // The unsaved-work check for every workspace, asked all at once up front rather than one row at a time.
    let checks: Vec<&Row> = p
        .rows
        .iter()
        .filter(|r| r.refused.is_none() && r.action == "remove" && !r.snapshot && r.entry.as_ref().is_some_and(|e| e.kind == "workspace"))
        .collect();
    let status: std::collections::HashMap<&str, (i32, String)> = checks
        .iter()
        .map(|r| r.id.as_str())
        .zip(crate::base::parallel::par_map(&checks, 8, |r| git(Path::new(&r.path), &["status", "--porcelain"])))
        .collect();
    let mut prune: Vec<String> = vec![];
    for (i, r) in p.rows.iter().filter(|r| r.refused.is_none()).enumerate() {
        afterward_task::progress(i as u32, total, &r.name);
        let failed_before = failures.len();
        'row: {
            let fail = |why: String| Failure { id: r.id.clone(), name: r.name.clone(), why };
            let remove = |ps: &[PathBuf]| if r.permanent { env.erase(ps) } else { env.remove(ps) };
            match r.action.as_str() {
                "purge" => match remove(&r.paths) {
                    Ok(()) => {
                        freed += r.bytes;
                        removed += 1
                    }
                    Err(e) => failures.push(fail(e)),
                },
                "clear" => {
                    // Keep the folder itself (apps expect it); clear what is inside. One batch first (fast); if that fails,
                    // child by child so one stuck file does not stop the rest.
                    // Deleting cannot be retried as a batch (part of it is already gone), so it is child by child from the start.
                    if !r.permanent && env.remove(&r.paths).is_ok() {
                        freed += r.bytes;
                        removed += 1;
                    } else {
                        // Children are independent: measure and remove them several at a time.
                        let done = crate::base::parallel::par_map(&r.paths, DU_THREADS, |c| {
                            let sz = du(c);
                            remove(std::slice::from_ref(c)).map(|()| sz)
                        });
                        let mut ok = true;
                        for d in done {
                            match d {
                                Ok(sz) => freed += sz,
                                Err(e) => {
                                    ok = false;
                                    failures.push(fail(e));
                                }
                            }
                        }
                        if ok {
                            removed += 1
                        }
                    }
                }
                _ => {
                    // The scan may be minutes old: if a workspace has gained unsaved work since, do not trust the old verdict.
                    if !r.snapshot && r.entry.as_ref().is_some_and(|e| e.kind == "workspace") {
                        let (code, changes) = status.get(r.id.as_str()).cloned().unwrap_or((-1, String::new()));
                        if !changes.trim().is_empty() {
                            failures.push(fail("it has uncommitted changes now. Scan again to review it.".into()));
                            break 'row;
                        }
                        // No answer is not the same as "clean" when there is no undo.
                        if r.permanent && code != 0 {
                            failures.push(fail("git could not check it for unsaved work. Move it to the Trash instead.".into()));
                            break 'row;
                        }
                    }
                    if r.snapshot {
                        if let Some(e) = &r.entry {
                            match vault::archive(e) {
                                Ok(Some(i)) => snaps.push(i.id),
                                Ok(None) => {}
                                Err(why) => {
                                    failures.push(fail(why));
                                    break 'row;
                                }
                            }
                        }
                    }
                    let which = r.entry.as_ref().and_then(|e| log::file_id(Path::new(&e.path)));
                    match remove(&r.paths) {
                        Ok(()) => {
                            freed += r.bytes;
                            removed += 1;
                            if let Some(e) = &r.entry {
                                if e.kind != "source" {
                                    let id = format!("{}-{}", chrono::Utc::now().timestamp_millis(), removed);
                                    let trash = log::trash_location(Path::new(&e.path), &env.home, which)
                                        .filter(|_| !r.permanent)
                                        .map(|p| p.to_string_lossy().into_owned());
                                    if trash.is_some() {
                                        restores.push(Restorable { row: r.id.clone(), id: id.clone() });
                                    }
                                    log::add_restore(log::RestoreRecord {
                                        id,
                                        date: now_iso(),
                                        name: e.name.clone(),
                                        bytes: r.bytes,
                                        path: e.path.clone(),
                                        trash,
                                        repo: e.repo.clone(),
                                        branch: e.branch.clone(),
                                        restored: false,
                                        file: which,
                                    });
                                }
                                if e.kind == "workspace" {
                                    if let Some(repo) = e.repo.clone().filter(|r| !prune.contains(r)) {
                                        prune.push(repo);
                                    }
                                }
                            }
                        }
                        Err(e) => failures.push(fail(e)),
                    }
                }
            }
        }
        afterward_task::step(&r.id, failures.len() == failed_before);
    }
    // Git forgets the removed worktrees: once per repository, after every row.
    crate::base::parallel::par_map(&prune, 8, |repo| git(Path::new(repo), &["worktree", "prune"]));
    let kind = if p.rows.iter().all(|r| r.action == "purge") {
        "build folders"
    } else if p.rows.iter().all(|r| r.action == "clear") {
        "caches"
    } else {
        "workspaces"
    };
    log::record(freed, removed, kind);
    Outcome { dry_run: false, plan: p, freed, removed, failures, snapshots: snaps, restores }
}

/// Take what a confirmed cleanup removed out of the scan it acted on, so the next screen shows the result at once instead
/// of measuring the whole disk again. Rows that failed, even in part, stay as they were.
pub fn forget(scan: &mut Scan, out: &Outcome) {
    if out.dry_run {
        return;
    }
    let failed: std::collections::HashSet<&str> = out.failures.iter().map(|f| f.id.as_str()).collect();
    let done: Vec<&Row> = out.plan.rows.iter().filter(|r| r.refused.is_none() && !failed.contains(r.id.as_str())).collect();
    for it in &mut scan.items {
        it.entries.retain_mut(|e| {
            let Some(r) = done.iter().find(|r| r.id == e.id) else { return true };
            if r.action != "purge" {
                return false;
            }
            e.artifacts.retain(|a| !r.paths.iter().any(|p| Path::new(&a.path) == p));
            e.artifact_bytes = e.artifacts.iter().map(|a| a.bytes).sum();
            if it.id == "build_folders" {
                e.bytes = e.artifact_bytes;
            } else {
                e.bytes = e.bytes.saturating_sub(r.bytes);
            }
            !(it.id == "build_folders" && e.artifacts.is_empty())
        });
        it.bytes = it.entries.iter().map(|e| e.bytes).sum();
    }
    scan.items.retain(|i| !i.entries.is_empty() && i.bytes > 0);
    scan.safe_bytes = scan.items.iter().filter(|i| i.tier.is_safe()).map(|i| i.bytes).sum();
    scan.total_bytes = scan.items.iter().map(|i| i.bytes).sum();
}

#[cfg(test)]
pub mod tests {
    use super::super::scan::{self, tests::fixture, Opts};
    use super::*;
    use std::sync::{Arc, Mutex};

    /// An Env whose "Trash" is a folder in the tempdir, recording what moved.
    pub fn test_env(home: &Path, trash: &Path) -> (Env, Arc<Mutex<Vec<PathBuf>>>) {
        let moved = Arc::new(Mutex::new(vec![]));
        let (t, m) = (trash.to_path_buf(), moved.clone());
        std::fs::create_dir_all(&t).unwrap();
        let mover: Mover = Box::new(move |ps| {
            for p in ps {
                let to = t.join(format!("{}-{}", m.lock().unwrap().len(), p.file_name().unwrap().to_string_lossy()));
                std::fs::rename(p, to).map_err(|e| e.to_string())?;
                m.lock().unwrap().push(p.clone());
            }
            Ok(())
        });
        let eraser: Mover = Box::new(|ps| ps.iter().try_for_each(|p| safety::erase_unchecked(p)));
        (Env { home: home.to_path_buf(), keep: vec![], mover, eraser, snapshots: true }, moved)
    }

    fn setup() -> Option<(tempfile::TempDir, PathBuf, Scan)> {
        if !have_git() {
            return None;
        }
        let t = tempfile::tempdir().unwrap();
        let home = fixture(t.path());
        let s = scan::scan(&Opts::sandbox(&home));
        Some((t, home, s))
    }

    #[test]
    fn an_entry_the_scan_no_longer_holds_is_marked_gone_and_named_by_its_folder() {
        let Some((t, home, s)) = setup() else { return };
        let (env, moved) = test_env(&home, &t.path().join("trash"));
        let id = format!("ws:{}", home.join("Developer/already-cleared").display());
        let out = run(&s, &Selection { entries: vec![id], ..Default::default() }, &env, &[], true);
        let row = &out.plan.rows[0];
        assert!(row.gone && row.refused.is_some());
        assert_eq!(row.name, "already-cleared");
        assert!(out.removed == 0 && moved.lock().unwrap().is_empty());
    }

    #[test]
    fn a_confirmed_cleanup_is_taken_out_of_the_remembered_scan() {
        let Some((t, home, s)) = setup() else { return };
        let (env, _) = test_env(&home, &t.path().join("trash"));
        let ids: Vec<String> = s.items.iter().filter(|i| i.tier.is_safe()).flat_map(|i| i.entries.iter().map(|e| e.id.clone())).collect();
        let mut after = s.clone();
        forget(&mut after, &run(&s, &Selection { entries: ids.clone(), ..Default::default() }, &env, &[], false));
        assert_eq!(after.total_bytes, s.total_bytes, "a dry run changes nothing");
        forget(&mut after, &run(&s, &Selection { entries: ids, ..Default::default() }, &env, &[], true));
        assert!(after.items.iter().all(|i| !i.tier.is_safe()), "{:?}", after.items.iter().map(|i| &i.id).collect::<Vec<_>>());
        assert_eq!(after.safe_bytes, 0);
        let left = s.items.iter().find(|i| i.id == "leftovers").unwrap().bytes;
        assert_eq!(after.total_bytes, left, "what was not selected is still there");
    }

    #[test]
    fn dry_run_moves_nothing_and_reports_exact_paths_and_bytes() {
        let Some((t, home, s)) = setup() else { return };
        let (env, moved) = test_env(&home, &t.path().join("trash"));
        let ids: Vec<String> = s.items.iter().filter(|i| i.tier.is_safe()).flat_map(|i| i.entries.iter().map(|e| e.id.clone())).collect();
        let out = run(&s, &Selection { entries: ids, ..Default::default() }, &env, &[], false);
        assert!(out.dry_run && out.freed == 0 && moved.lock().unwrap().is_empty());
        assert!(out.plan.bytes > 0 && out.plan.count >= 2, "{:?}", out.plan.rows.iter().map(|r| (&r.id, &r.action)).collect::<Vec<_>>());
        assert!(home.join("Developer/app/node_modules/pkg/index.js").exists(), "dry run must not touch files");
        let purge = out.plan.rows.iter().find(|r| r.action == "purge").unwrap();
        assert!(purge.paths[0].ends_with("node_modules"));
    }

    #[test]
    fn confirm_moves_build_folders_and_clears_cache_contents_but_keeps_the_cache_folder() {
        let Some((t, home, s)) = setup() else { return };
        let (env, moved) = test_env(&home, &t.path().join("trash"));
        let ids: Vec<String> = s.items.iter().filter(|i| i.tier.is_safe()).flat_map(|i| i.entries.iter().map(|e| e.id.clone())).collect();
        let before = run(&s, &Selection { entries: ids.clone(), ..Default::default() }, &env, &[], false).plan.bytes;
        let out = run(&s, &Selection { entries: ids, ..Default::default() }, &env, &[], true);
        assert!(out.failures.is_empty(), "{:?}", out.failures);
        assert_eq!(out.freed, before);
        assert!(!home.join("Developer/app/node_modules").exists());
        assert!(home.join("Developer/app/src/main.rs").exists(), "source files are never touched");
        assert!(home.join(".npm/_cacache").is_dir(), "cache folder itself stays");
        assert!(!home.join(".npm/_cacache/x").exists());
        assert!(moved.lock().unwrap().len() >= 2);
        // Safe selection never includes the only-here leftover.
        assert!(home.join(".claude/projects/-gone/a.jsonl").exists());
    }

    #[test]
    fn each_row_is_reported_as_it_is_dealt_with() {
        let Some((t, home, s)) = setup() else { return };
        let (env, _) = test_env(&home, &t.path().join("trash"));
        let ids: Vec<String> = s.items.iter().filter(|i| i.tier.is_safe()).flat_map(|i| i.entries.iter().map(|e| e.id.clone())).collect();
        let tasks = afterward_task::Registry::new(0);
        let out = tasks
            .run(
                afterward_task::Spec { keep: true, ..Default::default() },
                || Ok::<_, String>(run(&s, &Selection { entries: ids, ..Default::default() }, &env, &[], true)),
                |_| String::new(),
            )
            .unwrap();
        let told: Vec<(String, bool)> = tasks.snapshot()[0].steps.iter().map(|s| (s.id.clone(), s.ok)).collect();
        let moved: Vec<(String, bool)> = out.plan.rows.iter().filter(|r| r.refused.is_none()).map(|r| (r.id.clone(), true)).collect();
        assert_eq!(told, moved);
    }

    #[test]
    fn refused_paths_and_unknown_ids_are_not_moved() {
        let Some((t, home, s)) = setup() else { return };
        let (mut env, moved) = test_env(&home, &t.path().join("trash"));
        let cache_id = s.items.iter().find(|i| i.id == "caches").unwrap().entries[0].id.clone();
        env.keep = vec![home.join(".npm")];
        let out =
            run(&s, &Selection { entries: vec![cache_id, "ws:/etc".into(), "ca:/nope".into()], ..Default::default() }, &env, &[], true);
        assert_eq!(out.removed, 0);
        assert!(moved.lock().unwrap().is_empty());
        assert_eq!(out.plan.refused, 3);
        assert!(out.plan.rows[0].refused.as_ref().unwrap().contains("keep"));
        assert!(home.join(".npm/_cacache/x/blob").exists());
    }

    #[test]
    fn leftover_chat_history_is_removed_whole_only_when_chosen() {
        let Some((t, home, s)) = setup() else { return };
        let (env, _) = test_env(&home, &t.path().join("trash"));
        let id = s.items.iter().find(|i| i.id == "leftovers").unwrap().entries[0].id.clone();
        let out = run(&s, &Selection { entries: vec![id], ..Default::default() }, &env, &[], true);
        assert_eq!(out.removed, 1);
        assert!(!home.join(".claude/projects/-gone").exists());
    }

    #[test]
    fn only_the_chosen_tiers_are_deleted_for_good_and_the_rest_go_to_the_trash() {
        let Some((t, home, s)) = setup() else { return };
        let (env, moved) = test_env(&home, &t.path().join("trash"));
        let ids: Vec<String> = s.items.iter().flat_map(|i| i.entries.iter().map(|e| e.id.clone())).collect();
        let sel = Selection { entries: ids, permanent: vec![Tier::Rebuildable], ..Default::default() };
        let dry = run(&s, &sel, &env, &[], false);
        assert!(home.join("Developer/app/node_modules").exists(), "a dry run deletes nothing, permanent or not");
        assert!(dry.plan.rows.iter().all(|r| r.permanent == (r.tier == Tier::Rebuildable)));
        let out = run(&s, &sel, &env, &[], true);
        assert!(out.failures.is_empty(), "{:?}", out.failures);
        assert!(!home.join("Developer/app/node_modules").exists() && !home.join(".claude/projects/-gone").exists());
        assert!(home.join(".npm/_cacache").is_dir() && home.join("Developer/app/src/main.rs").exists());
        let moved = moved.lock().unwrap();
        assert!(!moved.iter().any(|p| p.ends_with("node_modules")), "deleted, so it never went to the Trash: {moved:?}");
        assert!(moved.iter().any(|p| p.ends_with("-gone")), "an unchosen tier still goes to the Trash: {moved:?}");
    }

    #[test]
    fn deleting_for_good_spares_a_folder_that_holds_something_kept() {
        let Some((t, home, s)) = setup() else { return };
        let (mut env, _) = test_env(&home, &t.path().join("trash"));
        env.keep = vec![home.join(".npm/_cacache/x")];
        let id = s.items.iter().find(|i| i.id == "caches").unwrap().entries[0].id.clone();
        let out = run(&s, &Selection { entries: vec![id], permanent: vec![Tier::Rebuildable], ..Default::default() }, &env, &[], true);
        assert_eq!(out.removed, 0);
        assert!(home.join(".npm/_cacache/x/blob").exists());
    }

    #[cfg(unix)]
    #[test]
    fn deleting_a_link_leaves_what_it_points_at() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join("real")).unwrap();
        std::fs::write(t.path().join("real/keep.txt"), "x").unwrap();
        std::fs::create_dir_all(t.path().join("doomed")).unwrap();
        std::os::unix::fs::symlink(t.path().join("real"), t.path().join("doomed/inside")).unwrap();
        std::os::unix::fs::symlink(t.path().join("real"), t.path().join("link")).unwrap();
        safety::erase_unchecked(&t.path().join("link")).unwrap();
        safety::erase_unchecked(&t.path().join("doomed")).unwrap();
        assert!(!t.path().join("doomed").exists() && t.path().join("real/keep.txt").exists());
    }

    fn worktree_entry(home: &Path, dirty: usize) -> Option<(Entry, Tier, String)> {
        let repo = home.join("Developer/app");
        let wt = home.join("Developer/wt-one");
        assert_eq!(super::super::util::run("git", &["worktree", "add", "-q", "-b", "feat", &wt.to_string_lossy()], Some(&repo)).0, 0);
        let e = Entry {
            id: format!("ws:{}", wt.display()),
            kind: "workspace".into(),
            name: "wt-one".into(),
            path: wt.to_string_lossy().into_owned(),
            repo: Some(repo.to_string_lossy().into_owned()),
            branch: Some("feat".into()),
            note: String::new(),
            bytes: du(&wt),
            artifact_bytes: 0,
            artifacts: vec![],
            last_activity: None,
            git: Some(scan::GitInfo {
                dirty,
                unpushed: 0,
                merged: true,
                default_branch: "main".into(),
                last_commit: None,
                subject: String::new(),
            }),
            pr: None,
            proofs: vec![],
            agent_running: false,
            verdict: scan::Verdict::Deprecated,
            safety: scan::Safety::Safe,
        };
        Some((e, Tier::OnRemote, "merged".into()))
    }

    #[test]
    fn a_workspace_that_gained_changes_since_the_scan_is_not_removed() {
        let Some((t, home, s)) = setup() else { return };
        let (env, moved) = test_env(&home, &t.path().join("trash"));
        let extra = vec![worktree_entry(&home, 0).unwrap()];
        std::fs::write(home.join("Developer/wt-one/new-work.txt"), "unsaved").unwrap();
        let out = run(&s, &Selection { entries: vec![extra[0].0.id.clone()], ..Default::default() }, &env, &extra, true);
        assert_eq!(out.removed, 0);
        assert_eq!(out.failures.len(), 1, "{:?}", out.failures);
        assert!(moved.lock().unwrap().is_empty() && home.join("Developer/wt-one/new-work.txt").exists());
    }

    #[test]
    fn a_dirty_workspace_gets_a_snapshot_before_it_is_removed() {
        let Some((t, home, s)) = setup() else { return };
        let (env, _) = test_env(&home, &t.path().join("trash"));
        let extra = vec![worktree_entry(&home, 1).unwrap()];
        std::fs::write(home.join("Developer/wt-one/new-work.txt"), "unsaved").unwrap();
        let out = run(&s, &Selection { entries: vec![extra[0].0.id.clone()], ..Default::default() }, &env, &extra, true);
        assert!(out.failures.is_empty(), "{:?}", out.failures);
        assert_eq!(out.snapshots.len(), 1);
        assert!(!home.join("Developer/wt-one").exists());
        let item = vault::list().into_iter().find(|i| i.id == out.snapshots[0]).unwrap();
        assert!(item.has_untracked);
        // And it comes back.
        assert!(vault::restore(&item).is_ok());
        assert_eq!(std::fs::read_to_string(home.join("Developer/wt-one/new-work.txt")).unwrap(), "unsaved");
    }
}
