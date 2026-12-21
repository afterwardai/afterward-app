//! Small helpers shared by the disk module: sizes and running tools.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub use crate::base::{
    cleanup_store::{load, save},
    paths::{home, tilde},
    time::{now_iso, parse_iso},
};

/// Run a program, return (exit status, stdout+stderr). Never panics; a missing program is status -1.
pub fn run(prog: &str, args: &[&str], cwd: Option<&Path>) -> (i32, String) {
    let mut c = Command::new(prog);
    c.args(args).stdin(Stdio::null());
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    match c.output() {
        Ok(o) => {
            let mut s = String::from_utf8_lossy(&o.stdout).into_owned();
            s.push_str(&String::from_utf8_lossy(&o.stderr));
            (o.status.code().unwrap_or(-1), s)
        }
        Err(e) => (-1, e.to_string()),
    }
}

/// stdout only, for commands whose output is parsed.
pub fn run_out(prog: &str, args: &[&str], cwd: Option<&Path>) -> (i32, String) {
    let mut c = Command::new(prog);
    c.args(args).stdin(Stdio::null()).stderr(Stdio::null());
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    match c.output() {
        Ok(o) => (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned()),
        Err(e) => (-1, e.to_string()),
    }
}

pub fn git(dir: &Path, args: &[&str]) -> (i32, String) {
    run_out("git", args, Some(dir))
}
pub fn have_git() -> bool {
    run_out("git", &["--version"], None).0 == 0
}

/// Bytes on disk under `path` (allocated, like `du`). A file counts as itself. Missing paths are 0.
pub fn du(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
    if !meta.is_dir() {
        return alloc(&meta);
    }
    measure_tree(path, None).0
}

/// Measure many paths at once; results keep the input order. Big and small folders share the threads as they free up.
pub fn du_many(paths: &[PathBuf]) -> Vec<u64> {
    crate::base::parallel::par_map(paths, DU_THREADS, |p| du(p))
}

/// `du` waits on the disk, so a few more at once than cores pays off; past that they only queue.
pub const DU_THREADS: usize = 12;

/// The in-process walk (used where `du` is missing) shares one pool.
fn pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::LazyLock<rayon::ThreadPool> = std::sync::LazyLock::new(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(DU_THREADS)
            .stack_size(8 << 20)
            .thread_name(|i| format!("aw-disk-{i}"))
            .build()
            .expect("disk thread pool")
    });
    &POOL
}

/// Which folders a walk reports on its own, with their size: `names` up to `max_depth` below the root,
/// never inside `.git` or inside an already reported folder.
pub struct Find<'a> {
    pub names: &'a [&'a str],
    pub max_depth: usize,
}

/// Size of `root` and, when `find` is given, the size of each matching folder inside it (largest first), from one walk.
/// Symlinks are counted as themselves and never followed; a hard-linked file counts once; unreadable folders count as empty.
pub fn measure_tree(root: &Path, find: Option<&Find>) -> (u64, Vec<(PathBuf, u64)>) {
    #[cfg(unix)]
    if let Some(r) = du_tree(root, find) {
        return r;
    }
    walk_tree(root, find)
}

/// One `du` run: `-d` makes it print every folder down to the depth asked, so the build folders come with the total.
#[cfg(unix)]
fn du_tree(root: &Path, find: Option<&Find>) -> Option<(u64, Vec<(PathBuf, u64)>)> {
    let r = root.to_string_lossy();
    let depth = find.map(|f| f.max_depth.to_string());
    let args: Vec<&str> = match &depth {
        Some(d) => vec!["-k", "-d", d, "--", &r],
        None => vec!["-sk", "--", &r],
    };
    let (_, out) = run_out("du", &args, None);
    let mut total = None;
    let mut found = vec![];
    for line in out.lines() {
        let Some((kb, p)) = line.split_once('\t') else { continue };
        let Ok(kb) = kb.trim().parse::<u64>() else { continue };
        let p = Path::new(p);
        if p == root {
            total = Some(kb * 1024);
            continue;
        }
        let (Some(f), Ok(rel)) = (find, p.strip_prefix(root)) else { continue };
        let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let Some((last, above)) = parts.split_last() else { continue };
        let blocked = above.iter().any(|a| a == ".git" || f.names.contains(&a.as_str()));
        if parts.len() <= f.max_depth && !blocked && f.names.contains(&last.as_str()) {
            found.push((p.to_path_buf(), kb * 1024));
        }
    }
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    total.map(|t| (t, found))
}

struct Walk<'a> {
    find: Option<&'a Find<'a>>,
    found: std::sync::Mutex<Vec<(PathBuf, u64)>>,
    /// Hard-linked files (pnpm stores, some toolchains) count once, as `du` counts them.
    seen: [std::sync::Mutex<std::collections::HashSet<(u64, u64)>>; 16],
}

/// The same, walked in-process on the pool.
fn walk_tree(root: &Path, find: Option<&Find>) -> (u64, Vec<(PathBuf, u64)>) {
    let w = Walk { find, found: Default::default(), seen: Default::default() };
    let own = std::fs::symlink_metadata(root).map(|m| alloc(&m)).unwrap_or(0);
    let total = own + pool().install(|| walk(&w, root, 0, find.is_some()));
    let mut found = w.found.into_inner().unwrap_or_default();
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    (total, found)
}

