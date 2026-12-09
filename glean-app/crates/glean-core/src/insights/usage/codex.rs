//! Codex: `~/.codex/sessions/**/*.jsonl`. Token counts are running totals, so a day's usage is the difference.
use super::*;
use crate::base::parallel::par_map;
use crate::base::project::project_from;
use serde_json::Value;

type Parsed = (Vec<UsageRow>, Option<SessionRec>, Option<(DateTime<Utc>, CodexLimits)>);

pub fn parse_text(text: &str, path: &str, bytes: u64) -> Parsed {
    let (mut cwd, mut sid, mut model, mut title) = (String::new(), String::new(), "gpt-5".to_string(), String::new());
    let mut prev = (0u64, 0u64, 0u64);
    let mut per_day: HashMap<NaiveDate, (u64, u64, u64)> = HashMap::new();
    let (mut first, mut last): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = (None, None);
    let mut limits: Option<(DateTime<Utc>, CodexLimits)> = None;
    for line in text.lines() {
        let is_tc = line.contains("\"token_count\"");
        let is_meta = cwd.is_empty() && line.contains("\"session_meta\"");
        let is_ctx = line.contains("\"turn_context\"");
        let is_user = title.is_empty() && line.contains("\"role\":\"user\"");
        if !(is_tc || is_meta || is_ctx || is_user) {
            continue;
        }
        let Ok(o) = serde_json::from_str::<Value>(line) else { continue };
        let Some(p) = o.get("payload").filter(|p| p.is_object()) else { continue };
        let date = o.get("timestamp").and_then(Value::as_str).and_then(parse_ts);
        if is_meta {
            cwd = p.get("cwd").and_then(Value::as_str).unwrap_or("").into();
            sid = p.get("id").and_then(Value::as_str).unwrap_or("").into();
        }
        if is_ctx {
            if let Some(m) = p.get("model").and_then(Value::as_str) {
                model = m.into();
            }
        }
        if is_user && p.get("type").and_then(Value::as_str) == Some("message") && p.get("role").and_then(Value::as_str) == Some("user") {
            if let Some(t) = p.pointer("/content/0/text").and_then(Value::as_str) {
                let t = t.trim();
                if !t.starts_with('<') && !t.starts_with('#') && !t.is_empty() {
                    title = t.replace('\n', " ").chars().take(100).collect();
                }
            }
        }
        if !is_tc || p.get("type").and_then(Value::as_str) != Some("token_count") {
            continue;
        }
        let Some(d) = date else { continue };
        first = Some(first.map_or(d, |f| f.min(d)));
        last = Some(last.map_or(d, |f| f.max(d)));
        if let Some(tot) = p.pointer("/info/total_token_usage") {
            let n = |k: &str| tot.get(k).and_then(Value::as_u64).unwrap_or(0);
            let cur = (n("input_tokens"), n("cached_input_tokens"), n("output_tokens"));
            if cur.0 >= prev.0 {
                let a = per_day.entry(local_day(d)).or_default();
                a.0 += cur.0 - prev.0;
                a.1 += cur.1.saturating_sub(prev.1);
                a.2 += cur.2.saturating_sub(prev.2);
                prev = cur;
            }
        }
        if let Some(rl) = p.get("rate_limits") {
            let g = |w: &str, k: &str| rl.get(w).and_then(|x| x.get(k)).and_then(Value::as_f64);
            if let (Some(pp), Some(sp), Some(pre), Some(sre)) =
                (g("primary", "used_percent"), g("secondary", "used_percent"), g("primary", "resets_at"), g("secondary", "resets_at"))
            {
                if limits.as_ref().is_none_or(|l| d > l.0) {
                    if let (Some(pr), Some(se)) = (from_secs(pre as i64), from_secs(sre as i64)) {
                        limits = Some((d, CodexLimits { primary_pct: pp, primary_resets: pr, weekly_pct: sp, weekly_resets: se }));
                    }
                }
            }
        }
    }
    let (Some(first), Some(last)) = (first, last) else { return (vec![], None, limits) };
    let proj = project_from(&cwd);
    let rows: Vec<UsageRow> = per_day
        .into_iter()
        .map(|(day, a)| UsageRow::new(Agent::Codex, day, &model, &proj, &sid, a.0.saturating_sub(a.1), a.2, a.1, 0))
        .collect();
    let info = SessionRec {
        file: path.into(),
        session_id: sid,
        agent: Agent::Codex,
        title: if title.is_empty() { "Codex session".into() } else { title },
        cwd,
        project: proj,
        first,
        last,
        cost: rows.iter().map(|r| r.cost()).sum(),
        tokens: rows.iter().map(|r| r.tokens()).sum(),
        bytes,
    };
    (rows, Some(info), limits)
}

pub fn load(root: &Path, days: i64) -> (Vec<UsageRow>, Vec<SessionRec>, Option<CodexLimits>) {
    let files = recent_jsonl(root, days);
    let parsed = par_map(&files, crate::base::parallel::cores(), |p| {
        cached("codex", p, file_sig(p), || {
            let text = std::fs::read(p).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
            parse_text(&text, &p.to_string_lossy(), file_size(p))
        })
    });
    let (mut rows, mut sessions, mut newest) = (Vec::new(), Vec::new(), None::<(DateTime<Utc>, CodexLimits)>);
    for p in parsed {
        rows.extend(p.0.iter().cloned());
        if let Some(i) = &p.1 {
            sessions.push(i.clone());
        }
        if let Some(l) = p.2 {
            if newest.is_none_or(|n| l.0 > n.0) {
                newest = Some(l);
            }
        }
    }
    (rows, sessions, newest.map(|n| n.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn differences_running_totals_per_day_and_reads_limits() {
        let l = |ts: &str, i: u64, c: u64, o: u64| {
            format!(
                r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{i},"cached_input_tokens":{c},"output_tokens":{o}}}}},"rate_limits":{{"primary":{{"used_percent":12.5,"resets_at":1893456000}},"secondary":{{"used_percent":3,"resets_at":1893999999}}}}}}}}"#
            )
        };
        let text = format!(
            "{}\n{}\n{}\n{}\n{}\n",
            r#"{"timestamp":"2026-12-01T09:00:00Z","type":"session_meta","payload":{"id":"abc","cwd":"/Users/x/Developer/api"}}"#,
            r#"{"timestamp":"2026-12-01T09:00:01Z","type":"turn_context","payload":{"model":"gpt-5-codex"}}"#,
            r#"{"timestamp":"2026-12-01T09:00:02Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"add retries"}]}}"#,
            l("2026-12-01T12:00:00Z", 1000, 400, 50),
            l("2026-12-01T12:05:00Z", 1500, 900, 80)
        );
        let (rows, info, lim) = parse_text(&text, "/f.jsonl", 10);
        let info = info.unwrap();
        assert_eq!((info.title.as_str(), info.project.as_str(), info.session_id.as_str()), ("add retries", "api", "abc"));
        let (i, c, o) = rows.iter().fold((0, 0, 0), |a, r| (a.0 + r.input, a.1 + r.cache_read, a.2 + r.output));
        assert_eq!((i, c, o), (600, 900, 80)); // 1500 total input minus 900 cached
        assert_eq!(rows[0].model, "gpt-5-codex");
        assert_eq!(lim.unwrap().1.primary_pct, 12.5);
    }
}
