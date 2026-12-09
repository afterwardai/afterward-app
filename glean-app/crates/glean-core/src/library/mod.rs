//! Library: apps, files, duplicates, containers and local models. Port of Cleanup/{AppScanner, Apps, LargeFiles, Dedup,
//! Trust, Docker, LocalModels}.swift.
//!
//! Every action method takes `confirm` (default false). Without it nothing is touched and the reply lists exactly what
//! would be removed and how many bytes. Files only ever go to the Trash through `crate::safety::trash`.
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

pub mod apps;
pub mod dedup;
pub mod docker;
pub mod files;
pub mod models;
pub mod trust;

pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    match method {
        "apps_scan" => crate::json(apps::scan()),
        "apps_remove" => apps::remove(args),
        "files_large" => files::large(args),
        "files_remove" => files::remove(args),
        "folders" => files::folders(args),
        "dups_scan" => dedup::scan(args),
        "dups_remove" => dedup::remove(args),
        "docker_scan" => crate::json(docker::scan()),
        "docker_remove" => docker::remove(args),
        "models_scan" => models::scan(args),
        "models_remove" => models::remove(args),
        "models_move" => models::move_to(args),
        "tiers" => crate::json(trust::tiers()),
        _ => Err(format!("library.{method} is not implemented")),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Shared pieces

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}

pub fn arg_bool(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}
pub fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}
pub fn arg_u64(args: &Value, key: &str) -> Option<u64> {
    args.get(key).and_then(Value::as_u64)
}
pub fn arg_strings(args: &Value, key: &str) -> Vec<String> {
    args.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
}

pub fn iso(t: Option<SystemTime>) -> Option<String> {
    t.map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

pub fn days_since(t: Option<SystemTime>, now: SystemTime) -> Option<i64> {
    t.and_then(|t| now.duration_since(t).ok()).map(|d| (d.as_secs() / 86_400) as i64)
}

#[cfg(unix)]
fn alloc(m: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::blocks(m) * 512
}
#[cfg(not(unix))]
fn alloc(m: &fs::Metadata) -> u64 {
    m.len()
}

#[cfg(unix)]
fn file_id(m: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    if m.nlink() > 1 {
        Some((m.dev(), m.ino()))
    } else {
        None
    }
}
#[cfg(not(unix))]
fn file_id(_: &fs::Metadata) -> Option<(u64, u64)> {
    None
}

/// Inode identity of a file, used to tell hard links to the same data apart from real copies.
#[cfg(unix)]
pub fn inode(m: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((m.dev(), m.ino()))
}
#[cfg(not(unix))]
pub fn inode(_: &fs::Metadata) -> Option<(u64, u64)> {
    None
}

/// Disk usage in bytes of allocated blocks, like `du -sk`: folders count themselves, symlinks are not followed and a
/// hard-linked file counts once.
pub fn du(path: &Path) -> u64 {
    let Ok(m) = fs::symlink_metadata(path) else { return 0 };
    if !m.is_dir() {
        return alloc(&m);
    }
    let mut seen: HashSet<(u64, u64)> = HashSet::new();
    let mut total = 0;
    for e in walkdir::WalkDir::new(path).follow_links(false).into_iter().filter_map(Result::ok) {
        let Ok(md) = e.metadata() else { continue };
        if let Some(id) = file_id(&md) {
            if !seen.insert(id) {
                continue;
            }
        }
        total += alloc(&md);
    }
    total
}

/// Sum of file lengths under `path` (apparent size). Used to check that a copy is complete.
pub fn tree_len(path: &Path) -> u64 {
    walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Run `f` over `items` on a few threads, keeping the order.
pub fn par_map<T: Sync, R: Send>(items: &[T], threads: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|s| {
        for _ in 0..threads.min(items.len()).max(1) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= items.len() {
                    break;
                }
                let r = f(&items[i]);
                out.lock().unwrap().push((i, r));
            });
        }
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

pub struct Run {
    pub ok: bool,
    pub out: String,
    pub err: String,
    pub missing: bool,
    pub timed_out: bool,
}

/// Run a program without a shell, with a deadline. Never inherits stdin.
pub fn run(bin: &str, args: &[&str], timeout: Duration) -> Run {
    let spawn = Command::new(bin).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match spawn {
        Ok(c) => c,
        Err(e) => {
            return Run {
                ok: false,
                out: String::new(),
                err: e.to_string(),
                missing: e.kind() == std::io::ErrorKind::NotFound,
                timed_out: false,
            }
        }
    };
    let (mut so, mut se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let t1 = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut so, &mut s);
        s
    });
    let t2 = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut se, &mut s);
        s
    });
    let start = Instant::now();
    let (mut ok, mut timed_out) = (false, false);
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                ok = st.success();
                break;
            }
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                timed_out = true;
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => break,
        }
    }
    Run { ok, out: t1.join().unwrap_or_default(), err: t2.join().unwrap_or_default(), missing: false, timed_out }
}

