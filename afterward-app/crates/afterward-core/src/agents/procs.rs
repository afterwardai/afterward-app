//! Agents running right now. Port of `AgentScanner` in Agents/Agents.swift, on `sysinfo` instead of `ps`.
use regex::Regex;
use serde::Serialize;
use std::{collections::HashMap, sync::OnceLock};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, Signal, System, UpdateKind};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AgentProc {
    pub pid: u32,
    pub ppid: u32,
    /// A catalog tool id, or "mcp".
    pub kind: String,
    pub label: String,
    pub elapsed_secs: u64,
    pub cpu: f32,
    pub rss: u64,
    pub cwd: Option<String>,
    pub command: String,
    pub busy_children: bool,
    /// "working" (CPU, or busy child processes) | "idle".
    pub state: String,
    /// An MCP server whose parent is init: its client died, nothing is using it.
    pub orphaned: bool,
}

fn exe_re(name: &str) -> Regex {
    Regex::new(&format!(r"(^|/){}( |$)", regex::escape(name))).unwrap()
}

struct Matchers {
    claude: Regex,
    codex: Regex,
    gemini: Regex,
    aider: Regex,
    opencode: Regex,
    pi: Regex,
    goose: Regex,
    zcode: Regex,
}
fn m() -> &'static Matchers {
    static M: OnceLock<Matchers> = OnceLock::new();
    M.get_or_init(|| Matchers {
        claude: exe_re("claude"),
        codex: exe_re("codex"),
        gemini: exe_re("gemini"),
        aider: exe_re("aider"),
        opencode: exe_re("opencode"),
        pi: exe_re("pi"),
        goose: exe_re("goose"),
        zcode: exe_re("zcode"),
    })
}

/// Which agent a command line belongs to (`AgentScanner.classify`).
pub fn classify(command: &str) -> Option<&'static str> {
    let c = command.to_lowercase();
    if c.contains("helper") || c.starts_with("ps ") || c.contains("afterward") || c.contains("afterward") {
        return None;
    }
    let m = m();
    if c.contains("claude-code") || m.claude.is_match(&c) {
        // The desktop app's main binary is not an agent; the CLI bundled under claude-code is.
        if c.contains(".app/contents/macos/claude") && !c.contains("claude-code") {
            return None;
        }
        return Some("claude");
    }
    if m.codex.is_match(&c) || c.contains("@openai/codex") {
        return Some("codex");
    }
    if m.gemini.is_match(&c) || c.contains("gemini-cli") {
        return Some("gemini");
    }
    if m.aider.is_match(&c) {
        return Some("aider");
    }
    if c.contains("cursor-agent") {
        return Some("cursor");
    }
    if m.opencode.is_match(&c) {
        return Some("opencode");
    }
    if m.pi.is_match(&c) || c.contains("pi-coding-agent") {
        return Some("pi");
    }
    if m.goose.is_match(&c) {
        return Some("goose");
    }
    if m.zcode.is_match(&c) || c.contains("zcode-cli") || c.contains("/.zcode/runtime") {
        return Some("zcode");
    }
    if c.contains("mcp") && !c.contains(".app/") {
        return Some("mcp");
    }
    None
}

fn label(kind: &str) -> String {
    if kind == "mcp" {
        "MCP server".into()
    } else {
        super::catalog::spec(kind).map(|s| s.name.to_string()).unwrap_or_else(|| kind.into())
    }
}

