//! Skills your agents can load. Port of Skills/Skills.swift: the model, untrusted-text sanitising, and discovery.
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    /// Who can load it: "Claude Code", "Codex", "Shared"…
    pub tools: Vec<String>,
    /// "user" | "plugin" | "project"
    pub scope: String,
    pub plugin: Option<String>,
    pub plugin_version: Option<String>,
    /// Every place it is listed (several tools often link to one folder).
    pub locations: Vec<String>,
    pub real_path: String,
    pub files: usize,
    pub bytes: u64,
    pub has_scripts: bool,
    pub modified: Option<DateTime<Utc>>,
    /// Changes whenever a file inside changes; keys the scan cache.
    pub signature: String,
}

impl SkillInfo {
    fn scope_order(&self) -> u8 {
        match self.scope.as_str() {
            "user" => 0,
            "plugin" => 1,
            _ => 2,
        }
    }
}

// MARK: Untrusted text

/// Skill files and scanner reports are written by strangers. Strip control characters, escape sequences and the
/// Unicode tricks that make text lie about itself (bidi overrides) before any of it reaches the window.
pub fn sanitize_text(s: &str, max: usize) -> String {
    let mut out = String::with_capacity(s.len().min(max + 8));
    let mut in_escape = false;
    for c in s.chars() {
        let v = c as u32;
        if in_escape {
            if (0x40..=0x7E).contains(&v) && c != '[' {
                in_escape = false
            }
            continue;
        }
        if c == '\u{1B}' {
            in_escape = true;
            continue;
        }
        if v == 0x0A || v == 0x09 {
            out.push(c);
            continue;
        }
        if v < 0x20 || v == 0x7F || (0x80..=0x9F).contains(&v) {
            continue;
        }
        if (0x202A..=0x202E).contains(&v) || (0x2066..=0x2069).contains(&v) || v == 0x200E || v == 0x200F {
            continue;
        }
        out.push(c);
    }
    if out.chars().count() > max {
        let mut t: String = out.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    } else {
        out
    }
}

/// One line: for list rows.
pub fn sanitize_line(s: &str, max: usize) -> String {
    sanitize_text(s, max).replace(['\n', '\t'], " ")
}

// MARK: Finding skills

#[derive(Debug, Clone)]
pub struct Root {
    pub tool: String,
    pub tool_id: Option<String>,
    pub path: PathBuf,
}

/// Folders that hold skills, per tool. `AFTERWARD_SKILL_ROOTS` (colon separated) replaces them, so tests never read real skills.
pub fn roots(home: &Path) -> Vec<Root> {
    if let Ok(custom) = std::env::var("AFTERWARD_SKILL_ROOTS") {
        if !custom.is_empty() {
            return custom
                .split(':')
                .map(|p| Root { tool: p.rsplit('/').next().unwrap_or("Custom").to_string(), tool_id: None, path: PathBuf::from(p) })
                .collect();
        }
    }
    let r = |tool: &str, id: Option<&str>, rel: &str| Root { tool: tool.into(), tool_id: id.map(String::from), path: home.join(rel) };
    vec![
        r("Claude Code", Some("claude"), ".claude/skills"),
        r("Shared", None, ".agents/skills"),
        r("Codex", Some("codex"), ".codex/skills"),
        r("Pi", Some("pi"), ".pi/agent/skills"),
        r("Gemini CLI", Some("gemini"), ".gemini/skills"),
        r("OpenCode", Some("opencode"), ".config/opencode/skills"),
        r("OpenCode", Some("opencode"), ".config/opencode/skill"),
        r("Cursor", Some("cursor"), ".cursor/skills"),
        r("Goose", Some("goose"), ".config/goose/skills"),
    ]
}

