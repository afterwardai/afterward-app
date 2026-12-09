//! What was cleaned, and how to put it back. Port of CleanLog.swift and RestoreLog (Trust.swift).
use super::util::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanRecord {
    pub date: String,
    pub bytes: u64,
    pub items: usize,
    pub kind: String,
}

pub fn records() -> Vec<CleanRecord> {
    load("cleanups.json").unwrap_or_default()
}

/// Cleanups that freed nothing are not worth a square.
pub fn record(bytes: u64, items: usize, kind: &str) {
    if bytes == 0 {
        return;
    }
    let mut l = records();
    l.push(CleanRecord { date: now_iso(), bytes, items, kind: kind.into() });
    save("cleanups.json", &l);
}

#[derive(Debug, Clone, Serialize)]
pub struct Day {
    pub day: String,
    pub bytes: u64,
    pub runs: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub total_bytes: u64,
    pub runs: usize,
    pub active_days: usize,
    pub current_streak: usize,
    pub longest_streak: usize,
    pub first: Option<String>,
    pub best: Option<Day>,
    pub days: Vec<Day>,
}

pub fn summarize(recs: &[CleanRecord], today: chrono::NaiveDate) -> Summary {
    let mut days: BTreeMap<chrono::NaiveDate, Day> = BTreeMap::new();
    for r in recs {
        let Some(d) = parse_iso(&r.date).map(|d| d.with_timezone(&chrono::Local).date_naive()) else { continue };
        let x = days.entry(d).or_insert(Day { day: d.to_string(), bytes: 0, runs: 0 });
        x.bytes += r.bytes;
        x.runs += 1;
    }
    let (mut longest, mut run, mut prev) = (0, 0, None::<chrono::NaiveDate>);
    for d in days.keys() {
        run = if prev.is_some_and(|p| p.succ_opt() == Some(*d)) { run + 1 } else { 1 };
        longest = longest.max(run);
        prev = Some(*d);
    }
    // The streak is alive if the last cleanup was today or yesterday.
    let mut cur = 0;
    let mut cursor = today;
    if !days.contains_key(&cursor) {
        if let Some(y) = cursor.pred_opt() {
            cursor = y;
        }
    }
    while days.contains_key(&cursor) {
        cur += 1;
        match cursor.pred_opt() {
            Some(p) => cursor = p,
            None => break,
        }
    }
    let best = days.values().max_by_key(|d| d.bytes).cloned();
    Summary {
        total_bytes: recs.iter().map(|r| r.bytes).sum(),
        runs: recs.len(),
        active_days: days.len(),
        current_streak: cur,
        longest_streak: longest,
        first: recs.iter().filter_map(|r| parse_iso(&r.date)).min().map(|d| d.to_rfc3339()),
        best,
        days: days.into_values().collect(),
    }
}

// ---- Restore records ----------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreRecord {
    pub id: String,
    pub date: String,
    pub name: String,
    pub bytes: u64,
    /// Where it lived.
    pub path: String,
    /// Where the Trash put it, when known.
    pub trash: Option<String>,
    /// The main checkout, for a worktree that can be recreated from its branch.
    pub repo: Option<String>,
    pub branch: Option<String>,
    #[serde(default)]
    pub restored: bool,
    /// Identity of the trashed folder, so Put back never takes a different one that now has its Trash name.
    #[serde(default)]
    pub file: Option<(u64, u64)>,
}
impl RestoreRecord {
    pub fn can_restore(&self) -> bool {
        !self.restored && (self.trash.as_ref().is_some_and(|t| Path::new(t).exists()) || (self.repo.is_some() && self.branch.is_some()))
    }
}

pub fn restores() -> Vec<RestoreRecord> {
    load("restores.json").unwrap_or_default()
}
pub fn add_restore(r: RestoreRecord) {
    let mut l = restores();
    l.push(r);
    let n = l.len();
    if n > 300 {
        l.drain(0..n - 300);
    }
    save("restores.json", &l);
}
fn mark(id: &str) {
    let mut l = restores();
    if let Some(r) = l.iter_mut().find(|r| r.id == id) {
        r.restored = true;
    }
    save("restores.json", &l);
}

