//! Small text helpers shared by the parsers: prompt cleaning, shell command keys, project names.

/// One line, cut to `n` characters with an ellipsis.
pub fn clip(s: &str, n: usize) -> String {
    let one = s.replace('\n', " ");
    if one.chars().count() > n {
        let mut t: String = one.chars().take(n).collect();
        t.push('…');
        t
    } else {
        one
    }
}

/// Keep the end of a long text (command output ends with the verdict).
pub fn clip_tail(s: &str, n: usize) -> String {
    let c = s.chars().count();
    if c > n {
        let t: String = s.chars().skip(c - n).collect();
        format!("…{t}")
    } else {
        s.to_string()
    }
}

pub fn clip_head(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        let mut t: String = s.chars().take(n).collect();
        t.push('…');
        t
    } else {
        s.to_string()
    }
}

/// Machine text that the agent harness injects as a "user" message. Not something the person typed.
const NOISE: [&str; 7] = [
    "<local-command-stdout",
    "<local-command-caveat",
    "<task-notification",
    "<user-prompt-submit-hook",
    "Caveat:",
    "[Request interrupted",
    "<bash-",
];

/// Harness reminders sit in front of the real request; drop them and keep what follows.
fn strip_reminders(s: &str) -> &str {
    let mut t = s.trim();
    while t.starts_with("<system-reminder>") {
        match t.find("</system-reminder>") {
            Some(e) => t = t[e + "</system-reminder>".len()..].trim_start(),
            None => return "",
        }
    }
    t
}

/// A spawned session opens with a note about where it came from. The task follows it.
pub fn drop_preamble(t: &str) -> &str {
    let rest = t.strip_prefix("Background (").and_then(|r| r.split_once("):")).map(|(_, rest)| rest.trim_start());
    rest.filter(|r| !r.is_empty()).unwrap_or(t)
}

/// Pasted text arrives wrapped in `<pasted_content id=…>` tags; keep the text.
fn untag(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find("<pasted_content").into_iter().chain(rest.find("</pasted_content")).min() {
        out.push_str(&rest[..i]);
        match rest[i..].find('>') {
            Some(e) => rest = &rest[i + e + 1..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// A readable prompt from a user message, or None when it is machine text.
/// Skill expansions bury the real request after `ARGUMENTS:`; pasted images lead with `[Image: …]`;
/// slash commands arrive as `<command-name>` tags and are shown as `/name args`.
pub fn clean_prompt(raw: &str, max: usize) -> Option<String> {
    let mut t = strip_reminders(raw).to_string();
    if t.is_empty() {
        return None;
    }
    if NOISE.iter().any(|n| t.starts_with(n)) {
        return None;
    }
    if t.starts_with("<command-name>") || t.starts_with("<command-message>") {
        let tag = |name: &str| -> Option<String> {
            let open = format!("<{name}>");
            let close = format!("</{name}>");
            let a = t.find(&open)? + open.len();
            let b = t[a..].find(&close)? + a;
            Some(t[a..b].trim().to_string())
        };
        let name = tag("command-name").or_else(|| tag("command-message")).unwrap_or_default();
        if name.is_empty() {
            return None;
        }
        let args = tag("command-args").unwrap_or_default();
        let name = name.trim_start_matches('/');
        let s = if args.is_empty() { format!("/{name}") } else { format!("/{name} {args}") };
        return Some(s.chars().take(max).collect());
    }
    if let Some(i) = t.find("ARGUMENTS:") {
        t = t[i + "ARGUMENTS:".len()..].to_string()
    } else if t.starts_with("Base directory for this skill") {
        return None;
    }
    while t.starts_with("[Image") {
        match t.find(']') {
            Some(e) => t = t[e + 1..].trim().to_string(),
            None => break,
        }
    }
    let t = untag(&t).replace('\n', " ");
    let t = drop_preamble(t.trim());
    if t.is_empty() {
        None
    } else {
        Some(t.chars().take(max).collect())
    }
}

/// Title rule from Usage.swift: not a tag, not a request marker, then cleaned to 100 characters.
pub fn clean_title(raw: &str) -> Option<String> {
    let t = strip_reminders(raw);
    if t.is_empty() || t.starts_with('<') || t.starts_with("[Request") {
        return None;
    }
    clean_prompt(t, 100)
}

/// Replace the working folder and home prefix so paths read short.
pub fn short_path(p: &str, cwd: &str) -> String {
    let home = dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_default();
    let mut s = if cwd.is_empty() { p.to_string() } else { p.replace(&format!("{cwd}/"), "") };
    if !home.is_empty() {
        s = s.replace(&home, "~")
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prompts() {
        assert_eq!(clean_prompt("[Image: a.png] fix the thing", 100).as_deref(), Some("fix the thing"));
        assert_eq!(clean_prompt("skill text ARGUMENTS: do x", 100).as_deref(), Some("do x"));
        assert_eq!(clean_prompt("<system-reminder>x</system-reminder>", 100), None);
        assert_eq!(
            clean_prompt("<system-reminder>\nctx\n</system-reminder>\n\nBackground: do the thing", 100).as_deref(),
            Some("Background: do the thing")
        );
        assert_eq!(clean_title("<system-reminder>a</system-reminder> Fix login").as_deref(), Some("Fix login"));
        assert_eq!(
            clean_prompt("<command-name>/review</command-name><command-args>pr 4</command-args>", 100).as_deref(),
            Some("/review pr 4")
        );
        assert_eq!(clean_prompt("Base directory for this skill: x", 100), None);
        assert_eq!(clean_title("<x>"), None);
        assert_eq!(clean_prompt("a\nb", 100).as_deref(), Some("a b"));
        assert_eq!(
            clean_prompt("<pasted_content id=\"08\">One PR each</pasted_content id=\"08\"> please", 100).as_deref(),
            Some("One PR each please")
        );
        assert_eq!(clean_prompt("Background (from another session): Fix it", 100).as_deref(), Some("Fix it"));
    }
    #[test]
    fn clips() {
        assert_eq!(clip("abcdef", 3), "abc…");
        assert_eq!(clip_tail("abcdef", 3), "…def");
    }
}