fn skill_dirs(root: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|rd| rd.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

fn manifest(dir: &Path) -> Option<String> {
    use std::io::Read;
    for name in ["SKILL.md", "skill.md"] {
        if let Ok(f) = std::fs::File::open(dir.join(name)) {
            let mut buf = Vec::new();
            if f.take(16 * 1024).read_to_end(&mut buf).is_ok() {
                return Some(String::from_utf8_lossy(&buf).to_string());
            }
        }
    }
    None
}

/// The leading `---` block: name, description, including folded and block scalars.
pub fn frontmatter(text: &str) -> HashMap<String, String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = HashMap::new();
    if lines.first().map(|l| l.trim()) != Some("---") {
        return out;
    }
    let mut i = 1;
    while i < lines.len() && lines[i].trim() != "---" {
        let line = lines[i];
        i += 1;
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        let Some(colon) = line.find(':') else { continue };
        let key = line[..colon].trim().to_string();
        let mut value = line[colon + 1..].trim().to_string();
        if ["|", ">", "|-", ">-", "|+", ">+"].contains(&value.as_str()) {
            let mut parts = vec![];
            while i < lines.len()
                && (lines[i].starts_with(' ') || lines[i].starts_with('\t') || lines[i].is_empty())
                && lines[i].trim() != "---"
            {
                parts.push(lines[i].trim().to_string());
                i += 1;
            }
            value = parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ");
        } else if value.chars().count() >= 2
            && ((value.starts_with('"') && value.ends_with('"')) || (value.starts_with('\'') && value.ends_with('\'')))
        {
            value = value[1..value.len() - 1].to_string();
        }
        out.insert(key, value);
    }
    out
}

const SCRIPT_EXTENSIONS: [&str; 11] = ["py", "sh", "bash", "zsh", "js", "mjs", "ts", "rb", "pl", "command", "ps1"];

fn is_exec(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = p;
        false
    }
}

struct Measure {
    files: usize,
    bytes: u64,
    scripts: bool,
    modified: Option<DateTime<Utc>>,
    signature: String,
}

/// Size, file count and a signature that changes whenever anything inside changes. Symlinks are listed, never followed.
fn measure(dir: &Path) -> Measure {
    let (mut files, mut bytes, mut scripts, mut newest) = (0usize, 0u64, false, 0i64);
    let mut entries: Vec<String> = vec![];
    let walker = walkdir::WalkDir::new(dir).follow_links(false).into_iter().filter_entry(|e| e.file_name() != ".git");
    for e in walker.flatten() {
        if e.depth() == 0 {
            continue;
        }
        let rel = e.path().to_string_lossy()[dir.to_string_lossy().len()..].to_string();
        if e.path_is_symlink() {
            entries.push(format!("l|{rel}"));
            continue;
        }
        if !e.file_type().is_file() {
            continue;
        }
        let Ok(md) = e.metadata() else { continue };
        files += 1;
        let size = md.len();
        let mod_s = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
        bytes += size;
        newest = newest.max(mod_s);
        let ext = e.path().extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if SCRIPT_EXTENSIONS.contains(&ext.as_str()) || is_exec(e.path()) {
            scripts = true
        }
        entries.push(format!("f|{rel}|{size}|{mod_s}"));
        if files >= 5000 {
            break;
        } // a skill is a handful of files; a huge folder is itself worth a look
    }
    entries.sort();
    let mut h = Sha256::new();
    for e in &entries {
        h.update(e.as_bytes())
    }
    let sig = hex::encode(h.finalize())[..24].to_string();
    Measure { files, bytes, scripts, modified: (newest > 0).then(|| DateTime::from_timestamp(newest, 0)).flatten(), signature: sig }
}

/// Everything `discover` needs from the machine, so tests can point it at a temp folder.
pub struct Sources<'a> {
    pub home: &'a Path,
    pub roots: Vec<Root>,
    /// `installed_plugins.json` of Claude Code, if plugins should be read.
    pub plugins_file: Option<PathBuf>,
    /// Main checkouts to look in for project skills.
    pub projects: Vec<String>,
    pub enabled: &'a dyn Fn(&str) -> bool,
}

