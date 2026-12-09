//! Agent configuration that already exists on disk, read only. Port of AgentConfig in Traces/TraceIndex.swift.
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct McpServer {
    pub name: String,
    pub agent: String,
    pub scope: String,
    pub kind: String,
}
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Hook {
    pub event: String,
    pub matcher: String,
    pub command: String,
}

fn kind(v: &Value) -> String {
    v.get("type").and_then(Value::as_str).map(String::from).unwrap_or_else(|| {
        if v.get("url").is_some() {
            "http".into()
        } else {
            "stdio".into()
        }
    })
}

/// MCP servers Claude Code and Codex are set up with: global ones and per-project ones.
pub fn mcp_servers(home: &Path) -> Vec<McpServer> {
    let mut out = Vec::new();
    if let Some(o) = std::fs::read_to_string(home.join(".claude.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        for (k, v) in o.get("mcpServers").and_then(Value::as_object).into_iter().flatten() {
            out.push(McpServer { name: k.clone(), agent: "Claude Code".into(), scope: "All projects".into(), kind: kind(v) });
        }
        for (path, p) in o.get("projects").and_then(Value::as_object).into_iter().flatten() {
            let scope = path.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
            for (k, v) in p.get("mcpServers").and_then(Value::as_object).into_iter().flatten() {
                out.push(McpServer { name: k.clone(), agent: "Claude Code".into(), scope: scope.clone(), kind: kind(v) });
            }
        }
    }
    if let Ok(toml) = std::fs::read_to_string(home.join(".codex/config.toml")) {
        for line in toml.lines() {
            let l = line.trim();
            let Some(rest) = l.strip_prefix("[mcp_servers.").and_then(|r| r.strip_suffix(']')) else { continue };
            let name = rest.split('.').next().unwrap_or("").replace('"', "");
            if !name.is_empty() && !out.iter().any(|s| s.agent == "Codex" && s.name == name) {
                out.push(McpServer { name, agent: "Codex".into(), scope: "All projects".into(), kind: "stdio".into() });
            }
        }
    }
    out.sort_by(|a, b| (&a.agent, &a.name).cmp(&(&b.agent, &b.name)));
    out
}

/// Hooks in Claude Code's settings: when each runs and what it runs.
pub fn hooks(home: &Path) -> Vec<Hook> {
    let Some(o) = std::fs::read_to_string(home.join(".claude/settings.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return vec![];
    };
    let mut out = Vec::new();
    for (event, v) in o.get("hooks").and_then(Value::as_object).into_iter().flatten() {
        for g in v.as_array().into_iter().flatten() {
            for h in g.get("hooks").and_then(Value::as_array).into_iter().flatten() {
                if let Some(c) = h.get("command").and_then(Value::as_str) {
                    out.push(Hook {
                        event: event.clone(),
                        matcher: g.get("matcher").and_then(Value::as_str).unwrap_or("").into(),
                        command: c.into(),
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| (&a.event, &a.command).cmp(&(&b.event, &b.command)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_servers_and_hooks_from_a_fake_home() {
        let h = tempfile::tempdir().unwrap();
        std::fs::write(
            h.path().join(".claude.json"),
            r#"{"mcpServers":{"github":{"type":"http"}},"projects":{"/Users/x/api":{"mcpServers":{"postgres":{"command":"pg"}}}}}"#,
        )
        .unwrap();
        std::fs::create_dir_all(h.path().join(".codex")).unwrap();
        std::fs::write(h.path().join(".codex/config.toml"), "[mcp_servers.filesystem]\ncommand = \"x\"\n[mcp_servers.filesystem.env]\n")
            .unwrap();
        std::fs::create_dir_all(h.path().join(".claude")).unwrap();
        std::fs::write(
            h.path().join(".claude/settings.json"),
            r#"{"hooks":{"PostToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"cargo fmt"}]}]}}"#,
        )
        .unwrap();
        let s = mcp_servers(h.path());
        assert_eq!(s.len(), 3);
        assert!(s.iter().any(|x| x.name == "postgres" && x.scope == "api" && x.kind == "stdio"));
        assert!(s.iter().any(|x| x.name == "github" && x.kind == "http"));
        assert_eq!(s.iter().filter(|x| x.agent == "Codex").count(), 1);
        assert_eq!(hooks(h.path()), vec![Hook { event: "PostToolUse".into(), matcher: "Edit".into(), command: "cargo fmt".into() }]);
    }
    #[test]
    fn missing_files_are_empty() {
        assert!(mcp_servers(Path::new("/nope")).is_empty() && hooks(Path::new("/nope")).is_empty());
    }
}
