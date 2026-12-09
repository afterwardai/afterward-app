//! Gemini CLI: `~/.gemini/tmp/<project-hash>/chats/*.jsonl` (or `.json`). Field names drift between releases, so the
//! reader probes the known variants and ignores lines it does not recognise.
use super::*;
use crate::base::project::project_from;
use serde_json::{Map, Value};

#[derive(Default)]
struct Acc {
    title: String,
    cwd: String,
    model: String,
    first: Option<DateTime<Utc>>,
    last: Option<DateTime<Utc>>,
    per_day: HashMap<NaiveDate, (u64, u64)>,
}

fn ingest(o: &Map<String, Value>, a: &mut Acc) {
    if a.cwd.is_empty() {
        if let Some(c) = o.get("cwd").and_then(Value::as_str) {
            a.cwd = c.into();
        }
    }
    if let Some(m) = o.get("model").and_then(Value::as_str).or_else(|| o.get("modelId").and_then(Value::as_str)) {
        a.model = m.into();
    }
    if a.title.is_empty() && o.get("role").and_then(Value::as_str) == Some("user") {
        let text = o
            .get("text")
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| o.get("content").and_then(Value::as_str).map(String::from))
            .or_else(|| {
                o.get("parts")
                    .and_then(Value::as_array)
                    .map(|ps| ps.iter().filter_map(|p| p.get("text")?.as_str()).collect::<Vec<_>>().join(" "))
            });
        if let Some(t) = text {
            let t = t.trim().to_string();
            if !t.is_empty() && !t.starts_with('<') {
                if let Some(c) = clean_title(&t) {
                    a.title = c;
                }
            }
        }
    }
    let when = match o.get("timestamp") {
        Some(Value::String(s)) => parse_ts(s),
        Some(v) if v.is_number() => v.as_f64().and_then(from_ms),
        _ => o.get("createdAt").and_then(Value::as_str).and_then(parse_ts),
    };
    if let Some(w) = when {
        a.first = Some(a.first.map_or(w, |f| f.min(w)));
        a.last = Some(a.last.map_or(w, |f| f.max(w)));
    }
    let Some(u) = o.get("usageMetadata").and_then(Value::as_object).or_else(|| o.get("usage").and_then(Value::as_object)) else { return };
    let pick = |ks: &[&str]| ks.iter().find_map(|k| u.get(*k).and_then(Value::as_u64)).unwrap_or(0);
    let (input, output) =
        (pick(&["promptTokenCount", "prompt_tokens", "input"]), pick(&["candidatesTokenCount", "completion_tokens", "output"]));
    if input + output == 0 {
        return;
    }
    let day = local_day(when.unwrap_or_else(Utc::now));
    let e = a.per_day.entry(day).or_default();
    e.0 += input;
    e.1 += output;
}

pub fn parse_text(text: &str, path: &Path, project_hash: &str, bytes: u64) -> Option<(SessionRec, Vec<UsageRow>)> {
    let mut a = Acc { model: "gemini".into(), ..Default::default() };
    for line in text.lines() {
        if let Ok(Value::Object(o)) = serde_json::from_str::<Value>(line) {
            ingest(&o, &mut a);
        }
    }
    if a.first.is_none() {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Array(arr)) => {
                for r in arr.iter().filter_map(Value::as_object) {
                    ingest(r, &mut a);
                }
            }
            Ok(Value::Object(d)) => {
                for k in ["messages", "turns", "events", "chat"] {
                    if let Some(arr) = d.get(k).and_then(Value::as_array) {
                        for r in arr.iter().filter_map(Value::as_object) {
                            ingest(r, &mut a);
                        }
                        break;
                    }
                }
                ingest(&d, &mut a);
            }
            _ => {}
        }
    }
    let (first, last) = (a.first?, a.last?);
    let sid = path.file_name()?.to_string_lossy().split('.').next().unwrap_or("").to_string();
    let proj = project_from(&a.cwd);
    let rows: Vec<UsageRow> =
        a.per_day.iter().map(|(d, t)| UsageRow::new(Agent::Gemini, *d, &a.model, &proj, &sid, t.0, t.1, 0, 0)).collect();
    let s = SessionRec {
        file: path.to_string_lossy().into(),
        session_id: sid,
        agent: Agent::Gemini,
        title: if a.title.is_empty() { "Gemini session".into() } else { a.title },
        cwd: a.cwd,
        project: if proj.is_empty() { project_hash.into() } else { proj },
        first,
        last,
        cost: rows.iter().map(|r| r.cost()).sum(),
        tokens: rows.iter().map(|r| r.tokens()).sum(),
        bytes,
    };
    Some((s, rows))
}

pub fn load(home: &Path) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let root = home.join(".gemini/tmp");
    let Ok(hashes) = std::fs::read_dir(&root) else { return (vec![], vec![]) };
    let (mut rows, mut sessions) = (Vec::new(), Vec::new());
    for h in hashes.flatten() {
        let Ok(files) = std::fs::read_dir(h.path().join("chats")) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if !matches!(p.extension().and_then(|e| e.to_str()), Some("jsonl" | "json")) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&p) else { continue };
            if let Some((s, r)) = parse_text(&String::from_utf8_lossy(&bytes), &p, &h.file_name().to_string_lossy(), bytes.len() as u64) {
                sessions.push(s);
                rows.extend(r);
            }
        }
    }
    (rows, sessions)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jsonl_variant() {
        let t = "{\"role\":\"user\",\"text\":\"explain the build\",\"timestamp\":\"2026-12-01T10:00:00Z\",\"cwd\":\"/Users/x/Developer/site\"}\n{\"model\":\"gemini-2.5-pro\",\"timestamp\":\"2026-12-01T10:00:05Z\",\"usageMetadata\":{\"promptTokenCount\":1200,\"candidatesTokenCount\":300}}\n";
        let (s, rows) = parse_text(t, Path::new("/x/chat-1.jsonl"), "hash", 9).unwrap();
        assert_eq!((s.title.as_str(), s.project.as_str(), s.session_id.as_str()), ("explain the build", "site", "chat-1"));
        assert_eq!((rows[0].input, rows[0].output, rows[0].model.as_str()), (1200, 300, "gemini-2.5-pro"));
    }
    #[test]
    fn whole_file_json_variant() {
        let t = r#"{"cwd":"/a/b","messages":[{"role":"user","parts":[{"text":"hi"},{"text":"there"}],"timestamp":1764590000000},{"usage":{"prompt_tokens":5,"completion_tokens":6},"timestamp":1764590001000}]}"#;
        let (s, rows) = parse_text(t, Path::new("/x/old.json"), "h", 1).unwrap();
        assert_eq!(s.title, "hi there");
        assert_eq!(rows[0].tokens(), 11);
    }
    #[test]
    fn nothing_dated_is_none() {
        assert!(parse_text("{}", Path::new("/x/a.json"), "h", 0).is_none());
    }
}
