//! The Prompts and Logs pages. Port of Traces/SessionsExtras.swift (the numbers are worked out here, not in the window).
use super::index::Session;
use super::parse::Prompt;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const DAYS: i64 = 30;
pub const MAX_PROMPTS: usize = 20_000;
pub const MAX_LOGS: usize = 5000;

pub fn median(a: &[f64]) -> f64 {
    percentile(a, 0.5)
}
pub fn percentile(a: &[f64], p: f64) -> f64 {
    if a.is_empty() {
        return 0.0;
    }
    let mut s = a.to_vec();
    s.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    s[(((s.len() - 1) as f64 * p + 0.5) as usize).min(s.len() - 1)]
}

fn recent(all: &[Session]) -> impl Iterator<Item = &Session> {
    let cutoff = Utc::now() - chrono::Duration::days(DAYS);
    all.iter().filter(move |s| super::index::read_in_full(s.agent()) && s.last() >= cutoff)
}

// MARK: prompts

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct PromptQuery {
    pub query: String,
    /// newest, longest, replies, tokens, cost
    pub sort: String,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct PromptRow {
    pub id: String,
    pub file: String,
    pub index: usize,
    pub text: String,
    pub project: String,
    pub session: String,
    pub at: DateTime<Utc>,
    pub words: u32,
    pub turns: u32,
    pub seconds: f64,
    pub wait_before: f64,
    pub out_tokens: u64,
    pub in_tokens: u64,
    pub peak_context: u64,
    pub cost: f64,
    #[serde(skip)]
    pub names_file: bool,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Pattern {
    pub file_turns: f64,
    pub plain_turns: f64,
    pub file_n: usize,
    pub plain_n: usize,
    pub median_words: f64,
    pub short_turns: f64,
    pub long_turns: f64,
    pub short_n: usize,
    pub long_n: usize,
}

fn row_of(s: &Session, i: usize, p: &Prompt) -> PromptRow {
    PromptRow {
        id: format!("{}#{i}", s.id()),
        file: s.id().into(),
        index: i,
        text: p.text.clone(),
        project: s.project(),
        session: s.title(),
        at: p.at,
        words: p.words,
        turns: p.turns,
        seconds: p.seconds,
        wait_before: p.wait_before,
        out_tokens: p.out_tokens,
        in_tokens: p.in_tokens,
        peak_context: p.peak_context,
        cost: p.cost,
        names_file: p.names_file,
    }
}

pub fn patterns(rows: &[PromptRow]) -> Pattern {
    let done: Vec<&PromptRow> = rows.iter().filter(|r| r.turns > 0).collect();
    let turns = |f: &dyn Fn(&&PromptRow) -> bool| -> Vec<f64> { done.iter().filter(|r| f(r)).map(|r| r.turns as f64).collect() };
    let file = turns(&|r| r.names_file);
    let plain = turns(&|r| !r.names_file);
    let short = turns(&|r| r.words < 15);
    let long = turns(&|r| r.words > 40);
    Pattern {
        file_turns: median(&file),
        plain_turns: median(&plain),
        file_n: file.len(),
        plain_n: plain.len(),
        median_words: median(&rows.iter().map(|r| r.words as f64).collect::<Vec<_>>()),
        short_turns: median(&short),
        long_turns: median(&long),
        short_n: short.len(),
        long_n: long.len(),
    }
}

pub fn prompts(all: &[Session], q: &PromptQuery) -> Value {
    let mut rows: Vec<PromptRow> = recent(all).flat_map(|s| s.sum.prompts.iter().enumerate().map(move |(i, p)| row_of(s, i, p))).collect();
    rows.sort_by(|a, b| b.at.cmp(&a.at));
    rows.truncate(MAX_PROMPTS);
    let pat = patterns(&rows);
    let ql = q.query.to_lowercase();
    let mut shown: Vec<&PromptRow> =
        rows.iter().filter(|r| ql.is_empty() || r.text.to_lowercase().contains(&ql) || r.project.to_lowercase().contains(&ql)).collect();
    match q.sort.as_str() {
        "longest" => shown.sort_by(|a, b| b.seconds.partial_cmp(&a.seconds).unwrap_or(std::cmp::Ordering::Equal)),
        "replies" => shown.sort_by(|a, b| b.turns.cmp(&a.turns)),
        "tokens" => shown.sort_by(|a, b| (b.out_tokens + b.in_tokens).cmp(&(a.out_tokens + a.in_tokens))),
        "cost" => shown.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal)),
        _ => {}
    }
    let limit = if q.limit == 0 { 200 } else { q.limit.min(1000) };
    let total_cost: f64 = rows.iter().map(|r| r.cost).sum();
    json!({
        "total": rows.len(), "shown": shown.len(), "days": DAYS, "pattern": pat, "total_cost": total_cost,
        "has_more": q.offset + limit < shown.len(),
        "rows": shown.iter().skip(q.offset).take(limit).collect::<Vec<_>>(),
    })
}

