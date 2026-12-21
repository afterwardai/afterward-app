//! The cleanable-items catalog: what Afterward can clear, grouped by what losing it would cost.
//! Port of Cleanup/Trust.swift (ReclaimPlanner), Core/Discovery.swift and Core/Analysis.swift.
use super::memo::{Dep, Memo};
use super::util::*;
use crate::safety;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub const ARTIFACT_NAMES: [&str; 18] = [
    "node_modules",
    "target",
    ".venv",
    "venv",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".turbo",
    ".gradle",
    "Pods",
    "DerivedData",
    ".build",
    "__pycache__",
    ".pytest_cache",
    ".parcel-cache",
    ".svelte-kit",
    ".cache",
];
const REPO_ROOTS: [&str; 10] = ["Developer", "Projects", "code", "src", "dev", "work", "repos", "GitHub", "Documents/GitHub", "Sites"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Rebuildable,
    OnRemote,
    OnlyHere,
}
impl Tier {
    pub fn is_safe(self) -> bool {
        self != Tier::OnlyHere
    }
    pub fn rank(self) -> u8 {
        match self {
            Tier::Rebuildable => 0,
            Tier::OnRemote => 1,
            Tier::OnlyHere => 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Artifact {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GitInfo {
    pub dirty: usize,
    pub unpushed: usize,
    pub merged: bool,
    pub default_branch: String,
    pub last_commit: Option<String>,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pr {
    pub number: u64,
    pub state: String,
    pub merged_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Proof {
    pub ok: bool,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    /// workspace | repo | cache | session
    pub kind: String,
    pub name: String,
    pub path: String,
    pub repo: Option<String>,
    pub branch: Option<String>,
    pub note: String,
    /// Bytes that removing the whole entry frees.
    pub bytes: u64,
    pub artifact_bytes: u64,
    pub artifacts: Vec<Artifact>,
    pub last_activity: Option<String>,
    pub git: Option<GitInfo>,
    pub pr: Option<Pr>,
    pub proofs: Vec<Proof>,
    pub agent_running: bool,
    #[serde(skip)]
    pub verdict: Verdict,
    #[serde(skip)]
    pub safety: Safety,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Verdict {
    #[default]
    Active,
    Deprecated,
    Dangling,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Safety {
    #[default]
    Safe,
    Caution,
    Danger,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub tier: Tier,
    pub title: String,
    pub subtitle: String,
    pub regret: String,
    pub bytes: u64,
    pub last_used: Option<String>,
    pub entries: Vec<Entry>,
    /// Safe items start ticked; "Only here" never does.
    pub preselected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scan {
    pub items: Vec<Item>,
    pub safe_bytes: u64,
    pub total_bytes: u64,
    pub scanned_at: String,
    pub roots: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Opts {
    pub home: PathBuf,
    pub roots: Vec<PathBuf>,
    pub keep: Vec<PathBuf>,
    pub stale_days: i64,
    pub use_gh: bool,
    pub check_agents: bool,
    pub worktree_sources: bool,
    /// Reuse what the last scan measured for folders that did not change since (see `memo`).
    pub incremental: bool,
}
impl Opts {
    pub fn real() -> Opts {
        let home = home();
        let st = super::settings::get();
        let roots = if st.roots.is_empty() {
            REPO_ROOTS.iter().map(|r| home.join(r)).collect()
        } else {
            st.roots.iter().map(PathBuf::from).collect()
        };
        Opts {
            home,
            roots,
            keep: safety::keep_folders(),
            stale_days: st.stale_days as i64,
            use_gh: true,
            check_agents: true,
            worktree_sources: true,
            incremental: true,
        }
    }
    /// Everything pointed at `home`, nothing external: for tests.
    pub fn sandbox(home: &Path) -> Opts {
        Opts {
            home: home.to_path_buf(),
            roots: vec![home.join("Developer")],
            keep: vec![],
            stale_days: 14,
            use_gh: false,
            check_agents: false,
            worktree_sources: false,
            incremental: false,
        }
    }
    fn clearable(&self, p: &Path) -> bool {
        !safety::is_protected_in(p, &self.home, &self.keep)
    }
    fn kept(&self, p: &Path) -> bool {
        safety::is_kept(p, &self.keep)
    }
}

// ---- Discovery ----------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct Cand {
    path: PathBuf,
    repo: Option<PathBuf>,
    branch: Option<String>,
    last: Option<chrono::DateTime<chrono::Utc>>,
}

fn is_main_checkout(p: &Path) -> bool {
    p.join(".git").is_dir()
}

fn local_repos(o: &Opts) -> Vec<PathBuf> {
    let mut out = vec![];
    for root in &o.roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if is_main_checkout(&p) {
                out.push(p)
            }
        }
    }
    out.sort();
    out
}

/// `.git` file of a linked worktree: `gitdir: /repo/.git/worktrees/<name>`.
pub fn owning_repo(wt: &Path) -> Option<PathBuf> {
    let s = std::fs::read_to_string(wt.join(".git")).ok()?;
    let line = s.lines().find(|l| l.starts_with("gitdir:"))?;
    let g = line.trim_start_matches("gitdir:").trim();
    let i = g.find("/.git/worktrees/").or_else(|| g.find("\\.git\\worktrees\\"))?;
    Some(PathBuf::from(&g[..i]))
}

fn git_worktrees(repo: &Path) -> Vec<Cand> {
    let (code, out) = git(repo, &["worktree", "list", "--porcelain"]);
    if code != 0 {
        return vec![];
    }
    let (mut res, mut path, mut branch): (Vec<Cand>, Option<PathBuf>, Option<String>) = (vec![], None, None);
    let mut flush = |path: &mut Option<PathBuf>, branch: &mut Option<String>| {
        if let Some(p) = path.take() {
            if p != repo {
                res.push(Cand { path: p, repo: Some(repo.to_path_buf()), branch: branch.take(), last: None })
            }
        }
        *branch = None;
    };
    for line in out.lines() {
        if let Some(p) = line.strip_prefix("worktree ") {
            flush(&mut path, &mut branch);
            path = Some(PathBuf::from(p));
        } else if let Some(b) = line.strip_prefix("branch ") {
            branch = Some(b.trim_start_matches("refs/heads/").to_string());
        }
    }
    flush(&mut path, &mut branch);
    res
}

fn discover(o: &Opts) -> (Vec<Cand>, Vec<PathBuf>) {
    let mut by: BTreeMap<PathBuf, Cand> = BTreeMap::new();
    let mut repos: HashSet<PathBuf> = HashSet::new();
    let mut add = |c: Cand, repos: &mut HashSet<PathBuf>| {
        if let Some(r) = &c.repo {
            repos.insert(r.clone());
        }
        let e = by.entry(c.path.clone()).or_insert_with(|| Cand { path: c.path.clone(), ..Default::default() });
        e.repo = e.repo.take().or(c.repo);
        e.branch = e.branch.take().or(c.branch);
        e.last = match (e.last, c.last) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
    };
    let local = local_repos(o);
    if o.worktree_sources {
        // Claude: its worktree index (macOS app) and `.claude/worktrees` inside each repo.
        let idx = o.home.join("Library/Application Support/Claude/git-worktrees.json");
        if let Some(v) = std::fs::read(&idx).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
            if let Some(map) = v.get("worktrees").and_then(|w| w.as_object()) {
                for (_, w) in map {
                    let Some(path) = w.get("path").and_then(|p| p.as_str()) else { continue };
                    let last =
                        w.get("createdAt").and_then(|c| c.as_f64()).and_then(|ms| chrono::DateTime::from_timestamp_millis(ms as i64));
                    add(
                        Cand {
                            path: path.into(),
                            repo: w.get("baseRepo").and_then(|b| b.as_str()).map(PathBuf::from),
                            branch: w.get("branch").and_then(|b| b.as_str()).map(String::from),
                            last,
                        },
                        &mut repos,
                    );
                }
            }
        }
        // Codex: ~/.codex/worktrees/<id>/<repo>
        if let Ok(rd) = std::fs::read_dir(o.home.join(".codex/worktrees")) {
            for id in rd.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')) {
                let Ok(inner) = std::fs::read_dir(id.path()) else { continue };
                for n in inner.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')) {
                    let p = n.path();
                    add(Cand { repo: owning_repo(&p), path: p, ..Default::default() }, &mut repos);
                }
            }
        }
        // Conductor's database (read only).
        let db = o.home.join("Library/Application Support/com.conductor.app/conductor.db");
        if db.exists() {
            if let Ok(conn) = rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) {
                if let Ok(mut st) = conn.prepare("SELECT w.directory_name, w.branch, w.updated_at, w.workspace_path, r.name, r.root_path FROM workspaces w LEFT JOIN repos r ON r.id = w.repository_id") {
                    let rows = st.query_map([], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?)));
                    if let Ok(rows) = rows {
                        for (dir, branch, upd, wp, rname, root) in rows.flatten() {
                            let Some(dir) = dir else { continue };
                            let path = wp.filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| o.home.join("conductor/workspaces").join(rname.unwrap_or_default()).join(dir));
                            let last = upd.as_deref().and_then(|s| parse_iso(s).or_else(|| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok().map(|n| n.and_utc())));
                            add(Cand { path, repo: root.filter(|s| !s.is_empty()).map(PathBuf::from), branch, last }, &mut repos);
                        }
                    }
                }
            }
        }
    }
    for r in &local {
        let dir = r.join(".claude/worktrees");
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')) {
                add(Cand { path: e.path(), repo: Some(r.clone()), ..Default::default() }, &mut repos);
            }
        }
        repos.insert(r.clone());
    }
    let repo_list: Vec<PathBuf> = repos.iter().filter(|r| is_main_checkout(r)).cloned().collect();
    for c in crate::base::parallel::par_map(&repo_list, GIT_THREADS, |r| git_worktrees(r)).into_iter().flatten() {
        add(c, &mut repos);
    }
    let cands = by.into_values().filter(|c| !is_main_checkout(&c.path)).collect();
    let mut rl = repo_list;
    rl.sort();
    (cands, rl)
}

