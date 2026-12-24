//! Which coding agents are on this Mac. Port of Core/ToolCatalog.swift: one entry per tool, detection by binary, app and
//! data folder, plus what the Swift version showed per tool (capabilities, notes). Versions and config paths are added here.
use serde::Serialize;
use std::path::{Path, PathBuf};

pub struct ToolSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    pub binaries: &'static [&'static str],
    /// macOS app bundle names.
    pub apps: &'static [&'static str],
    /// Relative to the home folder.
    pub data_dirs: &'static [&'static str],
    /// Settings files worth showing, relative to home.
    pub config_files: &'static [&'static str],
    pub workspaces: bool,
    pub usage: bool,
    pub agents: bool,
    pub note: Option<&'static str>,
}

const D: ToolSpec = ToolSpec {
    id: "",
    name: "",
    blurb: "",
    binaries: &[],
    apps: &[],
    data_dirs: &[],
    config_files: &[],
    workspaces: false,
    usage: false,
    agents: true,
    note: None,
};

pub const TOOLS: &[ToolSpec] = &[
    ToolSpec { id: "claude", name: "Claude Code", blurb: "Anthropic's coding agent, CLI and desktop app", binaries: &["claude"], apps: &["Claude.app"], data_dirs: &[".claude"], config_files: &[".claude/settings.json", ".claude.json"], workspaces: true, usage: true, ..D },
    ToolSpec { id: "conductor", name: "Conductor", blurb: "Runs Claude and Codex in parallel workspaces", apps: &["Conductor.app"], data_dirs: &["conductor", "Library/Application Support/com.conductor.app"], workspaces: true, agents: false, ..D },
    ToolSpec { id: "codex", name: "Codex", blurb: "OpenAI's coding agent, CLI and app", binaries: &["codex"], apps: &["Codex.app"], data_dirs: &[".codex"], config_files: &[".codex/config.toml"], workspaces: true, usage: true, ..D },
    ToolSpec { id: "superset", name: "Superset", blurb: "Runs many agents side by side in git worktrees", apps: &["Superset.app"], data_dirs: &[".superset"], workspaces: true, agents: false, ..D },
    ToolSpec { id: "pi", name: "Pi", blurb: "Minimal terminal coding agent", binaries: &["pi"], data_dirs: &[".pi/agent", ".pi"], config_files: &[".pi/agent/settings.json"], usage: true, ..D },
    ToolSpec { id: "zcode", name: "ZCode", blurb: "Z.ai's desktop coding agent", binaries: &["zcode"], apps: &["ZCode.app"], data_dirs: &[".zcode"],
        note: Some("Finds its disk footprint and running agents. Its history is an undocumented SQLite format, so usage and sessions aren't tracked yet."), ..D },
    ToolSpec { id: "cursor", name: "Cursor", blurb: "AI code editor and cursor-agent CLI", binaries: &["cursor-agent"], apps: &["Cursor.app"], data_dirs: &[".cursor"], config_files: &[".cursor/mcp.json", ".cursor/hooks.json", ".cursor/cli-config.json"], usage: true,
        note: Some("Lists Cursor Agent chats and counts activity. Cursor does not record tokens or cost on disk, so spend is not shown."), ..D },
    ToolSpec { id: "goose", name: "Goose", blurb: "Open-source agent from Block", binaries: &["goose"], data_dirs: &[".config/goose", ".local/share/goose"], config_files: &[".config/goose/config.yaml"], usage: true, ..D },
    ToolSpec { id: "gemini", name: "Gemini CLI", blurb: "Google's terminal agent", binaries: &["gemini"], data_dirs: &[".gemini"], config_files: &[".gemini/settings.json"], usage: true,
        note: Some("Reads session transcripts under ~/.gemini/tmp/<project>/chats/. Needs Gemini CLI's chat logging turned on (the default)."), ..D },
    ToolSpec { id: "aider", name: "Aider", blurb: "Pair-programming agent in the terminal", binaries: &["aider"], data_dirs: &[".aider"], config_files: &[".aider.conf.yml"], usage: true,
        note: Some("Reads per-repo .aider.chat.history.md files in your project roots. Tokens and cost come from Aider's own footers and are only present when its chat history is enabled."), ..D },
    ToolSpec { id: "grok", name: "Grok", blurb: "xAI's terminal coding agent", binaries: &["grok"], data_dirs: &[".grok"], usage: true,
        note: Some("Reads per-session summaries under ~/.grok/sessions. Grok writes tokens into its own update stream; spend is estimated from the model."), ..D },
    ToolSpec { id: "opencode", name: "OpenCode", blurb: "Open-source terminal agent", binaries: &["opencode"], data_dirs: &[".local/share/opencode", ".config/opencode"], config_files: &[".config/opencode/opencode.json"], usage: true, ..D },
];

