//! Large and old files, and the folder map. Port of Cleanup/LargeFiles.swift (and the folder view of DiskView.swift).
use super::trust::{file_regret, file_tier, Tier};
use super::*;
use crate::base::parallel::par_map;
use std::time::UNIX_EPOCH;

#[derive(Serialize, Clone, Debug)]
pub struct BigFile {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub bytes: u64,
    pub opened: Option<String>,
    pub days_unused: Option<i64>,
    pub in_cloud: bool,
    /// "Movies", "Virtual machines", "Archives", "Disk images", "Other"
    pub kind: String,
    pub tier: Tier,
    pub regret: String,
    pub package: bool,
}

const SKIP: [&str; 13] = [
    "OrbStack",
    "Library",
    "Developer",
    ".Trash",
    "node_modules",
    ".git",
    "Applications",
    ".cache",
    ".npm",
    ".cargo",
    ".rustup",
    ".docker",
    ".orbstack",
];
const PACKAGE_EXTS: [&str; 12] = [
    "utm",
    "app",
    "photoslibrary",
    "pvm",
    "vmwarevm",
    "sparsebundle",
    "band",
    "fcpbundle",
    "imovielibrary",
    "tvlibrary",
    "musiclibrary",
    "logicx",
];

pub fn kind_of(ext: &str) -> &'static str {
    match ext {
        "mov" | "mp4" | "mkv" | "avi" | "m4v" | "webm" => "Movies",
        "utm" | "vmdk" | "vdi" | "qcow2" | "vhd" | "vhdx" | "pvm" | "vmwarevm" | "sparsebundle" => "Virtual machines",
        "zip" | "gz" | "tgz" | "tar" | "7z" | "rar" | "bz2" | "xz" => "Archives",
        "dmg" | "iso" | "pkg" => "Disk images",
        _ => "Other",
    }
}

fn atime_or_mtime(m: &fs::Metadata) -> Option<SystemTime> {
    m.accessed().ok().or_else(|| m.modified().ok())
}

fn big_file(path: &Path, bytes: u64, opened: Option<SystemTime>, package: bool, home: &Path, now: SystemTime) -> BigFile {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let in_cloud = false;
    let tier = file_tier(path, home, in_cloud);
    BigFile {
        path: path.to_string_lossy().into_owned(),
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        folder: shown(path.parent().unwrap_or(Path::new(""))),
        bytes,
        opened: iso(opened),
        days_unused: days_since(opened, now),
        in_cloud,
        kind: kind_of(&ext).into(),
        tier,
        regret: file_regret(tier, in_cloud).into(),
        package,
    }
}

/// Every single file (or package) of at least `min_bytes` under `root`, biggest first. Hidden items, ~/Library and
/// developer folders are skipped. A package such as a `.utm` or photo library counts as one item.
pub fn walk_large(root: &Path, min_bytes: u64, now: SystemTime) -> Vec<BigFile> {
    let home = home();
    let mut found: Vec<(PathBuf, bool)> = vec![];
    let mut it = walkdir::WalkDir::new(root).min_depth(1).follow_links(false).into_iter();
    while let Some(next) = it.next() {
        let Ok(e) = next else { continue };
        let name = e.file_name().to_string_lossy();
        if name.starts_with('.') || SKIP.contains(&name.as_ref()) {
            if e.file_type().is_dir() {
                it.skip_current_dir();
            }
            continue;
        }
        let ext = e.path().extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
        if e.file_type().is_dir() {
            if PACKAGE_EXTS.contains(&ext.as_str()) {
                it.skip_current_dir();
                if ext != "app" {
                    found.push((e.path().to_path_buf(), true));
                }
            }
        } else if e.file_type().is_file() && e.metadata().map(|m| alloc_len(&m) >= min_bytes).unwrap_or(false) {
            found.push((e.path().to_path_buf(), false));
        }
    }
    let mut out: Vec<BigFile> = par_map(&found, 6, |(p, pkg)| {
        let Ok(m) = fs::symlink_metadata(p) else { return None };
        let bytes = if *pkg { du(p) } else { alloc_len(&m) };
        (bytes >= min_bytes).then(|| big_file(p, bytes, atime_or_mtime(&m), *pkg, &home, now))
    })
    .into_iter()
    .flatten()
    .collect();
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    out
}