// ---- Measuring ----------------------------------------------------------------------------------------------

/// Git runs as a separate process for each question, so a few more threads than cores keeps them busy.
const GIT_THREADS: usize = 16;

/// Git-ignored, well-known build and dependency folders under `root` (safe to regenerate).
/// For main checkouts: only finds them (a checkout can hold every worktree in `.claude`), then measures each.
pub fn artifacts_in(root: &Path, skip_dot_claude: bool) -> Vec<Artifact> {
    let mut found: Vec<PathBuf> = vec![];
    let it = walkdir::WalkDir::new(root).max_depth(4).follow_links(false).into_iter().filter_entry(|e| {
        let n = e.file_name().to_string_lossy();
        !(n == ".git" || (skip_dot_claude && n == ".claude" && e.depth() == 1))
    });
    let mut walker = it;
    while let Some(Ok(e)) = walker.next() {
        if e.depth() == 0 || !e.file_type().is_dir() {
            continue;
        }
        if ARTIFACT_NAMES.contains(&e.file_name().to_string_lossy().as_ref()) {
            found.push(e.path().to_path_buf());
            walker.skip_current_dir();
        }
    }
    let keep = ignored_only(root, found);
    let sizes = du_many(&keep);
    sorted(keep.into_iter().zip(sizes).collect())
}

