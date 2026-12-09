//! What each agent is configured with, read from its own files and never changed here. Port of `AgentConfig` in
//! Traces/TraceIndex.swift (Claude Code and Codex MCP servers, Claude Code hooks), widened to Cursor, Gemini CLI and
//! OpenCode, which store the same things in files of their own. Secrets in `env` and arguments are never returned.
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct McpServer {
    pub name: String,
    /// Display name of the agent ("Claude Code").
    pub agent: String,
    pub agent_id: String,
    /// "All projects" or the project folder name.
    pub scope: String,
    /// "stdio" | "http" | "sse"
    pub kind: String,
    /// The program, or the host for a remote server. No arguments, no environment.
    pub target: String,
    pub source: String,
    /// Program and arguments, or the URL, for the safety check. May hold secrets, so it is never sent anywhere.
    #[serde(skip)]
    pub line: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Hook {
    pub agent: String,
    pub agent_id: String,
    pub event: String,
    /// Empty = every tool.
    pub matcher: String,
    pub command: String,
    /// "command" | "prompt" | …
    pub kind: String,
    pub source: String,
}

fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

fn kind_of(v: &Value) -> String {
    v.get("type")
        .and_then(Value::as_str)
        .map(|t| {
            match t {
                "local" => "stdio",
                "remote" => "http",
                o => o,
            }
            .to_string()
        })
        .unwrap_or_else(|| if v.get("url").is_some() || v.get("httpUrl").is_some() { "http".into() } else { "stdio".into() })
}

/// "npx", never "npx -y @scope/pkg --token abc".
fn target_of(v: &Value) -> String {
    if let Some(u) = v.get("url").or_else(|| v.get("httpUrl")).and_then(Value::as_str) {
        let rest = u.split("://").nth(1).unwrap_or(u);
        return rest.split(['/', '?', '#']).next().unwrap_or("").rsplit('@').next().unwrap_or("").to_string();
    }
    let cmd = match v.get("command") {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Array(a)) => a.first().and_then(Value::as_str).map(String::from),
        _ => None,
    };
    cmd.map(|c| c.rsplit('/').next().unwrap_or(&c).to_string()).unwrap_or_default()
}

fn line_of(v: &Value) -> String {
    if let Some(u) = v.get("url").or_else(|| v.get("httpUrl")).and_then(Value::as_str) {
        return u.to_string();
    }
    let words = |x: Option<&Value>| match x {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a.iter().filter_map(|w| w.as_str().map(String::from)).collect(),
        _ => vec![],
    };
    let mut all = words(v.get("command"));
    all.extend(words(v.get("args")));
    all.join(" ")
}

fn servers_from(map: Option<&Value>, agent: &str, id: &str, scope: &str, source: &str, out: &mut Vec<McpServer>) {
    for (name, v) in map.and_then(Value::as_object).into_iter().flatten() {
        out.push(McpServer {
            name: name.clone(),
            agent: agent.into(),
            agent_id: id.into(),
            scope: scope.into(),
            kind: kind_of(v),
            target: target_of(v),
            source: source.into(),
            line: line_of(v),
        });
    }
}

pub fn claude_mcp(home: &Path) -> Vec<McpServer> {
    let p = home.join(".claude.json");
    let Some(o) = read_json(&p) else { return vec![] };
    let src = p.to_string_lossy().to_string();
    let mut out = vec![];
    servers_from(o.get("mcpServers"), "Claude Code", "claude", "All projects", &src, &mut out);
    for (path, proj) in o.get("projects").and_then(Value::as_object).into_iter().flatten() {
        let scope = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.clone());
        servers_from(proj.get("mcpServers"), "Claude Code", "claude", &scope, &src, &mut out);
    }
    out
}

pub fn codex_mcp(home: &Path) -> Vec<McpServer> {
    let p = home.join(".codex/config.toml");
    let Some(t) = std::fs::read_to_string(&p).ok().and_then(|s| s.parse::<toml::Table>().ok()) else { return vec![] };
    let Some(servers) = t.get("mcp_servers").and_then(|v| v.as_table()) else { return vec![] };
    servers
        .iter()
        .map(|(name, v)| {
            let json = serde_json::to_value(v).unwrap_or(Value::Null);
            McpServer {
                name: name.clone(),
                agent: "Codex".into(),
                agent_id: "codex".into(),
                scope: "All projects".into(),
                kind: kind_of(&json),
                target: target_of(&json),
                source: p.to_string_lossy().to_string(),
                line: line_of(&json),
            }
        })
        .collect()
}