// MARK: timeline

const MOST: usize = 600;

#[derive(Debug, Clone, Serialize)]
pub struct Block {
    pub file: String,
    pub title: String,
    pub agent: String,
    pub project: String,
    pub first: i64,
    pub last: i64,
    /// When it was busy, cut to the window. Empty when the log does not say, so only the whole extent is known.
    pub spans: Vec<[i64; 2]>,
    pub cost: f64,
    pub outcome: String,
    pub tone: String,
    pub errors: u32,
}

/// Every session that was alive in the last `hours`, newest first.
pub fn timeline(all: &[Session], hours: i64, now: DateTime<Utc>, states: &super::outcome::States) -> Value {
    let hours = hours.clamp(1, 24 * 30);
    let (from, to) = (now.timestamp() - hours * 3600, now.timestamp());
    let mut found: Vec<&Session> =
        all.iter().filter(|s| s.sum.is_session() && s.sum.first.is_some() && s.last().timestamp() >= from).collect();
    found.sort_by_key(|s| std::cmp::Reverse(s.last()));
    let total = found.len();
    found.truncate(MOST);
    let blocks: Vec<Block> = found
        .into_iter()
        .map(|s| {
            let o = super::history::outcome(s.last(), &s.sum, super::index::read_in_full(s.agent()), states);
            Block {
                file: s.id().into(),
                title: s.title(),
                agent: s.agent().into(),
                project: s.project(),
                first: s.first().timestamp(),
                last: s.last().timestamp(),
                spans: s.sum.spans.iter().filter(|x| x[1] >= from).map(|x| [x[0].max(from), x[1].min(to)]).collect(),
                cost: s.cost(),
                outcome: o.label,
                tone: o.tone,
                errors: s.sum.tool_errors + s.sum.api_errors,
            }
        })
        .collect();
    json!({ "from": from, "to": to, "total": total, "sessions": blocks })
}

// MARK: logs

const SLOTS: usize = 48;
/// How many of a problem's latest occurrences are listed.
const SHOWN: usize = 6;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct LogQuery {
    /// all, warn, error
    pub level: String,
    pub query: String,
    pub project: String,
    /// 1, 7 or 30
    pub days: i64,
    /// "recent" or, by default, most often first
    pub sort: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    pub id: String,
    pub file: String,
    pub at: DateTime<Utc>,
    pub level: String,
    pub project: String,
    pub session: String,
    pub message: String,
    pub tool: String,
    pub what: String,
    pub why: String,
}

/// One problem, however many times it happened.
#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub key: String,
    pub level: String,
    pub title: String,
    pub why: String,
    pub count: usize,
    pub sessions: usize,
    pub projects: Vec<String>,
    pub first: DateTime<Utc>,
    pub last: DateTime<Utc>,
    pub recent: Vec<LogLine>,
}

pub fn all_lines(all: &[Session]) -> Vec<LogLine> {
    let mut lines: Vec<LogLine> = recent(all)
        .flat_map(|s| {
            s.sum.events.iter().map(move |e| LogLine {
                id: format!("{}{}", s.id(), e.id),
                file: s.id().into(),
                at: e.at,
                level: e.level.clone(),
                project: s.project(),
                session: s.title(),
                message: e.message.clone(),
                tool: e.tool.clone(),
                what: e.what.clone(),
                why: e.why.clone(),
            })
        })
        .collect();
    lines.sort_by(|a, b| b.at.cmp(&a.at));
    lines.truncate(MAX_LOGS);
    lines
}