/// A workspace's whole size and its build folders, in one walk of the tree.
fn measure_workspace(root: &Path) -> (u64, Vec<Artifact>) {
    let (total, found) = measure_tree(root, Some(&Find { names: &ARTIFACT_NAMES, max_depth: 4 }));
    let keep: HashSet<PathBuf> = ignored_only(root, found.iter().map(|(p, _)| p.clone()).collect()).into_iter().collect();
    (total, sorted(found.into_iter().filter(|(p, _)| keep.contains(p)).collect()))
}

/// Only the folders git ignores: a built-looking folder that is checked in is source, not a build.
fn ignored_only(root: &Path, found: Vec<PathBuf>) -> Vec<PathBuf> {
    if found.is_empty() {
        return vec![];
    }
    let rel: Vec<String> = found.iter().filter_map(|p| p.strip_prefix(root).ok().map(|r| r.to_string_lossy().into_owned())).collect();
    let mut args: Vec<&str> = vec!["check-ignore", "--"];
    args.extend(rel.iter().map(|s| s.as_str()));
    let (_, out) = git(root, &args);
    let ignored: HashSet<&str> = out.lines().map(|l| l.trim_end_matches('/')).collect();
    found.iter().zip(&rel).filter(|(_, r)| ignored.contains(r.as_str())).map(|(p, _)| p.clone()).collect()
}

fn sorted(v: Vec<(PathBuf, u64)>) -> Vec<Artifact> {
    let mut v: Vec<Artifact> =
        v.into_iter().filter(|(_, b)| *b > 0).map(|(p, b)| Artifact { path: p.to_string_lossy().into_owned(), bytes: b }).collect();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    v
}

/// The default branch of a repository and the commit it points at, asked once per repository rather than per worktree.
#[derive(Debug, Clone, Default)]
struct Base {
    name: String,
    tip: String,
}

fn repo_base(repo: &Path) -> Base {
    let mut name = git(repo, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]).1.trim().to_string();
    if name.is_empty() {
        name = ["origin/main", "origin/master", "main", "master"]
            .iter()
            .find(|b| git(repo, &["rev-parse", "--verify", "-q", b]).0 == 0)
            .map(|s| s.to_string())
            .unwrap_or_default();
    }
    let tip = if name.is_empty() { String::new() } else { git(repo, &["rev-parse", &name]).1.trim().to_string() };
    Base { name, tip }
}

/// What `git status` says: the expensive question, since it looks at every file. Kept between scans while nothing in the
/// worktree or its git folder changes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Status {
    dirty: usize,
    head: String,
}

fn git_status(path: &Path) -> Option<Status> {
    // `--branch` adds the HEAD commit as a `# branch.oid` header; every other line is one change.
    // `--no-optional-locks`: a scan never writes the index, so reading a worktree does not count as changing it.
    let (code, status) = git(path, &["--no-optional-locks", "status", "--porcelain=v2", "--branch"]);
    if code != 0 {
        return None;
    }
    let head = status.lines().find_map(|l| l.strip_prefix("# branch.oid ")).unwrap_or_default().trim().to_string();
    Some(Status { dirty: status.lines().filter(|l| !l.starts_with("# ")).count(), head })
}

/// The folders `git status` reads: the worktree and its own folder inside the repository's `.git`.
fn status_deps(path: &Path) -> Vec<Dep> {
    let mut d = vec![Dep::on(path)];
    if let Some(g) = std::fs::read_to_string(path.join(".git"))
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("gitdir:").map(|g| path.join(g.trim()))))
    {
        d.push(Dep::on(&g));
    }
    d
}

/// A commit is never edited, so its date and subject are kept for as long as it is someone's HEAD.
fn git_log(path: &Path) -> (Option<String>, String) {
    let log = git(path, &["log", "-1", "--format=%ct%x00%s"]).1;
    let (ct, subject) = log.trim_end_matches('\n').split_once('\0').unwrap_or(("", ""));
    let last = ct.trim().parse::<i64>().ok().and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|d| d.to_rfc3339());
    (last, subject.trim().to_string())
}

/// Uncommitted changes, unpushed commits, last commit and whether the branch landed. Only the unpushed count is always
/// asked again (it follows the remote branches); the rest is reused when its inputs did not change.
fn git_info(path: &Path, base: &Base, memo: &Memo) -> Option<GitInfo> {
    let st = memo.get(&format!("st:{}", path.display()), || status_deps(path), || git_status(path))?;
    let mut g = GitInfo { dirty: st.dirty, ..Default::default() };
    g.unpushed = git(path, &["rev-list", "--count", "HEAD", "--not", "--remotes"]).1.trim().parse::<usize>().unwrap_or(0);
    let (last, subject) =
        if st.head.is_empty() { git_log(path) } else { memo.get(&format!("log:{}", st.head), Vec::new, || git_log(path)) };
    g.last_commit = last;
    g.subject = subject;
    if !base.name.is_empty() {
        g.default_branch = base.name.replace("origin/", "");
        // Merged = the branch had its own commits and they are all in the default branch now. Fixed for a pair of commits.
        g.merged = !st.head.is_empty()
            && st.head != base.tip
            && memo.get(&format!("mg:{}:{}", st.head, base.tip), Vec::new, || {
                git(path, &["merge-base", "--is-ancestor", "HEAD", &base.name]).0 == 0
            });
    }
    Some(g)
}

