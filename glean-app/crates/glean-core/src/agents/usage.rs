//! What actually got used, counted from the logs Claude Code already writes (`~/.claude/projects/*/*.jsonl`): calls per MCP
//! server and runs and failures per stop hook, over the last 30 days. Port of the `mcp`/`hooks`/`hookFails` counting in
//! Traces/TraceIndex.swift. Counts are cached per log file (path, size, mtime), so only new activity is read again.
use regex::bytes::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FileUsage {
    /// server → calls
    pub mcp_calls: BTreeMap<String, u64>,
    /// server → distinct tool names seen
    pub mcp_tools: BTreeMap<String, BTreeSet<String>>,
    /// stop hook command (first 90 chars) → runs / failures
    pub hook_runs: BTreeMap<String, u64>,
    pub hook_fails: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Usage {
    pub sessions: usize,
    pub days: u32,
    pub mcp_calls: BTreeMap<String, u64>,
    pub mcp_tools: BTreeMap<String, BTreeSet<String>>,
    pub hook_runs: BTreeMap<String, u64>,
    pub hook_fails: BTreeMap<String, u64>,
}

impl Usage {
    pub fn hook_run_total(&self) -> u64 {
        self.hook_runs.values().sum()
    }
    pub fn hook_error_total(&self) -> u64 {
        self.hook_fails.values().sum()
    }
    /// Calls for a configured server name. Claude Code rewrites characters outside `[A-Za-z0-9_-]` to `_` in tool names.
    pub fn calls_for(&self, name: &str) -> u64 {
        self.mcp_calls.get(&normalize(name)).copied().unwrap_or(0)
    }
    pub fn tools_for(&self, name: &str) -> usize {
        self.mcp_tools.get(&normalize(name)).map(|s| s.len()).unwrap_or(0)
    }
    /// Runs/failures of a configured hook: logged commands that contain its first 30 characters.
    pub fn hook_counts(&self, command: &str) -> (Option<u64>, u64) {
        let key: String = command.chars().take(30).collect();
        let runs: Vec<u64> = self.hook_runs.iter().filter(|(k, _)| k.contains(&key)).map(|(_, v)| *v).collect();
        let fails: u64 = self.hook_fails.iter().filter(|(k, _)| k.contains(&key)).map(|(_, v)| *v).sum();
        (if runs.is_empty() { None } else { Some(runs.iter().sum()) }, fails)
    }
}

pub fn normalize(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
}

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Counts in one log. Cheap prefilter on raw bytes; only matching lines are parsed.
pub fn scan_file(path: &Path) -> FileUsage {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r#""name":\s*"mcp__|stop_hook_summary"#).unwrap());
    let mut u = FileUsage::default();
    let Ok(f) = std::fs::File::open(path) else { return u };
    let mut r = BufReader::with_capacity(1 << 20, f);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match r.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if !re.is_match(&buf) {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(&buf) else { continue };
        match v.get("type").and_then(Value::as_str) {
            Some("assistant") => {
                for item in v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                    if item.get("type").and_then(Value::as_str) != Some("tool_use") {
                        continue;
                    }
                    let Some(name) = item.get("name").and_then(Value::as_str) else { continue };
                    if !name.starts_with("mcp__") {
                        continue;
                    }
                    let parts: Vec<&str> = name.split("__").collect();
                    if parts.len() > 1 {
                        *u.mcp_calls.entry(parts[1].to_string()).or_insert(0) += 1;
                        if parts.len() > 2 {
                            u.mcp_tools.entry(parts[1].to_string()).or_default().insert(parts[2..].join("__"));
                        }
                    }
                }
            }
            Some("system") if v.get("subtype").and_then(Value::as_str) == Some("stop_hook_summary") => {
                for h in v.get("hookInfos").and_then(Value::as_array).into_iter().flatten() {
                    if let Some(c) = h.get("command").and_then(Value::as_str) {
                        *u.hook_runs.entry(clip(c, 90)).or_insert(0) += 1
                    }
                }
                for e in v.get("hookErrors").and_then(Value::as_array).into_iter().flatten() {
                    let msg = e
                        .as_str()
                        .map(String::from)
                        .or_else(|| e.get("command").and_then(Value::as_str).map(String::from))
                        .unwrap_or_else(|| "hook".into());
                    *u.hook_fails.entry(clip(&msg, 90)).or_insert(0) += 1;
                }
            }
            _ => {}
        }
    }
    u
}

#[derive(Serialize, Deserialize, Default)]
struct CacheEntry {
    size: u64,
    mtime: u64,
    usage: FileUsage,
}

fn logs(root: &Path, days: u32) -> Vec<(PathBuf, u64, u64)> {
    let cutoff = SystemTime::now() - Duration::from_secs(days as u64 * 86_400);
    let mut out = vec![];
    for p in std::fs::read_dir(root).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(p.path()).into_iter().flatten().flatten() {
            let path = f.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Ok(md) = f.metadata() else { continue };
            let Ok(m) = md.modified() else { continue };
            if m < cutoff {
                continue;
            }
            out.push((path, md.len(), m.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)));
        }
    }
    out
}

