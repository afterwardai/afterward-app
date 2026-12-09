//! Claude Code: `~/.claude/projects/**/*.jsonl`.
use super::*;
use crate::base::parallel::par_map;
use crate::base::project::project_from;
use serde::Deserialize;
use serde_json::Value;

#[derive(Default, Clone)]
pub struct FileResult {
    pub items: Vec<(String, UsageRow)>,
    pub title: String,
    pub cwd: String,
    pub session_id: String,
    pub first: Option<DateTime<Utc>>,
    pub last: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    cwd: Option<String>,
    #[serde(rename = "sessionId")]
    session_id: Option<String>,
    message: Option<Msg>,
}
#[derive(Deserialize)]
struct Msg {
    id: Option<String>,
    model: Option<String>,
    usage: Option<U>,
}
#[derive(Deserialize)]
struct U {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
}

/// Cost, title and activity for one session file.
pub fn parse_text(text: &str, file_name: &str) -> FileResult {
    let mut r = FileResult::default();
    let mut local: HashMap<String, UsageRow> = HashMap::new();
    for line in text.lines() {
        if r.title.is_empty() && line.contains("\"type\":\"user\"") {
            if let Some(t) = user_title(line) {
                r.title = t;
            }
        }
        if !line.contains("\"usage\"") {
            continue;
        }
        let Ok(l) = serde_json::from_str::<Line>(line) else { continue };
        let (Some(m), Some(ts)) = (l.message, l.timestamp.as_deref().and_then(parse_ts)) else { continue };
        let (Some(u), Some(id), Some(model)) = (m.usage, m.id, m.model) else { continue };
        if model == "<synthetic>" {
            continue;
        }
        if r.cwd.is_empty() {
            if let Some(c) = &l.cwd {
                r.cwd = c.clone();
            }
        }
        if r.session_id.is_empty() {
            if let Some(s) = &l.session_id {
                r.session_id = s.clone();
            }
        }
        r.first = Some(r.first.map_or(ts, |f| f.min(ts)));
        r.last = Some(r.last.map_or(ts, |f| f.max(ts)));
        let row = UsageRow::new(
            Agent::Claude,
            local_day(ts),
            &model,
            &project_from(l.cwd.as_deref().unwrap_or(&r.cwd)),
            l.session_id.as_deref().unwrap_or(file_name),
            u.input_tokens.unwrap_or(0),
            u.output_tokens.unwrap_or(0),
            u.cache_read_input_tokens.unwrap_or(0),
            u.cache_creation_input_tokens.unwrap_or(0),
        );
        if local.get(&id).is_some_and(|old| old.output >= row.output) {
            continue;
        }
        local.insert(id, row);
    }
    r.items = local.into_iter().collect();
    r
}

fn user_title(line: &str) -> Option<String> {
    let o: Value = serde_json::from_str(line).ok()?;
    if o.get("type")?.as_str()? != "user" {
        return None;
    }
    let msg = o.get("message")?;
    let text = match msg.get("content")? {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => {
            a.iter().find(|b| b.get("type").and_then(Value::as_str) == Some("text")).and_then(|b| b.get("text")?.as_str().map(String::from))
        }
        _ => None,
    }?;
    let t = text.trim();
    if t.is_empty() || t.starts_with('<') || t.starts_with("[Request") {
        return None;
    }
    clean_title(t)
}

pub fn parse_file(path: &Path) -> FileResult {
    let Ok(bytes) = std::fs::read(path) else { return FileResult::default() };
    parse_text(&String::from_utf8_lossy(&bytes), &path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
}

pub fn load(root: &Path, days: i64) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let files = recent_jsonl(root, days);
    let parsed: Vec<Arc<FileResult>> =
        par_map(&files, crate::base::parallel::cores(), |p| cached("claude", p, file_sig(p), || parse_file(p)));
    combine(&files, &parsed)
}

/// One API message is logged once per content block, so dedupe by message id across files (the larger output wins).
pub fn combine(files: &[PathBuf], parsed: &[Arc<FileResult>]) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let mut by_id: HashMap<&str, (&UsageRow, usize)> = HashMap::new();
    for (i, r) in parsed.iter().enumerate() {
        for (id, row) in &r.items {
            if by_id.get(id.as_str()).is_some_and(|(old, _)| old.output >= row.output) {
                continue;
            }
            by_id.insert(id.as_str(), (row, i));
        }
    }
    let mut per_file: HashMap<usize, (f64, u64)> = HashMap::new();
    let mut rows = Vec::with_capacity(by_id.len());
    for (row, i) in by_id.values() {
        let e = per_file.entry(*i).or_default();
        e.0 += row.cost();
        e.1 += row.tokens();
        rows.push((*row).clone());
    }
    let mut sessions = Vec::new();
    for (i, (f, r)) in files.iter().zip(parsed).enumerate() {
        let (Some(first), Some(last)) = (r.first, r.last) else { continue };
        let (cost, tokens) = per_file.get(&i).copied().unwrap_or((0.0, 0));
        sessions.push(SessionRec {
            file: f.to_string_lossy().to_string(),
            session_id: if r.session_id.is_empty() {
                f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
            } else {
                r.session_id.clone()
            },
            agent: Agent::Claude,
            title: if r.title.is_empty() { "Untitled session".into() } else { r.title.clone() },
            cwd: r.cwd.clone(),
            project: project_from(&r.cwd),
            first,
            last,
            cost,
            tokens,
            bytes: file_size(f),
        });
    }
    (rows, one_per_session(sessions))
}

