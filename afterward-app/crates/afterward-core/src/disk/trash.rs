//! The Trash: what is in it, and emptying part or all of it.
//!
//! Moving things to the Trash does not give the space back until it is emptied, so this is where Cleanup finishes the job.
//! Emptying deletes for good, which is why it is a dry run until `confirm` is set, and why it only ever touches the direct
//! children of `~/.Trash` that it is told about by name. A name is never a path: `..` and `/` are refused, and a symlink in the
//! Trash is removed itself, never what it points at.
use super::util::{du_many, mtime};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The biggest items listed one by one; the rest are only counted, so a Trash with thousands of files stays quick to show.
const LISTED: usize = 60;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub bytes: u64,
    pub dir: bool,
    /// When it was last changed, the closest thing the Trash keeps to "when it was thrown away".
    pub changed: Option<DateTime<Utc>>,
    pub age_days: Option<i64>,
}

#[derive(Serialize, Debug)]
pub struct TrashScan {
    /// False when the folder could not be read: the app has no permission to look in the Trash yet.
    pub readable: bool,
    pub why: Option<String>,
    pub count: usize,
    pub bytes: u64,
    /// The largest items, biggest first.
    pub items: Vec<Item>,
    /// Bytes and count of everything older than 30 days, for the "older than a month" shortcut.
    pub old_bytes: u64,
    pub old_count: usize,
}

pub fn bin(home: &Path) -> PathBuf {
    home.join(".Trash")
}