fn walk(w: &Walk, dir: &Path, depth: usize, detect: bool) -> u64 {
    use rayon::prelude::*;
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut bytes = 0u64;
    let mut subs: Vec<(PathBuf, u64)> = vec![];
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            subs.push((e.path(), alloc(&m)));
        } else {
            bytes += w.count(&m);
        }
    }
    bytes
        + subs
            .par_iter()
            .map(|(p, own)| {
                let name = p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
                let found = detect && w.find.is_some_and(|f| depth < f.max_depth && f.names.contains(&name.as_ref()));
                let inner = detect && !found && name != ".git";
                let size = own + walk(w, p, depth + 1, inner);
                if found {
                    w.found.lock().unwrap().push((p.clone(), size));
                }
                size
            })
            .sum::<u64>()
}

impl Walk<'_> {
    #[cfg(unix)]
    fn count(&self, m: &std::fs::Metadata) -> u64 {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() > 1 && !self.seen[(m.ino() % 16) as usize].lock().unwrap().insert((m.dev(), m.ino())) {
            return 0;
        }
        alloc(m)
    }
    #[cfg(not(unix))]
    fn count(&self, m: &std::fs::Metadata) -> u64 {
        alloc(m)
    }
}

#[cfg(unix)]
fn alloc(m: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    m.blocks() * 512
}
#[cfg(not(unix))]
fn alloc(m: &std::fs::Metadata) -> u64 {
    m.len()
}

pub fn mtime(p: &Path) -> Option<chrono::DateTime<chrono::Utc>> {
    std::fs::metadata(p).ok()?.modified().ok().map(chrono::DateTime::<chrono::Utc>::from)
}
pub fn is_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

/// stdout as raw bytes, for binary diffs.
pub fn git_bytes(dir: &Path, args: &[&str]) -> (i32, Vec<u8>) {
    match Command::new("git").args(args).current_dir(dir).stdin(Stdio::null()).stderr(Stdio::null()).output() {
        Ok(o) => (o.status.code().unwrap_or(-1), o.stdout),
        Err(_) => (-1, vec![]),
    }
}

/// Like `run_out`, but gives up after `secs` (a stuck Docker daemon or a slow network must not freeze a screen). Timeout is status -2.
pub fn run_out_timeout(prog: &str, args: &[&str], cwd: Option<&Path>, secs: u64) -> (i32, String) {
    use std::io::Read;
    let mut c = Command::new(prog);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    let Ok(mut child) = c.spawn() else { return (-1, String::new()) };
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = stdout.as_mut() {
            let mut b = vec![];
            let _ = o.read_to_end(&mut b);
            s = String::from_utf8_lossy(&b).into_owned();
        }
        s
    });
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return (st.code().unwrap_or(-1), reader.join().unwrap_or_default()),
            Ok(None) if start.elapsed().as_secs() >= secs => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return (-2, String::new());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(_) => return (-1, String::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree with build folders at several depths, one inside `.git`, one too deep, one inside another, and a hard link.
    fn tree(t: &Path) -> PathBuf {
        let r = t.join("ws");
        for (d, n) in [
            ("node_modules/a", 40_000),
            ("node_modules/a/dist", 8_000),
            ("app/web/target", 30_000),
            (".git/x/target", 5_000),
            ("a/b/c/d/dist", 5_000),
            ("src", 3_000),
        ] {
            std::fs::create_dir_all(r.join(d)).unwrap();
            std::fs::write(r.join(d).join("f"), vec![1u8; n]).unwrap();
        }
        #[cfg(unix)]
        std::fs::hard_link(r.join("src/f"), r.join("src/linked")).unwrap();
        r
    }

    fn names(found: &[(PathBuf, u64)], root: &Path) -> Vec<String> {
        let mut v: Vec<String> = found.iter().map(|(p, _)| p.strip_prefix(root).unwrap().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn one_walk_finds_build_folders_with_their_sizes() {
        let t = tempfile::tempdir().unwrap();
        let r = tree(t.path());
        let find = Find { names: &["node_modules", "target", "dist"], max_depth: 4 };
        for (how, (total, found)) in [("measure", measure_tree(&r, Some(&find))), ("walk", walk_tree(&r, Some(&find)))] {
            assert_eq!(names(&found, &r), vec!["app/web/target", "node_modules"], "{how}");
            let nm = found.iter().find(|(p, _)| p.ends_with("node_modules")).unwrap().1;
            assert_eq!(nm, du(&r.join("node_modules")), "{how}: a found folder is as big as measuring it alone");
            assert!(total >= found.iter().map(|f| f.1).sum::<u64>() + 3_000, "{how}");
        }
    }

    #[test]
    fn the_walk_matches_du_and_counts_a_hard_link_once() {
        let t = tempfile::tempdir().unwrap();
        let r = tree(t.path());
        assert_eq!(walk_tree(&r, None).0, du(&r));
        assert_eq!(du_many(&[r.join("src"), r.join("missing")])[1], 0);
    }
}