/// First executable in `candidates`, else the first match on PATH.
pub fn find_binary(name: &str, candidates: &[PathBuf]) -> Option<PathBuf> {
    let exec = |p: &Path| fs::metadata(p).map(|m| m.is_file() && is_exec(&m)).unwrap_or(false);
    if let Some(p) = candidates.iter().find(|p| exec(p)) {
        return Some(p.clone());
    }
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|d| d.join(name)).find(|p| exec(p)))
}
#[cfg(unix)]
fn is_exec(m: &fs::Metadata) -> bool {
    std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0
}
#[cfg(not(unix))]
fn is_exec(_: &fs::Metadata) -> bool {
    true
}

pub fn shown(path: &Path) -> String {
    let h = home();
    match path.strip_prefix(&h) {
        Ok(r) if !h.as_os_str().is_empty() => format!("~/{}", r.display()),
        _ => path.display().to_string(),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Removal plumbing: one shape for every "move to the Trash" action

#[derive(Serialize, Clone, Debug)]
pub struct Planned {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Skip {
    pub path: String,
    pub reason: String,
}

#[derive(Serialize, Default, Debug)]
pub struct Outcome {
    pub confirm: bool,
    pub items: Vec<Planned>,
    pub bytes: u64,
    pub moved: Vec<String>,
    pub freed: u64,
    pub failed: Vec<Skip>,
    pub skipped: Vec<Skip>,
}

/// The two things that decide whether a path may be removed. Production code uses `Guard::real()`; tests pass fakes
/// so they can run against tempdirs without touching the real Trash.
pub struct Guard<'a> {
    pub protected: &'a dyn Fn(&Path) -> bool,
    pub trash: &'a dyn Fn(&Path) -> Result<(), String>,
}
impl Guard<'static> {
    pub fn real() -> Self {
        Guard { protected: &crate::safety::is_protected, trash: &crate::safety::trash }
    }
}

impl Outcome {
    pub fn new(confirm: bool) -> Self {
        Outcome { confirm, ..Default::default() }
    }
    pub fn skip(&mut self, path: impl Into<String>, reason: impl Into<String>) {
        self.skipped.push(Skip { path: path.into(), reason: reason.into() });
    }

    /// Drop items nested inside another planned item and anything the guard refuses, then total the rest.
    pub fn settle(&mut self, g: &Guard) {
        let mut seen = HashSet::new();
        let all = std::mem::take(&mut self.items);
        let paths: Vec<PathBuf> = all.iter().filter(|p| p.command.is_none()).map(|p| PathBuf::from(&p.path)).collect();
        for p in all {
            if p.command.is_none() {
                let pp = Path::new(&p.path);
                if !seen.insert(p.path.clone()) {
                    continue;
                }
                if paths.iter().any(|o| o != pp && pp.starts_with(o)) {
                    continue;
                }
                if (g.protected)(pp) {
                    self.skip(p.path.clone(), "Protected: Glean never removes this.");
                    continue;
                }
            }
            self.items.push(p);
        }
        self.bytes = self.items.iter().map(|p| p.bytes).sum();
    }

    /// Move every file item to the Trash (only when `confirm`). Items with a `command` are left to the caller.
    pub fn execute(&mut self, g: &Guard) {
        if !self.confirm {
            return;
        }
        let total = self.items.len() as u32;
        for p in self.items.iter().filter(|p| p.command.is_none()) {
            afterward_task::progress((self.moved.len() + self.failed.len()) as u32, total, &p.name);
            let done = (g.trash)(Path::new(&p.path));
            afterward_task::step(&p.path, done.is_ok());
            match done {
                Ok(()) => {
                    self.moved.push(p.path.clone());
                    self.freed += p.bytes;
                }
                Err(e) => self.failed.push(Skip { path: p.path.clone(), reason: e }),
            }
        }
    }
}

#[cfg(test)]
pub mod testutil {
    use super::*;
    use std::io::Write;

    pub fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(path).unwrap().write_all(bytes).unwrap();
    }
    pub fn never_protected(_: &Path) -> bool {
        false
    }
    /// A trash that only renames into `bin`, so tests never reach the real Trash.
    pub fn fake_trash(bin: PathBuf) -> impl Fn(&Path) -> Result<(), String> {
        move |p: &Path| {
            fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
            let n = bin.read_dir().map(|d| d.count()).unwrap_or(0);
            fs::rename(p, bin.join(format!("{n}-{}", p.file_name().unwrap().to_string_lossy()))).map_err(|e| e.to_string())
        }
    }
}