/// Every installed skill, one record per real folder (several tools linking to one folder show as one skill).
pub fn discover(src: &Sources) -> Vec<SkillInfo> {
    let mut by_real: HashMap<PathBuf, SkillInfo> = HashMap::new();
    let mut add = |dir: &Path, tool: &str, scope: &str, plugin: Option<&str>, version: Option<&str>| {
        let Ok(real) = std::fs::canonicalize(dir) else { return };
        if !real.is_dir() {
            return;
        }
        let Some(man) = manifest(&real) else { return };
        let dir_s = dir.to_string_lossy().to_string();
        if let Some(e) = by_real.get_mut(&real) {
            if !e.tools.iter().any(|t| t == tool) {
                e.tools.push(tool.into())
            }
            if !e.locations.contains(&dir_s) {
                e.locations.push(dir_s)
            }
            let new_order = match scope {
                "user" => 0,
                "plugin" => 1,
                _ => 2,
            };
            if new_order < e.scope_order() {
                e.scope = scope.into()
            }
            return;
        }
        let fm = frontmatter(&man);
        let m = measure(&real);
        let fallback = real.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        by_real.insert(
            real.clone(),
            SkillInfo {
                name: sanitize_line(fm.get("name").unwrap_or(&fallback), 80),
                description: sanitize_line(fm.get("description").map(String::as_str).unwrap_or(""), 500),
                tools: vec![tool.into()],
                scope: scope.into(),
                plugin: plugin.map(|p| sanitize_line(p, 80)),
                plugin_version: version.map(|v| sanitize_line(v, 40)),
                locations: vec![dir_s],
                real_path: real.to_string_lossy().to_string(),
                files: m.files,
                bytes: m.bytes,
                has_scripts: m.scripts,
                modified: m.modified,
                signature: m.signature,
            },
        );
    };

    for r in &src.roots {
        if r.tool_id.as_deref().map(|id| (src.enabled)(id)).unwrap_or(true) {
            for d in skill_dirs(&r.path) {
                add(&d, &r.tool, "user", None, None)
            }
        }
    }
    if std::env::var_os("AFTERWARD_SKILL_ROOTS").is_none() {
        // Plugins installed in Claude Code. Only the installed version of each, not every cached copy.
        if (src.enabled)("claude") {
            if let Some(f) = &src.plugins_file {
                if let Some(json) = std::fs::read_to_string(f).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) {
                    for (key, installs) in json.get("plugins").and_then(|p| p.as_object()).into_iter().flatten() {
                        for inst in installs.as_array().into_iter().flatten() {
                            let Some(base) = inst.get("installPath").and_then(|v| v.as_str()) else { continue };
                            if !Path::new(base).starts_with(src.home) {
                                continue;
                            } // never wander outside home
                            for d in skill_dirs(&Path::new(base).join("skills")) {
                                add(&d, "Claude Code", "plugin", Some(key), inst.get("version").and_then(|v| v.as_str()))
                            }
                        }
                    }
                }
            }
        }
        for repo in &src.projects {
            for sub in [".claude/skills", ".agents/skills"] {
                for d in skill_dirs(&Path::new(repo).join(sub)) {
                    add(&d, "Project", "project", None, None)
                }
            }
        }
    }
    let mut v: Vec<SkillInfo> = by_real.into_values().collect();
    v.sort_by(|a, b| (a.name.to_lowercase(), &a.real_path).cmp(&(b.name.to_lowercase(), &b.real_path)));
    v
}

