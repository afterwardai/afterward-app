//! Taking a skill out of use, reversibly. Port of Skills/SkillQuarantine.swift. The folder is moved into the quarantine
//! (inside Afterward's data folder) with a record of every link that pointed at it, so restoring puts everything back.
//! Scanner findings are heuristics, so removal has to be reversible. Nothing here deletes: the only removals go through
//! the `trash` callback, which the caller wires to `crate::safety::trash`.
use super::skills::SkillInfo;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Link {
    pub path: String,
    pub target: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Quarantined {
    pub id: String,
    pub name: String,
    pub original_path: String,
    pub links: Vec<Link>,
    pub tools: Vec<String>,
    pub removed_at: DateTime<Utc>,
    pub bytes: u64,
    /// What the scan said when it was removed.
    pub verdict: Option<String>,
    pub score: Option<i64>,
    pub top_finding: Option<String>,
}

pub fn directory(data_dir: &Path) -> PathBuf {
    data_dir.join("SkillQuarantine")
}

#[derive(Debug, Default, serde::Serialize)]
pub struct Plan {
    /// Indexes into the skills passed to `plan`.
    pub removable: Vec<usize>,
    pub skipped: Vec<Skipped>,
}
#[derive(Debug, serde::Serialize)]
pub struct Skipped {
    pub index: usize,
    pub name: String,
    pub scope: String,
    pub reason: String,
}

fn is_symlink(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}
fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Which of these may be removed. Plugin and project skills are not yours to delete from here: a plugin puts its skills
/// back on the next update, and a project's live in a git repository.
pub fn plan(skills: &[SkillInfo], home: &Path, roots: &[PathBuf]) -> Plan {
    let mut plan = Plan::default();
    let roots: Vec<PathBuf> = roots.iter().map(|r| real(r)).collect();
    let home = real(home);
    for (i, s) in skills.iter().enumerate() {
        let skip = |reason: String| Skipped { index: i, name: s.name.clone(), scope: s.scope.clone(), reason };
        match s.scope.as_str() {
            "plugin" => plan.skipped.push(skip(format!(
                "part of the plugin {}: uninstall the plugin instead, or it comes back on the next update",
                s.plugin.clone().unwrap_or_default()
            ))),
            "project" => plan.skipped.push(skip("lives in a project repository: delete it there so git shows the change".into())),
            _ => {
                let path = Path::new(&s.real_path);
                let r = real(path);
                let parent_ok = r.parent().map(|p| roots.iter().any(|x| x == p)).unwrap_or(false);
                let manifest = r.join("SKILL.md").exists() || r.join("skill.md").exists();
                if r.starts_with(&home) && r != home && parent_ok && !is_symlink(path) && manifest {
                    plan.removable.push(i)
                } else {
                    plan.skipped.push(skip("not a skill folder in a known skills location, so I won't touch it".into()))
                }
            }
        }
    }
    plan
}

fn safe_name(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(40).collect()
}

/// Takes one skill out of use. `trash` removes the links other tools used (so none dangle); a failure there is not fatal.
pub fn remove(
    s: &SkillInfo,
    scan: Option<(&str, i64, Option<String>)>,
    qdir: &Path,
    trash: &dyn Fn(&Path) -> Result<(), String>,
) -> Result<Quarantined, String> {
    // Links from other tools (~/.claude/skills/x -> ~/.agents/skills/x). Only real symlinks that point at this folder.
    let mut links = vec![];
    for loc in s.locations.iter().filter(|l| **l != s.real_path) {
        let lp = Path::new(loc);
        if !is_symlink(lp) {
            continue;
        }
        if let Ok(t) = std::fs::read_link(lp) {
            let resolved = real(&lp.parent().unwrap_or(Path::new("/")).join(&t));
            if resolved.to_string_lossy() == s.real_path {
                links.push(Link { path: loc.clone(), target: t.to_string_lossy().to_string() })
            }
        }
    }
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let id = format!("{stamp}-{}-{}", safe_name(&s.name), s.signature.chars().take(6).collect::<String>());
    let folder = qdir.join(&id);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700));
    }
    if let Err(e) = std::fs::rename(&s.real_path, folder.join("skill")) {
        let _ = std::fs::remove_dir(&folder); // nothing changed; the folder we made is empty
        return Err(format!("Couldn't move {}: {e}", s.name));
    }
    for l in &links {
        if is_symlink(Path::new(&l.path)) {
            let _ = trash(Path::new(&l.path));
        }
    }
    let q = Quarantined {
        id,
        name: s.name.clone(),
        original_path: s.real_path.clone(),
        links,
        tools: s.tools.clone(),
        removed_at: Utc::now(),
        bytes: s.bytes,
        verdict: scan.as_ref().map(|x| x.0.to_string()),
        score: scan.as_ref().map(|x| x.1),
        top_finding: scan.and_then(|x| x.2),
    };
    let rec = serde_json::to_vec_pretty(&q).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::write(folder.join("record.json"), rec) {
        // The skill is already in the quarantine; say so rather than pretend nothing happened.
        return Err(format!("Moved {} but couldn't write its record ({e}). It is in {}.", s.name, folder.display()));
    }
    Ok(q)
}

