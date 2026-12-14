//! Naming a shell command by what it is.
use std::path::Path;

const MULTI_WORD: [&str; 22] = [
    "npm",
    "pnpm",
    "yarn",
    "bun",
    "cargo",
    "git",
    "swift",
    "go",
    "make",
    "docker",
    "npx",
    "uv",
    "gh",
    "kubectl",
    "brew",
    "pip",
    "pip3",
    "python",
    "python3",
    "node",
    "xcodebuild",
    "deno",
];

/// Leading `cd` steps and comment lines say where or why, not what ran.
fn skip_preamble(mut c: &str) -> &str {
    loop {
        c = c.trim_start();
        let end = if c.starts_with('#') {
            c.find('\n').map(|i| i + 1)
        } else if c.starts_with("cd ") {
            ["&&", ";", "|", "\n"].iter().filter_map(|s| c.find(s).map(|i| (i, i + s.len()))).min().map(|x| x.1)
        } else {
            None
        };
        match end {
            Some(i) => c = &c[i..],
            None => return c,
        }
    }
}

/// "cd x && cargo test --all" becomes "cargo test": what the command is, without its arguments.
pub fn command_key(cmd: &str) -> String {
    let c = skip_preamble(cmd);
    let words: Vec<&str> = c.split([' ', '\n']).filter(|w| !w.is_empty()).filter(|w| !w.contains('=') || w.starts_with('-')).collect();
    let Some(first) = words.first() else { return "shell".into() };
    let head = Path::new(first).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| first.to_string());
    if !(MULTI_WORD.contains(&head.as_str()) && words.len() > 1 && !words[1].starts_with('-')) {
        return head.chars().take(40).collect();
    }
    if matches!(head.as_str(), "npm" | "pnpm" | "yarn" | "bun") && words[1] == "run" && words.len() > 2 {
        return format!("{head} run {}", words[2]).chars().take(40).collect();
    }
    format!("{head} {}", words[1]).chars().take(40).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_keys() {
        assert_eq!(command_key("cd x && cargo test --all"), "cargo test");
        assert_eq!(command_key("pnpm run build"), "pnpm run build");
        assert_eq!(command_key("FOO=1 /usr/bin/ls -la"), "ls");
        assert_eq!(command_key("git -C x status"), "git");
        assert_eq!(command_key(""), "shell");
        assert_eq!(command_key("npm install"), "npm install");
    }

    #[test]
    fn arguments_and_variables_are_left_out() {
        assert_eq!(command_key("cd x && cargo test --all"), "cargo test");
        assert_eq!(command_key("pnpm run build"), "pnpm run build");
        assert_eq!(command_key("npm install left-pad"), "npm install");
        assert_eq!(command_key("git --no-pager log"), "git");
        assert_eq!(command_key("FOO=1 /usr/bin/ls -la"), "ls");
        assert_eq!(command_key("  "), "shell");
        assert_eq!(command_key("psql -f x.sql"), "psql");
        assert_eq!(command_key("cd /a/b\nsed -n 1,9p f"), "sed");
        assert_eq!(command_key("# look first\ncd x; grep -rn foo ."), "grep");
    }
}