/// Events over the last `span` seconds in 48 equal slots: [errors, everything else], oldest first.
pub fn slots(lines: &[&LogLine], now: DateTime<Utc>, span: i64) -> Vec<[u32; 2]> {
    let mut s = vec![[0u32; 2]; SLOTS];
    for l in lines {
        let ago = (now - l.at).num_seconds();
        if !(0..span).contains(&ago) {
            continue;
        }
        let i = SLOTS - 1 - ((ago * SLOTS as i64 / span) as usize).min(SLOTS - 1);
        s[i][if l.level == "error" { 0 } else { 1 }] += 1;
    }
    s
}

/// "mcp__server__do_thing" reads as "server: do thing".
fn tool_name(tool: &str) -> String {
    match tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) {
        Some((server, call)) => format!("{}: {}", server.trim_start_matches("plugin_"), call.replace('_', " ")),
        None => tool.to_string(),
    }
}

/// The same complaint about another file or another line number is the same problem.
fn shape(text: &str) -> String {
    static PATH: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static NUM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let path = PATH.get_or_init(|| regex::Regex::new(r"(?:~|\.)?(?:/[\w.@+-]+){2,}/?").unwrap());
    let num = NUM.get_or_init(|| regex::Regex::new(r"\d+(?:\.\d+)?").unwrap());
    num.replace_all(&path.replace_all(text, "a file"), "N").into_owned()
}

/// What makes two events one problem, and what to call it.
fn problem(l: &LogLine) -> (String, String) {
    let tool = tool_name(&l.tool);
    let shell = l.tool.eq_ignore_ascii_case("bash");
    let (id, title) = if l.tool.is_empty() {
        let m = shape(&l.message);
        let title = if m.starts_with("Context was compacted") { "Context was compacted".to_string() } else { l.message.clone() };
        (title.clone(), title)
    } else if l.level == "warn" {
        (format!("{}|{}", l.tool, shape(&l.what)), format!("You declined {}", if shell { l.what.clone() } else { tool }))
    } else if shell {
        // "cargo test" names a job. "grep" or "sed" alone does not, so there the reason tells problems apart.
        let title = if ["", "for", "while", "if", "echo", "cd"].contains(&l.what.as_str()) {
            "A shell script failed".to_string()
        } else {
            format!("{} failed", l.what)
        };
        let reason = if l.what.contains(' ') { String::new() } else { shape(&l.why) };
        (format!("bash|{}|{reason}", l.what), title)
    } else if l.tool == "Hook" {
        (format!("hook|{}", shape(&l.what)), format!("Hook failed: {}", l.what))
    } else if l.why.is_empty() {
        (format!("{}|", l.tool), format!("{tool} failed"))
    } else {
        (format!("{}|{}", l.tool, shape(&l.why)), format!("{tool} failed: {}", shape(&l.why)))
    };
    (format!("{}|{id}", l.level), title)
}

pub fn group(lines: &[&LogLine]) -> Vec<Group> {
    let mut at: std::collections::HashMap<String, usize> = Default::default();
    let mut groups: Vec<(Group, std::collections::HashMap<String, usize>, std::collections::HashSet<String>)> = vec![];
    // Newest first, so the first line seen is the latest one.
    for l in lines {
        let (key, title) = problem(l);
        let i = *at.entry(key.clone()).or_insert_with(|| {
            groups.push((
                Group {
                    key,
                    level: l.level.clone(),
                    title,
                    why: String::new(),
                    count: 0,
                    sessions: 0,
                    projects: vec![],
                    first: l.at,
                    last: l.at,
                    recent: vec![],
                },
                Default::default(),
                Default::default(),
            ));
            groups.len() - 1
        });
        let (g, projects, sessions) = &mut groups[i];
        g.count += 1;
        g.first = g.first.min(l.at);
        if g.why.is_empty() {
            g.why = l.why.clone()
        }
        if g.recent.len() < SHOWN {
            g.recent.push((*l).clone())
        }
        if !l.project.is_empty() {
            *projects.entry(l.project.clone()).or_insert(0) += 1
        }
        sessions.insert(l.file.clone());
    }
    groups
        .into_iter()
        .map(|(mut g, projects, sessions)| {
            let mut p: Vec<(String, usize)> = projects.into_iter().collect();
            p.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            g.projects = p.into_iter().map(|x| x.0).collect();
            g.sessions = sessions.len();
            g
        })
        .collect()
}