/// A squash merge leaves the branch's commits "unpushed" once the remote branch is gone: only newer ones are real.
fn squash_fix(g: &mut GitInfo, path: &Path, pr: &Option<Pr>) {
    if let Some(Pr { state, merged_at: Some(at), .. }) = pr {
        if state == "MERGED" && g.unpushed > 0 {
            let since = format!("--since={at}");
            let after = git(path, &["rev-list", "--count", "HEAD", "--not", "--remotes", &since]).1.trim().parse::<usize>().unwrap_or(0);
            if after == 0 {
                g.unpushed = 0;
            }
        }
    }
}

fn gh_prs(repo: &Path) -> std::collections::HashMap<String, Pr> {
    let mut out = std::collections::HashMap::new();
    let (code, s) = run_out_timeout(
        "gh",
        &["pr", "list", "--state", "all", "--limit", "300", "--json", "headRefName,number,state,mergedAt"],
        Some(repo),
        25,
    );
    if code != 0 {
        return out;
    }
    let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(&s) else { return out };
    for p in v {
        let (Some(b), Some(n), Some(st)) = (p["headRefName"].as_str(), p["number"].as_u64(), p["state"].as_str()) else { continue };
        if out.get(b).is_some_and(|o: &Pr| o.number > n) {
            continue;
        }
        out.insert(
            b.to_string(),
            Pr { number: n, state: st.to_string(), merged_at: p["mergedAt"].as_str().filter(|s| !s.is_empty()).map(String::from) },
        );
    }
    out
}

fn running_dirs(o: &Opts) -> Vec<PathBuf> {
    if !o.check_agents {
        return vec![];
    }
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cwd(UpdateKind::Always));
    let agents = ["claude", "codex", "opencode", "cursor-agent", "goose", "aider", "gemini", "pi", "node"];
    sys.processes()
        .values()
        .filter(|p| agents.iter().any(|a| p.name().to_string_lossy().to_lowercase() == *a))
        .filter_map(|p| p.cwd().map(|c| c.to_path_buf()))
        .collect()
}

fn classify(e: &mut Entry, stale_days: i64, now: chrono::DateTime<chrono::Utc>) {
    e.verdict = Verdict::Active;
    e.safety = Safety::Safe;
    match e.kind.as_str() {
        "cache" | "session" => {
            e.verdict = Verdict::Deprecated;
            return;
        }
        "repo" => return,
        _ => {}
    }
    let Some(g) = e.git.clone() else {
        e.verdict = Verdict::Deprecated;
        e.safety = Safety::Caution;
        e.proofs.push(Proof { ok: false, text: "Its link to the repository is broken, so git no longer tracks this folder".into() });
        return;
    };
    let pr_state = e.pr.as_ref().map(|p| p.state.as_str());
    let landed = g.merged || (pr_state == Some("MERGED") && g.unpushed == 0);
    let mut why = false;
    if g.dirty == 0 && (pr_state == Some("MERGED") || pr_state == Some("CLOSED") || g.merged) {
        why = true;
    }
    if let Some(last) = e.last_activity.as_deref().and_then(parse_iso) {
        if pr_state != Some("OPEN") && (now - last).num_days() >= stale_days {
            why = true;
        }
    }
    e.verdict = if why { Verdict::Deprecated } else { Verdict::Active };
    if g.dirty > 0 {
        e.safety = Safety::Danger;
    } else if !landed && g.unpushed > 0 {
        e.safety = Safety::Caution;
    }
}

/// The facts behind a verdict, so a row never asks you to take its word for it.
fn proofs(e: &Entry, now: chrono::DateTime<chrono::Utc>) -> Vec<Proof> {
    let mut out = vec![];
    let g = e.git.as_ref();
    match (&e.pr, g) {
        (Some(pr), _) if pr.state == "MERGED" => out.push(Proof { ok: true, text: format!("PR #{} merged", pr.number) }),
        (Some(pr), _) if pr.state == "CLOSED" => out.push(Proof { ok: true, text: format!("PR #{} closed without merging", pr.number) }),
        (_, Some(g)) if g.merged => out.push(Proof { ok: true, text: format!("Branch is merged into {}", g.default_branch) }),
        (Some(pr), _) => out.push(Proof { ok: false, text: format!("PR #{} is still open", pr.number) }),
        _ => {}
    }
    if let Some(g) = g {
        out.push(Proof {
            ok: g.dirty == 0,
            text: if g.dirty == 0 {
                "Working tree is clean".into()
            } else {
                format!("{} uncommitted change{}", g.dirty, if g.dirty == 1 { "" } else { "s" })
            },
        });
        out.push(Proof {
            ok: g.unpushed == 0,
            text: if g.unpushed == 0 {
                "Every commit is on a remote".into()
            } else {
                format!("{} commit{} exist only in this folder", g.unpushed, if g.unpushed == 1 { "" } else { "s" })
            },
        });
    }
    out.push(Proof {
        ok: !e.agent_running,
        text: if e.agent_running { "An agent is running here".into() } else { "No agent is running here".into() },
    });
    if let Some(last) = e.last_activity.as_deref().and_then(parse_iso) {
        let d = (now - last).num_days();
        out.push(Proof {
            ok: true,
            text: if d <= 0 { "Last opened today".into() } else { format!("Not opened for {d} day{}", if d == 1 { "" } else { "s" }) },
        });
    }
    out
}

// ---- Caches and leftovers ------------------------------------------------------------------------------------

