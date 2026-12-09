//! Pi: `~/.pi/agent/sessions/**/*.jsonl`. One `message` line per turn; assistant turns carry usage and Pi's own USD cost.
use super::*;
use crate::base::parallel::par_map;
use crate::base::project::project_from;
use serde_json::Value;

pub fn parse_text(text: &str, path: &str, bytes: u64) -> (Vec<UsageRow>, Option<SessionRec>) {
    let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let (mut cwd, mut sid, mut title) = (String::new(), stem, String::new());
    let mut rows: Vec<UsageRow> = Vec::new();
    let (mut first, mut last): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = (None, None);
    for line in text.lines() {
        let is_usage = line.contains("\"usage\"");
        let is_user = title.is_empty() && line.contains("\"role\":\"user\"");
        let is_session = cwd.is_empty() && line.contains("\"type\":\"session\"");
        if !(is_usage || is_user || is_session) {
            continue;
        }
        let Ok(o) = serde_json::from_str::<Value>(line) else { continue };
        if is_session {
            cwd = o.get("cwd").and_then(Value::as_str).unwrap_or("").into();
            if let Some(i) = o.get("id").and_then(Value::as_str) {
                sid = i.into();
            }
        }
        let Some(m) = o.get("message") else { continue };
        if is_user && m.get("role").and_then(Value::as_str) == Some("user") {
            let t = match m.get("content") {
                Some(Value::String(s)) => Some(s.clone()),
                Some(Value::Array(a)) => a
                    .iter()
                    .find(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                    .and_then(|b| b.get("text")?.as_str().map(String::from)),
                _ => None,
            };
            if let Some(t) = t {
                let t = t.trim().to_string();
                if !t.is_empty() {
                    if let Some(c) = clean_title(&t) {
                        title = c;
                    }
                }
            }
        }
        if m.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let (Some(u), Some(ms)) = (m.get("usage"), m.get("timestamp").and_then(Value::as_f64)) else { continue };
        let Some(d) = from_ms(ms) else { continue };
        first = Some(first.map_or(d, |f| f.min(d)));
        last = Some(last.map_or(d, |f| f.max(d)));
        let cost = u.pointer("/cost/total").and_then(Value::as_f64).unwrap_or(0.0);
        let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
        let mut row = UsageRow::new(
            Agent::Pi,
            local_day(d),
            m.get("model").and_then(Value::as_str).unwrap_or("pi"),
            &project_from(&cwd),
            &sid,
            n("input"),
            n("output"),
            n("cacheRead"),
            n("cacheWrite"),
        );
        row.cost_override = Some(cost);
        rows.push(row);
    }
    let (Some(first), Some(last)) = (first, last) else { return (vec![], None) };
    let info = SessionRec {
        file: path.into(),
        session_id: sid.clone(),
        agent: Agent::Pi,
        title: if title.is_empty() { "Pi session".into() } else { title },
        cwd: cwd.clone(),
        project: project_from(&cwd),
        first,
        last,
        cost: rows.iter().map(|r| r.cost()).sum(),
        tokens: rows.iter().map(|r| r.tokens()).sum(),
        bytes,
    };
    (rows, Some(info))
}

pub fn load(root: &Path, days: i64) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let files = recent_jsonl(root, days);
    let parsed = par_map(&files, crate::base::parallel::cores(), |p| {
        cached("pi", p, file_sig(p), || {
            let text = std::fs::read(p).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
            parse_text(&text, &p.to_string_lossy(), file_size(p))
        })
    });
    let (mut rows, mut sessions) = (Vec::new(), Vec::new());
    for p in parsed {
        rows.extend(p.0.iter().cloned());
        if let Some(i) = &p.1 {
            sessions.push(i.clone());
        }
    }
    (rows, sessions)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_reported_cost() {
        let text = concat!(
            "{\"type\":\"session\",\"id\":\"p1\",\"cwd\":\"/Users/x/Developer/web\"}\n",
            "{\"message\":{\"role\":\"user\",\"content\":\"tidy the nav\"}}\n",
            "{\"message\":{\"role\":\"assistant\",\"model\":\"some-model\",\"timestamp\":1764590000000,\"usage\":{\"input\":100,\"output\":50,\"cacheRead\":10,\"cacheWrite\":0,\"cost\":{\"total\":0.25}}}}\n");
        let (rows, info) = parse_text(text, "/x/p1.jsonl", 3);
        assert_eq!(rows.len(), 1);
        assert!((rows[0].cost() - 0.25).abs() < 1e-9);
        assert_eq!(rows[0].family(), "Pi");
        let i = info.unwrap();
        assert_eq!((i.title.as_str(), i.project.as_str(), i.session_id.as_str()), ("tidy the nav", "web", "p1"));
    }
}