/// Usage over the last `days` days. `cache_file` keeps per-log counts between calls (None = no cache).
pub fn collect(root: &Path, days: u32, cache_file: Option<&Path>) -> Usage {
    let mut cache: BTreeMap<String, CacheEntry> =
        cache_file.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let files = logs(root, days);
    let mut total = Usage { days, sessions: files.len(), ..Default::default() };
    let mut next: BTreeMap<String, CacheEntry> = BTreeMap::new();
    let mut todo: Vec<(String, u64, u64)> = vec![];
    for (path, size, mtime) in files {
        let key = path.to_string_lossy().to_string();
        match cache.remove(&key) {
            Some(e) if e.size == size && e.mtime == mtime => {
                next.insert(key, e);
            }
            _ => todo.push((key, size, mtime)),
        }
    }
    // Logs that are new or changed are read in parallel: a first run over months of sessions is gigabytes.
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 8);
    let cursor = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<(String, CacheEntry)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut out = vec![];
                    loop {
                        let i = cursor.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let Some((key, size, mtime)) = todo.get(i) else { break };
                        out.push((key.clone(), CacheEntry { size: *size, mtime: *mtime, usage: scan_file(Path::new(key)) }));
                    }
                    out
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    next.extend(done);
    for entry in next.values() {
        for (k, v) in &entry.usage.mcp_calls {
            *total.mcp_calls.entry(k.clone()).or_insert(0) += v
        }
        for (k, v) in &entry.usage.mcp_tools {
            total.mcp_tools.entry(k.clone()).or_default().extend(v.iter().cloned())
        }
        for (k, v) in &entry.usage.hook_runs {
            *total.hook_runs.entry(k.clone()).or_insert(0) += v
        }
        for (k, v) in &entry.usage.hook_fails {
            *total.hook_fails.entry(k.clone()).or_insert(0) += v
        }
    }
    if let Some(p) = cache_file {
        if let Ok(s) = serde_json::to_vec(&next) {
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(tmp, p);
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(dir: &Path, name: &str, lines: &[&str]) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, lines.join("\n") + "\n").unwrap();
        p
    }
    const CALL: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__github__create_issue","input":{}},{"type":"text","text":"mcp__ not a call"},{"type":"tool_use","name":"Bash","input":{}}]}}"#;
    const CALL2: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__github__list_prs","input":{}},{"type":"tool_use","name":"mcp__my-db__query","input":{}}]}}"#;
    const HOOK: &str = r#"{"type":"system","subtype":"stop_hook_summary","hookInfos":[{"command":"~/bin/notify.sh done"},{"command":"cargo fmt --check"}],"hookErrors":["cargo fmt --check"]}"#;

    #[test]
    fn counts_mcp_calls_and_hook_runs() {
        let d = tempfile::tempdir().unwrap();
        log(&d.path().join("proj"), "a.jsonl", &[CALL, "garbage mcp__", CALL2, HOOK, HOOK]);
        let u = collect(d.path(), 30, None);
        assert_eq!(u.sessions, 1);
        assert_eq!((u.calls_for("github"), u.calls_for("my-db"), u.calls_for("unused")), (2, 1, 0));
        assert_eq!(u.tools_for("github"), 2);
        assert_eq!(u.hook_run_total(), 4);
        assert_eq!(u.hook_error_total(), 2);
        assert_eq!(u.hook_counts("~/bin/notify.sh done and more"), (None, 0)); // longer than what was logged
        assert_eq!(u.hook_counts("cargo fmt --check"), (Some(2), 2));
        assert_eq!(u.hook_counts("never ran"), (None, 0));
    }

    #[test]
    fn server_names_with_odd_characters_match_claudes_rewrite() {
        let d = tempfile::tempdir().unwrap();
        log(
            &d.path().join("p"),
            "a.jsonl",
            &[r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__my_server_v2__go"}]}}"#],
        );
        let u = collect(d.path(), 30, None);
        assert_eq!(u.calls_for("my server.v2"), 1);
    }

    #[test]
    fn cache_is_reused_until_the_log_changes() {
        let d = tempfile::tempdir().unwrap();
        let cache = d.path().join("cache.json");
        let logs = d.path().join("logs");
        let p = log(&logs.join("p"), "a.jsonl", &[CALL]);
        assert_eq!(collect(&logs, 30, Some(&cache)).calls_for("github"), 1);
        // Corrupt what the cache holds for this file: an unchanged log must come from the cache, not be re-read.
        let mut c: BTreeMap<String, CacheEntry> = serde_json::from_str(&std::fs::read_to_string(&cache).unwrap()).unwrap();
        c.values_mut().for_each(|e| {
            e.usage.mcp_calls.insert("github".into(), 99);
        });
        std::fs::write(&cache, serde_json::to_vec(&c).unwrap()).unwrap();
        assert_eq!(collect(&logs, 30, Some(&cache)).calls_for("github"), 99);
        // A log that grew is read again.
        std::fs::write(&p, format!("{CALL}\n{CALL}\n")).unwrap();
        assert_eq!(collect(&logs, 30, Some(&cache)).calls_for("github"), 2);
    }

    #[test]
    fn old_logs_and_missing_roots_are_ignored() {
        let d = tempfile::tempdir().unwrap();
        let p = log(&d.path().join("p"), "old.jsonl", &[CALL]);
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(40 * 86_400)).unwrap();
        assert_eq!(collect(d.path(), 30, None).sessions, 0);
        assert_eq!(collect(Path::new("/definitely/not/here"), 30, None).sessions, 0);
    }
}