/// Some apps retitle their processes ("Codex (Aperitif)"), so the command line alone hides what they are. When argv[0] is
/// the executable's own name with a title after it, the real path is classified too. Helpers are refused either way.
/// Only the first three arguments count: later ones are data (a path or a prompt that happens to say "codex").
pub fn classify_proc(argv: &str, exe: &str) -> Option<&'static str> {
    let head: String = argv.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
    if argv.to_lowercase().contains("helper") || exe.to_lowercase().contains("helper") {
        return None;
    }
    let found = classify(&head).or_else(|| {
        let exe_name = exe.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
        let retitled = !exe_name.is_empty() && argv.to_lowercase().starts_with(&exe_name);
        if retitled {
            classify(exe)
        } else {
            None
        }
    })?;
    // Inside an app bundle only the tool's own executable counts: the Claude desktop app is not the CLI, and a Codex
    // service next to it is not an agent.
    let path = if exe.is_empty() { argv } else { exe };
    let lower = path.to_lowercase();
    if lower.contains(".app/contents/macos/") && found != "mcp" {
        let name = lower.rsplit('/').next().unwrap_or("");
        let own = super::catalog::spec(found).map(|t| t.binaries.contains(&name) || t.id == name).unwrap_or(false);
        if !own || (found == "claude" && !lower.contains("claude-code")) {
            return None;
        }
    }
    Some(found)
}
/// Everything running that looks like an agent or an MCP server. Takes ~250 ms: CPU needs two samples.
pub fn scan() -> Vec<AgentProc> {
    let mut sys = System::new();
    // The command line and executable are not read unless asked for; without them every process is just its name.
    let kind = ProcessRefreshKind::nothing().with_cpu().with_memory().with_cmd(UpdateKind::OnlyIfNotSet).with_exe(UpdateKind::OnlyIfNotSet);
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    let me = std::process::id();
    let cmd = |p: &sysinfo::Process| -> String {
        let c = p.cmd().iter().map(|s| s.to_string_lossy()).collect::<Vec<_>>().join(" ");
        if c.is_empty() {
            p.name().to_string_lossy().to_string()
        } else {
            c
        }
    };
    let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut cpu: HashMap<u32, f32> = HashMap::new();
    for (pid, p) in sys.processes() {
        cpu.insert(pid.as_u32(), p.cpu_usage());
        if let Some(pp) = p.parent() {
            kids.entry(pp.as_u32()).or_default().push(pid.as_u32())
        }
    }
    fn desc(p: u32, kids: &HashMap<u32, Vec<u32>>, cpu: &HashMap<u32, f32>, depth: u32) -> f32 {
        if depth >= 6 {
            return 0.0;
        }
        kids.get(&p).map(|k| k.iter().map(|c| cpu.get(c).copied().unwrap_or(0.0) + desc(*c, kids, cpu, depth + 1)).sum()).unwrap_or(0.0)
    }
    let mut out: Vec<AgentProc> = sys
        .processes()
        .iter()
        .filter(|(pid, _)| pid.as_u32() != me)
        .filter_map(|(pid, p)| {
            let command = cmd(p);
            let exe = p.exe().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
            let kind = classify_proc(&command, &exe)?;
            let pid = pid.as_u32();
            let ppid = p.parent().map(|x| x.as_u32()).unwrap_or(0);
            let busy = desc(pid, &kids, &cpu, 0) >= 5.0;
            let c = p.cpu_usage();
            Some(AgentProc {
                pid,
                ppid,
                kind: kind.into(),
                label: label(kind),
                elapsed_secs: p.run_time(),
                cpu: c,
                rss: p.memory(),
                cwd: None,
                command: command.chars().take(400).collect(),
                busy_children: busy,
                state: if c >= 2.0 || busy { "working".into() } else { "idle".into() },
                orphaned: kind == "mcp" && ppid == 1,
            })
        })
        .collect();
    // The working folder costs a system call per process, so only the ones we kept.
    let pids: Vec<Pid> = out.iter().map(|a| Pid::from_u32(a.pid)).collect();
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&pids), true, ProcessRefreshKind::nothing().with_cwd(UpdateKind::OnlyIfNotSet));
    for a in out.iter_mut() {
        a.cwd = sys.process(Pid::from_u32(a.pid)).and_then(|p| p.cwd()).map(|d| d.to_string_lossy().to_string());
    }
    // Agents first, then MCP servers; busiest first.
    out.sort_by(|a, b| {
        ((a.kind == "mcp") as u8).cmp(&((b.kind == "mcp") as u8)).then(b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal))
    });
    out
}

/// Sends the signal to one process, but only if it is still an agent we listed (a pid can be reused).
pub fn stop(pid: u32, force: bool) -> Result<(), String> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[Pid::from_u32(pid)]),
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::OnlyIfNotSet).with_exe(UpdateKind::OnlyIfNotSet),
    );
    let p = sys.process(Pid::from_u32(pid)).ok_or("That process has already ended.")?;
    let c = p.cmd().iter().map(|s| s.to_string_lossy()).collect::<Vec<_>>().join(" ");
    let exe = p.exe().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    if pid == std::process::id() || classify_proc(&c, &exe).is_none() {
        return Err("That is not a running agent, so I won't stop it.".into());
    }
    let sent = p.kill_with(if force { Signal::Kill } else { Signal::Term }).unwrap_or_else(|| p.kill());
    if sent {
        Ok(())
    } else {
        Err("The system refused to stop it.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifies_agents_and_mcp() {
        assert_eq!(classify("/Users/x/.local/bin/claude --resume"), Some("claude"));
        assert_eq!(classify("node /usr/lib/node_modules/@anthropic-ai/claude-code/cli.js"), Some("claude"));
        assert_eq!(classify("/Applications/Claude.app/Contents/MacOS/Claude"), None);
        assert_eq!(classify("/Applications/Claude.app/Contents/Frameworks/Claude Helper (GPU)"), None);
        assert_eq!(classify("codex exec"), Some("codex"));
        assert_eq!(classify("/opt/homebrew/bin/aider --model x"), Some("aider"));
        assert_eq!(classify("cursor-agent"), Some("cursor"));
        assert_eq!(classify("/usr/bin/pi"), Some("pi"));
        assert_eq!(classify("/usr/bin/pip install"), None); // `pi` must be a whole word
        assert_eq!(classify("npx -y @upstash/context7-mcp"), Some("mcp"));
        assert_eq!(classify("/x/afterward-app"), None);
        // A retitled Electron process is recognised by its real executable, and its helpers are refused.
        assert_eq!(classify_proc("Codex (Aperitif)", "/Applications/Codex.app/Contents/MacOS/Codex"), Some("codex"));
        assert_eq!(classify_proc("ugrep -G --exclude-dir=.git", "/home/u/.local/share/claude/versions/2.1.332"), None); // Claude's embedded grep
        assert_eq!(classify_proc("npm run storybook --port 4000 /work/codex /x", "/usr/bin/node"), None); // later arguments are data
        assert_eq!(classify_proc("node /usr/lib/node_modules/@openai/codex/bin/codex.js exec", "/usr/bin/node"), Some("codex"));
        assert_eq!(
            classify_proc(
                "Codex (Aperitif Renderer)",
                "/Applications/Codex.app/Contents/Frameworks/Codex Helper (Renderer).app/Contents/MacOS/Codex Helper (Renderer)"
            ),
            None
        );
        assert_eq!(classify_proc("claude", "/Users/x/.local/share/claude/versions/2.1.332"), Some("claude"));
        assert_eq!(classify_proc("Claude", "/Applications/Claude.app/Contents/MacOS/Claude"), None);
        assert_eq!(classify("ps -ax claude"), None);
    }
}
