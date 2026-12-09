//! What your own history suggests changing: which agent was cheapest for each kind of task, which servers and hooks earn
//! their place, and which habits cost time. Port of Insights/Advice.swift.
use super::config::McpServer;
use super::trace::{TraceAgg, TraceSummary};
use super::usage::{Agent, SessionRec};
use crate::base::stats::median;
use chrono::{Duration, Utc};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

pub const MIN_SESSIONS: usize = 5;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Cell {
    pub n: usize,
    pub cost: f64,
    pub minutes: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdvisorRow {
    pub kind: String,
    pub total: usize,
    pub cells: BTreeMap<String, Cell>,
    pub best: Option<Agent>,
    pub tip: String,
    pub saving: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Goto {
    pub area: &'static str,
    pub page: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Tip {
    /// "agent" (Pick the right agent), "harness" (Trim the harness) or "habit" (Change a habit).
    pub group: &'static str,
    pub title: String,
    pub body: String,
    pub save: Option<String>,
    pub action: &'static str,
    pub goto: Goto,
    /// The one number behind the suggestion, drawn as a bar, and a line saying where it comes from.
    pub value: String,
    pub caption: String,
    pub fraction: f64,
    pub why: String,
}

#[derive(Debug, Clone, Default)]
pub struct Advice {
    pub rows: Vec<AdvisorRow>,
    pub tips: Vec<Tip>,
    /// Estimated saving from switching agents, per 30 days.
    pub monthly: f64,
    pub agg: TraceAgg,
    pub sessions: usize,
}

pub fn kind(title: &str) -> &'static str {
    let t = title.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| t.contains(x));
    if has(&[" ci", "ci ", "pipeline", "workflow", "github action"]) {
        return "Debug CI";
    }
    if has(&["test"]) {
        return "Write tests";
    }
    if has(&["doc", "readme", "release note", "changelog", "write up", "blog"]) {
        return "Docs and release notes";
    }
    if has(&["refactor", "rename", "clean up", "cleanup", "simplif", "reorganiz", "restructure"]) {
        return "Refactor";
    }
    if has(&["migrat", "schema", "database"]) {
        return "Database migrations";
    }
    if has(&["fix", "bug", "error", "crash", "broken", "fail", "not work", "issue"]) {
        return "Fix a bug";
    }
    if has(&["design", "ui", "style", "redesign", "layout", "theme"]) {
        return "Design and UI";
    }
    if has(&["add", "implement", "create", "build", "support", "feature", "write", "make"]) {
        return "Add a feature";
    }
    "Other"
}

fn money(v: f64) -> String {
    format!("${v:.2}")
}

pub fn compute(sessions: &[SessionRec], traces: &[TraceSummary], servers: &[McpServer]) -> Advice {
    let mut out = Advice::default();
    let from = Utc::now() - Duration::days(30);
    let recent: Vec<&SessionRec> = sessions.iter().filter(|s| s.last >= from && s.cost > 0.0).collect();
    out.sessions = recent.len();
    out.agg = TraceAgg::compute(traces, from, Utc::now() + Duration::hours(1));

    let mut groups: BTreeMap<&str, BTreeMap<Agent, Vec<&SessionRec>>> = BTreeMap::new();
    for s in &recent {
        groups.entry(kind(&s.title)).or_default().entry(s.agent).or_default().push(s);
    }
    for (k, by) in &groups {
        if *k == "Other" {
            continue;
        }
        let cells: BTreeMap<Agent, Cell> = by
            .iter()
            .map(|(a, list)| {
                let costs: Vec<f64> = list.iter().map(|s| s.cost).collect();
                let mins: Vec<f64> = list.iter().map(|s| ((s.last - s.first).num_milliseconds() as f64 / 1000.0).max(0.0) / 60.0).collect();
                (*a, Cell { n: list.len(), cost: median(&costs), minutes: median(&mins) })
            })
            .collect();
        let total: usize = by.values().map(Vec::len).sum();
        let enough: Vec<(&Agent, &Cell)> = cells.iter().filter(|(_, c)| c.n >= MIN_SESSIONS).collect();
        let n_enough = enough.len();
        let best = enough.iter().min_by(|a, b| a.1.cost.partial_cmp(&b.1.cost).unwrap_or(std::cmp::Ordering::Equal)).map(|(a, _)| **a);
        let most = cells.iter().max_by_key(|(_, c)| c.n).map(|(a, _)| *a);
        let mut tip = if n_enough < 2 {
            "Too little history to compare agents".to_string()
        } else {
            format!("Keep {}", best.unwrap_or(Agent::Claude).name())
        };
        let mut saving = 0.0;
        if let (Some(best), Some(most)) = (best, most) {
            if best != most {
                let (b, m) = (&cells[&best], &cells[&most]);
                if m.n >= MIN_SESSIONS && m.cost > b.cost * 1.15 {
                    saving = (m.cost - b.cost) * m.n as f64;
                    tip = format!("Try {}. About {} cheaper a session.", best.name(), money(m.cost - b.cost));
                    out.tips.push(Tip {
                        group: "agent",
                        title: format!("{k}: try {}", best.name()),
                        body: format!(
                            "Its median session cost {} against {} with {}, over {} and {} sessions.",
                            money(b.cost),
                            money(m.cost),
                            most.name(),
                            b.n,
                            m.n
                        ),
                        save: Some(format!("about ${saving:.0} a month")),
                        action: "See the comparison",
                        goto: Goto { area: "insights", page: "advisor" },
                        value: format!("${saving:.0}"),
                        caption: "a month".into(),
                        fraction: if m.cost > 0.0 { ((m.cost - b.cost) / m.cost).min(1.0) } else { 0.0 },
                        why: "Median cost per session, by kind of task, over your last 30 days.".into(),
                    });
                }
            }
        }
        out.rows.push(AdvisorRow {
            kind: k.to_string(),
            total,
            cells: cells.into_iter().map(|(a, c)| (a.id().to_string(), c)).collect(),
            best: if n_enough >= 2 { best } else { None },
            tip,
            saving,
        });
    }
    out.rows.sort_by(|a, b| b.total.cmp(&a.total).then(a.kind.cmp(&b.kind)));
    out.monthly = out.rows.iter().map(|r| r.saving).sum();
    out.tips.sort_by(|a, b| b.save.cmp(&a.save));

    // Harness: servers nobody called, hooks that fail, commands that keep failing.
    let a = &out.agg;
    if a.sessions > 0 {
        let mut unused: Vec<&str> = servers
            .iter()
            .filter(|s| s.agent == "Claude Code")
            .map(|s| s.name.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|n| a.mcp.get(*n).copied().unwrap_or(0) == 0)
            .collect();
        unused.sort();
        if !unused.is_empty() {
            out.tips.push(Tip {
                group: "harness",
                title: if unused.len() == 1 {
                    format!("{} was never called", unused[0])
                } else {
                    format!("{} MCP servers were never called", unused.len())
                },
                body: format!(
                    "No Claude Code session used {} in 30 days. Each server's tool list is sent with every request.",
                    unused.iter().take(3).copied().collect::<Vec<_>>().join(", ")
                ),
                save: None,
                action: "Open MCP servers",
                goto: Goto { area: "agents", page: "mcp" },
                value: "0 calls".into(),
                caption: "in 30 days".into(),
                fraction: 0.03,
                why: "Each server's tool list is sent with every request, used or not.".into(),
            });
        }
        if let Some((cmd, n)) = a.hook_fails.iter().max_by(|x, y| x.1.cmp(y.1).then(y.0.cmp(x.0))) {
            out.tips.push(Tip {
                group: "harness",
                title: format!("A hook failed {n} times"),
                body: cmd.clone(),
                save: None,
                action: "Open hooks",
                goto: Goto { area: "agents", page: "hooks" },
                value: n.to_string(),
                caption: "failures".into(),
                fraction: (a.hook_fail_rate() * 4.0).min(1.0),
                why: "Counted from hook results in your session logs.".into(),
            });
        }
        let rate = |k: &String, v: &usize| *v as f64 / a.cmd_runs.get(k).copied().unwrap_or(1) as f64;
        let worst = a
            .cmd_fails
            .iter()
            .filter(|(k, _)| a.cmd_runs.get(*k).copied().unwrap_or(0) >= 8)
            .max_by(|x, y| rate(x.0, x.1).partial_cmp(&rate(y.0, y.1)).unwrap_or(std::cmp::Ordering::Equal).then(y.0.cmp(x.0)));
        if let Some((cmd, fails)) = worst {
            let runs = a.cmd_runs[cmd];
            if *fails as f64 / runs as f64 >= 0.15 {
                out.tips.push(Tip {
                    group: "harness",
                    title: format!("{cmd} fails {}% of the time", fails * 100 / runs),
                    body: format!("{fails} of {runs} runs failed. Fixing it once helps every session."),
                    save: None,
                    action: "See what fails",
                    goto: Goto { area: "insights", page: "reliability" },
                    value: format!("{}%", fails * 100 / runs),
                    caption: "fail rate".into(),
                    fraction: *fails as f64 / runs as f64,
                    why: "Failed runs are counted per command.".into(),
                });
            }
        }
        if a.big_context >= 3 {
            out.tips.push(Tip {
                group: "habit",
                title: format!("{} sessions passed 150K tokens", a.big_context),
                body: "Every reply in a long session re-sends its whole history. Starting a fresh session sooner costs less.".into(),
                save: None,
                action: "See context use",
                goto: Goto { area: "insights", page: "context" },
                value: format!("{}%", a.big_context * 100 / a.sessions.max(1)),
                caption: "of sessions".into(),
                fraction: a.big_context as f64 / a.sessions.max(1) as f64,
                why: "Based on the largest context each session reached.".into(),
            });
        }
        if a.idle_breaks >= 10 {
            out.tips.push(Tip {
                group: "habit",
                title: format!("{} replies came after a 5 minute pause", a.idle_breaks),
                body: "The prompt cache expires after about 5 minutes, so the next turn pays full price for the whole context.".into(),
                save: None,
                action: "See context use",
                goto: Goto { area: "insights", page: "context" },
                value: a.idle_breaks.to_string(),
                caption: "after pauses".into(),
                fraction: (a.idle_breaks as f64 / a.prompts.max(1) as f64).min(1.0),
                why: "The prompt cache expires about 5 minutes after the last reply.".into(),
            });
        }
        if !a.loops.is_empty() {
            out.tips.push(Tip {
                group: "habit",
                title: format!("{} loops in 30 days", a.loops.len()),
                body: "An agent repeated the same failing command or edit. Stopping it early saves the retries.".into(),
                save: None,
                action: "See the loops",
                goto: Goto { area: "insights", page: "reliability" },
                value: a.loops.len().to_string(),
                caption: "loops".into(),
                fraction: (a.loops.len() as f64 / a.sessions.max(1) as f64).min(1.0),
                why: "The same command or edit four or more times in a row.".into(),
            });
        }
    }
    out
}

/// Harness rows for the advisor page: `[name, what, usage, status, tone]`.
#[derive(Debug, Clone, Serialize)]
pub struct HarnessRow {
    pub name: String,
    pub what: String,
    pub usage: String,
    pub status: String,
    pub tone: &'static str,
}

pub fn harness(a: &TraceAgg, servers: &[McpServer], hooks: &[super::config::Hook]) -> Vec<HarnessRow> {
    let mut out = Vec::new();
    for s in servers {
        let calls: i64 = if s.agent == "Claude Code" { a.mcp.get(&s.name).copied().unwrap_or(0) as i64 } else { -1 };
        out.push(HarnessRow {
            name: s.name.clone(),
            what: format!("MCP server · {} · {}", s.agent, s.scope),
            usage: if calls < 0 { "–".into() } else { format!("{calls} calls") },
            status: if calls < 0 {
                "Not measured".into()
            } else if calls == 0 {
                "Unused in 30 days".into()
            } else {
                "In use".into()
            },
            tone: if calls < 0 {
                "gray"
            } else if calls == 0 {
                "amber"
            } else {
                "blue"
            },
        });
    }
    let mut skills: Vec<(&String, &usize)> = a.skills.iter().collect();
    skills.sort_by(|x, y| y.1.cmp(x.1).then(x.0.cmp(y.0)));
    for (k, v) in skills.into_iter().take(6) {
        out.push(HarnessRow {
            name: k.clone(),
            what: "Skill · Claude Code".into(),
            usage: format!("{v} loads"),
            status: "In use".into(),
            tone: "blue",
        });
    }
    let find = |m: &HashMap<String, usize>, c: &str| -> Option<usize> {
        let p: String = c.chars().take(30).collect();
        m.iter().find(|(k, _)| k.contains(&p)).map(|(_, v)| *v)
    };
    for h in hooks {
        let fails = find(&a.hook_fails, &h.command).unwrap_or(0);
        let runs = find(&a.hooks, &h.command);
        out.push(HarnessRow {
            name: h.command.chars().take(70).collect(),
            what: format!("Hook · {}{}", h.event, if h.matcher.is_empty() { String::new() } else { format!(" · {}", h.matcher) }),
            usage: runs.map_or("–".into(), |r| format!("{r} runs")),
            status: if fails > 0 { format!("Failed {fails} times") } else { "Healthy".into() },
            tone: if fails > 0 { "amber" } else { "blue" },
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn sess(agent: Agent, title: &str, cost: f64) -> SessionRec {
        let now = Utc::now();
        SessionRec {
            file: format!("{title}{cost}{agent:?}"),
            session_id: "s".into(),
            agent,
            title: title.into(),
            cwd: "/x/p".into(),
            project: "p".into(),
            first: now - Duration::minutes(30),
            last: now,
            cost,
            tokens: 1,
            bytes: 1,
        }
    }

    #[test]
    fn classifies_by_first_words() {
        assert_eq!(kind("Fix the flaky CI on Windows"), "Debug CI");
        assert_eq!(kind("add tests for retry"), "Write tests");
        assert_eq!(kind("Write release notes"), "Docs and release notes");
        assert_eq!(kind("Refactor billing"), "Refactor");
        assert_eq!(kind("Fix pagination"), "Fix a bug");
        assert_eq!(kind("hello"), "Other");
    }

    #[test]
    fn recommends_the_cheaper_agent_only_with_enough_history() {
        let mut s = Vec::new();
        for _ in 0..6 {
            s.push(sess(Agent::Claude, "Refactor the parser", 2.0));
        }
        for _ in 0..5 {
            s.push(sess(Agent::Codex, "Refactor the cache", 1.0));
        }
        // Too few for Aider: ignored even though it is cheapest.
        for _ in 0..2 {
            s.push(sess(Agent::Aider, "Refactor again", 0.1));
        }
        let a = compute(&s, &[], &[]);
        let r = a.rows.iter().find(|r| r.kind == "Refactor").unwrap();
        assert_eq!(r.best, Some(Agent::Codex));
        assert!((r.saving - 6.0).abs() < 1e-9); // $1 cheaper x the 6 sessions of the agent used most
        assert!(r.tip.starts_with("Try Codex"), "{}", r.tip);
        assert_eq!(a.tips.len(), 1);
        assert_eq!(a.tips[0].save.as_deref(), Some("about $6 a month"));
        assert!((a.monthly - 6.0).abs() < 1e-9);
    }

    #[test]
    fn near_equal_costs_make_no_tip() {
        let mut s = Vec::new();
        for _ in 0..6 {
            s.push(sess(Agent::Claude, "Refactor a", 1.1));
            s.push(sess(Agent::Codex, "Refactor b", 1.0));
        }
        let a = compute(&s, &[], &[]);
        assert!(a.tips.is_empty());
        assert!(a.rows[0].tip.starts_with("Keep"));
    }

    #[test]
    fn harness_tips_from_traces() {
        use super::super::trace::TracePrompt;
        let now = Utc::now();
        let mut t = TraceSummary { first: Some(now), last: Some(now), peak_context: 200_000, tool_calls: 1, ..Default::default() };
        t.prompts.push(TracePrompt { at: now, text: "x".into(), words: 1, turns: 1, seconds: 1.0, wait_before: 0.0, names_file: false });
        t.cmd_runs.insert("cargo test".into(), 10);
        t.cmd_fails.insert("cargo test".into(), 5);
        t.loops.push(super::super::trace::TraceLoop { what: "w".into(), detail: "d".into(), count: 4 });
        let servers =
            vec![McpServer { name: "github".into(), agent: "Claude Code".into(), scope: "All projects".into(), kind: "stdio".into() }];
        let a = compute(&[], &[t.clone(), t.clone(), t], &servers);
        let titles: Vec<&str> = a.tips.iter().map(|t| t.title.as_str()).collect();
        assert!(titles.contains(&"github was never called"), "{titles:?}");
        assert!(titles.contains(&"cargo test fails 50% of the time"), "{titles:?}");
        assert!(titles.contains(&"3 sessions passed 150K tokens"), "{titles:?}");
        assert!(titles.contains(&"3 loops in 30 days"), "{titles:?}");
    }
}