/// Which file or folder this is, however it is later renamed. A move on one disk keeps it.
pub fn file_id(path: &Path) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(path).ok().map(|m| (m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Where macOS put the folder `id` after `trash`. Matched by identity, never by name: with a name collision macOS renames
/// the new arrival, so the same name may be an older folder. None when it cannot be told for sure.
pub fn trash_location(path: &Path, home: &Path, id: Option<(u64, u64)>) -> Option<PathBuf> {
    let id = id?;
    if path.exists() {
        return None;
    }
    let trash = home.join(".Trash");
    let same = trash.join(path.file_name()?);
    if file_id(&same) == Some(id) {
        return Some(same);
    }
    // Listing the Trash needs a permission the app may not have; then there is simply no Put back for this one.
    std::fs::read_dir(trash).ok()?.flatten().map(|e| e.path()).find(|p| file_id(p) == Some(id))
}

/// Put one item back. Returns None on success, or what went wrong. Never recreates anything outside `home`.
pub fn restore(r: &RestoreRecord, home: &Path, keep: &[PathBuf]) -> Option<String> {
    let dest = Path::new(&r.path);
    if crate::safety::is_protected_in(dest, home, keep) {
        return Some(format!("{} was not inside your home folder, so it was not restored.", r.name));
    }
    // Whatever is at that Trash path now must still be the folder that was moved there.
    if let Some(t) = r.trash.as_deref().filter(|t| Path::new(t).exists() && r.file.is_none_or(|id| file_id(Path::new(t)) == Some(id))) {
        if dest.exists() {
            return Some(format!("{} already exists at its old path.", r.name));
        }
        if let Some(p) = dest.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Err(e) = std::fs::rename(t, dest) {
            return Some(e.to_string());
        }
        mark(&r.id);
        if let (Some(repo), Some(branch)) = (&r.repo, &r.branch) {
            if let Err(why) = relink(Path::new(repo), dest, branch) {
                return Some(format!("{} is back, but git does not list it as a worktree: {why}", r.name));
            }
        }
        return None;
    }
    let (Some(repo), Some(branch)) = (&r.repo, &r.branch) else {
        return Some("It is no longer in the Trash, and there is no branch to recreate it from.".into());
    };
    if dest.exists() {
        return Some(format!("{} already exists at its old path.", r.name));
    }
    let repo = Path::new(repo);
    let _ = git(repo, &["fetch", "origin", branch]);
    let mut res = run("git", &["worktree", "add", &r.path, branch], Some(repo));
    if res.0 != 0 {
        res = run("git", &["worktree", "add", "-B", branch, &r.path, &format!("origin/{branch}")], Some(repo));
    }
    if res.0 != 0 {
        return Some(if res.1.trim().is_empty() { "git could not recreate the worktree.".into() } else { res.1 });
    }
    mark(&r.id);
    None
}

/// A removed worktree is pruned from its repository, so the folder put back from the Trash points at nothing. Give it a
/// new link, borrowed from an empty worktree on the same branch. The files in the folder are not touched; only the index
/// is rebuilt, so what was staged before shows as not staged.
fn relink(repo: &Path, dest: &Path, branch: &str) -> Result<(), String> {
    if !dest.join(".git").is_file() || git(dest, &["rev-parse", "--git-dir"]).0 == 0 {
        return Ok(());
    }
    let name = dest.file_name().ok_or("it has no folder name")?;
    let spare = dest.with_file_name(format!(".{}.relink", name.to_string_lossy()));
    if spare.exists() {
        return Err(format!("{} is in the way", spare.display()));
    }
    let made = run("git", &["worktree", "add", "--force", "--no-checkout", &spare.to_string_lossy(), branch], Some(repo));
    if made.0 != 0 {
        return Err(made.1.trim().to_string());
    }
    std::fs::rename(spare.join(".git"), dest.join(".git")).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir(&spare);
    let fixed = run("git", &["worktree", "repair", &dest.to_string_lossy()], Some(repo));
    if fixed.0 != 0 {
        return Err(fixed.1.trim().to_string());
    }
    let _ = git(dest, &["reset", "-q"]);
    Ok(())
}

/// A grid of recent days for the contribution chart: oldest first, `weeks` columns of 7, Monday first. None for days after today.
pub fn weeks_grid(weeks: usize, today: chrono::NaiveDate) -> Vec<Vec<Option<String>>> {
    use chrono::Datelike;
    let back = today.weekday().num_days_from_monday() as i64;
    let this = today - chrono::Duration::days(back);
    (0..weeks)
        .map(|w| {
            let start = this - chrono::Duration::days(7 * (weeks - 1 - w) as i64);
            (0..7)
                .map(|d| {
                    let day = start + chrono::Duration::days(d);
                    if day > today {
                        None
                    } else {
                        Some(day.to_string())
                    }
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn put_back_never_picks_an_older_folder_with_the_same_name() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        let (gone, bin) = (home.join("work/app"), home.join(".Trash"));
        std::fs::create_dir_all(&gone).unwrap();
        std::fs::create_dir_all(bin.join("app")).unwrap(); // trashed earlier, same name
        let id = file_id(&gone);
        std::fs::rename(&gone, bin.join("app 2")).unwrap(); // what macOS does on a collision
        assert_eq!(trash_location(&gone, home, id), Some(bin.join("app 2")));
        std::fs::remove_dir(bin.join("app 2")).unwrap();
        assert_eq!(trash_location(&gone, home, id), None);
    }

    use super::*;
    fn rec(d: &str, bytes: u64) -> CleanRecord {
        CleanRecord { date: format!("{d}T12:00:00Z"), bytes, items: 1, kind: "x".into() }
    }
    #[test]
    fn streaks_count_consecutive_days_up_to_today_or_yesterday() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        let s = summarize(&[rec("2026-03-07", 5), rec("2026-03-08", 5), rec("2026-03-09", 7), rec("2026-02-01", 1)], today);
        assert_eq!(s.current_streak, 3);
        assert_eq!(s.longest_streak, 3);
        assert_eq!(s.active_days, 4);
        assert_eq!(s.total_bytes, 18);
        let s2 = summarize(&[rec("2026-03-01", 5)], today);
        assert_eq!(s2.current_streak, 0);
    }
    #[test]
    fn a_worktree_put_back_from_the_trash_is_a_worktree_again() {
        if !have_git() {
            return;
        }
        std::env::set_var("AFTERWARD_DATA", std::env::temp_dir().join(format!("afterward-test-{}", std::process::id())));
        let t = tempfile::tempdir().unwrap();
        let home = t.path().canonicalize().unwrap();
        let (repo, wt, trash) = (home.join("Developer/app"), home.join("Developer/app-feat"), home.join("trashed-app-feat"));
        std::fs::create_dir_all(&repo).unwrap();
        for a in [
            &["init", "-q"][..],
            &["config", "user.email", "t@example.com"],
            &["config", "user.name", "t"],
            &["commit", "-q", "--allow-empty", "-m", "one"],
        ] {
            assert_eq!(git(&repo, a).0, 0);
        }
        assert_eq!(git(&repo, &["worktree", "add", "-q", "-b", "feat", &wt.to_string_lossy()]).0, 0);
        std::fs::write(wt.join("notes.txt"), "unsaved").unwrap();
        std::fs::rename(&wt, &trash).unwrap();
        assert_eq!(git(&repo, &["worktree", "prune"]).0, 0);
        let r = RestoreRecord {
            id: "1".into(),
            date: now_iso(),
            name: "app-feat".into(),
            bytes: 1,
            path: wt.to_string_lossy().into_owned(),
            trash: Some(trash.to_string_lossy().into_owned()),
            repo: Some(repo.to_string_lossy().into_owned()),
            branch: Some("feat".into()),
            restored: false,
            file: file_id(&trash),
        };
        assert_eq!(restore(&r, &home, &[]), None);
        assert_eq!(std::fs::read_to_string(wt.join("notes.txt")).unwrap(), "unsaved");
        let (code, status) = git(&wt, &["status", "--porcelain", "--branch"]);
        assert!(code == 0 && status.contains("## feat") && status.contains("?? notes.txt"), "{status}");
    }
    #[test]
    fn grid_is_whole_weeks_ending_this_week() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 3, 11).unwrap(); // Wednesday
        let g = weeks_grid(3, today);
        assert_eq!(g.len(), 3);
        assert!(g.iter().all(|w| w.len() == 7));
        assert_eq!(g[2][2].as_deref(), Some("2026-03-11"));
        assert!(g[2][3].is_none());
    }
}
