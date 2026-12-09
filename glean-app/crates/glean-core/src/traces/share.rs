//! Sharing and exporting: redacted transcripts, Markdown exports, resume in Terminal, reveal, move a log to the Trash.
//! Port of Traces/SessionHistory.swift (`Redactor`, `ShareSheet`, `Resume`) and Traces/TraceNotes.swift (`TraceExport`).
use super::clean::clean_prompt;
use super::detail::Detail;
use super::notes::Note;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
};

// MARK: redaction

pub struct Kind {
    pub id: &'static str,
    pub label: &'static str,
    pub tone: &'static str,
    pub pattern: String,
    pub replace: &'static str,
}

pub fn kinds() -> Vec<Kind> {
    let home = dirs::home_dir().map(|h| regex::escape(&h.to_string_lossy())).unwrap_or_else(|| "$^".into());
    vec![
        Kind {
            id: "key",
            label: "API key",
            tone: "red",
            pattern: r"\b(sk-[A-Za-z0-9_\-]{16,}|AKIA[0-9A-Z]{16}|xox[baprs]-[A-Za-z0-9\-]{10,})".into(),
            replace: "[API key]",
        },
        Kind {
            id: "token",
            label: "Token",
            tone: "red",
            pattern:
                r"\b(gh[pousr]_[A-Za-z0-9]{20,}|glpat-[A-Za-z0-9_\-]{16,}|eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{6,})"
                    .into(),
            replace: "[token]",
        },
        Kind {
            id: "db",
            label: "Database",
            tone: "amber",
            pattern: r#"\b(postgres(ql)?|mysql|mongodb(\+srv)?|redis)://[^\s"']+"#.into(),
            replace: "[database URL]",
        },
        Kind {
            id: "email",
            label: "Email",
            tone: "amber",
            pattern: r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b".into(),
            replace: "[email]",
        },
        Kind { id: "home", label: "Home path", tone: "gray", pattern: home, replace: "~" },
        Kind { id: "ip", label: "IP address", tone: "gray", pattern: r"\b(?:\d{1,3}\.){3}\d{1,3}\b".into(), replace: "[IP]" },
    ]
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Found {
    pub id: String,
    pub label: String,
    pub tone: String,
    pub count: usize,
    pub sample: String,
}

/// What looks private in `text`, with a masked sample of the first match of each kind.
pub fn scan(text: &str) -> Vec<Found> {
    kinds()
        .into_iter()
        .filter_map(|k| {
            let re = Regex::new(&k.pattern).ok()?;
            let mut it = re.find_iter(text);
            let first = it.next()?;
            let count = 1 + it.count();
            let s = first.as_str();
            let sample =
                if k.id == "home" { s.to_string() } else { format!("{}…••••••", s.chars().take(6).collect::<String>()) };
            Some(Found { id: k.id.into(), label: k.label.into(), tone: k.tone.into(), count, sample })
        })
        .collect()
}

/// Replace every match of the kinds named in `on`.
pub fn apply(text: &str, on: &[String]) -> String {
    let mut t = text.to_string();
    for k in kinds().into_iter().filter(|k| on.iter().any(|o| o == k.id)) {
        if let Ok(re) = Regex::new(&k.pattern) {
            t = re.replace_all(&t, regex::NoExpand(k.replace)).into_owned()
        }
    }
    t
}

/// The conversation as Markdown: your prompts, the agent's replies and the commands it ran. No file contents or tool output.
pub fn transcript(file: &Path) -> String {
    let Ok(f) = File::open(file) else { return String::new() };
    let mut out = String::new();
    let mut rd = BufReader::with_capacity(1 << 20, f);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match rd.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let Ok(o) = serde_json::from_slice::<Value>(&buf) else { continue };
        if o.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(m) = o.get("message") else { continue };
        match o.get("type").and_then(Value::as_str) {
            Some("user") => {
                if o.get("isMeta").and_then(Value::as_bool) == Some(true)
                    || o.get("isCompactSummary").and_then(Value::as_bool) == Some(true)
                {
                    continue;
                }
                let mut text = match m.get("content") {
                    Some(Value::String(s)) => Some(s.clone()),
                    _ => None,
                };
                let mut skip = false;
                for b in m.get("content").and_then(Value::as_array).into_iter().flatten() {
                    match b.get("type").and_then(Value::as_str) {
                        Some("tool_result") => {
                            skip = true;
                            break;
                        }
                        Some("text") if text.is_none() => text = b.get("text").and_then(Value::as_str).map(String::from),
                        _ => {}
                    }
                }
                if skip {
                    continue;
                }
                if let Some(c) = text.and_then(|t| clean_prompt(&t, 20_000)) {
                    out.push_str(&format!("\n## You\n\n{c}\n"))
                }
            }
            Some("assistant") => {
                for b in m.get("content").and_then(Value::as_array).into_iter().flatten() {
                    match b.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            if let Some(t) = b.get("text").and_then(Value::as_str) {
                                if !t.is_empty() {
                                    out.push_str(&format!("\n## Agent\n\n{t}\n"))
                                }
                            }
                        }
                        Some("tool_use") => {
                            if let Some(n) = b.get("name").and_then(Value::as_str) {
                                let i = b.get("input");
                                let d = ["command", "file_path", "pattern", "query"]
                                    .iter()
                                    .find_map(|k| i.and_then(|i| i.get(*k)).and_then(Value::as_str))
                                    .unwrap_or("");
                                let d: String = d.replace('\n', " ").chars().take(200).collect();
                                out.push_str(&format!("\n- {n}{}\n", if d.is_empty() { String::new() } else { format!(": `{d}`") }));
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    out
}

// MARK: exports

pub fn session_markdown(title: &str, agent: &str, project: &str, when: &str, detail: &Detail, note: &Note) -> String {
    let mut md = format!(
        "# {title}\n\n{agent} · {project} · {when} · ${:.2} · {} tool calls, {} failed\n\n",
        detail.cost, detail.tool_calls, detail.failed
    );
    if !note.text.is_empty() || !note.tags.is_empty() {
        md.push_str(&format!("> {} {}\n\n", note.tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" "), note.text));
    }
    for (i, t) in detail.turns.iter().enumerate() {
        md.push_str(&format!("## Turn {}\n\n**You:** {}\n\n", i + 1, t.prompt));
        for sp in &t.spans {
            md.push_str(&format!("- {}`{}` {} ({} ms)\n", if sp.failed { "FAILED " } else { "" }, sp.name, sp.title, sp.ms as i64))
        }
        md.push_str(&format!("\n**Agent:** {}\n\n", t.reply));
    }
    md
}

/// A file in Downloads that never overwrites another file.
pub fn save_download(dir: &Path, name: &str, text: &str) -> Result<PathBuf, String> {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '-' }).collect();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{e}")),
        None => (clean.clone(), String::new()),
    };
    let mut p = dir.join(&clean);
    let mut n = 1;
    while p.exists() {
        p = dir.join(format!("{stem}-{n}{ext}"));
        n += 1
    }
    std::fs::write(&p, text).map_err(|e| e.to_string())?;
    Ok(p)
}

pub fn downloads_dir() -> PathBuf {
    dirs::download_dir().unwrap_or_else(crate::base::paths::data_dir)
}

// MARK: resume, reveal

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The Terminal script that resumes a session, or None when the id could not be a real one.
pub fn resume_script(agent: &str, session_id: &str, file: &str, cwd: &str) -> Option<String> {
    // The id comes from a log file any process can write, and ends up in a shell script: allow only what real ids contain.
    if !Regex::new(r"^[A-Za-z0-9_-]{1,80}$").unwrap().is_match(session_id) {
        return None;
    }
    let cmd = match agent {
        "Claude" => format!("claude --resume {}", shell_quote(session_id)),
        "Codex" => format!("codex resume {}", shell_quote(session_id)),
        "Pi" => format!("pi --session {}", shell_quote(file)),
        "OpenCode" => format!("opencode --session {}", shell_quote(session_id)),
        _ => return None,
    };
    Some(format!("#!/bin/zsh -l\ncd {} && {cmd}\n", shell_quote(cwd)))
}

#[cfg(target_os = "macos")]
pub fn open_resume(script: &str, session_id: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::base::paths::data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("resume-{}.command", session_id.chars().take(8).collect::<String>()));
    std::fs::write(&path, script).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    std::process::Command::new("open").arg(&path).spawn().map(|_| ()).map_err(|e| e.to_string())
}
#[cfg(not(target_os = "macos"))]
pub fn open_resume(_script: &str, _session_id: &str) -> Result<(), String> {
    Err("Resume opens Terminal, which is available on macOS only. Copy the command instead.".into())
}