pub fn spec(id: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|t| t.id == id)
}

impl ToolSpec {
    pub fn capabilities(&self) -> Vec<&'static str> {
        let mut v = vec![];
        if self.workspaces {
            v.push("Workspaces")
        }
        if self.usage {
            v.push("Usage")
        }
        if self.agents {
            v.push("Running agents")
        }
        v.push("Disk footprint");
        v
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Detection {
    pub id: String,
    pub name: String,
    pub blurb: String,
    pub note: Option<String>,
    pub capabilities: Vec<String>,
    pub binary: Option<String>,
    pub app: Option<String>,
    pub data_path: Option<String>,
    pub found: bool,
    /// "app installed, command at ~/.local/bin/claude" (`Detection.evidence`).
    pub evidence: String,
    pub version: Option<String>,
    /// Config files that exist.
    pub config_paths: Vec<String>,
    pub enabled: bool,
}

/// Folders executables are searched in: the usual install places plus PATH and each nvm Node version.
pub fn bin_dirs(home: &Path, path_env: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = [".local/bin", ".cargo/bin", ".bun/bin", ".volta/bin", ".npm-global/bin", ".pi/agent/bin", ".zcode/bin"]
        .iter()
        .map(|d| home.join(d))
        .collect();
    v.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].iter().map(PathBuf::from));
    v.extend(std::env::split_paths(path_env));
    if let Ok(rd) = std::fs::read_dir(home.join(".nvm/versions/node")) {
        v.extend(rd.flatten().map(|e| e.path().join("bin")))
    }
    v
}

fn is_executable(p: &Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else { return false };
    if !m.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn tilde(p: &str, home: &Path) -> String {
    match p.strip_prefix(home.to_string_lossy().as_ref()) {
        Some(rest) => format!("~{rest}"),
        None => p.to_string(),
    }
}

/// Cheap file-system checks only. No process is started. `bin_dirs` is passed in, so a test sees only its own folders and
/// not the tools installed on the machine it runs on.
pub fn detect_in(home: &Path, bin_dirs: &[PathBuf], app_dirs: &[PathBuf]) -> Vec<Detection> {
    TOOLS
        .iter()
        .map(|s| {
            let binary = s
                .binaries
                .iter()
                .find_map(|b| bin_dirs.iter().map(|d| d.join(b)).find(|p| is_executable(p)))
                .map(|p| p.to_string_lossy().to_string());
            let app = s
                .apps
                .iter()
                .find_map(|a| app_dirs.iter().map(|d| d.join(a)).find(|p| p.exists()))
                .map(|p| p.to_string_lossy().to_string());
            // An empty folder is a leftover, not an install.
            let data_path = s
                .data_dirs
                .iter()
                .map(|d| home.join(d))
                .find(|p| std::fs::read_dir(p).map(|mut r| r.next().is_some()).unwrap_or(false))
                .map(|p| p.to_string_lossy().to_string());
            let mut parts = vec![];
            if app.is_some() {
                parts.push("app installed".to_string())
            }
            if let Some(b) = &binary {
                parts.push(format!("command at {}", tilde(b, home)))
            }
            if let (Some(d), None, None) = (&data_path, &app, &binary) {
                parts.push(format!("data in {}", tilde(d, home)))
            }
            let config_paths =
                s.config_files.iter().map(|c| home.join(c)).filter(|p| p.exists()).map(|p| p.to_string_lossy().to_string()).collect();
            Detection {
                id: s.id.into(),
                name: s.name.into(),
                blurb: s.blurb.into(),
                note: s.note.map(String::from),
                capabilities: s.capabilities().into_iter().map(String::from).collect(),
                found: binary.is_some() || app.is_some() || data_path.is_some(),
                binary,
                app,
                data_path,
                evidence: parts.join(", "),
                version: None,
                config_paths,
                enabled: true,
            }
        })
        .collect()
}

pub fn app_dirs(home: &Path) -> Vec<PathBuf> {
    vec![PathBuf::from("/Applications"), home.join("Applications"), PathBuf::from("/System/Applications")]
}

/// `--version` of the command; the app's own version only when there is no command (an app's version is not the CLI's). Bounded to `timeout` so a hung CLI never blocks the page.
pub fn version_of(d: &Detection, timeout: std::time::Duration) -> Option<String> {
    if let Some(b) = &d.binary {
        return run_version(b, timeout);
    }
    d.app.as_ref().and_then(|a| app_version(Path::new(a)))
}

fn run_version(bin: &str, timeout: std::time::Duration) -> Option<String> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(bin).arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait().ok()? {
            Some(st) => {
                if !st.success() {
                    return None;
                }
                let mut out = String::new();
                use std::io::Read;
                child.stdout.take()?.take(4096).read_to_string(&mut out).ok()?;
                return parse_version(&out);
            }
            None if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => std::thread::sleep(std::time::Duration::from_millis(15)),
        }
    }
}