fn days_since(t: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<i64> {
    t.map(|t| (now - t).num_days().max(0))
}

pub fn scan(home: &Path, now: DateTime<Utc>) -> TrashScan {
    let dir = bin(home);
    let read = match std::fs::read_dir(&dir) {
        Ok(r) => r,
        Err(e) => {
            let why = if e.kind() == std::io::ErrorKind::PermissionDenied {
                "Afterward is not allowed to look in the Trash. Give it Full Disk Access in System Settings, Privacy & Security."
                    .to_string()
            } else if e.kind() == std::io::ErrorKind::NotFound {
                return TrashScan { readable: true, why: None, count: 0, bytes: 0, items: vec![], old_bytes: 0, old_count: 0 };
            } else {
                format!("The Trash could not be read: {e}")
            };
            return TrashScan { readable: false, why: Some(why), count: 0, bytes: 0, items: vec![], old_bytes: 0, old_count: 0 };
        }
    };
    let names: Vec<String> = read.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let paths: Vec<PathBuf> = names.iter().map(|n| dir.join(n)).collect();
    let sizes = du_many(&paths);
    let mut items: Vec<Item> = names
        .into_iter()
        .zip(paths.iter().zip(sizes))
        .map(|(name, (p, bytes))| {
            let changed = std::fs::symlink_metadata(p).ok().and_then(|m| m.modified().ok()).map(DateTime::<Utc>::from);
            Item {
                name,
                bytes,
                dir: std::fs::symlink_metadata(p).map(|m| m.is_dir()).unwrap_or(false),
                changed,
                age_days: days_since(changed, now),
            }
        })
        .collect();
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    let old = |i: &&Item| i.age_days.is_some_and(|d| d >= 30);
    let (bytes, count) = (items.iter().map(|i| i.bytes).sum(), items.len());
    let (old_bytes, old_count) = (items.iter().filter(old).map(|i| i.bytes).sum(), items.iter().filter(old).count());
    items.truncate(LISTED);
    TrashScan { readable: true, why: None, count, bytes, items, old_bytes, old_count }
}

/// What to empty: named items, or everything older than some days, or everything.
#[derive(Default, Debug, Clone)]
pub struct Pick {
    pub names: Vec<String>,
    pub older_than_days: Option<i64>,
    pub all: bool,
}

#[derive(Serialize, Debug)]
pub struct Plan {
    pub count: usize,
    pub bytes: u64,
    pub items: Vec<Item>,
}

/// A name from the user is one folder entry, never a path.
fn child(home: &Path, name: &str) -> Result<PathBuf, String> {
    let mut parts = Path::new(name).components();
    let ok = matches!((parts.next(), parts.next()), (Some(std::path::Component::Normal(_)), None))
        && !name.contains('/')
        && !name.contains('\\');
    if !ok || name.is_empty() {
        return Err(format!("\"{name}\" is not an item in the Trash."));
    }
    Ok(bin(home).join(name))
}

/// What a pick would delete, worked out from what is in the Trash now. Nothing is changed.
pub fn plan(home: &Path, now: DateTime<Utc>, pick: &Pick) -> Result<Plan, String> {
    if !pick.all && pick.names.is_empty() && pick.older_than_days.is_none() {
        return Err("Nothing was picked.".into());
    }
    let dir = bin(home);
    let mut chosen: Vec<PathBuf> = vec![];
    if pick.all || pick.older_than_days.is_some() {
        let read = std::fs::read_dir(&dir).map_err(|e| format!("The Trash could not be read: {e}"))?;
        for e in read.filter_map(|e| e.ok()) {
            let p = e.path();
            let age = days_since(std::fs::symlink_metadata(&p).ok().and_then(|m| m.modified().ok()).map(DateTime::<Utc>::from), now);
            if pick.all || matches!((age, pick.older_than_days), (Some(a), Some(n)) if a >= n) {
                chosen.push(p);
            }
        }
    }
    for n in &pick.names {
        let p = child(home, n)?;
        if std::fs::symlink_metadata(&p).is_err() {
            return Err(format!("\"{n}\" is no longer in the Trash."));
        }
        if !chosen.contains(&p) {
            chosen.push(p);
        }
    }
    let sizes = du_many(&chosen);
    let mut items: Vec<Item> = chosen
        .iter()
        .zip(sizes)
        .map(|(p, bytes)| {
            let changed = mtime(p);
            Item {
                name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                bytes,
                dir: super::util::is_dir(p),
                changed,
                age_days: days_since(changed, now),
            }
        })
        .collect();
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    Ok(Plan { count: items.len(), bytes: items.iter().map(|i| i.bytes).sum(), items })
}

#[derive(Serialize, Debug)]
pub struct Emptied {
    pub count: usize,
    pub bytes: u64,
    pub failed: Vec<String>,
}

/// Delete what a plan lists, for good. Each item is checked once more to be a direct child of the Trash, and a symlink is removed
/// itself. An item that cannot be deleted is reported and the rest carry on.
pub fn empty(home: &Path, plan: &Plan) -> Emptied {
    let (mut count, mut bytes, mut failed) = (0, 0, vec![]);
    for item in &plan.items {
        match child(home, &item.name).and_then(|p| crate::safety::erase_unchecked(&p)) {
            Ok(()) => {
                count += 1;
                bytes += item.bytes;
            }
            Err(e) => failed.push(e),
        }
    }
    Emptied { count, bytes, failed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    fn home() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join(".Trash")).unwrap();
        t
    }
    fn put(home: &Path, name: &str, bytes: usize) -> PathBuf {
        let p = home.join(".Trash").join(name);
        fs::write(&p, vec![7u8; bytes]).unwrap();
        p
    }
    fn age(p: &Path, days: u64) {
        let f = fs::OpenOptions::new().write(true).open(p).or_else(|_| fs::File::open(p)).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(days * 86_400)).unwrap();
    }

    #[test]
    fn an_empty_or_missing_trash_is_readable_and_empty() {
        let t = tempfile::tempdir().unwrap();
        let s = scan(t.path(), Utc::now());
        assert!(s.readable && s.count == 0 && s.bytes == 0);
        let t = home();
        let s = scan(t.path(), Utc::now());
        assert!(s.readable && s.count == 0);
    }

    #[test]
    fn scan_lists_biggest_first_and_counts_what_is_old() {
        let t = home();
        put(t.path(), "small.txt", 10);
        let big = put(t.path(), "big.bin", 200_000);
        let old = put(t.path(), "old.log", 50_000);
        age(&old, 45);
        let s = scan(t.path(), Utc::now());
        assert_eq!(s.count, 3);
        assert_eq!(s.items[0].name, "big.bin");
        assert!(s.bytes >= 250_000);
        assert_eq!((s.old_count, s.items.iter().find(|i| i.name == "old.log").unwrap().age_days), (1, Some(45)));
        assert!(s.old_bytes >= 50_000 && s.old_bytes < 100_000);
        assert!(big.exists());
    }

    #[test]
    fn planning_deletes_nothing() {
        let t = home();
        let a = put(t.path(), "a.bin", 1000);
        let p = plan(t.path(), Utc::now(), &Pick { all: true, ..Default::default() }).unwrap();
        assert_eq!(p.count, 1);
        assert!(a.exists(), "a plan is a dry run");
    }

    #[test]
    fn emptying_removes_only_what_was_picked() {
        let t = home();
        let (a, b, c) = (put(t.path(), "a.bin", 10), put(t.path(), "b.bin", 10), put(t.path(), "c.bin", 10));
        let pick = Pick { names: vec!["a.bin".into(), "c.bin".into()], ..Default::default() };
        let p = plan(t.path(), Utc::now(), &pick).unwrap();
        let done = empty(t.path(), &p);
        assert_eq!((done.count, done.failed.len()), (2, 0));
        assert!(!a.exists() && !c.exists() && b.exists());
    }

    #[test]
    fn older_than_keeps_the_recent_items() {
        let t = home();
        let (fresh, stale) = (put(t.path(), "fresh.txt", 10), put(t.path(), "stale.txt", 10));
        age(&stale, 40);
        let p = plan(t.path(), Utc::now(), &Pick { older_than_days: Some(30), ..Default::default() }).unwrap();
        assert_eq!(p.items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["stale.txt"]);
        empty(t.path(), &p);
        assert!(fresh.exists() && !stale.exists());
    }

    #[test]
    fn a_folder_is_emptied_whole_but_a_symlink_never_takes_its_target() {
        let t = home();
        let outside = t.path().join("keep-me");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("precious.txt"), "x").unwrap();
        let dir = t.path().join(".Trash/old project");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/a.rs"), "fn main(){}").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, t.path().join(".Trash/link")).unwrap();
        let p = plan(t.path(), Utc::now(), &Pick { all: true, ..Default::default() }).unwrap();
        let done = empty(t.path(), &p);
        assert!(done.failed.is_empty(), "{:?}", done.failed);
        assert!(!dir.exists() && std::fs::read_dir(bin(t.path())).unwrap().count() == 0);
        assert!(outside.join("precious.txt").exists(), "the link was removed, not what it pointed at");
    }

    #[test]
    fn a_name_is_never_a_path() {
        let t = home();
        let outside = t.path().join("Documents");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("thesis.txt"), "x").unwrap();
        for bad in ["../Documents", "..", ".", "a/b", "/etc", "", "x\\y"] {
            let r = plan(t.path(), Utc::now(), &Pick { names: vec![bad.into()], ..Default::default() });
            assert!(r.is_err(), "{bad:?} should be refused");
        }
        // Even a hand-made plan cannot reach outside the Trash.
        let forged = Plan {
            count: 1,
            bytes: 1,
            items: vec![Item { name: "../Documents".into(), bytes: 1, dir: true, changed: None, age_days: None }],
        };
        let done = empty(t.path(), &forged);
        assert_eq!((done.count, done.failed.len()), (0, 1));
        assert!(outside.join("thesis.txt").exists());
    }

    #[test]
    fn picking_nothing_or_a_missing_item_is_an_error() {
        let t = home();
        assert!(plan(t.path(), Utc::now(), &Pick::default()).is_err());
        assert!(plan(t.path(), Utc::now(), &Pick { names: vec!["gone.txt".into()], ..Default::default() })
            .unwrap_err()
            .contains("no longer"));
    }

    #[test]
    fn an_item_that_vanished_between_plan_and_empty_is_reported_and_the_rest_carry_on() {
        let t = home();
        let (a, b) = (put(t.path(), "a.bin", 10), put(t.path(), "b.bin", 10));
        let p = plan(t.path(), Utc::now(), &Pick { all: true, ..Default::default() }).unwrap();
        fs::remove_file(&a).unwrap();
        let done = empty(t.path(), &p);
        assert_eq!((done.count, done.failed.len()), (1, 1));
        assert!(!b.exists());
    }
}
