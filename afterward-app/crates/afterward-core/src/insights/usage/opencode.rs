//! OpenCode: `~/.local/share/opencode/opencode.db` (SQLite, read-only).
//! A provider-reported positive `cost` becomes the row's `cost_override`; otherwise the cost is estimated from tokens.
use super::*;
use crate::base::project::project_from;

pub fn db_path(home: &Path) -> PathBuf {
    home.join(".local/share/opencode/opencode.db")
}

pub fn load(home: &Path) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let p = db_path(home);
    if !p.exists() {
        return (vec![], vec![]);
    }
    let r = cached("opencode", &p, file_sig(&p), || read(&p));
    (r.0.clone(), r.1.clone())
}

struct S {
    directory: String,
    title: String,
}

pub fn read(path: &Path) -> (Vec<UsageRow>, Vec<SessionRec>) {
    let Some(db) = open_ro(path) else { return (vec![], vec![]) };
    let mut sessions: HashMap<String, S> = HashMap::new();
    if let Ok(mut st) = db.prepare("SELECT id, COALESCE(directory, ''), COALESCE(title, '') FROM session_v2") {
        if let Ok(it) = st.query_map([], |r| Ok((sql_text(r, 0), S { directory: sql_text(r, 1), title: sql_text(r, 2) }))) {
            for x in it.flatten() {
                sessions.insert(x.0, x.1);
            }
        }
    }
    let sql = "SELECT session_id, type, time_created,
        json_extract(data, '$.model.id'), json_extract(data, '$.model.providerID'),
        json_extract(data, '$.tokens.input'), json_extract(data, '$.tokens.output'), json_extract(data, '$.tokens.reasoning'),
        json_extract(data, '$.tokens.cache.read'), json_extract(data, '$.tokens.cache.write'),
        json_extract(data, '$.cost'), json_extract(data, '$.metadata.displayText'), json_extract(data, '$.text')
        FROM session_message WHERE type IN ('user', 'assistant') ORDER BY session_id, seq";
    let mut rows: Vec<UsageRow> = Vec::new();
    let mut title: HashMap<String, String> = HashMap::new();
    let mut span: HashMap<String, (DateTime<Utc>, DateTime<Utc>)> = HashMap::new();
    let mut cost: HashMap<String, f64> = HashMap::new();
    let mut toks: HashMap<String, u64> = HashMap::new();
    if let Ok(mut st) = db.prepare(sql) {
        if let Ok(mut q) = st.query([]) {
            while let Ok(Some(r)) = q.next() {
                let sid = sql_text(r, 0);
                let kind = sql_text(r, 1);
                let Some(when) = from_ms(sql_int(r, 2) as f64) else { continue };
                let e = span.entry(sid.clone()).or_insert((when, when));
                e.0 = e.0.min(when);
                e.1 = e.1.max(when);
                if kind == "user" {
                    if !title.contains_key(&sid) {
                        let (dt, tx) = (sql_text(r, 11), sql_text(r, 12));
                        let cand = if dt.is_empty() { tx } else { dt };
                        let cand = cand.trim();
                        if !cand.is_empty() && !cand.starts_with('<') {
                            if let Some(c) = clean_title(cand) {
                                title.insert(sid.clone(), c);
                            }
                        }
                    }
                    continue;
                }
                let (input, output) = (sql_int(r, 5).max(0) as u64, sql_int(r, 6).max(0) as u64);
                let (cr, cw) = (sql_int(r, 8).max(0) as u64, sql_int(r, 9).max(0) as u64);
                let provider_cost = sql_real(r, 10).unwrap_or(0.0);
                if input + output + cr + cw == 0 {
                    continue;
                }
                let dir = sessions.get(&sid).map(|s| s.directory.as_str()).unwrap_or("");
                let (model, prov) = (sql_text(r, 3), sql_text(r, 4));
                let full = if prov.is_empty() { model } else { format!("{prov}/{model}") };
                let mut row = UsageRow::new(Agent::OpenCode, local_day(when), &full, &project_from(dir), &sid, input, output, cr, cw);
                if provider_cost > 0.0 {
                    row.cost_override = Some(provider_cost);
                }
                *cost.entry(sid.clone()).or_default() += row.cost();
                *toks.entry(sid.clone()).or_default() += row.tokens();
                rows.push(row);
            }
        }
    }
    let db_size = file_size(path);
    let per = db_size / span.len().max(1) as u64;
    let mut out = Vec::new();
    for (id, s) in &sessions {
        let Some((first, last)) = span.get(id).copied() else { continue };
        out.push(SessionRec {
            file: format!("{}#{id}", path.display()),
            session_id: id.clone(),
            agent: Agent::OpenCode,
            title: title.get(id).cloned().unwrap_or_else(|| if s.title.is_empty() { "OpenCode session".into() } else { s.title.clone() }),
            cwd: s.directory.clone(),
            project: project_from(&s.directory),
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
    fn reads_a_synthetic_db() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("opencode.db");
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute_batch(
            "CREATE TABLE session_v2 (id TEXT, slug TEXT, directory TEXT, title TEXT, agent TEXT, time_created INT, time_updated INT);
            CREATE TABLE session_message (id TEXT, session_id TEXT, type TEXT, seq INT, time_created INT, time_updated INT, data TEXT);
            INSERT INTO session_v2 VALUES ('s1','a','/Users/x/Developer/afterward','Scratch','build',1,1);
            INSERT INTO session_v2 VALUES ('s2','b','/x','Empty','build',1,1);",
        )
        .unwrap();
        c.execute(
            "INSERT INTO session_message VALUES ('m1','s1','user',1,1764590000000,0,?1)",
            [r#"{"text":"add a search box","metadata":{"displayText":"add a search box"}}"#],
        )
        .unwrap();
        c.execute("INSERT INTO session_message VALUES ('m2','s1','assistant',2,1764590060000,0,?1)", [r#"{"model":{"id":"claude-sonnet-5-5","providerID":"anthropic"},"tokens":{"input":1000,"output":200,"cache":{"read":5000,"write":0}},"cost":0.5}"#]).unwrap();
        c.execute(
            "INSERT INTO session_message VALUES ('m3','s1','assistant',3,1764590090000,0,?1)",
            [r#"{"model":{"id":"gpt-5"},"tokens":{"input":0,"output":0}}"#],
        )
        .unwrap();
        drop(c);
        let (rows, sessions) = read(&p);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].model, "anthropic/claude-sonnet-5-5");
        assert!((rows[0].cost() - 0.5).abs() < 1e-9);
        assert_eq!(sessions.len(), 1);
        assert_eq!((sessions[0].title.as_str(), sessions[0].project.as_str()), ("add a search box", "afterward"));
    }
    #[test]
    fn missing_db_is_empty() {
        assert!(load(Path::new("/definitely/not/here")).0.is_empty());
    }
}