#[cfg(unix)]
fn alloc_len(m: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::blocks(m) * 512
}
#[cfg(not(unix))]
fn alloc_len(m: &fs::Metadata) -> u64 {
    m.len()
}

/// `{ min_bytes?: 100_000_000, root?: "~ by default" }`
pub fn large(args: &Value) -> Result<Value, String> {
    let min = arg_u64(args, "min_bytes").unwrap_or(100_000_000);
    let root = arg_str(args, "root").map(PathBuf::from).unwrap_or_else(home);
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    let mut files = walk_large(&root, min, SystemTime::now());
    let total = files.iter().map(|f| f.bytes).sum::<u64>();
    let count = files.len();
    files.truncate(2000);
    crate::json(serde_json::json!({ "files": files, "count": count, "total_bytes": total, "min_bytes": min, "root": root }))
}

/// `{ paths: [..], confirm }`. Only files and folders inside the home folder that the guard allows.
pub fn remove(args: &Value) -> Result<Value, String> {
    crate::json(remove_with(args, &home(), &Guard::real()))
}

pub fn remove_with(args: &Value, home: &Path, g: &Guard) -> Outcome {
    let mut out = Outcome::new(arg_bool(args, "confirm"));
    for p in arg_strings(args, "paths") {
        let path = PathBuf::from(&p);
        if !path.is_absolute() || path.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            out.skip(p, "Not a full path.");
            continue;
        }
        if fs::symlink_metadata(&path).is_err() {
            out.skip(p, "It is already gone.");
            continue;
        }
        if !path.starts_with(home) {
            out.skip(p, "Only files inside your home folder can be removed here.");
            continue;
        }
        let bytes = du(&path);
        out.items.push(Planned {
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path: p,
            kind: "File".into(),
            bytes,
            command: None,
        });
    }
    out.settle(g);
    out.execute(g, arg_bool(args, "permanent"));
    out
}

#[derive(Serialize)]
pub struct FolderEntry {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub is_dir: bool,
    pub modified: Option<String>,
    pub share: f64,
}