/// Main checkouts under the project roots (`Discovery.localRepos`).
pub fn local_repos(roots: &[String]) -> Vec<String> {
    let mut v = vec![];
    for r in roots {
        if let Ok(rd) = std::fs::read_dir(r) {
            for e in rd.flatten() {
                if e.path().join(".git").exists() {
                    v.push(e.path().to_string_lossy().to_string())
                }
            }
        }
    }
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, s: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }

    #[test]
    fn sanitize_strips_escapes_controls_and_bidi() {
        assert_eq!(sanitize_text("a\u{1B}[31mred\u{1B}[0m b\u{7}c", 100), "ared bc");
        assert_eq!(sanitize_text("x\u{202E}evil\u{200F}", 100), "xevil");
        assert_eq!(sanitize_text("keep\ttabs\nand lines", 100), "keep\ttabs\nand lines");
        assert_eq!(sanitize_line("a\nb\tc", 100), "a b c");
        assert_eq!(sanitize_text("abcdefghij", 5), "abcd…");
    }

    #[test]
    fn frontmatter_handles_plain_quoted_and_block_scalars() {
        let fm = frontmatter("---\nname: my-skill\ndescription: >\n  First line\n  second line\nother: 'quoted'\n---\nbody");
        assert_eq!(fm["name"], "my-skill");
        assert_eq!(fm["description"], "First line second line");
        assert_eq!(fm["other"], "quoted");
        assert!(frontmatter("no front matter").is_empty());
    }

    #[test]
    fn discovers_dedupes_links_and_plugins() {
        let h = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(h.path()).unwrap();
        write(&home.join(".agents/skills/alpha/SKILL.md"), "---\nname: alpha\ndescription: Does a\n---\n");
        write(&home.join(".agents/skills/alpha/run.sh"), "echo hi");
        write(&home.join(".agents/skills/not-a-skill/readme.txt"), "x");
        #[cfg(unix)]
        {
            std::fs::create_dir_all(home.join(".claude/skills")).unwrap();
            std::os::unix::fs::symlink(home.join(".agents/skills/alpha"), home.join(".claude/skills/alpha")).unwrap();
        }
        write(&home.join("plug/skills/beta/SKILL.md"), "---\nname: beta\n---\n");
        write(&home.join("outside.json"), "");
        write(
            &home.join("installed.json"),
            &format!(
                "{{\"plugins\":{{\"p@m\":[{{\"installPath\":\"{}\",\"version\":\"1.2\"}},{{\"installPath\":\"/etc/elsewhere\"}}]}}}}",
                home.join("plug").display()
            ),
        );
        write(&home.join("proj/.claude/skills/gamma/skill.md"), "---\nname: gamma\n---\n");
        let all = |_: &str| true;
        let src = Sources {
            home: &home,
            roots: roots(&home),
            plugins_file: Some(home.join("installed.json")),
            projects: vec![home.join("proj").to_string_lossy().to_string()],
            enabled: &all,
        };
        std::env::remove_var("AFTERWARD_SKILL_ROOTS");
        let skills = discover(&src);
        let names: Vec<_> = skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "beta", "gamma"]);
        let a = &skills[0];
        assert!(a.has_scripts && a.files == 2 && a.scope == "user");
        #[cfg(unix)]
        {
            assert_eq!(a.tools.len(), 2);
            assert_eq!(a.locations.len(), 2);
        }
        assert_eq!(
            (skills[1].scope.as_str(), skills[1].plugin.as_deref(), skills[1].plugin_version.as_deref()),
            ("plugin", Some("p@m"), Some("1.2"))
        );
        assert_eq!(skills[2].scope, "project");
        // The signature changes when a file changes, and is stable otherwise.
        let before = a.signature.clone();
        assert_eq!(discover(&src)[0].signature, before);
        write(&home.join(".agents/skills/alpha/run.sh"), "echo changed and longer");
        assert_ne!(discover(&src)[0].signature, before);
    }

    #[test]
    fn disabled_tools_are_skipped() {
        let h = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(h.path()).unwrap();
        write(&home.join(".codex/skills/x/SKILL.md"), "---\nname: x\n---\n");
        std::env::remove_var("AFTERWARD_SKILL_ROOTS");
        let off = |id: &str| id != "codex";
        let src = Sources { home: &home, roots: roots(&home), plugins_file: None, projects: vec![], enabled: &off };
        assert!(discover(&src).is_empty());
    }
}
