//! Aider: per-repo `.aider.chat.history.md`. After each turn Aider appends `> Tokens: ...` and `> Cost: $x message, $y session.`
//! lines (cost computed by litellm), which are the source of truth for spend.
use super::*;

pub const HISTORY: &str = ".aider.chat.history.md";
const ROOTS: [&str; 10] = ["Developer", "Projects", "code", "src", "dev", "work", "repos", "GitHub", "Documents/GitHub", "Sites"];

/// Histories one or two levels under each project root (`root/repo/` and `root/user/repo/`).
pub fn find(home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for r in ROOTS {
        let Ok(entries) = std::fs::read_dir(home.join(r)) else { continue };
        for e in entries.flatten() {
            let direct = e.path().join(HISTORY);
            if direct.exists() {
                out.push(direct);
                continue;
            }
            let Ok(sub) = std::fs::read_dir(e.path()) else { continue };
            for s in sub.flatten() {
                let p = s.path().join(HISTORY);
                if p.exists() {
                    out.push(p);
                }
            }
        }
    }
    out
}

pub fn load(home: &Path) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let (mut rows, mut sessions) = (Vec::new(), Vec::new());
    for p in find(home) {
        let Ok(bytes) = std::fs::read(&p) else { continue };
        let meta = std::fs::metadata(&p).ok();
        let last = meta.as_ref().and_then(|m| m.modified().ok()).map(DateTime::<Utc>::from).unwrap_or_else(Utc::now);
        let first = meta.as_ref().and_then(|m| m.created().ok()).map(DateTime::<Utc>::from).unwrap_or(last);
        if let Some((s, r)) = parse(&String::from_utf8_lossy(&bytes), &p, first, last, bytes.len() as u64) {
            sessions.push(s);
            rows.extend(r);
        }
    }
    (rows, sessions)
}

pub fn parse(text: &str, path: &Path, first: DateTime<Utc>, last: DateTime<Utc>, bytes: u64) -> Option<(SessionRec, Option<UsageRow>)> {
    let (mut title, mut model) = (String::new(), "aider".to_string());
    let (mut sent_total, mut recv_total) = (0u64, 0u64);
    let (mut session_cost, mut last_msg_cost) = (0.0f64, 0.0f64);
    for line in text.lines() {
        if title.is_empty() {
            if let Some(t) = line.strip_prefix("#### ") {
                let t = t.trim();
                if !t.is_empty() && !t.starts_with('/') {
                    title = t.chars().take(100).collect();
                }
            }
        }
        if line.starts_with("# aider chat started") {
            if let Some(i) = line.find("with model ") {
                let rest = line[i + "with model ".len()..].trim();
                if !rest.is_empty() {
                    model = rest.into();
                }
            }
        }
        if line.starts_with("> Tokens:") || line.starts_with("> **Tokens:**") {
            let (s, r) = parse_token_line(line);
            sent_total = sent_total.max(s);
            recv_total = recv_total.max(r);
        }
        if line.starts_with("> Cost:") || line.starts_with("> **Cost:**") {
            let (m, s) = parse_cost_line(line);
            if m > 0.0 {
                last_msg_cost = m;
            }
            if s > 0.0 {
                session_cost = session_cost.max(s);
            }
        }
    }
    let cwd = path.parent()?.to_string_lossy().to_string();
    let project = path.parent()?.file_name()?.to_string_lossy().to_string();
    let total = sent_total + recv_total;
    let sid = format!("aider-{project}");
    let rec = SessionRec {
        file: path.to_string_lossy().into(),
        session_id: sid.clone(),
        agent: Agent::Aider,
        title: if title.is_empty() { format!("Aider chat in {project}") } else { title },
        cwd,
        project: project.clone(),
        first,
        last,
        cost: session_cost,
        tokens: total,
        bytes,
    };
    let row = (total > 0).then(|| {
        let mut r = UsageRow::new(Agent::Aider, local_day(last), &model, &project, &sid, sent_total, recv_total, 0, 0);
        r.cost_override = if session_cost > 0.0 {
            Some(session_cost)
        } else if last_msg_cost > 0.0 {
            Some(last_msg_cost)
        } else {
            None
        };
        r
    });
    Some((rec, row))
}