fn json_mcp(home: &Path, rel: &str, key: &str, agent: &str, id: &str) -> Vec<McpServer> {
    let p = home.join(rel);
    let mut out = vec![];
    if let Some(o) = read_json(&p) {
        servers_from(o.get(key), agent, id, "All projects", &p.to_string_lossy(), &mut out)
    }
    out
}

/// Every MCP server set up for any agent, sorted by agent then name.
pub fn mcp_servers(home: &Path) -> Vec<McpServer> {
    let mut v = claude_mcp(home);
    v.extend(codex_mcp(home));
    v.extend(json_mcp(home, ".cursor/mcp.json", "mcpServers", "Cursor", "cursor"));
    v.extend(json_mcp(home, ".gemini/settings.json", "mcpServers", "Gemini CLI", "gemini"));
    v.extend(json_mcp(home, ".config/opencode/opencode.json", "mcp", "OpenCode", "opencode"));
    v.sort_by(|a, b| (&a.agent, &a.name, &a.scope).cmp(&(&b.agent, &b.name, &b.scope)));
    v
}

/// `{ "Event": [ { "matcher": "Edit|Write", "hooks": [ { "type": "command", "command": "…" } ] } ] }`: the shape Claude Code
/// and Gemini CLI use.
fn nested_hooks(hooks: Option<&Value>, agent: &str, id: &str, source: &str, out: &mut Vec<Hook>) {
    for (event, groups) in hooks.and_then(Value::as_object).into_iter().flatten() {
        for g in groups.as_array().into_iter().flatten() {
            let matcher = g.get("matcher").and_then(Value::as_str).unwrap_or("").to_string();
            for h in g.get("hooks").and_then(Value::as_array).into_iter().flatten() {
                let kind = h.get("type").and_then(Value::as_str).unwrap_or("command").to_string();
                let text = h.get("command").or_else(|| h.get("prompt")).or_else(|| h.get("url")).and_then(Value::as_str);
                if let Some(c) = text {
                    out.push(Hook {
                        agent: agent.into(),
                        agent_id: id.into(),
                        event: event.clone(),
                        matcher: matcher.clone(),
                        command: c.into(),
                        kind,
                        source: source.into(),
                    })
                }
            }
        }
    }
}

pub fn claude_hooks(home: &Path) -> Vec<Hook> {
    let p = home.join(".claude/settings.json");
    let mut out = vec![];
    if let Some(o) = read_json(&p) {
        nested_hooks(o.get("hooks"), "Claude Code", "claude", &p.to_string_lossy(), &mut out)
    }
    out
}

