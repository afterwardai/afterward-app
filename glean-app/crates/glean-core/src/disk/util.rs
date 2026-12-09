//! Small helpers shared by the disk module: paths, JSON persistence, sizes, running tools.
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// Where Cleanup keeps its own files: a `cleanup` folder inside Glean's data folder, so it never shares file names with the
/// Swift app's files (cleanups.json, rules.json, sizes.json...) in the same place. `GLEAN_DATA` redirects the base (tests, demos).
pub fn data_dir() -> PathBuf {
    let base = match std::env::var_os("GLEAN_DATA") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        // Tests never read or write the real folder.
        _ if cfg!(test) => std::env::temp_dir().join("afterward-test-data"),
        _ => dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("Glean"),
    };
    let d = base.join("cleanup");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn load<T: DeserializeOwned>(name: &str) -> Option<T> {
    let bytes = std::fs::read(data_dir().join(name)).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(e) => {
            // Keep the unreadable file instead of letting the next save replace it with defaults.
            let _ = std::fs::write(data_dir().join(format!("{name}.corrupt")), &bytes);
            eprintln!("Glean: {name} could not be read ({e}). Kept a copy as {name}.corrupt.");
            None
        }
    }
}

pub fn save<T: Serialize>(name: &str, v: &T) {
    let dir = data_dir();
    let tmp = dir.join(format!("{name}.tmp"));
    if let Ok(bytes) = serde_json::to_vec_pretty(v) {
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join(name));
        }
    }
}

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}
pub fn parse_iso(s: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&chrono::Utc))
}

pub fn tilde(p: &Path, home: &Path) -> String {
    match p.strip_prefix(home) {
        Ok(r) if r.as_os_str().is_empty() => "~".into(),
        Ok(r) => format!("~/{}", r.display()),
        Err(_) => p.display().to_string(),
    }
}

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
    #[cfg(unix)]
    {
        let (code, out) = run_out("du", &["-sk", &path.to_string_lossy()], None);
        if code == 0 || !out.is_empty() {
            if let Some(kb) = out.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                return kb * 1024;
            }
        }
    }
    walk_size(path)
}

fn walk_size(path: &Path) -> u64 {
    walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| !m.is_dir())
        .map(|m| alloc(&m))
        .sum()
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

/// Measure many paths at once; results keep the input order.
pub fn du_many(paths: &[PathBuf]) -> Vec<u64> {
    let mut out = vec![0u64; paths.len()];
    std::thread::scope(|s| {
        let handles: Vec<_> = paths
            .chunks(paths.len().div_ceil(6).max(1))
            .map(|chunk| s.spawn(move || chunk.iter().map(|p| du(p)).collect::<Vec<_>>()))
            .collect();
        let mut i = 0;
        for h in handles {
            for v in h.join().unwrap_or_default() {
                if i < out.len() {
                    out[i] = v;
                    i += 1;
                }
            }
        }
    });
    out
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