pub fn list(qdir: &Path) -> Vec<Quarantined> {
    let mut v: Vec<Quarantined> = std::fs::read_dir(qdir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|d| {
                    let q: Quarantined = serde_json::from_str(&std::fs::read_to_string(d.path().join("record.json")).ok()?).ok()?;
                    (d.file_name().to_string_lossy() == q.id).then_some(q)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.removed_at.cmp(&a.removed_at));
    v
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && !id.contains("..") && !id.contains('/') && !id.contains('\\')
}

/// Puts the folder back where it was, and the links that pointed at it.
pub fn restore(q: &Quarantined, qdir: &Path, home: &Path) -> Result<(), String> {
    if !valid_id(&q.id) {
        return Err("This record is damaged.".into());
    }
    let folder = qdir.join(&q.id);
    let skill = folder.join("skill");
    if !skill.exists() {
        return Err("The saved copy is gone.".into());
    }
    let home = real(home);
    let orig = Path::new(&q.original_path);
    if !orig.starts_with(&home) {
        return Err("The original location is outside your home folder, so I won't restore it automatically.".into());
    }
    if orig.exists() {
        return Err(format!("{} already exists. Move it away first.", q.original_path));
    }
    if let Some(p) = orig.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?
    }
    std::fs::rename(&skill, orig).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    for l in &q.links {
        let lp = Path::new(&l.path);
        if lp.starts_with(&home) && !lp.exists() && !is_symlink(lp) {
            if let Some(p) = lp.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            let _ = std::os::unix::fs::symlink(&l.target, lp);
        }
    }
    // What is left of the record folder holds only record.json.
    let _ = std::fs::remove_file(folder.join("record.json"));
    let _ = std::fs::remove_dir(&folder);
    Ok(())
}

