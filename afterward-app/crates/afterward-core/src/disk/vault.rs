//! Recovery snapshots taken before a workspace with unsaved work is removed. Port of Cleanup/Vault.swift.
use super::scan::Entry;
use super::util::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub repo_path: String,
    pub branch: Option<String>,
    pub head_sha: String,
    pub date: String,
    pub has_bundle: bool,
    pub has_patch: bool,
    pub has_untracked: bool,
    pub bytes: u64,
    pub notes: Vec<String>,
}

pub fn root() -> PathBuf {
    let r = crate::base::paths::cleanup_dir().join("Vault");
    let _ = std::fs::create_dir_all(&r);
    r
}

pub fn needs_snapshot(e: &Entry) -> bool {
    if e.kind != "workspace" {
        return false;
    }
    let Some(g) = &e.git else { return false };
    g.dirty > 0 || (!g.merged && e.pr.as_ref().is_none_or(|p| p.state != "MERGED") && g.unpushed > 0)
}

fn file_size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// ids name a folder inside the vault and a git ref, and meta.json is just a file: never trust it to point elsewhere.
pub fn valid_id(id: &str, folder: Option<&str>) -> bool {
    !id.is_empty() && !id.contains('/') && !id.contains('\\') && !id.contains("..") && id != "." && folder.is_none_or(|f| f == id)
}
fn ref_name(id: &str) -> String {
    format!("refs/vault/{}", id.chars().map(|c| if c.is_alphanumeric() || "._-".contains(c) { c } else { '-' }).collect::<String>())
}

