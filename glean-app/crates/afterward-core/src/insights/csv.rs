//! CSV export of spend. The UI saves the returned text through a Blob download.
use super::usage::{Agent, UsageRow};
use chrono::NaiveDate;
use std::collections::BTreeMap;

/// Quote when needed, and neutralise spreadsheet formulas in free text such as project names.
fn field(s: &str) -> String {
    let formula = s.starts_with(['=', '+', '@']) || (s.starts_with('-') && s.parse::<f64>().is_err());
    if formula || s.contains([',', '"', '\n', '\r']) {
        format!("\"{}{}\"", if formula { "'" } else { "" }, s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// One line per day, agent, model and project. Money is USD at public list prices unless the agent reported its own cost.
pub fn export(rows: &[&UsageRow]) -> String {
    #[derive(Default)]
    struct A {
        sessions: std::collections::BTreeSet<String>,
        input: u64,
        output: u64,
        cache_read: u64,
        cache_write: u64,
        cost: f64,
    }
    let mut by: BTreeMap<(NaiveDate, Agent, String, String), A> = BTreeMap::new();
    for r in rows {
        let a = by.entry((r.day, r.agent, r.model.clone(), r.project.clone())).or_default();
        a.sessions.insert(r.session.clone());
        a.input += r.input;
        a.output += r.output;
        a.cache_read += r.cache_read;
        a.cache_write += r.cache_write;
        a.cost += r.cost();
    }
    let mut out =
        String::from("date,agent,model,project,sessions,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,cost_usd\n");
    for ((day, agent, model, project), a) in by {
        out.push_str(&format!(
            "{day},{},{},{},{},{},{},{},{},{:.4}\n",
            agent.name(),
            field(&model),
            field(&project),
            a.sessions.len(),
            a.input,
            a.output,
            a.cache_read,
            a.cache_write,
            a.cost
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn groups_and_escapes() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let a = UsageRow::new(Agent::Claude, d, "claude-sonnet-5-5", "my,proj", "s1", 1_000_000, 0, 0, 0);
        let b = UsageRow::new(Agent::Claude, d, "claude-sonnet-5-5", "my,proj", "s2", 0, 1_000_000, 0, 0);
        let c = UsageRow::new(Agent::Codex, d, "gpt-5", "=cmd()", "s3", 1_000_000, 0, 0, 0);
        let csv = export(&[&a, &b, &c]);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "date,agent,model,project,sessions,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,cost_usd");
        assert_eq!(lines[1], "2026-12-01,Claude Code,claude-sonnet-5-5,\"my,proj\",2,1000000,1000000,0,0,18.0000");
        assert_eq!(lines[2], "2026-12-01,Codex,gpt-5,\"'=cmd()\",1,1000000,0,0,0,1.2500");
        assert_eq!(lines.len(), 3);
    }
}
