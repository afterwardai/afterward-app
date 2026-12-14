//! Where each agent's context goes: what a session carries before any work, what tool results add, which installed
//! skills are never called, and how large the instruction files are. Read-only: nothing here writes to any file.
use super::config;
use super::trace::{self, TraceSummary};
use super::trim::{self, Extra, Suggestion};
use super::usage::Agent;
use crate::agents::skills::SkillInfo;
use crate::base::stats::median;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{hash_map::Entry, BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};

pub const LONG_SESSION: u64 = 400_000;
const TOP_TOOLS: usize = 8;
const TOP_COMMANDS: usize = 10;
const TOP_FILES: usize = 12;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Upper edges of "how full sessions get"; the last bucket has none.
const PEAK_BUCKETS: [u64; 5] = [25_000, 50_000, 100_000, 150_000, 200_000];
const CURVES: usize = 3;
/// Fewer replies than this draw no useful curve.
const CURVE_REPLIES: usize = 8;

/// One kind of run: your sessions, or the subagents they start.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Start {
    pub runs: usize,
    pub first_median: u64,
    /// Percent of all context sent that is the first request's size sent again. An estimate.
    pub resent_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Share {
    pub name: String,
    pub chars: u64,
    pub share: f64,
    /// A shell command that reads or searches files.
    pub reading: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IdleSkill {
    pub name: String,
    pub scope: String,
    pub plugin: Option<String>,
    /// Another measured agent called it, so removing it would take it from that one too.
    pub used_elsewhere: bool,
    /// Characters of its name and description, what listing it costs.
    #[serde(skip)]
    pub listing_chars: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Skills {
    pub installed: usize,
    pub unused: Vec<IdleSkill>,
    /// Skills this agent did call, as (name, plugin).
    #[serde(skip)]
    pub used: HashSet<(String, Option<String>)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InstructionFile {
    pub path: String,
    pub bytes: u64,
    pub lines: usize,
    /// Characters divided by four. An estimate, not a token count.
    pub est_tokens: u64,
    /// Places this row stands for: a repo's worktrees, or files with the very same text.
    pub copies: usize,
}

/// One of the longest sessions, and its context size at each reply (sampled).
#[derive(Debug, Clone, Serialize)]
pub struct Curve {
    pub file: String,
    pub title: String,
    pub project: String,
    pub values: Vec<u64>,
    pub peak: u64,
}

/// Things that cost more than they need to. `None` where the agent's logs cannot show it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Habits {
    pub idle_replies: Option<usize>,
    pub model_switches: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cache {
    pub hit_pct: u64,
    pub saved: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Footprint {
    pub main: Start,
    pub subagents: Start,
    /// Median of each session's largest request.
    pub peak_median: u64,
    /// Sessions by their largest request, in the buckets of `PEAK_BUCKETS`.
    pub peaks: Vec<usize>,
    pub curves: Vec<Curve>,
    pub habits: Habits,
    /// Filled from usage records, which the traces do not price.
    pub cache: Option<Cache>,
    pub compactions: usize,
    pub past_400k: usize,
    pub tools: Vec<Share>,
    pub tool_chars: u64,
    pub bash: Vec<Share>,
    pub bash_chars: u64,
    pub skills: Skills,
    pub files: Vec<InstructionFile>,
    pub file_count: usize,
    pub suggestions: Vec<Suggestion>,
    #[serde(skip)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentFootprint {
    pub agent: &'static str,
    pub name: &'static str,
    #[serde(flatten)]
    pub footprint: Footprint,
}

/// Every measured agent, busiest first, and the agents you used whose logs do not say enough to measure.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub agents: Vec<AgentFootprint>,
    pub unmeasured: Vec<&'static str>,
}

fn start(runs: &[&TraceSummary]) -> Start {
    let seen: Vec<&&TraceSummary> = runs.iter().filter(|t| t.first_context > 0).collect();
    let firsts: Vec<f64> = seen.iter().map(|t| t.first_context as f64).collect();
    let sent: u64 = seen.iter().map(|t| t.sent_context).sum();
    let resent: u64 = seen.iter().map(|t| t.resent_start).sum();
    Start {
        runs: seen.len(),
        first_median: median(&firsts).round() as u64,
        resent_pct: (sent > 0).then(|| resent as f64 * 100.0 / sent as f64),
    }
}

/// The largest `top` entries, and the rest as "other".
fn shares<'a>(maps: impl Iterator<Item = &'a HashMap<String, u64>>, top: usize) -> (Vec<Share>, u64) {
    let mut sum: BTreeMap<&str, u64> = BTreeMap::new();
    for m in maps {
        for (k, v) in m {
            *sum.entry(k).or_default() += v;
        }
    }
    let total: u64 = sum.values().sum();
    if total == 0 {
        return (Vec::new(), 0);
    }
    let mut v: Vec<(&str, u64)> = sum.into_iter().filter(|x| x.1 > 0).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let rest: u64 = v.iter().skip(top).map(|x| x.1).sum();
    v.truncate(top);
    if rest > 0 {
        v.push(("other", rest));
    }
    (
        v.into_iter().map(|(n, c)| Share { name: n.into(), chars: c, share: c as f64 / total as f64, reading: trim::reads(n) }).collect(),
        total,
    )
}

/// Whether `agent` can load this skill. `disabled` holds the plugins switched off in Claude Code's settings. Agents
/// other than Claude Code also read the shared `.agents/skills` folders.
fn loads(agent: Agent, s: &SkillInfo, disabled: &HashSet<String>) -> bool {
    if s.plugin.as_ref().is_some_and(|p| disabled.contains(p)) {
        return false;
    }
    let shared = agent != Agent::Claude;
    let folder = if shared { "/.agents/skills/" } else { "/.claude/skills/" };
    s.tools.iter().any(|t| t == agent.name() || (shared && t == "Shared"))
        || (s.scope == "project" && s.locations.iter().any(|l| l.contains(folder)))
}

/// The instruction files an agent reads: (your own, the names looked for in each folder).
fn instruction_names(agent: Agent) -> (&'static [&'static str], &'static [&'static str]) {
    match agent {
        Agent::Claude => (&[".claude/CLAUDE.md"], &["CLAUDE.md", "AGENTS.md", ".claude/CLAUDE.md"]),
        Agent::Codex => (&[".codex/AGENTS.md"], &["AGENTS.md", "AGENTS.override.md"]),
        Agent::Pi => (&[".pi/agent/AGENTS.md"], &["AGENTS.md", "CLAUDE.md"]),
        Agent::OpenCode => (&[".config/opencode/AGENTS.md"], &["AGENTS.md", "CLAUDE.md"]),
        Agent::Goose => (&[".config/goose/.goosehints"], &[".goosehints", "AGENTS.md"]),
        _ => (&[], &[]),
    }
}