/// (name, path relative to home, note). Per-OS lists; paths that do not exist are skipped.
pub fn cache_targets() -> Vec<(&'static str, &'static str, &'static str)> {
    let mut v: Vec<(&str, &str, &str)> = vec![
        ("Claude edit-rewind history", ".claude/file-history", "File snapshots used to rewind edits"),
        ("Claude shell snapshots", ".claude/shell-snapshots", "Recreated on next session"),
        ("Claude telemetry queue", ".claude/telemetry", "Unsent usage events"),
        ("npm cache", ".npm/_cacache", "Re-downloaded when needed"),
        ("Cargo registry cache", ".cargo/registry/cache", "Crates re-downloaded when needed"),
    ];
    if cfg!(target_os = "macos") {
        v.extend([
            ("Claude desktop cache", "Library/Application Support/Claude/Cache", "Chromium cache, rebuilt automatically"),
            ("Claude desktop code cache", "Library/Application Support/Claude/Code Cache", "Chromium cache, rebuilt automatically"),
            ("Conductor logs", "Library/Application Support/com.conductor.app/logs", "App logs"),
            ("Xcode DerivedData", "Library/Developer/Xcode/DerivedData", "Build products, rebuilt on demand"),
            ("Xcode device support", "Library/Developer/Xcode/iOS DeviceSupport", "Symbols re-downloaded on device connect"),
            ("pnpm store", "Library/pnpm/store", "Re-downloaded when needed"),
            ("Yarn cache", "Library/Caches/Yarn", "Re-downloaded when needed"),
            ("Homebrew downloads", "Library/Caches/Homebrew", "Old bottles and downloads"),
            ("pip cache", "Library/Caches/pip", "Re-downloaded when needed"),
            ("User logs", "Library/Logs", "App and crash logs"),
        ]);
    } else if cfg!(target_os = "windows") {
        v.extend([
            ("Temporary files", "AppData/Local/Temp", "Apps recreate what they need. Files in use are skipped"),
            ("pnpm store", "AppData/Local/pnpm/store", "Re-downloaded when needed"),
            ("Yarn cache", "AppData/Local/Yarn/Cache", "Re-downloaded when needed"),
            ("pip cache", "AppData/Local/pip/Cache", "Re-downloaded when needed"),
            ("npm cache (logs)", "AppData/Local/npm-cache", "Re-downloaded when needed"),
        ]);
    } else {
        v.extend([
            ("User cache", ".cache", "Tool and app caches, rebuilt on demand"),
            ("pnpm store", ".local/share/pnpm/store", "Re-downloaded when needed"),
            ("Trash-safe thumbnails", ".cache/thumbnails", "Regenerated when a folder is opened"),
        ]);
    }
    v
}

fn cache_entries(o: &Opts, memo: &Memo) -> Vec<Entry> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let items: Vec<(String, PathBuf, String)> = cache_targets()
        .into_iter()
        .map(|(n, rel, note)| (n.to_string(), o.home.join(rel), note.to_string()))
        .filter(|(_, p, _)| p.is_dir())
        .filter(|(_, p, _)| seen.insert(p.clone()))
        .collect();
    // `~/.cache` already contains its children; do not list them twice.
    let parents: Vec<PathBuf> = items.iter().map(|(_, p, _)| p.clone()).collect();
    let items: Vec<_> = items.into_iter().filter(|(_, p, _)| !parents.iter().any(|q| q != p && p.starts_with(q))).collect();
    let paths: Vec<PathBuf> = items.iter().map(|(_, p, _)| p.clone()).collect();
    let sizes =
        crate::base::parallel::par_map(&paths, DU_THREADS, |p| memo.get(&format!("ca:{}", p.display()), || vec![Dep::on(p)], || du(p)));
    items
        .into_iter()
        .zip(sizes)
        .filter(|(_, b)| *b > 0)
        .map(|((name, path, note), bytes)| Entry {
            id: format!("ca:{}", path.display()),
            kind: "cache".into(),
            name,
            path: path.to_string_lossy().into_owned(),
            repo: None,
            branch: None,
            note,
            bytes,
            artifact_bytes: 0,
            artifacts: vec![],
            last_activity: None,
            git: None,
            pr: None,
            proofs: vec![],
            agent_running: false,
            verdict: Verdict::Deprecated,
            safety: Safety::Safe,
        })
        .collect()
}

/// The folder an agent session ran in, read from the first lines of its log.
fn session_cwd(dir: &Path) -> Option<String> {
    use std::io::Read;
    static RX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#""cwd":"([^"]+)""#).unwrap());
    let rx = &*RX;
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jsonl")).collect();
    files.sort();
    for f in files.into_iter().take(5) {
        let Ok(h) = std::fs::File::open(&f) else { continue };
        let mut buf = vec![];
        let _ = h.take(256 * 1024).read_to_end(&mut buf);
        if let Some(c) = rx.captures(&String::from_utf8_lossy(&buf)) {
            return Some(c[1].replace("\\/", "/").replace("\\\\", "\\"));
        }
    }
    None
}

fn orphan_sessions(o: &Opts, memo: &Memo) -> Vec<Entry> {
    let root = o.home.join(".claude/projects");
    let Ok(rd) = std::fs::read_dir(&root) else { return vec![] };
    let dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|d| d.is_dir()).collect();
    crate::base::parallel::par_map(&dirs, DU_THREADS, |d| orphan(d, memo)).into_iter().flatten().collect()
}

