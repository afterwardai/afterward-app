//! Agent sessions, read from the logs agents already write. Today: Claude Code (`~/.claude/projects/*/*.jsonl`).
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::SystemTime,
};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SessionInfo {
    pub id: String,
    /// The log file, so the screen can open this session's trace.
    pub file: String,
    pub agent: String,
    pub project: String,
    pub title: String,
    pub last: DateTime<Utc>,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub cache_read: u64,
}

pub fn claude_root() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".claude").join("projects"))
}

/// Sessions whose log changed within `days`, newest first. Unreadable or half-written files are skipped, never fatal.
pub fn scan(root: &Path, days: i64) -> Vec<SessionInfo> {
    let cutoff = SystemTime::now() - std::time::Duration::from_secs((days.max(0) as u64) * 86_400);
    let mut out = Vec::new();
    let Ok(projects) = std::fs::read_dir(root) else { return out };
    for p in projects.flatten() {
        let Ok(files) = std::fs::read_dir(p.path()) else { continue };
        for f in files.flatten() {
            let path = f.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let fresh = f.metadata().and_then(|m| m.modified()).map(|t| t >= cutoff).unwrap_or(false);
            if !fresh {
                continue;
            }
            if let Some(s) = cached(&path) {
                out.push(s)
            }
        }
    }
    out.sort_by(|a, b| b.last.cmp(&a.last));
    out
}

/// `parse`, remembered until the log changes: Today refreshes often and a long range holds many logs.
fn cached(path: &Path) -> Option<SessionInfo> {
    type Seen = HashMap<PathBuf, (SystemTime, u64, Option<SessionInfo>)>;
    static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Default::default);
    let meta = std::fs::metadata(path).ok()?;
    let key = (meta.modified().ok()?, meta.len());
    if let Some((t, len, s)) = SEEN.lock().ok()?.get(path) {
        if (*t, *len) == key {
            return s.clone();
        }
    }
    let s = parse(path);
    SEEN.lock().ok()?.insert(path.to_path_buf(), (key.0, key.1, s.clone()));
    s
}

fn parse(path: &Path) -> Option<SessionInfo> {
    let id = path.file_stem()?.to_string_lossy().to_string();
    let reader = BufReader::new(File::open(path).ok()?);
    let (mut title, mut project, mut last) = (String::new(), String::new(), None::<DateTime<Utc>>);
    let (mut tin, mut tout, mut cache) = (0u64, 0u64, 0u64);
    for line in reader.lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if project.is_empty() {
            if let Some(c) = v.get("cwd").and_then(Value::as_str) {
                project = Path::new(c).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
            }
        }
        if let Some(t) = v.get("timestamp").and_then(Value::as_str).and_then(|t| t.parse::<DateTime<Utc>>().ok()) {
            last = Some(last.map_or(t, |l| l.max(t)))
        }
        match v.get("type").and_then(Value::as_str) {
            Some("user") if title.is_empty() && !v.get("isMeta").and_then(Value::as_bool).unwrap_or(false) => {
                let c = v.pointer("/message/content");
                let text = match c {
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(Value::Array(a)) => a.iter().find_map(|x| x.get("text").and_then(Value::as_str).map(String::from)),
                    _ => None,
                };
                if let Some(t) = text.and_then(|t| clean_title(&t)) {
                    title = t
                }
            }
            Some("assistant") => {
                if let Some(u) = v.pointer("/message/usage") {
                    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    tin += n("input_tokens") + n("cache_creation_input_tokens");
                    tout += n("output_tokens");
                    cache += n("cache_read_input_tokens");
                }
            }
            _ => {}
        }
    }
    Some(SessionInfo {
        id,
        file: path.display().to_string(),
        agent: "Claude Code".into(),
        project,
        title,
        last: last?,
        tokens_in: tin,
        tokens_out: tout,
        cache_read: cache,
    })
}

/// A readable title from a user message, or None when the message is machine text (hooks, reminders, command output) that says nothing about the task.
fn clean_title(raw: &str) -> Option<String> {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix("<command-message>") {
        let name = rest.split("</command-message>").next().unwrap_or("").trim();
        return if name.is_empty() { None } else { Some(format!("/{name}")) };
    }
    if t.starts_with('<') || t.starts_with("Caveat:") {
        return None;
    }
    let one: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.is_empty() {
        None
    } else {
        Some(one.chars().take(90).collect())
    }
}

/// Tokens per local calendar day for the last `days` days, oldest first, for the sparklines.
pub fn daily_tokens(sessions: &[SessionInfo], days: usize) -> Vec<f64> {
    let today = chrono::Local::now().date_naive();
    let mut out = vec![0.0; days];
    for s in sessions {
        let d = s.last.with_timezone(&chrono::Local).date_naive();
        let ago = (today - d).num_days();
        if ago >= 0 && (ago as usize) < days {
            out[days - 1 - ago as usize] += (s.tokens_in + s.tokens_out) as f64
        }
    }
    out
}

/// Tokens per hour for the last 24 hours, oldest first.
pub fn hourly_tokens(sessions: &[SessionInfo], now: DateTime<Utc>) -> Vec<f64> {
    let mut out = vec![0.0; 24];
    for s in sessions {
        let ago = (now - s.last).num_seconds().max(0) / 3600;
        if ago < 24 {
            out[23 - ago as usize] += (s.tokens_in + s.tokens_out) as f64
        }
    }
    out
}

pub fn started_within(s: &SessionInfo, d: Duration) -> bool {
    Utc::now() - s.last <= d
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_title_project_and_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("-Users-x-afterward");
        std::fs::create_dir_all(&p).unwrap();
        let now = Utc::now().to_rfc3339();
        let log = format!(
            "{{\"type\":\"user\",\"cwd\":\"/Users/x/afterward\",\"timestamp\":\"{now}\",\"message\":{{\"content\":\"fix the   retry loop\"}}}}\nnot json\n{{\"type\":\"assistant\",\"timestamp\":\"{now}\",\"message\":{{\"usage\":{{\"input_tokens\":10,\"output_tokens\":5,\"cache_read_input_tokens\":100,\"cache_creation_input_tokens\":2}}}}}}\n"
        );
        std::fs::write(p.join("abc.jsonl"), log).unwrap();
        let s = scan(dir.path(), 7);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].project.as_str(), s[0].title.as_str()), ("afterward", "fix the retry loop"));
        assert_eq!((s[0].tokens_in, s[0].tokens_out, s[0].cache_read), (12, 5, 100));
    }
    #[test]
    fn titles_skip_machine_text() {
        assert_eq!(clean_title("<system-reminder>x</system-reminder>"), None);
        assert_eq!(
            clean_title("<command-message>frontend-design</command-message>\n<command-name>/frontend-design</command-name>"),
            Some("/frontend-design".into())
        );
        assert_eq!(clean_title("  fix   the\nbug "), Some("fix the bug".into()));
    }
    #[test]
    fn missing_root_is_empty() {
        assert!(scan(Path::new("/definitely/not/here"), 7).is_empty())
    }
}