/// Every hook set up for any agent, by agent, event, then command.
pub fn hooks(home: &Path) -> Vec<Hook> {
    let mut v = claude_hooks(home);
    let g = home.join(".gemini/settings.json");
    if let Some(o) = read_json(&g) {
        nested_hooks(o.get("hooks"), "Gemini CLI", "gemini", &g.to_string_lossy(), &mut v)
    }
    // Cursor: { "hooks": { "beforeShellExecution": [ { "command": "…" } ] } }
    let c = home.join(".cursor/hooks.json");
    if let Some(o) = read_json(&c) {
        for (event, list) in o.get("hooks").and_then(Value::as_object).into_iter().flatten() {
            for h in list.as_array().into_iter().flatten() {
                if let Some(cmd) = h.get("command").and_then(Value::as_str) {
                    v.push(Hook {
                        agent: "Cursor".into(),
                        agent_id: "cursor".into(),
                        event: event.clone(),
                        matcher: h.get("matcher").and_then(Value::as_str).unwrap_or("").into(),
                        command: cmd.into(),
                        kind: "command".into(),
                        source: c.to_string_lossy().to_string(),
                    });
                }
            }
        }
    }
    v.sort_by(|a, b| (&a.agent, &a.event, &a.command).cmp(&(&b.agent, &b.event, &b.command)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(p: &Path, s: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }

    #[test]
    fn reads_claude_global_and_project_servers_without_secrets() {
        let h = tempfile::tempdir().unwrap();
        w(
            &h.path().join(".claude.json"),
            r#"{"mcpServers":{"github":{"command":"/opt/bin/npx","args":["-y","pkg","--token","SECRET"],"env":{"GITHUB_TOKEN":"SECRET"}},
            "linear":{"type":"http","url":"https://user:pw@mcp.linear.app/mcp?key=SECRET"}},
            "projects":{"/Users/x/api-server":{"mcpServers":{"postgres":{"command":"psql-mcp"}}},"/Users/x/none":{}}}"#,
        );
        let s = claude_mcp(h.path());
        assert_eq!(s.len(), 3);
        let gh = s.iter().find(|x| x.name == "github").unwrap();
        assert_eq!((gh.kind.as_str(), gh.target.as_str(), gh.scope.as_str()), ("stdio", "npx", "All projects"));
        let lin = s.iter().find(|x| x.name == "linear").unwrap();
        assert_eq!((lin.kind.as_str(), lin.target.as_str()), ("http", "mcp.linear.app"));
        assert_eq!(s.iter().find(|x| x.name == "postgres").unwrap().scope, "api-server");
        let dump = serde_json::to_string(&s).unwrap();
        assert!(!dump.contains("SECRET") && !dump.contains("pw@"));
    }

    #[test]
    fn reads_codex_toml_servers_including_quoted_names() {
        let h = tempfile::tempdir().unwrap();
        w(&h.path().join(".codex/config.toml"), "model = \"x\"\n[mcp_servers.computer-use]\ncommand = \"/a/b/cu\"\n[mcp_servers.computer-use.env]\nK = \"v\"\n[mcp_servers.\"my.server\"]\nurl = \"https://h.example/mcp\"\n");
        let s = codex_mcp(h.path());
        assert_eq!(s.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["computer-use", "my.server"]);
        assert_eq!((s[0].kind.as_str(), s[0].target.as_str()), ("stdio", "cu"));
        assert_eq!((s[1].kind.as_str(), s[1].target.as_str()), ("http", "h.example"));
    }

    #[test]
    fn reads_other_agents_and_tolerates_bad_files() {
        let h = tempfile::tempdir().unwrap();
        w(&h.path().join(".cursor/mcp.json"), r#"{"mcpServers":{"fs":{"command":"fs-mcp"}}}"#);
        w(
            &h.path().join(".config/opencode/opencode.json"),
            r#"{"mcp":{"remote1":{"type":"remote","url":"https://r.example"},"loc":{"type":"local","command":["/x/y","a"]}}}"#,
        );
        w(&h.path().join(".gemini/settings.json"), "{ not json");
        let s = mcp_servers(h.path());
        assert_eq!(
            s.iter().map(|x| (x.agent_id.as_str(), x.name.as_str(), x.kind.as_str(), x.target.as_str())).collect::<Vec<_>>(),
            vec![("cursor", "fs", "stdio", "fs-mcp"), ("opencode", "loc", "stdio", "y"), ("opencode", "remote1", "http", "r.example")]
        );
        assert!(mcp_servers(Path::new("/definitely/not/here")).is_empty());
    }

    #[test]
    fn reads_hooks_with_matchers_and_other_kinds() {
        let h = tempfile::tempdir().unwrap();
        w(
            &h.path().join(".claude/settings.json"),
            r#"{"hooks":{"PostToolUse":[{"matcher":"Edit|Write","hooks":[{"type":"command","command":"prettier --check \"$FILE\""},{"type":"command"}]}],
            "Stop":[{"hooks":[{"type":"command","command":"~/bin/notify.sh done"}]}],"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"prompt","prompt":"Is this safe?"}]}]}}"#,
        );
        w(&h.path().join(".cursor/hooks.json"), r#"{"version":1,"hooks":{"beforeShellExecution":[{"command":"./guard.sh"}]}}"#);
        let hooks = hooks(h.path());
        assert_eq!(hooks.len(), 4);
        let post = hooks.iter().find(|x| x.event == "PostToolUse").unwrap();
        assert_eq!(
            (post.matcher.as_str(), post.command.as_str(), post.agent_id.as_str()),
            ("Edit|Write", "prettier --check \"$FILE\"", "claude")
        );
        assert_eq!(hooks.iter().find(|x| x.event == "Stop").unwrap().matcher, "");
        assert_eq!(hooks.iter().find(|x| x.event == "PreToolUse").unwrap().kind, "prompt");
        assert_eq!(hooks.iter().find(|x| x.agent_id == "cursor").unwrap().command, "./guard.sh");
    }
}
