//! Deletion guard shared by every module that removes files. Port of Cleaner.refusal / Prefs.isKept in the Swift app.
//! Rules: nothing is removed unless it sits at least two levels below the home folder after symlinks are resolved,
//! nothing in the user's keep list is removed, and a removal is either `trash` or
//! `erase` (deleted for good). `erase` runs only when the request says so: the app asks for it unless the user picks the Trash.
//! A request that says nothing means the Trash, which is what automations send.
use std::path::{Path, PathBuf};

const KEEP_FILE: &str = "keep-folders.json";

/// Folders the user wants left out of every cleanup list, rule and basket. Settings keeps them in prefs.json; the older
/// keep-folders.json still counts, so no folder ever loses its protection by being stored in the other place.
pub fn keep_folders() -> Vec<PathBuf> {
    let older = crate::base::cleanup_store::load::<Vec<String>>(KEEP_FILE).unwrap_or_default();
    kept_list(&crate::settings::load().keep_folders, &older, &crate::base::paths::home())
}

/// Both lists as paths, once each. "~/x" means a folder in the home folder, as people type it.
fn kept_list(settings: &[String], older: &[String], home: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for s in settings.iter().chain(older).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let p = match s.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(s),
        };
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// Replace the list. The older file is emptied only once the new list is safely saved.
pub fn set_keep_folders(list: &[String]) -> Result<(), String> {
    let clean: Vec<String> = list.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    crate::settings::prefs::update(|p| p.keep_folders = clean)?;
    crate::base::cleanup_store::save(KEEP_FILE, &Vec::<String>::new());
    Ok(())
}

/// Resolve symlinks; for a path that does not exist, resolve its parent and re-attach the name.
fn resolve(p: &Path) -> PathBuf {
    if let Ok(c) = std::fs::canonicalize(p) {
        return c;
    }
    match (p.parent(), p.file_name()) {
        (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => resolve(parent).join(name),
        _ => p.to_path_buf(),
    }
}

/// True when `path` is one of the keep folders or sits inside one.
pub fn is_kept(path: &Path, keep: &[PathBuf]) -> bool {
    keep.iter().any(|k| path == k || path.starts_with(k))
}

/// Why a path may never be removed, in words that tell the user what to do instead. None when it may be removed.
/// The one place that decides, so what Cleanup offers and what it will actually move can not drift apart.
pub fn refusal(path: &Path, home: &Path, keep: &[PathBuf]) -> Option<String> {
    // An app bundle directly inside /Applications is the one place outside home the Apps page may remove from.
    #[cfg(target_os = "macos")]
    {
        if path.parent() == Some(Path::new("/Applications")) && path.extension().is_some_and(|e| e == "app") {
            return if is_kept(path, keep) { Some("it is in your keep list".into()) } else { None };
        }
    }
    let p = resolve(path);
    let root = resolve(home);
    if !p.starts_with(&root) || p == root {
        return Some("it is outside your home folder".into());
    }
    if p.components().count() < root.components().count() + 2 {
        return Some("it sits directly under your home folder".into());
    }
    if p.starts_with(root.join(".Trash")) {
        return Some("it is already in the Trash".into());
    }
    let keep_resolved: Vec<PathBuf> = keep.iter().map(|k| resolve(k)).collect();
    if is_kept(&p, &keep_resolved) {
        return Some("it is in your keep list".into());
    }
    None
}

pub fn is_protected_in(path: &Path, home: &Path, keep: &[PathBuf]) -> bool {
    refusal(path, home, keep).is_some()
}

/// True when `path` must never be removed. Other modules call this before they list anything as removable.
pub fn is_protected(path: &Path) -> bool {
    let Some(home) = dirs::home_dir() else { return true };
    is_protected_in(path, &home, &keep_folders())
}

/// Move to the Trash. Never `remove_file`. Returns an error rather than moving when the guard objects.
pub fn trash(path: &Path) -> Result<(), String> {
    if let Some(why) = refusal_for_real(path) {
        return Err(format!("{} was not removed because {why}.", path.display()));
    }
    trash::delete(path).map_err(|e| e.to_string())
}

/// Move several paths to the Trash in one go (quietly, without asking Finder one file at a time). Every path is checked first;
/// if any is refused nothing is moved.
pub fn trash_many(paths: &[PathBuf]) -> Result<(), String> {
    for p in paths {
        if let Some(why) = refusal_for_real(p) {
            return Err(format!("{} was not removed because {why}.", p.display()));
        }
    }
    if paths.is_empty() {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut ctx = trash::TrashContext::default();
        ctx.set_delete_method(DeleteMethod::NsFileManager);
        ctx.delete_all(paths).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        trash::delete_all(paths).map_err(|e| e.to_string())
    }
}

/// A keep folder sits inside `path`. Deleting the whole of `path` for good would take it along.
pub fn holds_kept(path: &Path, keep: &[PathBuf]) -> bool {
    let p = resolve(path);
    keep.iter().any(|k| {
        let k = resolve(k);
        k != p && k.starts_with(&p)
    })
}

/// Delete for good: no Trash, no undo. A symlink is removed itself, never what it points at. Every path is checked first.
/// A folder is first renamed into Afterward's own `erasing` folder, which is instant, so it is gone from where it was at once;
/// its files are then deleted on background threads. If the rename cannot happen (another disk), it is deleted in place.
pub fn erase(paths: &[PathBuf]) -> Result<(), String> {
    let keep = keep_folders();
    for p in paths {
        if let Some(why) = refusal_for_real(p) {
            return Err(format!("{} was not removed because {why}.", p.display()));
        }
        if holds_kept(p, &keep) {
            return Err(format!("{} was not removed because it holds a folder from your keep list.", p.display()));
        }
    }
    paths.iter().try_for_each(|p| match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => match erasing::stage(p) {
            Some(()) => Ok(()),
            None => erase_unchecked(p),
        },
        _ => erase_unchecked(p),
    })
}