/// A session's helpers write their own `agent-*.jsonl` logs; their spend belongs to that session, not to extra sessions.
fn one_per_session(all: Vec<SessionRec>) -> Vec<SessionRec> {
    let helper = |s: &SessionRec| Path::new(&s.file).file_name().is_some_and(|n| n.to_string_lossy().starts_with("agent-"));
    let (helpers, mut out): (Vec<SessionRec>, Vec<SessionRec>) = all.into_iter().partition(helper);
    let mut at: HashMap<String, usize> = out.iter().enumerate().map(|(i, s)| (s.session_id.clone(), i)).collect();
    for h in helpers {
        match at.get(&h.session_id) {
            Some(&i) => {
                let s = &mut out[i];
                s.cost += h.cost;
                s.tokens += h.tokens;
                s.bytes += h.bytes;
                s.first = s.first.min(h.first);
                s.last = s.last.max(h.last);
            }
            // The session's own log is older than the period: its helpers still make one entry.
            None => {
                at.insert(h.session_id.clone(), out.len());
                out.push(h);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn helper_logs_count_into_their_session() {
        let now = chrono::Utc::now();
        let rec = |file: &str, title: &str, cost: f64| SessionRec {
            file: file.into(),
            session_id: "s".into(),
            agent: Agent::Claude,
            title: title.into(),
            cwd: "/x".into(),
            project: "x".into(),
            first: now,
            last: now,
            cost,
            tokens: 10,
            bytes: 1,
        };
        let out = one_per_session(vec![rec("/p/s/subagents/agent-1.jsonl", "helper", 2.0), rec("/p/s.jsonl", "mine", 1.0)]);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].title.as_str(), out[0].file.as_str(), out[0].cost, out[0].tokens), ("mine", "/p/s.jsonl", 3.0, 20));
    }

    use super::*;
    fn line(id: &str, out: u64, ts: &str) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{ts}","cwd":"/Users/x/Developer/afterward","sessionId":"s1","message":{{"id":"{id}","model":"claude-sonnet-5-5","usage":{{"input_tokens":10,"output_tokens":{out},"cache_read_input_tokens":100,"cache_creation_input_tokens":5}}}}}}"#
        )
    }
    #[test]
    fn dedupes_blocks_of_one_message_and_keeps_larger_output() {
        let text = format!(
            "{}\n{}\n{}\n{}\n{}\n",
            r#"{"type":"user","message":{"content":"fix the loop"}}"#,
            line("m1", 5, "2026-12-01T10:00:00.000Z"),
            line("m1", 40, "2026-12-01T10:00:01.000Z"),
            line("m2", 7, "2026-12-01T10:05:00.000Z"),
            r#"{"type":"assistant","timestamp":"2026-12-01T10:06:00.000Z","message":{"id":"x","model":"<synthetic>","usage":{"output_tokens":9}}}"#
        );
        let r = parse_text(&text, "f.jsonl");
        assert_eq!(r.title, "fix the loop");
        assert_eq!(r.items.len(), 2);
        let m1 = r.items.iter().find(|(i, _)| i == "m1").unwrap();
        assert_eq!((m1.1.output, m1.1.input, m1.1.cache_read, m1.1.cache_write), (40, 10, 100, 5));
        assert_eq!(m1.1.project, "afterward");
    }
    #[test]
    fn merges_across_files() {
        let a = Arc::new(parse_text(&line("m1", 5, "2026-12-01T10:00:00.000Z"), "a"));
        let b = Arc::new(parse_text(
            &format!("{}\n{}", line("m1", 9, "2026-12-01T10:00:00.000Z"), line("m3", 3, "2026-12-01T10:30:00.000Z")),
            "b",
        ));
        let (rows, sessions) = combine(&[PathBuf::from("/x/a.jsonl"), PathBuf::from("/x/b.jsonl")], &[a, b]);
        assert_eq!(rows.len(), 2);
        assert_eq!(sessions.len(), 2);
        assert!(rows.iter().any(|r| r.output == 9));
        assert_eq!(sessions[0].tokens, 0); // the first file lost m1 to the longer copy
    }
    #[test]
    fn garbage_lines_are_skipped() {
        let r = parse_text("not json \"usage\"\n{\"usage\":1}\n", "f");
        assert!(r.items.is_empty() && r.first.is_none());
    }
}