fn orphan(dir: &Path, memo: &Memo) -> Option<Entry> {
    {
        let dir = dir.to_path_buf();
        let key = dir.display();
        let cwd = memo.get(&format!("ss:{key}"), || vec![Dep::on(&dir)], || session_cwd(&dir))?;
        // Whether the project still exists is not something the session folder knows: always asked.
        if Path::new(&cwd).exists() {
            return None;
        }
        let (newest, bytes) = memo.get(
            &format!("ssz:{key}"),
            || vec![Dep::on(&dir)],
            || {
                let newest = std::fs::read_dir(&dir).ok().and_then(|r| r.flatten().filter_map(|x| mtime(&x.path())).max());
                (newest.map(|d| d.to_rfc3339()), du(&dir))
            },
        );
        let short: Vec<&str> = cwd.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
        let name = short[short.len().saturating_sub(2)..].join("/");
        Some(Entry {
            id: format!("ss:{}", dir.display()),
            kind: "session".into(),
            name,
            path: dir.to_string_lossy().into_owned(),
            repo: None,
            branch: None,
            note: "Chat history for a folder that no longer exists".into(),
            bytes,
            artifact_bytes: 0,
            artifacts: vec![],
            last_activity: newest,
            git: None,
            pr: None,
            proofs: vec![],
            agent_running: false,
            verdict: Verdict::Deprecated,
            safety: Safety::Safe,
        })
    }
}

// ---- The catalog ---------------------------------------------------------------------------------------------

/// A thread's answer, or nothing if it panicked.
fn joined<T: Default>(h: std::thread::ScopedJoinHandle<'_, T>) -> T {
    h.join().unwrap_or_default()
}