pub fn logs(all: &[Session], q: &LogQuery) -> Value {
    let days = if q.days <= 0 { DAYS } else { q.days.min(DAYS) };
    let now = Utc::now();
    let from = now - chrono::Duration::days(days);
    let lines = all_lines(all);
    let within: Vec<&LogLine> = lines.iter().filter(|l| l.at >= from).collect();
    let mut names: std::collections::BTreeSet<&str> = within.iter().map(|l| l.project.as_str()).filter(|p| !p.is_empty()).collect();
    if !q.project.is_empty() {
        names.insert(&q.project);
    }
    let ql = q.query.to_lowercase();
    let shown: Vec<&LogLine> = within
        .iter()
        .copied()
        .filter(|l| {
            (q.level.is_empty() || q.level == "all" || l.level == q.level)
                && (q.project.is_empty() || l.project == q.project)
                && (ql.is_empty() || [&l.message, &l.why, &l.project].iter().any(|t| t.to_lowercase().contains(&ql)))
        })
        .collect();
    let mut groups = group(&shown);
    if q.sort == "recent" {
        groups.sort_by(|a, b| b.last.cmp(&a.last))
    } else {
        groups.sort_by(|a, b| b.count.cmp(&a.count).then(b.last.cmp(&a.last)))
    }
    let found = groups.len();
    groups.truncate(100);
    json!({
        "total": within.len(), "shown": shown.len(), "days": days,
        "errors": shown.iter().filter(|l| l.level == "error").count(),
        "slots": slots(&shown, now, days * 86_400),
        "projects": names, "found": found, "groups": groups,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traces::parse::{Event, Summary};
    use std::sync::Arc;

    fn session(file: &str, prompts: Vec<Prompt>, events: Vec<Event>) -> Session {
        let mut s = Summary {
            file: file.into(),
            agent: "Claude".into(),
            title: "T".into(),
            cwd: "/w/app".into(),
            first: Some(Utc::now()),
            last: Some(Utc::now()),
            prompts,
            events,
            ..Default::default()
        };
        s.tool_calls = 1;
        Session { sum: Arc::new(s), side_cost: 0.0 }
    }
    fn prompt(text: &str, words: u32, turns: u32, secs: f64, file: bool) -> Prompt {
        Prompt { at: Utc::now(), text: text.into(), words, turns, seconds: secs, names_file: file, ..Default::default() }
    }

    #[test]
    fn median_matches_the_swift_rounding() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[5.0]), 5.0);
        assert_eq!(median(&[1.0, 2.0, 3.0, 4.0]), 3.0); // index (3*0.5+0.5) = 2
        assert_eq!(median(&[9.0, 1.0, 5.0]), 5.0);
    }

    #[test]
    fn prompt_patterns_compare_file_naming_and_length() {
        let mut ps = vec![];
        for _ in 0..5 {
            ps.push(prompt("fix src/a.rs", 3, 4, 10.0, true))
        }
        for _ in 0..5 {
            ps.push(prompt("make it better please now", 5, 10, 10.0, false))
        }
        let rows = prompts(&[session("/a", ps, vec![])], &PromptQuery::default());
        assert_eq!(rows["total"], 10);
        assert_eq!(rows["pattern"]["file_turns"], 4.0);
        assert_eq!(rows["pattern"]["plain_turns"], 10.0);
        assert_eq!(rows["pattern"]["short_n"], 10);
    }

    #[test]
    fn prompt_sort_and_search() {
        let ps = vec![prompt("alpha task", 2, 3, 100.0, false), prompt("beta task", 2, 9, 5.0, false)];
        let s = [session("/a", ps, vec![])];
        let by_replies = prompts(&s, &PromptQuery { sort: "replies".into(), ..Default::default() });
        assert_eq!(by_replies["rows"][0]["text"], "beta task");
        let by_long = prompts(&s, &PromptQuery { sort: "longest".into(), ..Default::default() });
        assert_eq!(by_long["rows"][0]["text"], "alpha task");
        let found = prompts(&s, &PromptQuery { query: "ALPHA".into(), ..Default::default() });
        assert_eq!(found["shown"], 1);
    }

    fn ev(id: &str, level: &str, mins: i64, tool: &str, what: &str, why: &str) -> Event {
        Event {
            id: id.into(),
            at: Utc::now() - chrono::Duration::minutes(mins),
            level: level.into(),
            message: format!("{tool} failed: {what}"),
            tool: tool.into(),
            what: what.into(),
            why: why.into(),
        }
    }

    #[test]
    fn logs_filter_by_level_range_and_bucket() {
        let s = [session(
            "/a",
            vec![],
            vec![
                ev("1", "error", 1, "Bash", "cargo test", ""),
                ev("2", "warn", 45, "Bash", "git push", ""),
                ev("3", "info", 60 * 30, "", "", ""),
            ],
        )];
        let day = logs(&s, &LogQuery { days: 1, ..Default::default() });
        assert_eq!(day["total"], 2, "the 30 hour old event is outside one day");
        assert_eq!(day["errors"], 1);
        let slots = day["slots"].as_array().unwrap();
        assert_eq!(slots[47][0], 1);
        assert_eq!(slots[46][1], 1, "45 minutes ago falls one slot back");
        let all = logs(&s, &LogQuery::default());
        assert_eq!(all["total"], 3);
        assert_eq!(logs(&s, &LogQuery { level: "error".into(), ..Default::default() })["shown"], 1);
        assert_eq!(logs(&s, &LogQuery { query: "GIT PUSH".into(), ..Default::default() })["shown"], 1);
        assert_eq!(logs(&s, &LogQuery { project: "elsewhere".into(), ..Default::default() })["shown"], 0);
    }

    #[test]
    fn repeats_of_one_problem_are_counted_together() {
        let s = [session(
            "/a",
            vec![],
            vec![
                ev("1", "error", 9, "Bash", "cargo test", "test a failed"),
                ev("2", "error", 5, "Bash", "cargo test", "test b failed"),
                ev("3", "error", 4, "Edit", "/w/app/a.rs", "String to replace not found in /w/app/a.rs"),
                ev("4", "error", 3, "Edit", "/w/app/b.rs", "String to replace not found in /w/app/b.rs"),
                ev("5", "error", 2, "mcp__github__list_issues", "x", ""),
                ev("6", "warn", 1, "Bash", "cargo test", ""),
            ],
        )];
        let grep = [session(
            "/b",
            vec![],
            vec![ev("1", "error", 3, "Bash", "grep", "a: No such file or directory"), ev("2", "error", 2, "Bash", "grep", "bad regex")],
        )];
        assert_eq!(logs(&grep, &LogQuery::default())["found"], 2, "one word is not a job, so reasons split it");
        let v = logs(&s, &LogQuery::default());
        assert_eq!(v["found"], 4);
        let titles: Vec<&str> = v["groups"].as_array().unwrap().iter().map(|g| g["title"].as_str().unwrap()).collect();
        assert_eq!(
            titles,
            [
                "Edit failed: String to replace not found in a file",
                "cargo test failed",
                "You declined cargo test",
                "github: list issues failed"
            ],
            "most often first, then newest"
        );
        assert_eq!(v["groups"][1]["count"], 2);
        assert_eq!(v["groups"][1]["why"], "test b failed", "the newest reason is the one shown");
        assert_eq!(v["groups"][1]["sessions"], 1);
    }

    #[test]
    fn the_timeline_keeps_sessions_alive_in_the_window_and_cuts_their_spans() {
        let now = Utc::now();
        let at = |mins: i64| now.timestamp() - mins * 60;
        let with = |file: &str, first: i64, last: i64, spans: Vec<[i64; 2]>| {
            let mut s = session(file, vec![prompt("go", 1, 1, 1.0, false)], vec![]);
            let sum = Arc::make_mut(&mut s.sum);
            (sum.first, sum.last, sum.spans) = (DateTime::from_timestamp(at(first), 0), DateTime::from_timestamp(at(last), 0), spans);
            s
        };
        let all = [
            with("/old", 600, 500, vec![]),
            with("/long", 600, 5, vec![[at(600), at(590)], [at(90), at(30)], [at(10), at(5)]]),
            with("/new", 20, 1, vec![]),
        ];
        let v = timeline(&all, 1, now, &Default::default());
        assert_eq!(v["total"], 2);
        assert_eq!(v["sessions"][0]["file"], "/new", "newest first");
        assert_eq!(v["sessions"][1]["spans"], json!([[at(60), at(30)], [at(10), at(5)]]));
        assert_eq!(v["sessions"][1]["first"], at(600), "the true start is kept");
    }
}
