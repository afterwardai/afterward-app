//! Cursor Agent: `~/.cursor/chats/<project>/<agentId>/store.db`. Only session metadata is on disk (title, model, time);
//! Cursor records no token or cost accounting, so sessions show zero spend.
use super::*;
use crate::base::project::project_from;
use serde_json::Value;

pub fn load(home: &Path) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let chats = home.join(".cursor/chats");
    let Ok(groups) = std::fs::read_dir(&chats) else { return (vec![], vec![]) };
    let workers = worker_map(home);
    let mut sessions = Vec::new();
    for g in groups.flatten() {
        let Ok(agents) = std::fs::read_dir(g.path()) else { continue };
        let project_hash = g.file_name().to_string_lossy().to_string();
        for a in agents.flatten() {
            let db = a.path().join("store.db");
            if !db.exists() {
                continue;
            }
            let agent_dir = a.file_name().to_string_lossy().to_string();
            if let Some(s) = parse_chat(&db, &project_hash, &agent_dir, &workers) {
                sessions.push(s);
            }
        }
    }
    (vec![], sessions)
}

/// Meta rows are hex-encoded JSON text.
pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.trim().to_lowercase().into_bytes();
    if !b.len().is_multiple_of(2) {
        return None;
    }
    b.chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()
}

fn parse_chat(path: &Path, project_hash: &str, agent_dir: &str, workers: &HashMap<String, String>) -> Option<SessionRec> {
    let db = open_ro(path)?;
    let hex: String = db.query_row("SELECT value FROM meta WHERE key = '0'", [], |r| Ok(sql_text(r, 0))).ok()?;
    let obj: Value = serde_json::from_slice(&hex_decode(&hex)?).ok()?;
    let agent_id = obj.get("agentId").and_then(Value::as_str).map(String::from).unwrap_or_else(|| agent_dir.to_string());
    let name = obj.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let created_ms = obj.get("createdAt").and_then(Value::as_f64).unwrap_or(0.0);
    let modified = mtime(path);
    let created = if created_ms > 0.0 { from_ms(created_ms) } else { None }.or(modified).unwrap_or_else(Utc::now);
    let cwd = workers.get(&agent_id).cloned().unwrap_or_default();
    let project = if cwd.is_empty() { project_hash.to_string() } else { project_from(&cwd) };
    Some(SessionRec {
        file: format!("{}#{agent_id}", path.display()),
        session_id: agent_id,
        agent: Agent::Cursor,
        title: if name.is_empty() { "Cursor session".into() } else { name },
        cwd,
        project,
        first: created,
        last: modified.unwrap_or(created),
        cost: 0.0,
        tokens: 0,
        bytes: file_size(path),
    })
}

/// `~/.cursor/agent-cli-state.json` maps display names ("~/Developer/foo @ Machine") to agent ids; invert it.
fn worker_map(home: &Path) -> HashMap<String, String> {
    let Ok(text) = std::fs::read_to_string(home.join(".cursor/agent-cli-state.json")) else { return HashMap::new() };
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return HashMap::new() };
    let mut out = HashMap::new();
    for (display, id) in v.get("workerIdsByDisplayName").and_then(Value::as_object).into_iter().flatten() {
        let Some(id) = id.as_str() else { continue };
        let mut p = display.as_str();
        if let Some(i) = p.find(" @ ") {
            p = &p[..i];
        }
        let p = if let Some(rest) = p.strip_prefix("~/") { format!("{}/{rest}", home.display()) } else { p.to_string() };
        out.insert(id.to_string(), p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_roundtrip() {
        assert_eq!(hex_decode("7b7d").unwrap(), b"{}");
        assert!(hex_decode("zz").is_none() && hex_decode("abc").is_none());
    }
    #[test]
    fn reads_chat_meta() {
        let home = tempfile::tempdir().unwrap();
        let d = home.path().join(".cursor/chats/proj/agent1");
        std::fs::create_dir_all(&d).unwrap();
        let c = rusqlite::Connection::open(d.join("store.db")).unwrap();
        c.execute_batch("CREATE TABLE meta (key TEXT, value TEXT);").unwrap();
        let json = r#"{"agentId":"agent1","name":"Fix flaky test","createdAt":1764590000000,"lastUsedModel":"gpt-5"}"#;
        let hex: String = json.bytes().map(|b| format!("{b:02x}")).collect();
        c.execute("INSERT INTO meta VALUES ('0', ?1)", [hex]).unwrap();
        drop(c);
        std::fs::write(
            home.path().join(".cursor/agent-cli-state.json"),
            r#"{"workerIdsByDisplayName":{"~/Developer/billing @ Mac":"agent1"}}"#,
        )
        .unwrap();
        let (rows, s) = load(home.path());
        assert!(rows.is_empty());
        assert_eq!((s[0].title.as_str(), s[0].project.as_str(), s[0].tokens), ("Fix flaky test", "billing", 0));
    }
}