/// Whether `call`, the name a Skill call or slash command used, means this skill. Plugin and folder skills are called as
/// `prefix:name`.
fn calls(call: &str, s: &SkillInfo) -> bool {
    let folder = Path::new(&s.real_path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    [s.name.as_str(), folder.as_str()].iter().any(|n| {
        call == *n
            || call.rsplit_once(':').is_some_and(|(prefix, last)| {
                last == *n
                    && match &s.plugin {
                        Some(p) => prefix == p.split('@').next().unwrap_or(p),
                        None => s.scope == "project",
                    }
            })
    })
}

fn skill_use<'a>(
    agent: Agent,
    installed: &[SkillInfo],
    disabled: &HashSet<String>,
    runs: impl Iterator<Item = &'a TraceSummary>,
) -> Skills {
    let called: HashSet<&str> = runs.flat_map(|t| t.skills.keys().chain(t.slash.keys())).map(String::as_str).collect();
    // Copies of one project skill in several checkouts are one skill.
    let mut by_name: BTreeMap<(&str, Option<&str>), (&SkillInfo, bool)> = BTreeMap::new();
    for s in installed.iter().filter(|s| loads(agent, s, disabled)) {
        let used = called.iter().any(|c| calls(c, s));
        by_name.entry((&s.name, s.plugin.as_deref())).or_insert((s, false)).1 |= used;
    }
    let installed = by_name.len();
    let (called, idle): (Vec<_>, Vec<_>) = by_name.into_values().partition(|x| x.1);
    let key = |s: &SkillInfo| (s.name.clone(), s.plugin.clone());
    Skills {
        installed,
        used: called.iter().map(|x| key(x.0)).collect(),
        unused: idle
            .into_iter()
            .map(|(s, _)| IdleSkill {
                name: s.name.clone(),
                scope: s.scope.clone(),
                plugin: s.plugin.clone(),
                used_elsewhere: false,
                listing_chars: (s.name.chars().count() + s.description.chars().count()) as u64,
            })
            .collect(),
    }
}

