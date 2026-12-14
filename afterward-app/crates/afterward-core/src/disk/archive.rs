//! Packs old session logs into one compressed file, then removes the originals.
//! Port of Archiver in AgentData.swift. The file stays in Afterward's folder and can be unpacked from History.
use super::util::*;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub root: String,
    pub files: Vec<String>,
    pub bytes: u64,
}

pub fn dir() -> PathBuf {
    let d = crate::base::paths::cleanup_dir().join("Archive");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn root_for(id: &str, home: &Path) -> PathBuf {
    if id == "codex" {
        home.join(".codex/sessions")
    } else {
        home.join(".claude/projects")
    }
}

/// Session logs not touched for `days`, relative to `root` so the archive unpacks back to the same place.
pub fn candidates(root: &Path, days: u32, now: chrono::DateTime<chrono::Utc>) -> Plan {
    let cutoff = now - chrono::Duration::days(days as i64);
    let resolved = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let (mut files, mut bytes) = (vec![], 0u64);
    for e in walkdir::WalkDir::new(root).follow_links(false).into_iter().filter_map(|e| e.ok()) {
        if !e.file_type().is_file() || e.path().extension().is_none_or(|x| x != "jsonl") {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        let Some(d) = m.modified().ok().map(chrono::DateTime::<chrono::Utc>::from) else { continue };
        if d >= cutoff {
            continue;
        }
        let full = std::fs::canonicalize(e.path()).unwrap_or_else(|_| e.path().to_path_buf());
        let Ok(rel) = full.strip_prefix(&resolved) else { continue };
        files.push(rel.to_string_lossy().into_owned());
        bytes += du(e.path());
    }
    Plan { root: root.to_string_lossy().into_owned(), files, bytes }
}

/// Returns the archive path. `mover` removes the originals (Trash or for good) only after tar succeeded and listing the archive shows every file in it.
pub fn archive(plan: &Plan, id: &str, into: Option<&Path>, mover: &dyn Fn(&[PathBuf]) -> Result<(), String>) -> Result<PathBuf, String> {
    if plan.files.is_empty() {
        return Err("Nothing is old enough.".into());
    }
    let folder = into.map(Path::to_path_buf).unwrap_or_else(dir);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let out = folder.join(format!("{id}-{}.tgz", chrono::Local::now().format("%Y-%m-%d-%H%M%S")));
    let list = std::env::temp_dir().join(format!("afterward-archive-{}.txt", std::process::id()));
    std::fs::write(&list, plan.files.join("\n")).map_err(|e| e.to_string())?;
    let r = run("tar", &["-czf", &out.to_string_lossy(), "-C", &plan.root, "-T", &list.to_string_lossy()], None);
    let _ = std::fs::remove_file(&list);
    let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    if r.0 != 0 || size == 0 {
        let _ = std::fs::remove_file(&out);
        return Err("Could not write the archive. Nothing was removed.".into());
    }
    let (code, listing) = run_out("tar", &["-tzf", &out.to_string_lossy()], None);
    let present: std::collections::HashSet<&str> = listing.lines().collect();
    if code != 0 || !plan.files.iter().all(|f| present.contains(f.as_str())) {
        let _ = std::fs::remove_file(&out);
        return Err("The archive did not contain every session, so nothing was removed.".into());
    }
    let originals: Vec<PathBuf> = plan.files.iter().map(|f| Path::new(&plan.root).join(f)).collect();
    mover(&originals).map_err(|e| format!("Archived to {}, but the originals could not be removed: {e}", out.display()))?;
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct Archived {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub date: String,
}

pub fn list() -> Vec<Archived> {
    let Ok(rd) = std::fs::read_dir(dir()) else { return vec![] };
    let mut v: Vec<Archived> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "tgz"))
        .map(|e| {
            let m = e.metadata().ok();
            Archived {
                name: e.file_name().to_string_lossy().into_owned(),
                path: e.path().to_string_lossy().into_owned(),
                bytes: m.as_ref().map_or(0, |m| m.len()),
                date: m.and_then(|m| m.modified().ok()).map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339()).unwrap_or_default(),
            }
        })
        .collect();
    v.sort_by(|a, b| b.name.cmp(&a.name));
    v
}

pub fn restore(archive: &Path, home: &Path) -> Result<(), String> {
    // Only files in Afterward's own archive folder may be unpacked.
    let inside = std::fs::canonicalize(archive).ok().zip(std::fs::canonicalize(dir()).ok()).is_some_and(|(a, d)| a.starts_with(d));
    if !inside {
        return Err("That file is not one of Afterward's archives.".into());
    }
    let name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let root = root_for(if name.starts_with("codex") { "codex" } else { "claude" }, home);
    let _ = std::fs::create_dir_all(&root);
    if run("tar", &["-xzf", &archive.to_string_lossy(), "-C", &root.to_string_lossy()], None).0 == 0 {
        Ok(())
    } else {
        Err(format!("Could not unpack {name}."))
    }
}
