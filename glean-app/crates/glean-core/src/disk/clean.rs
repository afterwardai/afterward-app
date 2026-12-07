//! The basket: turn a selection from the catalog into a plan (a dry run that says exactly what would move), and run it.
//! Everything removed goes to the Trash through `Env::remove` -> `safety::trash`. Port of Cleaner.swift + Basket in Trust.swift.
use super::scan::{Entry, Scan, Tier};
use super::util::*;
use super::{log, vault};
use crate::safety;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

type Mover = Box<dyn Fn(&[PathBuf]) -> Result<(), String> + Send + Sync>;

/// What a cleanup may touch and how it removes. The real one moves to the Trash through the guarded `safety` functions;
/// tests build one that moves into a folder inside the tempdir.
pub struct Env { pub home: PathBuf, pub keep: Vec<PathBuf>, pub mover: Mover, pub snapshots: bool }
impl Env {
    pub fn real() -> Env {
        Env { home: home(), keep: safety::keep_folders(), snapshots: true, mover: Box::new(|ps| if ps.len() == 1 { safety::trash(&ps[0]) } else { safety::trash_many(ps) }) }
    }
    pub fn refusal(&self, p: &Path) -> Option<String> { safety::refusal(p, &self.home, &self.keep) }
    /// Check every path, then move. A refused path stops the whole batch before anything moves.
    pub fn remove(&self, ps: &[PathBuf]) -> Result<(), String> {
        for p in ps { if let Some(why) = self.refusal(p) { return Err(format!("{} was not removed because {why}.", p.display())); } }
        (self.mover)(ps)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Selection {
    /// Entry ids from the last scan ("ws:/path", "ca:/path", "ss:/path", "repo:/path") or "src:<source id>".
    pub entries: Vec<String>,
    /// Workspaces where only the build folders go, not the whole folder.
    pub build_only: Vec<String>,
    /// Save a recovery snapshot before removing a workspace with unsaved work (default on).
    pub snapshot: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub id: String, pub name: String, pub path: String,
    /// purge: only its build folders. remove: the whole folder. clear: what is inside, keeping the folder.
    pub action: String,
    pub item: String, pub tier: Tier,
    pub bytes: u64,
    pub paths: Vec<PathBuf>,
    pub snapshot: bool,
    pub refused: Option<String>,
    #[serde(skip)] pub entry: Option<Entry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan { pub rows: Vec<Row>, pub bytes: u64, pub count: usize, pub snapshots: usize, pub refused: usize }

#[derive(Debug, Clone, Serialize)]
pub struct Failure { pub id: String, pub name: String, pub why: String }

#[derive(Debug, Clone, Serialize)]
pub struct Outcome { pub dry_run: bool, pub plan: Plan, pub freed: u64, pub removed: usize, pub failures: Vec<Failure>, pub snapshots: Vec<String> }

pub fn plan(scan: &Scan, sel: &Selection, env: &Env, extra: &[(Entry, Tier, String)]) -> Plan {
    let mut rows: Vec<Row> = vec![];
    let mut all: Vec<(&Entry, Tier, &str)> = vec![];
    for it in &scan.items { for e in &it.entries { all.push((e, it.tier, it.id.as_str())); } }
    for (e, t, i) in extra { all.push((e, *t, i.as_str())); }
    for id in &sel.entries {
        let Some((e, tier, item)) = all.iter().find(|(e, _, _)| &e.id == id) else {
            rows.push(Row { id: id.clone(), name: id.clone(), path: String::new(), action: "remove".into(), item: String::new(), tier: Tier::OnlyHere, bytes: 0, paths: vec![], snapshot: false, refused: Some("it is no longer in the scan. Scan again.".into()), entry: None });
            continue;
        };
        let path = Path::new(&e.path);
        let build_only = *item == "build_folders" || sel.build_only.contains(id);
        let mut row = Row { id: e.id.clone(), name: e.name.clone(), path: e.path.clone(), action: String::new(), item: item.to_string(), tier: *tier, bytes: 0, paths: vec![], snapshot: false, refused: None, entry: Some((*e).clone()) };
        if let Some(why) = env.refusal(path) { row.refused = Some(why); }
        if build_only {
            row.action = "purge".into();
            // Only folders that sit inside the workspace, and that the guard accepts.
            for a in &e.artifacts {
                let ap = PathBuf::from(&a.path);
                if ap.starts_with(path) && ap != path && env.refusal(&ap).is_none() && ap.exists() { row.bytes += a.bytes; row.paths.push(ap); }
            }
            if row.paths.is_empty() && row.refused.is_none() { row.refused = Some("it has no build folders left to clear.".into()); }
        } else if e.kind == "cache" || e.kind == "source" {
            row.action = "clear".into();
            if let Ok(rd) = std::fs::read_dir(path) { for c in rd.flatten() { row.paths.push(c.path()); } }
            row.bytes = e.bytes;
        } else {
            row.action = "remove".into();
            row.paths = vec![path.to_path_buf()];
            row.bytes = e.bytes;
            if e.kind == "workspace" {
                if path.join(".git").is_dir() { row.refused = Some("it looks like a main checkout, not a worktree.".into()); }
                else if e.agent_running { row.refused = Some("an agent is running there.".into()); }
                row.snapshot = env.snapshots && vault::needs_snapshot(e);
            }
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
    if !confirm { return Outcome { dry_run: true, plan: p, freed: 0, removed: 0, failures: vec![], snapshots: vec![] }; }
    let (mut freed, mut removed, mut failures, mut snaps) = (0u64, 0usize, vec![], vec![]);
    let total = p.rows.iter().filter(|r| r.refused.is_none()).count() as u32;
    for (i, r) in p.rows.iter().filter(|r| r.refused.is_none()).enumerate() {
        afterward_task::progress(i as u32, total, &r.name);
        let failed_before = failures.len();
        'row: {
        let fail = |why: String| Failure { id: r.id.clone(), name: r.name.clone(), why };
        match r.action.as_str() {
            "purge" => match env.remove(&r.paths) { Ok(()) => { freed += r.bytes; removed += 1 } Err(e) => failures.push(fail(e)) },
            "clear" => {
                // Keep the folder itself (apps expect it); clear what is inside. One batch first (fast); if that fails,
                // child by child so one stuck file does not stop the rest.
                match env.remove(&r.paths) {
                    Ok(()) => { freed += r.bytes; removed += 1; }
                    Err(_) => {
                        let mut ok = true;
                        for c in &r.paths { let sz = du(c); match env.remove(std::slice::from_ref(c)) { Ok(()) => freed += sz, Err(e) => { ok = false; failures.push(fail(e)); } } }
                        if ok { removed += 1 }
                    }
                }
            }
            _ => {
                // The scan may be minutes old: if a workspace has gained unsaved work since, do not trust the old verdict.
                if !r.snapshot && r.entry.as_ref().map_or(false, |e| e.kind == "workspace") && !git(Path::new(&r.path), &["status", "--porcelain"]).1.trim().is_empty() {
                    failures.push(fail("it has uncommitted changes now. Scan again to review it.".into())); break 'row;
                }
                if r.snapshot {
                    if let Some(e) = &r.entry { match vault::archive(e) { Ok(Some(i)) => snaps.push(i.id), Ok(None) => {}, Err(why) => { failures.push(fail(why)); break 'row } } }
                }
                match env.remove(&r.paths) {
                    Ok(()) => {
                        freed += r.bytes; removed += 1;
                        if let Some(e) = &r.entry {
                            if e.kind != "source" {
                                log::add_restore(log::RestoreRecord { id: format!("{}-{}", chrono::Utc::now().timestamp_millis(), removed), date: now_iso(), name: e.name.clone(), bytes: r.bytes, path: e.path.clone(),
                                    trash: log::trash_location(Path::new(&e.path), &env.home).map(|p| p.to_string_lossy().into_owned()), repo: e.repo.clone(), branch: e.branch.clone(), restored: false });
                            }
                            if e.kind == "workspace" { if let Some(repo) = &e.repo { let _ = git(Path::new(repo), &["worktree", "prune"]); } }
                        }
                    }
                    Err(e) => failures.push(fail(e)),
                }
            }
        }
        }
        afterward_task::step(&r.id, failures.len() == failed_before);
    }
    let kind = if p.rows.iter().all(|r| r.action == "purge") { "build folders" } else if p.rows.iter().all(|r| r.action == "clear") { "caches" } else { "workspaces" };
    log::record(freed, removed, kind);
    Outcome { dry_run: false, plan: p, freed, removed, failures, snapshots: snaps }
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
        let mover: Mover = Box::new(move |ps| { for p in ps { let to = t.join(format!("{}-{}", m.lock().unwrap().len(), p.file_name().unwrap().to_string_lossy())); std::fs::rename(p, to).map_err(|e| e.to_string())?; m.lock().unwrap().push(p.clone()); } Ok(()) });
        (Env { home: home.to_path_buf(), keep: vec![], mover, snapshots: true }, moved)
    }

    fn setup() -> Option<(tempfile::TempDir, PathBuf, Scan)> {
        if !have_git() { return None; }
        std::env::set_var("GLEAN_DATA", std::env::temp_dir().join(format!("glean-test-{}", std::process::id())));
        let t = tempfile::tempdir().unwrap();
        let home = fixture(t.path());
        let s = scan::scan(&Opts::sandbox(&home));
        Some((t, home, s))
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
        let out = tasks.run(afterward_task::Spec { keep: true, ..Default::default() }, || Ok::<_, String>(run(&s, &Selection { entries: ids, ..Default::default() }, &env, &[], true)), |_| String::new()).unwrap();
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
        let out = run(&s, &Selection { entries: vec![cache_id, "ws:/etc".into(), "ca:/nope".into()], ..Default::default() }, &env, &[], true);
        assert_eq!(out.removed, 0); assert!(moved.lock().unwrap().is_empty());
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

    fn worktree_entry(home: &Path, dirty: usize) -> Option<(Entry, Tier, String)> {
        let repo = home.join("Developer/app");
        let wt = home.join("Developer/wt-one");
        assert_eq!(super::super::util::run("git", &["worktree", "add", "-q", "-b", "feat", &wt.to_string_lossy()], Some(&repo)).0, 0);
        let e = Entry { id: format!("ws:{}", wt.display()), kind: "workspace".into(), name: "wt-one".into(), path: wt.to_string_lossy().into_owned(), repo: Some(repo.to_string_lossy().into_owned()), branch: Some("feat".into()),
            note: String::new(), bytes: du(&wt), artifact_bytes: 0, artifacts: vec![], last_activity: None,
            git: Some(scan::GitInfo { dirty, unpushed: 0, merged: true, default_branch: "main".into(), last_commit: None, subject: String::new() }), pr: None, proofs: vec![], agent_running: false, verdict: scan::Verdict::Deprecated, safety: scan::Safety::Safe };
        Some((e, Tier::OnRemote, "merged".into()))
    }

    #[test]
    fn a_workspace_that_gained_changes_since_the_scan_is_not_removed() {
        let Some((t, home, s)) = setup() else { return };
        let (env, moved) = test_env(&home, &t.path().join("trash"));
        let extra = vec![worktree_entry(&home, 0).unwrap()];
        std::fs::write(home.join("Developer/wt-one/new-work.txt"), "unsaved").unwrap();
        let out = run(&s, &Selection { entries: vec![extra[0].0.id.clone()], ..Default::default() }, &env, &extra, true);
        assert_eq!(out.removed, 0); assert_eq!(out.failures.len(), 1, "{:?}", out.failures);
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