/// An MCP server's name as it appears inside tool names.
fn tool_name_part(server: &str) -> String {
    server.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

/// Claude Code servers set up for every project that no run called.
fn idle_servers<'a>(home: &Path, runs: impl Iterator<Item = &'a TraceSummary>) -> Vec<String> {
    let called: HashSet<String> = runs.flat_map(|t| t.mcp.keys()).map(|k| tool_name_part(k)).collect();
    let servers = config::mcp_servers(home).into_iter().filter(|s| s.agent == "Claude Code" && s.scope == "All projects");
    servers.map(|s| s.name).filter(|n| !called.contains(&tool_name_part(n))).collect()
}

/// Plugins switched off in Claude Code's settings.
pub fn disabled_plugins(home: &Path) -> HashSet<String> {
    let json: serde_json::Value =
        std::fs::read_to_string(home.join(".claude/settings.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let map = json.get("enabledPlugins").and_then(|v| v.as_object());
    map.into_iter().flatten().filter(|(_, v)| v.as_bool() == Some(false)).map(|(k, _)| k.clone()).collect()
}

/// Where instruction files can sit for sessions run in these folders: your own, then each folder and its parents up to
/// your home folder.
fn candidates(agent: Agent, home: &Path, cwds: &[&str]) -> Vec<PathBuf> {
    let (own, names) = instruction_names(agent);
    let mut v: Vec<PathBuf> = own.iter().map(|p| home.join(p)).collect();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for cwd in cwds.iter().map(Path::new).filter(|p| p.is_absolute()) {
        let inside = cwd.starts_with(home);
        for dir in cwd.ancestors() {
            if !seen.insert(dir.to_path_buf()) {
                break;
            }
            for name in names {
                v.push(dir.join(name));
            }
            if !inside || dir == home {
                break;
            }
        }
    }
    v
}

/// A worktree holds its own checkout of the repo's files. The same file, seen from the main checkout.
fn outside_worktree(path: &Path) -> PathBuf {
    let parts: Vec<_> = path.components().collect();
    let at = parts.windows(2).position(|w| w[0].as_os_str() == ".claude" && w[1].as_os_str() == "worktrees");
    match at {
        Some(i) if parts.len() > i + 3 => parts[..i].iter().chain(&parts[i + 3..]).collect(),
        _ => path.to_path_buf(),
    }
}

/// One row per file: a repo's worktrees fold into it, and so do places holding the very same text. A row shows the main
/// checkout's version, or the largest one when the main checkout has none.
fn instruction_files(agent: Agent, home: &Path, cwds: &[&str]) -> Vec<InstructionFile> {
    let mut real: HashSet<PathBuf> = HashSet::new();
    // Where the file lives, ignoring worktrees: (in the main checkout, the row, its text's digest).
    let mut by_place: BTreeMap<PathBuf, (bool, InstructionFile, Vec<u8>)> = BTreeMap::new();
    for path in candidates(agent, home, cwds) {
        let Ok(canon) = std::fs::canonicalize(&path) else { continue };
        let Ok(meta) = std::fs::metadata(&canon) else { continue };
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES || !real.insert(canon.clone()) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&canon) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let place = outside_worktree(&path);
        let main = place == path;
        let shown = match place.strip_prefix(home) {
            Ok(rel) => format!("~/{}", rel.display()),
            Err(_) => place.display().to_string(),
        };
        let row = InstructionFile {
            path: shown,
            bytes: meta.len(),
            lines: text.lines().count(),
            est_tokens: text.chars().count() as u64 / 4,
            copies: 1,
        };
        let digest = Sha256::digest(&bytes).to_vec();
        match by_place.get_mut(&place) {
            None => {
                by_place.insert(place, (main, row, digest));
            }
            Some(kept) => {
                let copies = kept.1.copies + 1;
                if (main, row.bytes) > (kept.0, kept.1.bytes) {
                    *kept = (main, row, digest);
                }
                kept.1.copies = copies;
            }
        }
    }
    let mut by_text: HashMap<(Option<std::ffi::OsString>, Vec<u8>), InstructionFile> = HashMap::new();
    for (place, (_, row, digest)) in by_place {
        match by_text.entry((place.file_name().map(Into::into), digest)) {
            Entry::Vacant(e) => {
                e.insert(row);
            }
            Entry::Occupied(mut e) => {
                let kept = e.get_mut();
                kept.copies += row.copies;
                if row.path.len() < kept.path.len() {
                    kept.path = row.path;
                }
            }
        }
    }
    let mut v: Vec<InstructionFile> = by_text.into_values().collect();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.path.cmp(&b.path)));
    v
}