/// `> Tokens: 5.4k sent, 180 cache write, 1.4k cache hit, 320 received.` -> (sent, received)
pub fn parse_token_line(line: &str) -> (u64, u64) {
    (extract_count(line, "sent"), extract_count(line, "received"))
}
/// `> Cost: $0.42 message, $12.34 session.` -> (message, session)
pub fn parse_cost_line(line: &str) -> (f64, f64) {
    (extract_dollars(line, "message"), extract_dollars(line, "session"))
}

fn extract_count(line: &str, label: &str) -> u64 {
    let Some(i) = line.find(label) else { return 0 };
    let mut buf: Vec<char> = Vec::new();
    let mut saw_digit = false;
    for c in line[..i].chars().rev() {
        if c.is_whitespace() || c == ',' {
            if saw_digit && !buf.is_empty() {
                continue;
            }
            if !buf.is_empty() {
                break;
            }
            continue;
        }
        if c.is_numeric() || matches!(c, '.' | 'k' | 'K' | 'm' | 'M') {
            buf.push(c);
            saw_digit = saw_digit || c.is_numeric();
        } else if saw_digit {
            break;
        }
    }
    let token: String = buf.into_iter().rev().filter(|c| *c != ',').collect();
    expand_count(&token).unwrap_or(0)
}

fn extract_dollars(line: &str, label: &str) -> f64 {
    let Some(i) = line.find(label) else { return 0.0 };
    let prefix = &line[..i];
    let Some(d) = prefix.rfind('$') else { return 0.0 };
    prefix[d + 1..].chars().take_while(|c| c.is_numeric() || *c == '.').collect::<String>().parse().unwrap_or(0.0)
}

/// "5.4k" -> 5400, "2.1M" -> 2100000, "123" -> 123.
pub fn expand_count(token: &str) -> Option<u64> {
    let lower = token.to_lowercase();
    if let Some(v) = lower.strip_suffix('k') {
        return v.parse::<f64>().ok().map(|v| (v * 1_000.0) as u64);
    }
    if let Some(v) = lower.strip_suffix('m') {
        return v.parse::<f64>().ok().map(|v| (v * 1_000_000.0) as u64);
    }
    lower.parse::<u64>().ok().or_else(|| lower.parse::<f64>().ok().map(|v| v as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn token_and_cost_lines() {
        assert_eq!(parse_token_line("> Tokens: 5.4k sent, 180 cache write, 1.4k cache hit, 320 received."), (5400, 320));
        assert_eq!(parse_token_line("> Tokens: 12,345 sent, 2.1M received."), (12345, 2_100_000));
        assert_eq!(parse_cost_line("> Cost: $0.42 message, $12.34 session."), (0.42, 12.34));
        assert_eq!(parse_cost_line("> Tokens: nothing"), (0.0, 0.0));
        assert_eq!(expand_count("1.5K"), Some(1500));
        assert_eq!(expand_count("x"), None);
    }
    #[test]
    fn parses_a_history_file() {
        let t = "# aider chat started at 2026-12-01 10:12 with model gpt-5\n\n#### /add src/a.rs\n#### add retries to the client\n\n> Tokens: 5.4k sent, 320 received.\n> Cost: $0.10 message, $0.30 session.\n> Tokens: 9k sent, 800 received.\n> Cost: $0.20 message, $0.55 session.\n";
        let now = Utc::now();
        let (s, row) = parse(t, Path::new("/Users/x/Developer/api/.aider.chat.history.md"), now, now, 10).unwrap();
        assert_eq!((s.title.as_str(), s.project.as_str(), s.tokens), ("add retries to the client", "api", 9800));
        let r = row.unwrap();
        assert_eq!((r.model.as_str(), r.input, r.output), ("gpt-5", 9000, 800));
        assert!((r.cost() - 0.55).abs() < 1e-9);
    }
    #[test]
    fn finds_histories_two_levels_deep() {
        let home = tempfile::tempdir().unwrap();
        for p in ["Developer/a", "Developer/org/b"] {
            std::fs::create_dir_all(home.path().join(p)).unwrap();
            std::fs::write(home.path().join(p).join(HISTORY), "x").unwrap();
        }
        assert_eq!(find(home.path()).len(), 2);
    }
}