pub fn scan(o: &Opts) -> Scan {
    let now = chrono::Utc::now();
    let mut warnings = vec![];
    let git_ok = have_git();
    if !git_ok {
        warnings.push("git was not found, so build folders and workspaces could not be checked.".into());
    }
    // Where the record of file changes stands before anything is read, and what the last scan measured that is still good.
    let mark = if o.incremental { super::memo::mark(&o.home) } else { None };
    let last = if mark.is_some() { Memo::load(&o.home) } else { Memo::default() };
    let memo = &last;
    let (cands, repos) = if git_ok { discover(o) } else { (vec![], vec![]) };
    // Worktrees whose folder is gone are not listed.
    let cands: Vec<Cand> = cands.into_iter().filter(|c| c.path.exists()).collect();
    let idx: Vec<usize> = (0..cands.len()).collect();
    let owners: Vec<Option<PathBuf>> = cands.iter().map(|c| c.repo.clone().or_else(|| owning_repo(&c.path))).collect();

    // Everything below is independent, so it all runs at once: GitHub answers over the network while git and the
    // disk walks run locally. The walks share one thread pool; git questions get their own threads.
    let (prs, running, git_infos, sizes, repo_entries, caches, orphans) = std::thread::scope(|s| {
        let prs = s.spawn(|| {
            if !(o.use_gh && run_out("gh", &["--version"], None).0 == 0) {
                return Default::default();
            }
            let rs: Vec<PathBuf> = owners.iter().flatten().cloned().collect::<HashSet<_>>().into_iter().collect();
            crate::base::parallel::par_map(&rs, rs.len().max(1), |r| (r.clone(), gh_prs(r)))
                .into_iter()
                .collect::<std::collections::HashMap<PathBuf, std::collections::HashMap<String, Pr>>>()
        });
        let running = s.spawn(|| running_dirs(o));
        let sizes = s.spawn(|| {
            crate::base::parallel::par_map(&cands, DU_THREADS, |c| {
                memo.get(&format!("sz:{}", c.path.display()), || vec![Dep::on(&c.path)], || measure_workspace(&c.path))
            })
        });
        let repo_entries = s.spawn(|| {
            let found = crate::base::parallel::par_map(&repos, DU_THREADS, |r| {
                memo.get(&format!("repo:{}", r.display()), || vec![Dep::except(r, &[".claude", ".git"])], || artifacts_in(r, true))
            });
            repos.iter().cloned().zip(found).filter(|(_, a)| !a.is_empty()).collect::<Vec<_>>()
        });
        let caches = s.spawn(|| cache_entries(o, memo));
        let orphans = s.spawn(|| orphan_sessions(o, memo));
        // Git, here: the default branch once per repository, then each worktree.
        let keys: Vec<PathBuf> = cands.iter().zip(&owners).map(|(c, r)| r.clone().unwrap_or_else(|| c.path.clone())).collect();
        let uniq: Vec<PathBuf> = keys.iter().cloned().collect::<HashSet<_>>().into_iter().collect();
        let bases: std::collections::HashMap<PathBuf, Base> =
            uniq.iter().cloned().zip(crate::base::parallel::par_map(&uniq, GIT_THREADS, |r| repo_base(r))).collect();
        let git_infos = crate::base::parallel::par_map(&idx, GIT_THREADS, |&i| git_info(&cands[i].path, &bases[&keys[i]], memo));
        (joined(prs), joined(running), git_infos, joined(sizes), joined(repo_entries), joined(caches), joined(orphans))
    });

    // Workspaces.
    let prs_of: Vec<Option<Pr>> = cands
        .iter()
        .zip(&owners)
        .map(|(c, repo)| c.branch.as_ref().and_then(|b| repo.as_ref().and_then(|r| prs.get(r)).and_then(|m| m.get(b))).cloned())
        .collect();
    let git_infos: Vec<Option<GitInfo>> = crate::base::parallel::par_map(&idx, GIT_THREADS, |&i| {
        git_infos[i].clone().map(|mut g| {
            squash_fix(&mut g, &cands[i].path, &prs_of[i]);
            g
        })
    });
    let ws: Vec<Entry> = cands
        .iter()
        .zip(owners)
        .zip(prs_of)
        .zip(git_infos)
        .zip(sizes)
        .filter_map(|((((c, repo), pr), g), (bytes, arts))| {
            let last =
                [c.last, g.as_ref().and_then(|g| g.last_commit.as_deref().and_then(parse_iso)), mtime(&c.path)].into_iter().flatten().max();
            let mut e = Entry {
                id: format!("ws:{}", c.path.display()),
                kind: "workspace".into(),
                name: c.path.file_name()?.to_string_lossy().into_owned(),
                path: c.path.to_string_lossy().into_owned(),
                repo: repo.as_ref().map(|r| r.to_string_lossy().into_owned()),
                branch: c.branch.clone(),
                note: g.as_ref().map(|g| g.subject.clone()).unwrap_or_default(),
                bytes,
                artifact_bytes: arts.iter().map(|a| a.bytes).sum(),
                artifacts: arts,
                last_activity: last.map(|d| d.to_rfc3339()),
                git: g,
                pr,
                proofs: vec![],
                agent_running: running.iter().any(|r| r.starts_with(&c.path)),
                verdict: Verdict::Active,
                safety: Safety::Safe,
            };
            classify(&mut e, o.stale_days, now);
            e.proofs = proofs(&e, now);
            Some(e)
        })
        .collect();

    // Main checkouts: only their rebuildable folders matter.
    let repo_entries: Vec<Entry> = repo_entries
        .into_iter()
        .filter_map(|(r, arts)| {
            let ab: u64 = arts.iter().map(|a| a.bytes).sum();
            Some(Entry {
                id: format!("repo:{}", r.display()),
                kind: "repo".into(),
                name: r.file_name()?.to_string_lossy().into_owned(),
                path: r.to_string_lossy().into_owned(),
                repo: Some(r.to_string_lossy().into_owned()),
                branch: None,
                note: "Main checkout".into(),
                bytes: ab,
                artifact_bytes: ab,
                artifacts: arts,
                last_activity: mtime(&r).map(|d| d.to_rfc3339()),
                git: None,
                pr: None,
                proofs: vec![],
                agent_running: running.iter().any(|d| d.starts_with(&r)),
                verdict: Verdict::Active,
                safety: Safety::Safe,
            })
        })
        .collect();

    let clearable = |e: &Entry| o.clearable(Path::new(&e.path));
    let kept = |e: &Entry| !o.keep.is_empty() && o.kept(Path::new(&e.path));
    let removing = |e: &Entry| e.kind == "workspace" && e.verdict == Verdict::Deprecated && e.safety != Safety::Danger && !kept(e);
    let mut holders: Vec<Entry> = ws
        .iter()
        .chain(repo_entries.iter())
        .filter(|e| clearable(e) && !removing(e) && e.verdict != Verdict::Dangling && !e.artifacts.is_empty())
        .cloned()
        .collect();
    // Build folders cost only the folders, not the whole workspace.
    for h in &mut holders {
        h.bytes = h.artifact_bytes;
    }
    let merged: Vec<Entry> = ws.iter().filter(|e| clearable(e) && removing(e) && e.safety == Safety::Safe).cloned().collect();
    let uncommitted: Vec<Entry> =
        ws.iter().filter(|e| clearable(e) && e.verdict == Verdict::Deprecated && e.safety == Safety::Danger && !kept(e)).cloned().collect();
    let unpushed: Vec<Entry> = ws
        .iter()
        .filter(|e| clearable(e) && e.verdict == Verdict::Deprecated && e.safety == Safety::Caution && !kept(e))
        .cloned()
        .collect();
    let caches: Vec<Entry> = caches.into_iter().filter(|e| clearable(e)).collect();
    let orphans: Vec<Entry> = orphans.into_iter().filter(|e| clearable(e)).collect();

    let sum = |l: &[Entry]| l.iter().map(|e| e.bytes).sum::<u64>();
    let newest = |l: &[Entry]| l.iter().filter_map(|e| e.last_activity.clone()).max();
    let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    let names = |l: &[Entry], n: usize| {
        let mut s = l.to_vec();
        s.sort_by(|a, b| b.bytes.cmp(&a.bytes));
        s.iter().take(n).map(|e| e.name.clone()).collect::<Vec<_>>().join(", ")
    };
    let mut items: Vec<Item> = vec![];
    let mut push = |id: &str, tier: Tier, title: String, subtitle: String, regret: &str, entries: Vec<Entry>| {
        let bytes = sum(&entries);
        items.push(Item {
            id: id.into(),
            tier,
            title,
            subtitle,
            regret: regret.into(),
            bytes,
            last_used: newest(&entries),
            preselected: tier.is_safe(),
            entries,
        });
    };
    if sum(&holders) > 0 {
        let n = holders.len();
        push(
            "build_folders",
            Tier::Rebuildable,
            format!("Build folders · {}", plural(n, "project")),
            "target, node_modules, .next, dist in your workspaces".into(),
            "Rebuilds in a few minutes",
            holders,
        );
    }
    if sum(&caches) > 0 {
        let n = caches.len();
        let sub = caches.iter().take(3).map(|e| e.name.clone()).collect::<Vec<_>>().join(", ");
        push("caches", Tier::Rebuildable, format!("Tool caches · {n}"), sub, "Downloads again when needed", caches);
    }
    if !merged.is_empty() {
        let n = merged.len();
        let sub = names(&merged, 2) + &if n > 2 { format!(" and {} more", n - 2) } else { String::new() };
        push(
            "merged",
            Tier::OnRemote,
            format!("{}, pull request merged or closed", plural(n, "workspace")),
            sub,
            "Recreate it from GitHub in a minute",
            merged,
        );
    }
    if !uncommitted.is_empty() {
        let n = uncommitted.len();
        let sub = names(&uncommitted, 2);
        push(
            "uncommitted",
            Tier::OnlyHere,
            format!("{} with uncommitted changes", plural(n, "workspace")),
            sub,
            "Lost, unless we save a snapshot first",
            uncommitted,
        );
    }
    if !unpushed.is_empty() {
        let n = unpushed.len();
        let sub = names(&unpushed, 2);
        push(
            "unpushed",
            Tier::OnlyHere,
            format!("{} with commits that exist only here", plural(n, "workspace")),
            sub,
            "Lost, unless we save a snapshot first",
            unpushed,
        );
    }
    if sum(&orphans) > 0 {
        let n = orphans.len();
        push(
            "leftovers",
            Tier::OnlyHere,
            format!("Leftover chat history · {n}"),
            "Left behind by agents in projects that no longer exist".into(),
            "Lost for good",
            orphans,
        );
    }

    // Sorted by what losing it would cost, then by size.
    items.sort_by(|a, b| a.tier.rank().cmp(&b.tier.rank()).then(b.bytes.cmp(&a.bytes)));
    let safe_bytes = items.iter().filter(|i| i.tier.is_safe()).map(|i| i.bytes).sum();
    let total_bytes = items.iter().map(|i| i.bytes).sum();
    if let Some(m) = mark {
        last.save(m);
    }
    Scan { items, safe_bytes, total_bytes, scanned_at: now_iso(), roots: o.roots.iter().map(|r| tilde(r, &o.home)).collect(), warnings }
}