pub fn compute(
    agent: Agent,
    main: &[TraceSummary],
    subagents: &[TraceSummary],
    installed: &[SkillInfo],
    home: &Path,
    from: DateTime<Utc>,
) -> Footprint {
    let recent = |t: &&TraceSummary| t.last.is_some_and(|l| l >= from);
    let main: Vec<&TraceSummary> = main.iter().filter(recent).collect();
    let subs: Vec<&TraceSummary> = subagents.iter().filter(recent).collect();
    let all = || main.iter().chain(subs.iter()).copied();
    let (tools, tool_chars) = shares(all().map(|t| &t.result_chars), TOP_TOOLS);
    let (bash, bash_chars) = shares(all().map(|t| &t.bash_chars), TOP_COMMANDS);
    let mut cwds: Vec<&str> = main.iter().map(|t| t.cwd.as_str()).collect();
    cwds.sort();
    cwds.dedup();
    let mut files = instruction_files(agent, home, &cwds);
    let file_count = files.len();
    files.truncate(TOP_FILES);
    let extra = Extra {
        idle_servers: if agent == Agent::Claude { idle_servers(home, all()) } else { Vec::new() },
        big_results: all().map(|t| t.big_results).sum(),
    };
    let claude = agent == Agent::Claude;
    let peaks: Vec<f64> = main.iter().map(|t| t.peak_context as f64).collect();
    let mut buckets = vec![0; PEAK_BUCKETS.len() + 1];
    for t in &main {
        buckets[PEAK_BUCKETS.iter().take_while(|edge| t.peak_context >= **edge).count()] += 1;
    }
    let out = Footprint {
        peak_median: median(&peaks) as u64,
        peaks: buckets,
        curves: curves(&main),
        habits: Habits {
            idle_replies: claude.then(|| main.iter().map(|t| t.idle_breaks).sum()),
            model_switches: claude.then(|| main.iter().map(|t| t.model_switches).sum()),
        },
        cache: None,
        main: start(&main),
        subagents: start(&subs),
        compactions: main.iter().map(|t| t.compactions).sum(),
        past_400k: main.iter().filter(|t| t.peak_context > LONG_SESSION).count(),
        tools,
        tool_chars,
        bash,
        bash_chars,
        skills: skill_use(agent, installed, &if agent == Agent::Claude { disabled_plugins(home) } else { HashSet::new() }, all()),
        files,
        file_count,
        suggestions: Vec::new(),
        extra,
    };
    out
}

/// The biggest sessions, by their largest request.
fn curves(main: &[&TraceSummary]) -> Vec<Curve> {
    let mut long: Vec<&TraceSummary> = main.iter().copied().filter(|t| t.context.len() >= CURVE_REPLIES).collect();
    long.sort_by_key(|t| std::cmp::Reverse(t.peak_context));
    long.truncate(CURVES);
    long.iter()
        .map(|t| Curve {
            file: t.file.clone(),
            title: trace::clean_prompt(&t.title()),
            project: t.project(),
            values: t.context.clone(),
            peak: t.peak_context,
        })
        .collect()
}