/// `{ path?: "~ by default" }`: sizes of everything directly inside a folder, biggest first. Drill down by calling again.
pub fn folders(args: &Value) -> Result<Value, String> {
    let path = arg_str(args, "path").map(PathBuf::from).unwrap_or_else(home);
    if !path.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    let kids: Vec<fs::DirEntry> = fs::read_dir(&path).map_err(|e| e.to_string())?.flatten().collect();
    let sizes = par_map(&kids, 8, |e| {
        let p = e.path();
        let m = fs::symlink_metadata(&p).ok();
        (
            du(&p),
            m.as_ref().map(|m| m.is_dir()).unwrap_or(false),
            m.and_then(|m| m.modified().ok().map(|t| t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))),
        )
    });
    let total: u64 = sizes.iter().map(|s| s.0).sum();
    let mut entries: Vec<FolderEntry> = kids
        .iter()
        .zip(sizes)
        .map(|(e, (bytes, is_dir, mod_s))| FolderEntry {
            name: e.file_name().to_string_lossy().into_owned(),
            path: e.path().to_string_lossy().into_owned(),
            bytes,
            is_dir,
            modified: mod_s.and_then(|s| iso(Some(UNIX_EPOCH + Duration::from_secs(s)))),
            share: if total > 0 { bytes as f64 / total as f64 } else { 0.0 },
        })
        .collect();
    entries.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    entries.truncate(300);
    crate::json(
        serde_json::json!({ "path": path, "parent": path.parent(), "shown": shown(&path), "total_bytes": total, "entries": entries }),
    )
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;
    use serde_json::json;

    #[test]
    fn permanent_deletes_and_a_request_that_says_nothing_uses_the_trash() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        let (gone, binned) = (home.join("Downloads/a.dmg"), home.join("Downloads/b.dmg"));
        write(&gone, b"a");
        write(&binned, b"b");
        let bin = t.path().join("bin");
        let trash = fake_trash(bin.clone());
        let g = Guard { protected: &never_protected, trash: &trash, erase: &crate::safety::erase_unchecked };

        let asked = json!({ "confirm": true, "paths": [gone.to_string_lossy()], "permanent": true });
        assert_eq!(remove_with(&asked, &home, &g).moved.len(), 1);
        assert!(!gone.exists() && !bin.exists(), "deleted for good, never in the Trash");

        let silent = json!({ "confirm": true, "paths": [binned.to_string_lossy()] });
        assert_eq!(remove_with(&silent, &home, &g).moved.len(), 1);
        assert!(!binned.exists());
        assert_eq!(std::fs::read_dir(&bin).unwrap().count(), 1, "the silent request went to the Trash");
    }

    #[test]
    fn finds_large_files_and_packages_and_skips_noise() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        write(&r.join("Movies/launch.mov"), &vec![0u8; 3_000_000]);
        write(&r.join("Downloads/Xcode.dmg"), &vec![0u8; 2_000_000]);
        write(&r.join("Downloads/small.zip"), &vec![0u8; 10_000]);
        write(&r.join("VMs/box.utm/Data/disk.img"), &vec![0u8; 2_500_000]);
        write(&r.join("Applications/Big.app/Contents/x"), &vec![0u8; 5_000_000]);
        write(&r.join("proj/node_modules/pkg/big.bin"), &vec![0u8; 5_000_000]);
        write(&r.join("Library/Caches/huge"), &vec![0u8; 5_000_000]);
        write(&r.join(".hidden/big"), &vec![0u8; 5_000_000]);
        let v = walk_large(r, 1_000_000, SystemTime::now());
        let names: Vec<&str> = v.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["launch.mov", "box.utm", "Xcode.dmg"], "{names:?}");
        assert!(v[0].bytes >= 3_000_000 && v.windows(2).all(|w| w[0].bytes >= w[1].bytes));
        assert_eq!(v[0].kind, "Movies");
        assert_eq!(v[1].kind, "Virtual machines");
        assert!(v[1].package);
        assert_eq!(v[2].kind, "Disk images");
        assert_eq!(v[0].tier, Tier::OnlyHere);
    }

    #[test]
    fn removal_stays_inside_home_and_is_a_dry_run_by_default() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        let a = home.join("Movies/a.mov");
        write(&a, &vec![0u8; 100_000]);
        write(&home.join("Movies/sub/b.mov"), &vec![0u8; 100_000]);
        let outside = t.path().join("elsewhere.txt");
        write(&outside, b"x");
        let trash = fake_trash(t.path().join("bin"));
        let g = Guard { protected: &never_protected, trash: &trash, erase: &crate::safety::erase_unchecked };
        let args = json!({ "paths": [a.to_string_lossy(), home.join("Movies").to_string_lossy(), outside.to_string_lossy(), "relative/x", home.join("nope").to_string_lossy()] });
        let r = remove_with(&args, &home, &g);
        assert!(a.exists() && r.moved.is_empty());
        assert_eq!(r.items.len(), 1, "a.mov is inside the Movies folder, which is also planned, so only the folder remains: {:?}", r.items);
        assert_eq!(r.skipped.len(), 3);
        let mut a2 = args.clone();
        a2["confirm"] = json!(true);
        let r = remove_with(&a2, &home, &g);
        assert_eq!(r.moved.len(), 1);
        assert!(outside.exists() && !home.join("Movies").exists());
    }

    #[test]
    fn protected_paths_are_refused() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().to_path_buf();
        write(&home.join("Documents/a.txt"), b"x");
        let trash = fake_trash(t.path().join("bin"));
        let protect = |p: &Path| p == home.join("Documents");
        let g = Guard { protected: &protect, trash: &trash, erase: &crate::safety::erase_unchecked };
        let r = remove_with(&json!({ "confirm": true, "paths": [home.join("Documents").to_string_lossy()] }), &home, &g);
        assert!(r.items.is_empty() && r.moved.is_empty() && r.skipped[0].reason.contains("Protected"));
        assert!(home.join("Documents/a.txt").exists());
    }

    #[test]
    fn folder_map_sizes_children() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("big/a"), &vec![0u8; 400_000]);
        write(&t.path().join("small/a"), &vec![0u8; 8_000]);
        let v = folders(&json!({ "path": t.path() })).unwrap();
        let e = v["entries"].as_array().unwrap();
        assert_eq!(e[0]["name"], "big");
        assert!(e[0]["share"].as_f64().unwrap() > 0.9);
    }
}
