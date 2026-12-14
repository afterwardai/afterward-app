//! Ways to carry less context, each from a number the footprint measured. They only say what to do and where.
use super::advice::Goto;
use super::footprint::{Footprint, IdleSkill};
use super::usage::Agent;
use serde::Serialize;

/// Claude Code's own advice for one instruction file.
const LONG_FILE_LINES: usize = 200;
const LONG_FILE_TOKENS: u64 = 4_000;
const FEW_SKILLS: usize = 5;
/// Fewer runs than this say little about what you do not use.
const ENOUGH_RUNS: usize = 5;
const HEAVY_START: u64 = 50_000;
const HEAVY_SUBAGENT: u64 = 40_000;
const READERS: [&str; 10] = ["sed", "cat", "head", "tail", "grep", "rg", "nl", "awk", "find", "ls"];

#[derive(Debug, Clone, Serialize)]
pub struct Link {
    pub label: &'static str,
    #[serde(flatten)]
    pub goto: Goto,
}

#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub id: &'static str,
    pub title: String,
    pub body: String,
    /// The number behind it, and what that number counts.
    pub figure: String,
    pub caption: &'static str,
    pub link: Option<Link>,
}

fn short(n: u64) -> String {
    match n {
        1_000_000.. => format!("{:.1}M", n as f64 / 1e6),
        1_000.. => format!("{}K", (n + 500) / 1_000),
        _ => n.to_string(),
    }
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn link(label: &'static str, area: &'static str, page: &'static str) -> Option<Link> {
    Some(Link { label, goto: Goto { area, page } })
}

/// A shell command that reads or searches files.
pub fn reads(command: &str) -> bool {
    READERS.contains(&command)
}

/// What the footprint does not keep but some suggestions need.
#[derive(Debug, Clone, Default)]
pub struct Extra {
    /// MCP servers set up but never called in the period.
    pub idle_servers: Vec<String>,
    /// Tool results too long to have been worth reading whole.
    pub big_results: usize,
}

/// What is carried by every request comes first, then habits.
pub fn suggest(agent: Agent, f: &Footprint) -> Vec<Suggestion> {
    let extra = &f.extra;
    let enough = f.main.runs + f.subagents.runs >= ENOUGH_RUNS;
    let claude = agent == Agent::Claude;
    let mut out = Vec::new();

    let long: Vec<_> = f.files.iter().filter(|x| x.lines > LONG_FILE_LINES || x.est_tokens > LONG_FILE_TOKENS).collect();
    if let Some(top) = long.first() {
        let split = if claude { "path-scoped files in .claude/rules/ or into skills" } else { "skills or files read only when needed" };
        let others = match long.len() - 1 {
            0 => String::new(),
            1 => " One other file is also long.".into(),
            n => format!(" {n} other files are also long."),
        };
        out.push(Suggestion {
            id: "files",
            title: format!("Shorten {}", top.path),
            body: format!(
                "It has {} and is sent with every request in its folder. Keep the rules every task needs and move the rest into {split}.{others}",
                plural(top.lines, "line")
            ),
            figure: format!("~{}", short(top.est_tokens)),
            caption: "tokens a request, estimate",
            link: None,
        });
    }

    let idle: Vec<&IdleSkill> = f.skills.unused.iter().filter(|s| !s.used_elsewhere).collect();
    let unused = idle.len();
    if enough && unused >= FEW_SKILLS {
        let plugins = idle.iter().filter(|s| s.plugin.is_some()).count();
        let from_plugins = if plugins == 0 {
            String::new()
        } else {
            format!(" {plugins} of them come from plugins, so turn off a whole plugin to remove those.")
        };
        out.push(Suggestion {
            id: "skills",
            title: format!("Move aside skills no agent called ({unused})"),
            body: format!(
                "Skill names and descriptions are listed to the agent when a session starts. Check the list first, since some are needed only now and then. Quarantine can be undone.{from_plugins}"
            ),
            figure: format!("~{}", short(idle.iter().map(|s| s.listing_chars).sum::<u64>() / 4)),
            caption: "tokens of listing at most, estimate",
            link: link("Open Skills", "agents", "skills"),
        });
    }

    if enough && !extra.idle_servers.is_empty() {
        let named = extra.idle_servers.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        out.push(Suggestion {
            id: "mcp",
            title: "Turn off MCP servers you did not call".into(),
            body: format!("No call to {named} in this range. A connected server adds its tools to sessions whether or not they are used."),
            figure: extra.idle_servers.len().to_string(),
            caption: if extra.idle_servers.len() == 1 { "server with no call" } else { "servers with no call" },
            link: link("Open MCP servers", "agents", "mcp"),
        });
    }

    let often_compacted = f.compactions >= 3 && f.compactions * 5 >= f.main.runs;
    if f.past_400k > 0 || often_compacted {
        let how = match agent {
            Agent::Claude => " In Claude Code, /clear starts fresh.",
            Agent::Codex => " In Codex, /new starts fresh.",
            _ => "",
        };
        out.push(Suggestion {
            id: "sessions",
            title: "Start a new session for each task".into(),
            body: format!("Every request re-sends the whole history. End a task with a short handoff note and continue from that.{how}"),
            figure: if f.past_400k > 0 { f.past_400k.to_string() } else { f.compactions.to_string() },
            caption: match f.past_400k {
                0 => "compactions",
                1 => "session past 400K",
                _ => "sessions past 400K",
            },
            link: None,
        });
    }

    if f.subagents.runs >= 10 && f.subagents.first_median >= HEAVY_SUBAGENT {
        out.push(Suggestion {
            id: "subagents",
            title: "Give subagents less to carry".into(),
            body: "Each run pays its starting block again. Give search and fetch work to small agents with a short tool list, and do quick lookups without one.".into(),
            figure: short(f.subagents.first_median),
            caption: "tokens before a subagent starts work",
            link: None,
        });
    }

    let reading: f64 = f.bash.iter().filter(|s| s.reading).map(|s| s.share).sum();
    let shell_is_large = f.tool_chars > 0 && f.bash_chars as f64 / f.tool_chars as f64 >= 0.3;
    if shell_is_large && reading >= 0.4 {
        out.push(Suggestion {
            id: "reading",
            title: "Read files in smaller pieces".into(),
            body: "Add a rule like this to your instruction file. Afterward does not edit it for you. A code navigation tool helps too."
                .into(),
            figure: format!("{:.0}%", reading * 100.0),
            caption: "of shell output is reading and searching",
            link: None,
        });
    }

    if extra.big_results >= 20 {
        out.push(Suggestion {
            id: "output",
            title: "Cap long tool output".into(),
            body: "A long result stays in every later request. Use quiet test and build flags, filter before printing, or let a subagent read it and report back.".into(),
            figure: extra.big_results.to_string(),
            caption: "results over 20K characters",
            link: None,
        });
    }

    if f.main.first_median >= HEAVY_START {
        let look = if claude {
            "Run /context in a new session to see the split, which the logs do not record, and start with the largest part."
        } else {
            "The logs do not record the split. Turn off tools, servers and instructions you do not need, one at a time, and watch this number."
        };
        out.push(Suggestion {
            id: "start",
            title: "Find what fills the first request".into(),
            body: look.into(),
            figure: short(f.main.first_median),
            caption: "tokens before any work",
            link: None,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::insights::footprint::{IdleSkill, InstructionFile, Share, Start};

    fn ids(v: &[Suggestion]) -> Vec<&str> {
        v.iter().map(|s| s.id).collect()
    }

    #[test]
    fn a_light_setup_gets_no_suggestions() {
        assert!(suggest(Agent::Claude, &Footprint::default()).is_empty());
    }

    #[test]
    fn each_measure_over_its_limit_is_named_with_its_number() {
        let idle = |i: usize| IdleSkill {
            name: format!("s{i}"),
            scope: "user".into(),
            plugin: (i == 0).then(|| "p@m".into()),
            used_elsewhere: i == 6,
            listing_chars: 1_000,
        };
        let share = |name: &str, share: f64| Share { name: name.into(), chars: 1, share, reading: reads(name) };
        let mut f = Footprint {
            main: Start { runs: 10, first_median: 120_000, resent_pct: None },
            subagents: Start { runs: 12, first_median: 56_000, resent_pct: None },
            past_400k: 2,
            compactions: 9,
            tool_chars: 100,
            bash_chars: 70,
            bash: vec![share("sed", 0.3), share("cargo test", 0.5), share("rg", 0.2)],
            files: vec![InstructionFile { path: "~/a/CLAUDE.md".into(), bytes: 1, lines: 700, est_tokens: 18_300, copies: 1 }],
            ..Default::default()
        };
        // The seventh is called by another agent, so it is not suggested.
        f.skills.unused = (0..7).map(idle).collect();
        f.extra = Extra { idle_servers: vec!["github".into()], big_results: 40 };
        let v = suggest(Agent::Claude, &f);
        assert_eq!(ids(&v), ["files", "skills", "mcp", "sessions", "subagents", "reading", "output", "start"]);
        assert_eq!(v.iter().map(|s| s.figure.as_str()).collect::<Vec<_>>(), ["~18K", "~2K", "1", "2", "56K", "50%", "40", "120K"]);
        assert!(v[1].body.contains("1 of them come from plugins"));
        assert!(suggest(Agent::Codex, &f)[3].body.contains("/new"));
        // Two runs are too few to say what you do not use.
        (f.main.runs, f.subagents.runs) = (2, 0);
        assert_eq!(ids(&suggest(Agent::Claude, &f)), ["files", "sessions", "reading", "output", "start"]);
    }
}
