//! Duplicate finder. Port of Cleanup/Dedup.swift: group by size, then hash with sha256. The Swift version merged
//! copies into APFS clones; this one lists the copies and lets you move all but one to the Trash. It never picks for
//! you: the reply carries a suggested copy to keep, and a removal is refused unless a verified identical copy stays.
use super::*;
use crate::base::parallel::par_map;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;

#[derive(Serialize, Clone, Debug)]
pub struct DupFile {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub modified: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Group {
    pub size: u64,
    pub hash: String,
    pub files: Vec<DupFile>,
    pub keep: usize,
    pub reclaim: u64,
}

#[derive(Serialize, Debug)]
pub struct Report {
    pub groups: Vec<Group>,
    pub scanned_files: usize,
    pub reclaim: u64,
    pub duplicate_files: usize,
    pub roots: Vec<String>,
}

const SKIP: [&str; 8] = ["Library", ".Trash", "node_modules", ".git", "Applications", ".cache", ".cargo", ".rustup"];
const PACKAGE_EXTS: [&str; 9] = ["app", "photoslibrary", "utm", "pvm", "vmwarevm", "sparsebundle", "band", "fcpbundle", "logicx"];

pub fn default_roots(home: &Path) -> Vec<PathBuf> {
    ["Downloads", "Documents", "Desktop", "Pictures", "Movies", "Music"].iter().map(|d| home.join(d)).filter(|p| p.is_dir()).collect()
}

fn sha256(path: &Path, limit: Option<usize>) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut left = limit.unwrap_or(usize::MAX);
    while left > 0 {
        let want = buf.len().min(left);
        let n = f.read(&mut buf[..want]).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        left -= n;
    }
    Some(hex::encode(h.finalize()))
}

fn copy_name(name: &str) -> bool {
    let stem = name.rsplit_once('.').map(|x| x.0).unwrap_or(name).to_lowercase();
    stem.ends_with(" copy")
        || stem.contains(" copy ")
        || stem.ends_with(')')
            && stem.rsplit_once('(').map(|x| x.1.trim_end_matches(')').chars().all(|c| c.is_ascii_digit())).unwrap_or(false)
}