// ---- Tests -----------------------------------------------------------------------------------------------------

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A fake home with a git repo holding a git-ignored node_modules, a cache folder and an orphaned session folder.
    pub fn fixture(t: &Path) -> PathBuf {
        let home = t.join("home");
        let repo = home.join("Developer/app");
        std::fs::create_dir_all(repo.join("node_modules/pkg")).unwrap();
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join(".gitignore"), "node_modules\ntarget\n").unwrap();
        std::fs::write(repo.join("src/main.rs"), "fn main(){}").unwrap();
        std::fs::write(repo.join("node_modules/pkg/index.js"), vec![b'x'; 200_000]).unwrap();
        let g = |a: &[&str]| {
            assert_eq!(run("git", a, Some(&repo)).0, 0, "git {a:?}");
        };
        g(&["init", "-q"]);
        g(&["add", "."]);
        g(&["-c", "user.email=a@b", "-c", "user.name=t", "commit", "-qm", "init"]);
        std::fs::create_dir_all(home.join(".npm/_cacache/x")).unwrap();
        std::fs::write(home.join(".npm/_cacache/x/blob"), vec![b'y'; 100_000]).unwrap();
        let sess = home.join(".claude/projects/-gone");
        std::fs::create_dir_all(&sess).unwrap();
        std::fs::write(sess.join("a.jsonl"), format!("{{\"cwd\":\"{}/missing/project\"}}\n", home.display())).unwrap();
        home
    }

    #[test]
    fn catalog_groups_by_tier_and_only_lists_gitignored_artifacts() {
        if !have_git() {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let home = fixture(t.path());
        // A built-looking folder that is NOT ignored must never be offered.
        std::fs::create_dir_all(home.join("Developer/app/dist")).unwrap();
        std::fs::write(home.join("Developer/app/dist/out.js"), "x").unwrap();
        let s = scan(&Opts::sandbox(&home));
        let build = s.items.iter().find(|i| i.id == "build_folders").expect("build item");
        assert_eq!(build.tier, Tier::Rebuildable);
        let arts: Vec<_> = build.entries.iter().flat_map(|e| e.artifacts.iter().map(|a| a.path.clone())).collect();
        assert_eq!(arts.len(), 1, "{arts:?}");
        assert!(arts[0].ends_with("node_modules"));
        assert!(s.items.iter().any(|i| i.id == "caches"));
        let left = s.items.iter().find(|i| i.id == "leftovers").expect("orphaned chat history");
        assert_eq!(left.tier, Tier::OnlyHere);
        assert!(!left.preselected);
        // Sorted: rebuildable first, only-here last.
        let ranks: Vec<u8> = s.items.iter().map(|i| i.tier.rank()).collect();
        assert!(ranks.windows(2).all(|w| w[0] <= w[1]), "{ranks:?}");
        assert!(s.safe_bytes > 0 && s.total_bytes >= s.safe_bytes);
    }

    /// A rescan reuses what did not change, and still sees work added to a worktree after the last scan.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_rescan_reuses_unchanged_folders_and_sees_new_work() {
        if !have_git() {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let _data = crate::base::paths::own_data_dir(t.path().join("data"));
        let home = std::fs::canonicalize(fixture(t.path())).unwrap();
        let repo = home.join("Developer/app");
        let wt = home.join("Developer/app-wt");
        assert_eq!(run("git", &["worktree", "add", "-q", "-b", "wt", &wt.to_string_lossy()], Some(&repo)).0, 0);
        let mut o = Opts::sandbox(&home);
        o.incremental = true;
        // Listed only when it counts as stale; a new worktree otherwise stays out of every group.
        o.stale_days = 0;
        if super::super::memo::mark(&home).is_none() {
            return;
        }
        let dirty = |s: &Scan| {
            s.items.iter().flat_map(|i| &i.entries).find(|e| e.path == wt.to_string_lossy()).and_then(|e| e.git.as_ref()).map(|g| g.dirty)
        };
        assert_eq!(dirty(&scan(&o)), Some(0));
        std::fs::write(wt.join("new.txt"), "unsaved").unwrap();
        // The system writes its record of changes a moment later.
        for _ in 0..50 {
            if dirty(&scan(&o)) == Some(1) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("the new file in the worktree was never noticed");
    }

    #[test]
    fn keep_list_hides_items() {
        if !have_git() {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let home = fixture(t.path());
        let mut o = Opts::sandbox(&home);
        o.keep = vec![home.join("Developer/app")];
        let s = scan(&o);
        assert!(s.items.iter().all(|i| i.id != "build_folders"), "kept folder must not be offered");
    }
}