pub fn reveal(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg("-R").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "windows")]
    {
        return std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        return std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn().map(|_| ()).map_err(|e| e.to_string());
    }
}

// MARK: move a log to the Trash

/// The log this call would move to the Trash, or why it refuses. Only `.jsonl` session logs inside an agent's own session folder qualify,
/// and a session kept in a shared database is never a file to trash.
pub fn trash_plan(file: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let p = Path::new(file);
    if p.extension().and_then(|e| e.to_str()) != Some("jsonl") {
        return Err("Only session logs (.jsonl) can be moved to the Trash from here.".into());
    }
    let canon = p.canonicalize().map_err(|_| "That log no longer exists.".to_string())?;
    let ok = roots.iter().filter_map(|r| r.canonicalize().ok()).any(|r| canon.starts_with(&r) && canon != r);
    if !ok {
        return Err("That file is not inside an agent's session folder.".into());
    }
    Ok(canon)
}

pub fn session_roots() -> Vec<PathBuf> {
    let Some(h) = dirs::home_dir() else { return vec![] };
    vec![h.join(".claude/projects"), h.join(".codex/sessions"), h.join(".pi/agent/sessions")]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_and_redacts_secrets() {
        let text =
            "key sk-abcdefghijklmnop1234 and mail bob@example.com, db postgres://u:p@h/db, ip 10.0.0.1, ghp_abcdefghijklmnopqrstuvwxyz1234";
        let found = scan(text);
        let ids: Vec<&str> = found.iter().map(|f| f.id.as_str()).collect();
        for want in ["key", "token", "db", "email", "ip"] {
            assert!(ids.contains(&want), "missing {want}: {ids:?}")
        }
        let key = found.iter().find(|f| f.id == "key").unwrap();
        assert_eq!(key.count, 1);
        assert!(key.sample.starts_with("sk-abc") && key.sample.ends_with("••••••"));
        let out = apply(text, &["key".into(), "email".into(), "db".into()]);
        assert!(!out.contains("sk-abcdef") && !out.contains("bob@example.com") && !out.contains("postgres://"));
        assert!(out.contains("[API key]") && out.contains("[email]") && out.contains("[database URL]"));
        assert!(out.contains("10.0.0.1"), "kinds not selected are left alone");
        assert!(scan("nothing private here").is_empty());
    }

    #[test]
    fn transcript_keeps_words_and_commands_but_not_output() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.jsonl");
        std::fs::write(&p, concat!(
            r#"{"type":"user","message":{"content":"fix the bug"}}"#, "\n",
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"On it."},{"type":"tool_use","id":"1","name":"Bash","input":{"command":"cargo test"}}]}}"#, "\n",
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"1","content":"SECRET OUTPUT"}]}}"#, "\n",
            r#"{"type":"user","isMeta":true,"message":{"content":"meta"}}"#, "\n",
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"subagent"}]}}"#, "\n",
        )).unwrap();
        let t = transcript(&p);
        assert!(t.contains("## You\n\nfix the bug") && t.contains("## Agent\n\nOn it.") && t.contains("- Bash: `cargo test`"));
        assert!(!t.contains("SECRET OUTPUT") && !t.contains("meta") && !t.contains("subagent"));
        assert_eq!(transcript(Path::new("/no/file")), "");
    }

    #[test]
    fn resume_scripts_are_safe() {
        let s = resume_script("Claude", "abc-123", "/f", "/w/it's").unwrap();
        assert!(s.contains("claude --resume 'abc-123'"));
        assert!(s.contains(r"cd '/w/it'\''s'"));
        assert_eq!(resume_script("Claude", "x; rm -rf ~", "/f", "/w"), None);
        assert_eq!(resume_script("Claude", "", "/f", "/w"), None);
        assert_eq!(resume_script("Aider", "abc", "/f", "/w"), None);
        assert!(resume_script("Pi", "p1", "/s/p.jsonl", "/w").unwrap().contains("pi --session '/s/p.jsonl'"));
    }

    #[test]
    fn downloads_never_overwrite() {
        let d = tempfile::tempdir().unwrap();
        let a = save_download(d.path(), "trace 1.md", "one").unwrap();
        let b = save_download(d.path(), "trace 1.md", "two").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "one");
        assert!(b.file_name().unwrap().to_string_lossy().ends_with("-1.md"));
        assert!(!a.file_name().unwrap().to_string_lossy().contains(' '));
    }

    #[test]
    fn trash_plan_only_accepts_session_logs_in_agent_folders() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("projects");
        std::fs::create_dir_all(root.join("p")).unwrap();
        let log = root.join("p/a.jsonl");
        std::fs::write(&log, "x").unwrap();
        let other = d.path().join("notes.jsonl");
        std::fs::write(&other, "x").unwrap();
        let txt = root.join("p/b.txt");
        std::fs::write(&txt, "x").unwrap();
        let roots = vec![root.clone()];
        assert!(trash_plan(log.to_str().unwrap(), &roots).is_ok());
        assert!(trash_plan(other.to_str().unwrap(), &roots).is_err(), "outside the session folders");
        assert!(trash_plan(txt.to_str().unwrap(), &roots).is_err(), "not a .jsonl");
        assert!(trash_plan(root.join("p/../../notes.jsonl").to_str().unwrap(), &roots).is_err(), "dot-dot escapes are resolved first");
        assert!(trash_plan("/no/such.jsonl", &roots).is_err());
        assert!(log.exists(), "planning never deletes");
    }

    #[test]
    fn markdown_export_lists_turns_and_failed_steps() {
        use crate::traces::detail::{Span, Turn};
        let det = Detail {
            turns: vec![Turn {
                prompt: "do it".into(),
                reply: "done".into(),
                spans: vec![Span { name: "Bash".into(), title: "cargo test".into(), ms: 1500.0, failed: true, ..Default::default() }],
                ..Default::default()
            }],
            tool_calls: 1,
            failed: 1,
            cost: 1.234,
            ..Default::default()
        };
        let md = session_markdown(
            "T",
            "Claude",
            "app",
            "now",
            &det,
            &Note { tags: vec!["slow".into()], text: "meh".into(), ..Default::default() },
        );
        assert!(md.starts_with("# T\n\nClaude · app · now · $1.23 · 1 tool calls, 1 failed"));
        assert!(md.contains("> #slow meh") && md.contains("- FAILED `Bash` cargo test (1500 ms)") && md.contains("**Agent:** done"));
    }
}