/// Suggestions come last, once every agent has been measured, because agents share skills.
pub fn advise(agents: &mut [(Agent, Footprint)]) {
    let used: HashSet<(String, Option<String>)> = agents.iter().flat_map(|a| a.1.skills.used.iter().cloned()).collect();
    for (agent, f) in agents {
        for s in &mut f.skills.unused {
            s.used_elsewhere = used.contains(&(s.name.clone(), s.plugin.clone()));
        }
        f.suggestions = trim::suggest(*agent, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::insights::trace::{parse_log, parse_text};
    use chrono::Duration;
    use serde_json::json;

    fn line(v: serde_json::Value) -> String {
        format!("{v}\n")
    }
    fn reply(at: &str, id: &str, ctx: u64, side: bool, content: serde_json::Value) -> String {
        line(json!({"type": "assistant", "timestamp": at, "isSidechain": side, "cwd": "/w/p",
            "message": {"id": id, "content": content, "usage": {"input_tokens": 10, "cache_read_input_tokens": ctx - 10, "output_tokens": 1}}}))
    }
    fn user(at: &str, side: bool, content: serde_json::Value) -> String {
        line(json!({"type": "user", "timestamp": at, "isSidechain": side, "cwd": "/w/p", "message": {"content": content}}))
    }
    fn bash(id: &str, cmd: &str) -> serde_json::Value {
        json!({"type": "tool_use", "id": id, "name": "Bash", "input": {"command": cmd}})
    }
    fn result(id: &str, content: serde_json::Value) -> serde_json::Value {
        json!({"type": "tool_result", "tool_use_id": id, "content": content})
    }

    fn session() -> TraceSummary {
        let at = "2026-12-10T10:00:00Z";
        let text = [
            user(at, false, json!("<command-message>ship</command-message>\n<command-name>/ship</command-name>")),
            reply(at, "a", 100_000, false, json!([bash("t1", "cd /w/p && sed -n 1,5p x")])),
            user(at, false, json!([result("t1", json!("123456"))])),
            // The same reply twice, as logs stream it, counts once.
            reply(at, "b", 300_000, false, json!([{"type": "tool_use", "id": "t2", "name": "mcp__s__go", "input": {}}])),
            reply(at, "b", 300_000, false, json!([])),
            user(at, false, json!([result("t2", json!([{"type": "text", "text": "ab"}, {"type": "image"}]))])),
            // After a compaction the context is smaller than the first request was.
            reply(at, "c", 50_000, false, json!([])),
            reply(at, "side", 9_000_000, true, json!([])),
        ]
        .concat();
        parse_text(&text, "s.jsonl", "/w")
    }

    #[test]
    fn parser_measures_the_start_and_tool_output() {
        let t = session();
        assert_eq!((t.first_context, t.sent_context, t.resent_start), (100_000, 450_000, 150_000));
        assert_eq!(t.result_chars["Bash"], 6);
        assert_eq!(t.result_chars["MCP tools"], 2);
        assert_eq!(t.bash_chars["sed"], 6);
        assert_eq!(t.slash["ship"], 1);
    }

    #[test]
    fn subagent_logs_are_read_only_when_asked_for() {
        let at = "2026-12-10T10:00:00Z";
        let text = reply(at, "a", 70_000, true, json!([]));
        assert_eq!(parse_text(&text, "f", "/w").first_context, 0);
        assert_eq!(parse_log(&text, "f", "/w", true).first_context, 70_000);
    }

    fn skill(name: &str, scope: &str, plugin: Option<&str>) -> SkillInfo {
        SkillInfo {
            name: name.into(),
            description: String::new(),
            tools: vec!["Claude Code".into()],
            scope: scope.into(),
            plugin: plugin.map(String::from),
            plugin_version: None,
            locations: vec![],
            real_path: format!("/w/skills/{name}"),
            files: 1,
            bytes: 1,
            has_scripts: false,
            modified: None,
            signature: String::new(),
        }
    }

    #[test]
    fn skills_without_a_call_are_listed() {
        let mut t = session();
        t.skills.insert("tools:deploy".into(), 1);
        t.skills.insert("other:lint".into(), 1);
        let installed = [
            skill("ship", "user", None),
            skill("deploy", "plugin", Some("tools@market")),
            skill("lint", "plugin", Some("tools@market")),
            skill("idle", "user", None),
            skill("off", "plugin", Some("gone@market")),
            SkillInfo { tools: vec!["Codex".into()], ..skill("codex-only", "user", None) },
        ];
        let disabled = HashSet::from(["gone@market".to_string()]);
        let u = skill_use(Agent::Claude, &installed, &disabled, std::iter::once(&t));
        assert_eq!(u.installed, 4);
        assert_eq!(u.unused.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["idle", "lint"]);
    }

    #[test]
    fn each_agent_has_its_own_skills_and_instruction_files() {
        let shared = SkillInfo { tools: vec!["Shared".into()], ..skill("shared", "user", None) };
        let mine = SkillInfo { tools: vec!["Codex".into()], ..skill("mine", "user", None) };
        let u = skill_use(Agent::Codex, &[skill("claude-only", "user", None), shared, mine], &HashSet::new(), std::iter::empty());
        assert_eq!(u.unused.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["mine", "shared"]);

        let h = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(h.path()).unwrap();
        for (path, text) in
            [(".codex/AGENTS.md", "mine"), (".claude/CLAUDE.md", "claude"), ("app/AGENTS.md", "app"), ("app/CLAUDE.md", "c")]
        {
            std::fs::create_dir_all(home.join(path).parent().unwrap()).unwrap();
            std::fs::write(home.join(path), text).unwrap();
        }
        let cwd = home.join("app").display().to_string();
        let paths: Vec<String> = instruction_files(Agent::Codex, &home, &[&cwd]).into_iter().map(|f| f.path).collect();
        assert_eq!(paths, ["~/.codex/AGENTS.md", "~/app/AGENTS.md"]);
    }

    #[test]
    fn totals_cover_the_period_and_files_are_left_alone() {
        let h = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(h.path()).unwrap();
        for dir in ["app", "app-worktree"] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
            std::fs::write(home.join(dir).join("AGENTS.md"), "rule one\nrule two\n").unwrap();
        }
        let tree = home.join("app/.claude/worktrees/w1");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::write(tree.join("AGENTS.md"), "rule one\nrule two\nrule three\n").unwrap();
        let before = std::fs::metadata(home.join("app/AGENTS.md")).unwrap().modified().unwrap();
        let now = Utc::now();
        let mut a = session();
        a.cwd = home.join("app").display().to_string();
        a.last = Some(now);
        a.peak_context = LONG_SESSION + 1;
        a.compactions = 2;
        let mut b = a.clone();
        b.cwd = home.join("app-worktree").display().to_string();
        let mut old = a.clone();
        old.last = Some(now - Duration::days(9));
        let mut c = a.clone();
        c.cwd = tree.display().to_string();
        (c.peak_context, c.compactions) = (0, 0);
        let f = compute(Agent::Claude, &[a, b, c, old], &[], &[], &home, now - Duration::days(7));
        assert_eq!(f.main, Start { runs: 3, first_median: 100_000, resent_pct: Some(150_000.0 * 100.0 / 450_000.0) });
        assert_eq!(f.subagents, Start::default());
        assert_eq!((f.past_400k, f.compactions), (2, 4));
        assert_eq!((f.tool_chars, f.tools[0].name.as_str(), f.tools[0].share), (24, "Bash", 0.75));
        assert_eq!((f.bash_chars, f.bash[0].name.as_str()), (18, "sed"));
        assert_eq!(f.files, [InstructionFile { path: "~/app/AGENTS.md".into(), bytes: 18, lines: 2, est_tokens: 4, copies: 3 }]);
        assert_eq!(std::fs::metadata(home.join("app/AGENTS.md")).unwrap().modified().unwrap(), before);
    }
}