/// A new snapshot folder that no earlier snapshot uses. Same-named workspaces can be removed within one second.
fn claim(root: &Path, name: &str) -> Result<(String, std::path::PathBuf), String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    for n in 1..1000 {
        let id = if n == 1 { name.to_string() } else { format!("{name}-{n}") };
        let dir = root.join(&id);
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok((id, dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Could not make a new snapshot folder. Nothing was removed.".into())
}

/// Ok(None) when there is nothing worth saving. Any failure means the caller must not remove the folder.
pub fn archive(e: &Entry) -> Result<Option<VaultItem>, String> {
    if !needs_snapshot(e) {
        return Ok(None);
    }
    let Some(repo) = e.repo.clone() else { return Ok(None) };
    let wt = Path::new(&e.path);
    let stamp = format!("{}-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"), e.name);
    if !valid_id(&stamp, None) {
        return Err("The workspace name is not safe to use as a snapshot name.".into());
    }
    let (id, dir) = claim(&root(), &stamp)?;
    let mut item = VaultItem {
        id: id.clone(),
        name: e.name.clone(),
        path: e.path.clone(),
        repo_path: repo,
        branch: e.branch.clone(),
        head_sha: git(wt, &["rev-parse", "HEAD"]).1.trim().to_string(),
        date: now_iso(),
        has_bundle: false,
        has_patch: false,
        has_untracked: false,
        bytes: 0,
        notes: vec![],
    };
    let mut problems: Vec<String> = vec![];
    let bundle = dir.join("commits.bundle");
    if git(wt, &["bundle", "create", &bundle.to_string_lossy(), "HEAD", "--not", "--remotes"]).0 == 0 {
        if file_size(&bundle) > 500_000_000 {
            let _ = std::fs::remove_file(&bundle);
            problems.push("the unpushed commits are over 500 MB".into());
        } else {
            item.has_bundle = true;
        }
    } else if e.git.as_ref().map_or(0, |g| g.unpushed) > 0 {
        problems.push("the unpushed commits couldn't be bundled".into());
    }
    let (code, diff) = git_bytes(wt, &["diff", "HEAD", "--binary"]);
    if code != 0 {
        problems.push("the uncommitted changes couldn't be read".into());
    } else if !diff.is_empty() {
        std::fs::write(dir.join("changes.patch"), &diff).map_err(|e| e.to_string())?;
        item.has_patch = true;
    }
    let (_, untracked) = git_bytes(wt, &["ls-files", "--others", "--exclude-standard", "-z"]);
    if !untracked.is_empty() {
        let list = dir.join("untracked.list");
        std::fs::write(&list, &untracked).map_err(|e| e.to_string())?;
        let tgz = dir.join("untracked.tgz");
        if run("tar", &["-czf", &tgz.to_string_lossy(), "-C", &e.path, "--null", "-T", &list.to_string_lossy()], None).0 == 0 {
            if file_size(&tgz) > 300_000_000 {
                let _ = std::fs::remove_file(&tgz);
                problems.push("the untracked files are over 300 MB".into());
            } else {
                item.has_untracked = true;
            }
        } else {
            problems.push("the untracked files couldn't be archived".into());
        }
        let _ = std::fs::remove_file(&list);
    }
    // Both removals below are of Afterward's own scratch files inside a snapshot folder it just created.
    if !problems.is_empty() {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("Not everything could be saved ({}). Nothing was removed.", problems.join("; ")));
    }
    if !(item.has_bundle || item.has_patch || item.has_untracked) {
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(None);
    }
    item.bytes = du(&dir);
    std::fs::write(dir.join("meta.json"), serde_json::to_vec_pretty(&item).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(Some(item))
}

pub fn list() -> Vec<VaultItem> {
    let Ok(rd) = std::fs::read_dir(root()) else { return vec![] };
    let mut v: Vec<VaultItem> = rd
        .flatten()
        .filter_map(|d| {
            let item: VaultItem = serde_json::from_slice(&std::fs::read(d.path().join("meta.json")).ok()?).ok()?;
            valid_id(&item.id, d.file_name().to_str()).then_some(item)
        })
        .collect();
    v.sort_by(|a, b| b.date.cmp(&a.date));
    v
}

/// Moves the snapshot folder to the Trash through `mover` (the guarded one in the app).
pub fn delete(id: &str, mover: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    if !valid_id(id, None) {
        return Err("That is not a snapshot.".into());
    }
    mover(&root().join(id))
}

pub fn restore(i: &VaultItem) -> Result<(), String> {
    let sha_ok = i.head_sha.len() >= 7 && i.head_sha.len() <= 64 && i.head_sha.chars().all(|c| c.is_ascii_hexdigit());
    if !valid_id(&i.id, None) || !sha_ok {
        return Err("This snapshot's record is damaged, so it can't be restored automatically.".into());
    }
    let dir = root().join(&i.id);
    let repo = Path::new(&i.repo_path);
    if !repo.join(".git").exists() {
        return Err(format!("The repository {} no longer exists.", i.repo_path));
    }
    if Path::new(&i.path).exists() {
        return Err(format!("{} already exists.", i.path));
    }
    if i.has_bundle && git(repo, &["fetch", &dir.join("commits.bundle").to_string_lossy(), &format!("HEAD:{}", ref_name(&i.id))]).0 != 0 {
        return Err("Couldn't import the saved commits.".into());
    }
    if git(repo, &["worktree", "add", "--detach", &i.path, &i.head_sha]).0 != 0 {
        return Err(format!("Couldn't recreate the worktree at commit {}.", &i.head_sha[..8.min(i.head_sha.len())]));
    }
    let wt = Path::new(&i.path);
    if let Some(b) = &i.branch {
        let tip = git(repo, &["rev-parse", "--verify", "-q", &format!("refs/heads/{b}")]);
        if tip.0 != 0 {
            let _ = git(wt, &["checkout", "-b", b]);
        } else if tip.1.trim() == i.head_sha {
            let _ = git(wt, &["checkout", b]);
        }
        // Branch moved on since: leave the worktree detached at the saved commit rather than guess.
    }
    if i.has_patch && git(wt, &["apply", "--binary", &dir.join("changes.patch").to_string_lossy()]).0 != 0 {
        return Err("Worktree restored, but the saved changes didn't apply cleanly. The patch is still in the vault.".into());
    }
    if i.has_untracked {
        let _ = run("tar", &["-xzf", &dir.join("untracked.tgz").to_string_lossy(), "-C", &i.path], None);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_second_snapshot_never_reuses_the_first_folder() {
        let d = tempfile::tempdir().unwrap();
        let (a, first) = super::claim(d.path(), "20260101-000000-x").unwrap();
        std::fs::write(first.join("changes.patch"), "kept").unwrap();
        let (b, second) = super::claim(d.path(), "20260101-000000-x").unwrap();
        assert_ne!(a, b);
        assert_ne!(first, second);
        assert!(std::fs::read_dir(second).unwrap().next().is_none());
    }
}
