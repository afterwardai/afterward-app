//! Goose: `~/.local/share/goose/sessions/sessions.db`. Its `usage_ledger` has one row per LLM call, with cost when known.
use super::*;
use crate::base::project::project_from;
use serde_json::Value;

pub fn db_path(home: &Path) -> PathBuf {
    home.join(".local/share/goose/sessions/sessions.db")
}

pub fn load(home: &Path) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let p = db_path(home);
    if !p.exists() {
        return (vec![], vec![]);
    }
    // The WAL changes without the main file changing, so sign the pair.
    let sig = format!("{}|{}", file_sig(&p), file_sig(&PathBuf::from(format!("{}-wal", p.display()))));
    let r = cached("goose", &p, sig, || read(&p));
    (r.0.clone(), r.1.clone())
}

struct G {
    name: String,
    dir: String,
    provider: String,
}

pub fn read(path: &Path) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let Some(db) = open_ro(path) else { return (vec![], vec![]) };
    let mut sess: HashMap<String, G> = HashMap::new();
    if let Ok(mut st) = db.prepare("SELECT id, COALESCE(name, ''), COALESCE(working_dir, ''), COALESCE(provider_name, '') FROM sessions") {
        if let Ok(it) =
            st.query_map([], |r| Ok((sql_text(r, 0), G { name: sql_text(r, 1), dir: sql_text(r, 2), provider: sql_text(r, 3) })))
        {
            for x in it.flatten() {
                sess.insert(x.0, x.1);
            }
        }
    }
    let mut title: HashMap<String, String> = HashMap::new();
    let mut span: HashMap<String, (DateTime<Utc>, DateTime<Utc>)> = HashMap::new();
    let note = |span: &mut HashMap<String, (DateTime<Utc>, DateTime<Utc>)>, sid: &str, ts: DateTime<Utc>| {
        let e = span.entry(sid.to_string()).or_insert((ts, ts));
        e.0 = e.0.min(ts);
        e.1 = e.1.max(ts);
    };
    if let Ok(mut st) = db.prepare("SELECT session_id, role, content_json, created_timestamp FROM messages ORDER BY session_id, id") {
        if let Ok(mut q) = st.query([]) {
            while let Ok(Some(r)) = q.next() {
                let (sid, role) = (sql_text(r, 0), sql_text(r, 1));
                if let Some(ts) = from_secs(sql_int(r, 3)) {
                    note(&mut span, &sid, ts);
                }
                if role != "user" || title.contains_key(&sid) {
                    continue;
                }
                let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&sql_text(r, 2)) else { continue };
                let Some(t) =
                    arr.iter().find(|b| b.get("type").and_then(Value::as_str) == Some("text")).and_then(|b| b.get("text")?.as_str())
                else {
                    continue;
                };
                let t = t.trim();
                if t.starts_with('<') {
                    continue;
                }
                if let Some(c) = clean_title(t) {
                    title.insert(sid, c);
                }
            }
        }
    }
    let mut rows = Vec::new();
    let mut cost: HashMap<String, f64> = HashMap::new();
    let mut toks: HashMap<String, u64> = HashMap::new();
    let ledger = "SELECT session_id, created_timestamp, COALESCE(model, ''), COALESCE(input_tokens, 0), COALESCE(output_tokens, 0),
        COALESCE(cache_read_tokens, 0), COALESCE(cache_write_tokens, 0), cost FROM usage_ledger WHERE COALESCE(is_compaction, 0) = 0";
    if let Ok(mut st) = db.prepare(ledger) {
        if let Ok(mut q) = st.query([]) {
            while let Ok(Some(r)) = q.next() {
                let sid = sql_text(r, 0);
                let Some(ts) = from_secs(sql_int(r, 1)) else { continue };
                let model = sql_text(r, 2);
                let (i, o, cr, cw) =
                    (sql_int(r, 3).max(0) as u64, sql_int(r, 4).max(0) as u64, sql_int(r, 5).max(0) as u64, sql_int(r, 6).max(0) as u64);
                let c = sql_real(r, 7).unwrap_or(0.0);
                if i + o + cr + cw == 0 {
                    continue;
                }
                let g = sess.get(&sid);
                let provider = g.map(|g| g.provider.as_str()).unwrap_or("");
                let full = if provider.is_empty() || model.contains('/') { model } else { format!("{provider}/{model}") };
                note(&mut span, &sid, ts);
                let mut row = UsageRow::new(
                    Agent::Goose,
                    local_day(ts),
                    &full,
                    &project_from(g.map(|g| g.dir.as_str()).unwrap_or("")),
                    &sid,
                    i,
                    o,
                    cr,
                    cw,
                );
                if c > 0.0 {
                    row.cost_override = Some(c);
                }
                *cost.entry(sid.clone()).or_default() += row.cost();
                *toks.entry(sid).or_default() += row.tokens();
                rows.push(row);
            }
        }
    }
    let per = file_size(path) / sess.len().max(1) as u64;
    let mut out = Vec::new();
    for (id, g) in &sess {
        let Some((first, last)) = span.get(id).copied() else { continue };
        out.push(SessionRec {
            file: format!("{}#{id}", path.display()),
            session_id: id.clone(),
            agent: Agent::Goose,
            title: title.get(id).cloned().unwrap_or_else(|| if g.name.is_empty() { "Goose session".into() } else { g.name.clone() }),
            cwd: g.dir.clone(),
            project: project_from(&g.dir),
            first,
            last,
            cost: cost.get(id).copied().unwrap_or(0.0),
            tokens: toks.get(id).copied().unwrap_or(0),
            bytes: per,
        });
    }
    (rows, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_ledger_cost_and_prompt_titles() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sessions.db");
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute_batch(r#"CREATE TABLE sessions (id TEXT, name TEXT, working_dir TEXT, provider_name TEXT, model_config_json TEXT);
            CREATE TABLE messages (id INTEGER, session_id TEXT, role TEXT, content_json TEXT, created_timestamp INT);
            CREATE TABLE usage_ledger (session_id TEXT, created_timestamp INT, model TEXT, input_tokens INT, output_tokens INT, cache_read_tokens INT, cache_write_tokens INT, cost REAL, is_compaction INT);
            INSERT INTO sessions VALUES ('g1','Named','/Users/x/Developer/api','anthropic','{}');
            INSERT INTO messages VALUES (1,'g1','user','[{"type":"text","text":"<turn-context>x</turn-context>"}]',1764590000);
            INSERT INTO messages VALUES (2,'g1','user','[{"type":"text","text":"write the migration"}]',1764590010);
            INSERT INTO usage_ledger VALUES ('g1',1764590020,'claude-sonnet-5-5',100,50,0,0,0.02,0);
            INSERT INTO usage_ledger VALUES ('g1',1764590030,'claude-sonnet-5-5',900,50,0,0,NULL,1);"#).unwrap();
        drop(c);
        let (rows, sessions) = read(&p);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].model, "anthropic/claude-sonnet-5-5");
        assert!((rows[0].cost() - 0.02).abs() < 1e-9);
        assert_eq!((sessions[0].title.as_str(), sessions[0].project.as_str()), ("write the migration", "api"));
    }
}