/// Forgets a quarantined skill for good: the folder goes to the Trash (via the callback), so even this can be undone.
pub fn delete(q: &Quarantined, qdir: &Path, trash: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    if !valid_id(&q.id) {
        return Err("This record is damaged.".into());
    }
    trash(&qdir.join(&q.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(t.path()).unwrap();
        let q = home.join("data/SkillQuarantine");
        (t, home, q)
    }
    fn skill(home: &Path, name: &str, scope: &str) -> SkillInfo {
        let dir = home.join(".agents/skills").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), "---\nname: x\n---\n").unwrap();
        fs::write(dir.join("run.sh"), "echo").unwrap();
        SkillInfo {
            name: name.into(),
            description: String::new(),
            tools: vec!["Shared".into()],
            scope: scope.into(),
            plugin: Some("p@m".into()),
            plugin_version: None,
            locations: vec![dir.to_string_lossy().to_string()],
            real_path: dir.to_string_lossy().to_string(),
            files: 2,
            bytes: 10,
            has_scripts: true,
            modified: None,
            signature: "abcdef123".into(),
        }
    }
    fn rm_link(p: &Path) -> Result<(), String> {
        fs::remove_file(p).map_err(|e| e.to_string())
    }

    #[test]
    fn plan_skips_plugin_project_and_unknown_locations() {
        let (_t, home, _q) = setup();
        let roots = vec![home.join(".agents/skills")];
        let mine = skill(&home, "mine", "user");
        let plug = skill(&home, "plug", "plugin");
        let proj = skill(&home, "proj", "project");
        // A folder in the right place without a manifest, and one outside any skills root.
        let nomanifest = {
            let mut s = skill(&home, "bare", "user");
            fs::remove_file(Path::new(&s.real_path).join("SKILL.md")).unwrap();
            s.name = "bare".into();
            s
        };
        let elsewhere = {
            let d = home.join("elsewhere/x");
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("SKILL.md"), "").unwrap();
            SkillInfo { real_path: d.to_string_lossy().to_string(), name: "x".into(), ..skill(&home, "tmp", "user") }
        };
        let p = plan(&[mine, plug, proj, nomanifest, elsewhere], &home, &roots);
        assert_eq!(p.removable, vec![0]);
        assert_eq!(p.skipped.len(), 4);
        assert!(p.skipped[0].reason.contains("plugin p@m"));
        assert!(p.skipped[1].reason.contains("git"));
    }

    #[test]
    fn remove_then_restore_puts_back_folder_and_links() {
        let (_t, home, q) = setup();
        let mut s = skill(&home, "alpha", "user");
        let link = home.join(".claude/skills/alpha");
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&s.real_path, &link).unwrap();
        s.locations.push(link.to_string_lossy().to_string());
        let rec = remove(&s, Some(("danger", 80, Some("curl | sh".into()))), &q, &rm_link).unwrap();
        assert!(!Path::new(&s.real_path).exists());
        assert!(q.join(&rec.id).join("skill/run.sh").exists());
        #[cfg(unix)]
        {
            assert_eq!(rec.links.len(), 1);
            assert!(!is_symlink(&link));
        }
        assert_eq!(list(&q), vec![rec.clone()]);
        assert_eq!((rec.verdict.as_deref(), rec.score), (Some("danger"), Some(80)));

        restore(&rec, &q, &home).unwrap();
        assert!(Path::new(&s.real_path).join("run.sh").exists());
        #[cfg(unix)]
        assert!(is_symlink(&link) && link.exists());
        assert!(list(&q).is_empty());
        // Restoring twice has nothing to restore.
        assert!(restore(&rec, &q, &home).is_err());
    }

    #[test]
    fn restore_refuses_when_something_is_in_the_way_or_the_record_is_forged() {
        let (_t, home, q) = setup();
        let s = skill(&home, "beta", "user");
        let rec = remove(&s, None, &q, &rm_link).unwrap();
        fs::create_dir_all(&s.real_path).unwrap();
        assert!(restore(&rec, &q, &home).unwrap_err().contains("already exists"));
        assert!(q.join(&rec.id).join("skill").exists()); // still safe in the quarantine
        let forged = Quarantined { id: "../escape".into(), ..rec.clone() };
        assert!(restore(&forged, &q, &home).is_err());
        assert!(delete(&forged, &q, &|_| Ok(())).is_err());
        let outside = Quarantined { original_path: "/etc/evil".into(), ..rec };
        assert!(restore(&outside, &q, &home).unwrap_err().contains("outside your home"));
    }

    #[test]
    fn delete_goes_through_the_trash_callback_only() {
        let (_t, home, q) = setup();
        let s = skill(&home, "gamma", "user");
        let rec = remove(&s, None, &q, &rm_link).unwrap();
        let seen = std::cell::RefCell::new(None);
        delete(&rec, &q, &|p| {
            *seen.borrow_mut() = Some(p.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert_eq!(seen.borrow().as_deref(), Some(q.join(&rec.id).as_path()));
        assert!(q.join(&rec.id).exists()); // this module never removes it itself
    }
}
