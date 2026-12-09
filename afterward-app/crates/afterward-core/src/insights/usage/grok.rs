//! Grok CLI: `~/.grok/sessions/<project>/<id>/{summary.json,updates.jsonl}`. Only the running `totalTokens` is recorded,
//! not an input/output split, so the whole total is priced as input (a stated lower bound for output-heavy sessions).
use super::*;
use crate::base::project::project_from;
use serde_json::Value;

fn date(v: Option<&Value>) -> Option<DateTime<Utc>> {
    match v? {
        Value::String(s) => parse_ts(s),
        n if n.is_number() => from_ms(n.as_f64()?),
        _ => None,
    }
}

/// The last parseable line of `updates.jsonl` that carries a total.
pub fn last_total_tokens(text: &str) -> u64 {
    for line in text.lines().rev() {
        if let Ok(o) = serde_json::from_str::<Value>(line) {
            for k in ["totalTokens", "total_tokens"] {
                if let Some(n) = o.get(k).and_then(Value::as_f64) {
                    return n.max(0.0) as u64;
                }
            }
        }
    }
    0
}

fn folder_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map(|it| it.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0)
}

pub fn parse_dir(dir: &Path, session_id: &str) -> Option<(SessionRec, Option<UsageRow>)> {
    let summary: Value = serde_json::from_slice(&std::fs::read(dir.join("summary.json")).ok()?).ok()?;
    let info = summary.get("info").filter(|i| i.is_object()).unwrap_or(&summary);
    let s = |k: &str| info.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let (cwd, title) = (s("cwd"), s("title"));
    let model = info.get("model").and_then(Value::as_str).unwrap_or("grok").to_string();
    let first = date(info.get("createdAt").or_else(|| info.get("created_at")).or_else(|| info.get("startedAt")))
        .or_else(|| mtime(&dir.join("summary.json")))
        .unwrap_or_else(Utc::now);
    let last = date(info.get("updatedAt").or_else(|| info.get("updated_at")).or_else(|| info.get("lastActivityAt")))
        .or_else(|| mtime(&dir.join("updates.jsonl")))
        .or_else(|| mtime(dir))
        .unwrap_or(first);
    let total = std::fs::read_to_string(dir.join("updates.jsonl")).map(|t| last_total_tokens(&t)).unwrap_or(0);
    let project = project_from(&cwd);
    let cost = if total > 0 { total as f64 * crate::base::pricing::price(&model).input / 1e6 } else { 0.0 };
    let rec = SessionRec {
        file: dir.join("summary.json").to_string_lossy().into(),
        session_id: session_id.into(),
        agent: Agent::Grok,
        title: if title.is_empty() { "Grok session".into() } else { title },
        cwd,
        project: project.clone(),
        first,
        last,
        cost,
        tokens: total,
        bytes: folder_bytes(dir),
    };
    let row = (total > 0).then(|| UsageRow::new(Agent::Grok, local_day(last), &model, &project, session_id, total, 0, 0, 0));
    Some((rec, row))
}

pub fn load(home: &Path) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let root = home.join(".grok/sessions");
    let Ok(projects) = std::fs::read_dir(&root) else { return (vec![], vec![]) };
    let (mut rows, mut sessions) = (Vec::new(), Vec::new());
    for p in projects.flatten() {
        if !p.path().is_dir() {
            continue;
        }
        let Ok(ids) = std::fs::read_dir(p.path()) else { continue };
        for id in ids.flatten() {
            if !id.path().join("summary.json").exists() {
                continue;
            }
            if let Some((s, r)) = parse_dir(&id.path(), &id.file_name().to_string_lossy()) {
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
    fn reads_summary_and_last_total() {
        let home = tempfile::tempdir().unwrap();
        let d = home.path().join(".grok/sessions/-proj/0193");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("summary.json"), r#"{"info":{"cwd":"/Users/x/Developer/api","title":"Port the parser","model":"grok-4","createdAt":"2026-12-01T10:00:00Z","updatedAt":"2026-12-01T11:00:00Z"}}"#).unwrap();
        std::fs::write(d.join("updates.jsonl"), "{\"totalTokens\":100}\n{\"totalTokens\":2500000}\nnot json\n").unwrap();
        let (rows, sessions) = load(home.path());
        assert_eq!(rows.len(), 1);
        assert_eq!((sessions[0].title.as_str(), sessions[0].tokens), ("Port the parser", 2_500_000));
        assert!((sessions[0].cost - 7.5).abs() < 1e-9); // 2.5M tokens at Grok's $3 input price
        assert_eq!(rows[0].input, 2_500_000);
    }
    #[test]
    fn no_total_means_no_row() {
        assert_eq!(last_total_tokens("{}\n{\"x\":1}\n"), 0);
    }
}
