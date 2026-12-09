//! Which project a working folder belongs to.

/// The project a working directory belongs to: worktrees and Conductor workspaces map back to their repository name.
pub fn project_from(cwd: &str) -> String {
    if let Some(i) = cwd.find("/.claude/worktrees/") {
        return last_component(&cwd[..i]).to_string();
    }
    if let Some(i) = cwd.find("/conductor/workspaces/") {
        return cwd[i + "/conductor/workspaces/".len()..].split('/').next().unwrap_or("").to_string();
    }
    if cwd.is_empty() {
        "unknown".into()
    } else {
        last_component(cwd).to_string()
    }
}

fn last_component(s: &str) -> &str {
    s.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktrees_and_workspaces_map_to_their_repository() {
        assert_eq!(project_from("/Users/x/Developer/afterward"), "afterward");
        assert_eq!(project_from("/Users/x/repo/.claude/worktrees/foo"), "repo");
        assert_eq!(project_from("/Users/x/conductor/workspaces/acme/city"), "acme");
        assert_eq!(project_from("/a/b/"), "b");
        assert_eq!(project_from(""), "unknown");
    }
}