/// The removal itself, without the guard. Only `erase` and the cleanup tests (on temp folders) reach it.
/// A folder's subfolders are deleted on several threads at once: deleting is mostly waiting on the disk, one file at a time.
pub(crate) fn erase_unchecked(p: &Path) -> Result<(), String> {
    let m = std::fs::symlink_metadata(p).map_err(|e| format!("{} could not be deleted: {e}", p.display()))?;
    if !m.is_dir() {
        return std::fs::remove_file(p).map_err(|e| format!("{} could not be deleted: {e}", p.display()));
    }
    erasing::pool().install(|| erasing::remove_tree(p));
    // Whatever the fast pass left (a file in use, a permission), the standard removal tries once more and names the problem.
    match std::fs::symlink_metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => std::fs::remove_dir_all(p).map_err(|e| format!("{} could not be deleted: {e}", p.display())),
    }
}

/// Folders already moved out of the way, waiting for their files to be deleted.
pub mod erasing {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    static QUEUE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    static WORKING: Mutex<bool> = Mutex::new(false);

    fn dir() -> PathBuf {
        crate::base::paths::cleanup_dir().join("erasing")
    }

    /// More threads than this only make them wait on each other for the disk.
    pub(crate) fn pool() -> &'static rayon::ThreadPool {
        static POOL: std::sync::LazyLock<rayon::ThreadPool> = std::sync::LazyLock::new(|| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(8)
                .stack_size(8 << 20)
                .thread_name(|i| format!("aw-erase-{i}"))
                .build()
                .expect("erase pool")
        });
        &POOL
    }

    /// Move `p` into the erasing folder and queue it. None when it could not be moved; then nothing changed.
    pub(super) fn stage(p: &Path) -> Option<()> {
        let d = dir();
        std::fs::create_dir_all(&d).ok()?;
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let to = d.join(format!("{}-{}-{n}", std::process::id(), chrono::Utc::now().timestamp_millis()));
        std::fs::rename(p, &to).ok()?;
        QUEUE.lock().unwrap().push(to);
        drain();
        Some(())
    }

    /// Delete everything queued, on one background thread (which spreads each folder over the pool). The first call also
    /// picks up what an earlier run left when the app quit before it finished.
    fn drain() {
        static SWEPT: std::sync::Once = std::sync::Once::new();
        SWEPT.call_once(|| {
            let mine = format!("{}-", std::process::id());
            if let Ok(rd) = std::fs::read_dir(dir()) {
                let old = rd.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with(&mine)).map(|e| e.path());
                QUEUE.lock().unwrap().extend(old);
            }
        });
        let mut w = WORKING.lock().unwrap();
        if *w {
            return;
        }
        *w = true;
        std::thread::spawn(|| loop {
            let next = QUEUE.lock().unwrap().pop();
            let Some(p) = next else {
                let mut w = WORKING.lock().unwrap();
                // Something may have been queued between the empty pop and taking the flag.
                if QUEUE.lock().unwrap().is_empty() {
                    *w = false;
                    return;
                }
                continue;
            };
            let _ = super::erase_unchecked(&p);
        });
    }

    /// Wait until every queued folder is deleted (for a command-line run that is about to exit, and for tests).
    pub fn wait() {
        while *WORKING.lock().unwrap() || !QUEUE.lock().unwrap().is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Delete a folder's contents and then the folder, subfolders in parallel. Never follows a symlink: the type comes
    /// from the folder listing, and a link is removed as a file. Errors are left for the caller's final check.
    pub(crate) fn remove_tree(dir: &Path) {
        use rayon::prelude::*;
        // Checked again right before listing, so a folder swapped for a link since is not followed.
        if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut subs: Vec<PathBuf> = vec![];
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => subs.push(e.path()),
                _ => {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        subs.par_iter().for_each(|s| remove_tree(s));
        let _ = std::fs::remove_dir(dir);
    }
}

fn refusal_for_real(path: &Path) -> Option<String> {
    let Some(home) = dirs::home_dir() else { return Some("the home folder is unknown".into()) };
    refusal(path, &home, &keep_folders())
}

#[cfg(test)]
mod tests {
    #[test]
    fn folders_kept_in_settings_are_protected() {
        let home = std::path::Path::new("/Users/someone");
        let list = super::kept_list(
            &["~/Documents/important".into(), "  ".into()],
            &["/Users/someone/old".into(), "~/Documents/important".into()],
            home,
        );
        assert_eq!(list, vec![home.join("Documents/important"), home.join("old")]);
        assert!(super::is_kept(&home.join("Documents/important/a/b"), &list));
    }

    use super::*;

    #[test]
    fn parallel_delete_removes_a_deep_tree_and_never_follows_a_link() {
        let t = tempfile::tempdir().unwrap();
        let doomed = t.path().join("doomed");
        for i in 0..30 {
            let d = doomed.join(format!("p{i}/lib/x"));
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("f.js"), "x").unwrap();
        }
        let precious = t.path().join("precious");
        std::fs::create_dir_all(&precious).unwrap();
        std::fs::write(precious.join("keep.txt"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&precious, doomed.join("p0/link")).unwrap();
        erase_unchecked(&doomed).unwrap();
        assert!(!doomed.exists());
        assert!(precious.join("keep.txt").exists(), "a link inside is removed itself, not what it points at");
    }

    #[test]
    fn refuses_home_and_direct_children_and_outside() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        std::fs::create_dir_all(home.join("Documents/x")).unwrap();
        std::fs::create_dir_all(home.join(".cache/pip")).unwrap();
        std::fs::create_dir_all(t.path().join("elsewhere/y")).unwrap();
        assert!(refusal(&home, &home, &[]).is_some());
        assert!(refusal(&home.join("Documents"), &home, &[]).unwrap().contains("directly under"));
        assert!(refusal(&t.path().join("elsewhere/y"), &home, &[]).unwrap().contains("outside"));
        assert!(refusal(Path::new("/"), &home, &[]).is_some());
        assert!(refusal(&home.join(".cache/pip"), &home, &[]).is_none());
        assert!(refusal(&home.join("Documents/x"), &home, &[]).is_none());
    }

    #[test]
    fn keep_list_and_symlinks_and_trash() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        std::fs::create_dir_all(home.join("a/b")).unwrap();
        std::fs::create_dir_all(home.join(".Trash/old")).unwrap();
        let keep = vec![home.join("a")];
        assert!(refusal(&home.join("a/b"), &home, &keep).unwrap().contains("keep"));
        assert!(refusal(&home.join(".Trash/old"), &home, &[]).unwrap().contains("Trash"));
        #[cfg(unix)]
        {
            std::fs::create_dir_all(t.path().join("out/deep")).unwrap();
            std::os::unix::fs::symlink(t.path().join("out/deep"), home.join("a/link")).unwrap();
            assert!(refusal(&home.join("a/link"), &home, &[]).unwrap().contains("outside"), "a link out of home must be refused");
        }
    }

    #[test]
    fn nonexistent_paths_are_judged_by_where_they_would_be() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        assert!(refusal(&home.join("Downloads"), &home, &[]).is_some());
        assert!(refusal(&home.join("x/y"), &home, &[]).is_none());
    }
}