/// The copy to keep: not a "copy" or "(1)" name, not sitting in Downloads, shortest path, then the oldest. A suggestion only.
pub fn suggest_keep(files: &[(PathBuf, Option<SystemTime>)], home: &Path) -> usize {
    files
        .iter()
        .enumerate()
        .min_by_key(|(_, (p, m))| {
            (
                copy_name(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                p.starts_with(home.join("Downloads")),
                p.as_os_str().len(),
                m.unwrap_or(SystemTime::now()),
            )
        })
        .map(|(i, _)| i)
        .unwrap_or(0)
}

/// Find identical files. `roots` are walked (hidden items, ~/Library, packages and developer folders are skipped),
/// files below `min_bytes` are ignored and hard links to one inode count once.
pub fn analyze(roots: &[PathBuf], min_bytes: u64, home: &Path) -> Report {
    let mut by_size: HashMap<u64, Vec<(PathBuf, Option<SystemTime>)>> = HashMap::new();
    let mut seen_ids: HashSet<(u64, u64)> = HashSet::new();
    let mut scanned = 0usize;
    for root in roots {
        let mut it = walkdir::WalkDir::new(root).follow_links(false).into_iter();
        while let Some(next) = it.next() {
            let Ok(e) = next else { continue };
            if e.depth() == 0 {
                continue;
            }
            let name = e.file_name().to_string_lossy();
            if name.starts_with('.') || SKIP.contains(&name.as_ref()) {
                if e.file_type().is_dir() {
                    it.skip_current_dir();
                }
                continue;
            }
            if e.file_type().is_dir() {
                if e.path().extension().and_then(|x| x.to_str()).map(|x| PACKAGE_EXTS.contains(&x.to_lowercase().as_str())).unwrap_or(false)
                {
                    it.skip_current_dir();
                }
                continue;
            }
            if !e.file_type().is_file() {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            scanned += 1;
            if m.len() < min_bytes.max(1) {
                continue;
            }
            if let Some(id) = inode(&m) {
                if !seen_ids.insert(id) {
                    continue;
                }
            }
            by_size.entry(m.len()).or_default().push((e.path().to_path_buf(), m.modified().ok()));
        }
    }
    // Only files whose size appears more than once can be duplicates; then a hash of the first megabyte; then the whole file.
    let candidates: Vec<(u64, PathBuf, Option<SystemTime>)> =
        by_size.into_iter().filter(|(_, v)| v.len() > 1).flat_map(|(s, v)| v.into_iter().map(move |(p, m)| (s, p, m))).collect();
    let heads = par_map(&candidates, 8, |(s, p, _)| sha256(p, Some(1 << 20)).map(|h| (*s, h)));
    let mut by_head: HashMap<(u64, String), Vec<usize>> = HashMap::new();
    for (i, h) in heads.into_iter().enumerate() {
        if let Some(k) = h {
            by_head.entry(k).or_default().push(i);
        }
    }
    let pending: Vec<Vec<usize>> = by_head.into_values().filter(|v| v.len() > 1).collect();
    let flat: Vec<usize> = pending.iter().flatten().copied().collect();
    let full = par_map(&flat, 8, |&i| sha256(&candidates[i].1, None));
    let full: HashMap<usize, String> = flat.iter().copied().zip(full).filter_map(|(i, h)| h.map(|h| (i, h))).collect();
    let mut groups = vec![];
    for g in pending {
        let mut by_full: HashMap<&String, Vec<usize>> = HashMap::new();
        for i in g {
            if let Some(h) = full.get(&i) {
                by_full.entry(h).or_default().push(i);
            }
        }
        for (hash, idx) in by_full {
            if idx.len() < 2 {
                continue;
            }
            let size = candidates[idx[0]].0;
            let list: Vec<(PathBuf, Option<SystemTime>)> = idx.iter().map(|&i| (candidates[i].1.clone(), candidates[i].2)).collect();
            let keep = suggest_keep(&list, home);
            let mut files: Vec<DupFile> = list
                .iter()
                .map(|(p, m)| DupFile {
                    path: p.to_string_lossy().into_owned(),
                    name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    folder: shown(p.parent().unwrap_or(Path::new(""))),
                    modified: iso(*m),
                })
                .collect();
            let keep_path = files[keep].path.clone();
            files.sort_by(|a, b| a.path.cmp(&b.path));
            let keep = files.iter().position(|f| f.path == keep_path).unwrap_or(0);
            groups.push(Group { size, hash: hash.clone(), reclaim: size * (files.len() as u64 - 1), files, keep });
        }
    }
    groups.sort_by(|a, b| b.reclaim.cmp(&a.reclaim).then(a.hash.cmp(&b.hash)));
    let reclaim = groups.iter().map(|g| g.reclaim).sum();
    let duplicate_files = groups.iter().map(|g| g.files.len() - 1).sum();
    Report {
        groups,
        scanned_files: scanned,
        reclaim,
        duplicate_files,
        roots: roots.iter().map(|r| r.to_string_lossy().into_owned()).collect(),
    }
}

/// `{ roots?: [..], min_bytes?: 1_000_000 }`
pub fn scan(args: &Value) -> Result<Value, String> {
    let h = home();
    let mut roots: Vec<PathBuf> = arg_strings(args, "roots").into_iter().map(PathBuf::from).filter(|p| p.is_dir()).collect();
    if roots.is_empty() {
        roots = default_roots(&h);
    }
    let mut r = analyze(&roots, arg_u64(args, "min_bytes").unwrap_or(1_000_000), &h);
    let total_groups = r.groups.len();
    r.groups.truncate(500);
    let mut v = crate::json(&r)?;
    v["group_count"] = total_groups.into();
    Ok(v)
}

/// `{ groups: [{ keep: path, remove: [path] }], confirm }`. Each file to remove is hashed again against the copy that
/// stays; if they differ, the copy to keep is gone, or the file is the only one left, it is skipped.
pub fn remove(args: &Value) -> Result<Value, String> {
    crate::json(remove_with(args, &home(), &Guard::real()))
}

pub fn remove_with(args: &Value, home: &Path, g: &Guard) -> Outcome {
    let mut out = Outcome::new(arg_bool(args, "confirm"));
    let groups = args.get("groups").and_then(Value::as_array).cloned().unwrap_or_default();
    let keeps: HashSet<String> = groups.iter().filter_map(|g| g.get("keep").and_then(Value::as_str).map(String::from)).collect();
    for grp in groups {
        let Some(keep) = grp.get("keep").and_then(Value::as_str) else { continue };
        let keep_p = Path::new(keep);
        let Ok(km) = fs::symlink_metadata(keep_p) else {
            for r in arg_strings(&grp, "remove") {
                out.skip(r, "The copy to keep is missing, so nothing was removed.");
            }
            continue;
        };
        if !km.is_file() {
            for r in arg_strings(&grp, "remove") {
                out.skip(r, "The copy to keep is not a regular file.");
            }
            continue;
        }
        let Some(kh) = sha256(keep_p, None) else { continue };
        for r in arg_strings(&grp, "remove") {
            let p = Path::new(&r);
            if r == keep {
                out.skip(r, "That is the copy you chose to keep.");
                continue;
            }
            if keeps.contains(&r) {
                out.skip(r, "Another group keeps this file.");
                continue;
            }
            if !p.starts_with(home) {
                out.skip(r, "Only files inside your home folder can be removed here.");
                continue;
            }
            let Ok(m) = fs::symlink_metadata(p) else {
                out.skip(r, "It is already gone.");
                continue;
            };
            if !m.is_file() {
                out.skip(r, "Not a regular file.");
                continue;
            }
            if m.len() != km.len() {
                out.skip(r, "Size differs from the copy you keep.");
                continue;
            }
            if let (Some(a), Some(b)) = (inode(&m), inode(&km)) {
                if a == b {
                    out.skip(r, "Same file as the copy you keep (a hard link), nothing to gain.");
                    continue;
                }
            }
            if sha256(p, None).as_deref() != Some(kh.as_str()) {
                out.skip(r, "Content differs from the copy you keep.");
                continue;
            }
            out.items.push(Planned {
                name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                path: r.clone(),
                kind: "Duplicate".into(),
                bytes: m.len(),
                command: None,
            });
        }
    }
    out.settle(g);
    out.execute(g, arg_bool(args, "permanent"));
    out
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;
    use serde_json::json;

    fn tree(r: &Path) {
        write(&r.join("Documents/report.pdf"), &vec![7u8; 50_000]);
        write(&r.join("Downloads/report.pdf"), &vec![7u8; 50_000]);
        write(&r.join("Downloads/report (1).pdf"), &vec![7u8; 50_000]);
        write(&r.join("Documents/other.pdf"), &vec![8u8; 50_000]); // same size, different bytes
        let mut tail = vec![9u8; 50_000];
        tail[49_999] = 1;
        write(&r.join("Desktop/a.bin"), &vec![9u8; 50_000]);
        write(&r.join("Desktop/b.bin"), &tail); // differs only in the last byte
        write(&r.join("Documents/tiny1"), b"abc");
        write(&r.join("Documents/tiny2"), b"abc");
        write(&r.join("Library/Caches/dup1"), &vec![7u8; 50_000]);
        write(&r.join("proj/node_modules/x/dup"), &vec![7u8; 50_000]);
    }

    #[test]
    fn groups_identical_files_only_and_suggests_a_sane_keeper() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        tree(r);
        let rep = analyze(&[r.to_path_buf()], 10_000, r);
        assert_eq!(rep.groups.len(), 1, "{:#?}", rep.groups);
        let g = &rep.groups[0];
        assert_eq!(g.files.len(), 3);
        assert_eq!(g.size, 50_000);
        assert_eq!(g.reclaim, 100_000);
        assert_eq!(rep.reclaim, 100_000);
        assert!(
            g.files[g.keep].path.ends_with("Documents/report.pdf"),
            "keeps the one outside Downloads, not the (1) copy: {}",
            g.files[g.keep].path
        );
        assert_eq!(rep.duplicate_files, 2);
    }

    #[test]
    fn hard_links_are_one_file_not_a_duplicate() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        write(&r.join("a/x.bin"), &vec![1u8; 20_000]);
        fs::create_dir_all(r.join("b")).unwrap();
        fs::hard_link(r.join("a/x.bin"), r.join("b/x.bin")).unwrap();
        assert!(analyze(&[r.to_path_buf()], 1, r).groups.is_empty());
    }

    #[test]
    fn removal_never_takes_the_only_copy_and_reverifies_content() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().to_path_buf();
        tree(&home);
        let trash = fake_trash(t.path().join("bin"));
        let g = Guard { protected: &never_protected, trash: &trash, erase: &crate::safety::erase_unchecked };
        let keep = home.join("Documents/report.pdf");
        let dup1 = home.join("Downloads/report.pdf");
        let dup2 = home.join("Downloads/report (1).pdf");
        let impostor = home.join("Documents/other.pdf");
        let a = json!({ "groups": [{ "keep": keep, "remove": [dup1, dup2, impostor, keep] }] });
        let dry = remove_with(&a, &home, &g);
        assert_eq!(dry.items.len(), 2);
        assert_eq!(dry.skipped.len(), 2, "{:?}", dry.skipped);
        assert!(dup1.exists());
        let mut a2 = a.clone();
        a2["confirm"] = json!(true);
        let done = remove_with(&a2, &home, &g);
        assert_eq!(done.moved.len(), 2);
        assert!(keep.exists() && impostor.exists() && !dup1.exists() && !dup2.exists());
        // Remove every copy, keeping a file that is missing: nothing may go.
        let b = json!({ "confirm": true, "groups": [{ "keep": home.join("Documents/gone.pdf"), "remove": [home.join("Desktop/a.bin")] }] });
        let r = remove_with(&b, &home, &g);
        assert!(r.moved.is_empty() && home.join("Desktop/a.bin").exists());
        // Same-name keep that differs in content.
        let c = json!({ "confirm": true, "groups": [{ "keep": home.join("Desktop/a.bin"), "remove": [home.join("Desktop/b.bin")] }] });
        assert!(remove_with(&c, &home, &g).moved.is_empty());
        // Two groups must not remove each other's keeper.
        let d = json!({ "confirm": true, "groups": [{ "keep": home.join("Documents/tiny1"), "remove": [home.join("Documents/tiny2")] }, { "keep": home.join("Documents/tiny2"), "remove": [home.join("Documents/tiny1")] }] });
        let r = remove_with(&d, &home, &g);
        assert!(r.moved.is_empty() && home.join("Documents/tiny1").exists() && home.join("Documents/tiny2").exists());
    }
}