/// First dotted number in the output ("2.1.4 (Claude Code)" → "2.1.4").
pub fn parse_version(out: &str) -> Option<String> {
    let re = regex::Regex::new(r"\d+\.\d+(\.\d+)?([-+.][0-9A-Za-z.]+)?").ok()?;
    re.find(out.lines().next().unwrap_or("")).map(|m| m.as_str().trim_end_matches('.').to_string())
}

fn app_version(app: &Path) -> Option<String> {
    let text = std::fs::read(app.join("Contents/Info.plist")).ok()?;
    let s = String::from_utf8_lossy(&text);
    let re = regex::Regex::new(r"<key>CFBundleShortVersionString</key>\s*<string>([^<]+)</string>").ok()?;
    re.captures(&s).map(|c| c[1].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_by_binary_app_and_data_folder() {
        let h = tempfile::tempdir().unwrap();
        let bin = h.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let claude = bin.join("claude");
        std::fs::write(&claude, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::create_dir_all(h.path().join(".codex")).unwrap(); // empty: a leftover
        std::fs::create_dir_all(h.path().join(".gemini")).unwrap();
        std::fs::write(h.path().join(".gemini/settings.json"), "{}").unwrap();
        let apps = h.path().join("Apps");
        std::fs::create_dir_all(apps.join("Cursor.app")).unwrap();
        let d = detect_in(h.path(), &[bin], &[apps]);
        let get = |id: &str| d.iter().find(|x| x.id == id).unwrap();
        assert!(get("claude").found && get("claude").evidence.starts_with("command at ~/.local/bin/claude"));
        assert!(!get("codex").found);
        assert!(get("gemini").found && get("gemini").evidence.starts_with("data in ~/.gemini"));
        assert_eq!(get("gemini").config_paths.len(), 1);
        assert!(get("cursor").found && get("cursor").evidence == "app installed");
        assert!(!get("goose").found);
    }
    #[test]
    fn parses_version_output() {
        assert_eq!(parse_version("2.1.4 (Claude Code)\n").as_deref(), Some("2.1.4"));
        assert_eq!(parse_version("codex-cli 0.46.0").as_deref(), Some("0.46.0"));
        assert_eq!(parse_version("aider 0.86.1.dev"), Some("0.86.1.dev".into()));
        assert_eq!(parse_version("no numbers"), None);
    }
    #[test]
    fn reads_app_version_from_plist() {
        let h = tempfile::tempdir().unwrap();
        let app = h.path().join("X.app/Contents");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("Info.plist"), "<dict><key>CFBundleShortVersionString</key>\n<string>3.4.5</string></dict>").unwrap();
        assert_eq!(app_version(&h.path().join("X.app")).as_deref(), Some("3.4.5"));
    }
}
