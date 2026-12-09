//! The storage map: how full the disk is, what fills it, free-space history and low-space alerts.
//! Port of Cleanup/Storage.swift, StorageMap.swift and the sampling half of Core/Guard.swift.
use super::util::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Default)]
pub struct DiskInfo {
    pub name: String,
    pub total: u64,
    pub free: u64,
    pub used: u64,
}

pub fn disk_info() -> DiskInfo {
    let s = crate::system::snapshot();
    let name = if cfg!(target_os = "macos") {
        "Macintosh HD"
    } else if cfg!(target_os = "windows") {
        "Local disk"
    } else {
        "Disk"
    };
    DiskInfo { name: name.into(), total: s.disk_total, free: s.disk_free, used: s.disk_total.saturating_sub(s.disk_free) }
}

#[derive(Debug, Clone, Serialize)]
pub struct Category {
    pub id: &'static str,
    pub name: &'static str,
    pub bytes: u64,
    pub folders: Vec<String>,
    pub goto: Option<&'static str>,
}

fn category_folders(home: &Path) -> Vec<(&'static str, &'static str, Vec<PathBuf>, Option<&'static str>)> {
    let h = |s: &str| home.join(s);
    let apps: Vec<PathBuf> = if cfg!(target_os = "macos") {
        vec!["/Applications".into(), h("Applications")]
    } else if cfg!(target_os = "windows") {
        vec!["C:\\Program Files".into(), "C:\\Program Files (x86)".into()]
    } else {
        vec!["/opt".into(), h(".local/share/applications")]
    };
    vec![
        ("apps", "Apps", apps, Some("cleanup/apps")),
        (
            "developer",
            "Developer",
            ["Developer", "Library/Developer", ".cargo", ".rustup", ".npm", ".gradle", ".docker", ".cache"].iter().map(|s| h(s)).collect(),
            Some("cleanup/clean"),
        ),
        (
            "agent",
            "Agent data",
            [".claude", ".codex", ".cursor", ".gemini", ".conductor", ".superset", ".pi"].iter().map(|s| h(s)).collect(),
            Some("cleanup/clean"),
        ),
        ("media", "Media", ["Movies", "Music", "Pictures", "Videos"].iter().map(|s| h(s)).collect(), Some("cleanup/files")),
        ("documents", "Documents", ["Documents", "Desktop", "Downloads"].iter().map(|s| h(s)).collect(), Some("cleanup/files")),
    ]
}

pub fn categories(home: &Path) -> Vec<Category> {
    let defs = category_folders(home);
    // Measure the folders of every category at once; a folder listed in two categories is only counted in the first.
    let mut seen: std::collections::HashSet<PathBuf> = Default::default();
    let mut flat: Vec<(usize, PathBuf)> = vec![];
    for (i, (_, _, fs, _)) in defs.iter().enumerate() {
        for f in fs {
            if f.exists() && seen.insert(f.clone()) {
                flat.push((i, f.clone()));
            }
        }
    }
    let sizes = du_many(&flat.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>());
    let mut totals = vec![0u64; defs.len()];
    for ((i, _), b) in flat.iter().zip(sizes) {
        totals[*i] += b;
    }
    defs.into_iter()
        .enumerate()
        .map(|(i, (id, name, fs, goto))| Category {
            id,
            name,
            bytes: totals[i],
            folders: fs.iter().map(|f| tilde(f, home)).collect(),
            goto,
        })
        .collect()
}

// ---- Map ------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct Hotspot {
    pub path: String,
    pub name: String,
    pub parent: String,
    pub bytes: u64,
    pub hint: Option<String>,
    pub cleanable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub id: &'static str,
    pub name: &'static str,
    pub detail: &'static str,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Node {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub hint: Option<String>,
    pub cleanable: bool,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapResult {
    pub groups: Vec<Group>,
    pub hotspots: Vec<Hotspot>,
    pub tree: Node,
    pub home_total: u64,
    pub apps: u64,
}

/// Plain-English explanations for folders people do not recognise. `clean` = safe to empty.
pub fn describe(path: &Path) -> Option<(&'static str, bool)> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let lower = path.to_string_lossy().to_lowercase();
    if lower.contains("orbstack") {
        return Some((
            "OrbStack containers, images and Linux VMs. Free space with `docker system prune -a` (add `--volumes` to drop unused volumes).",
            false,
        ));
    }
    if lower.contains("docker") {
        return Some((
            "Docker images and volumes. In Docker Desktop use Troubleshoot, then Clean / Purge data, or run `docker system prune -a`.",
            false,
        ));
    }
    Some(match name.as_str() {
        "target" => ("Build output (Rust or Java). Safe to delete; the next build recreates it.", true),
        "node_modules" => ("JavaScript dependencies. Reinstall any time with npm, pnpm or yarn.", true),
        ".cache" => ("Tool and model caches. Rebuilt on demand.", true),
        "Caches" => ("App caches. Apps recreate what they need.", true),
        "DerivedData" => ("Xcode build products. Rebuilt on demand.", true),
        ".npm" | ".yarn" => ("Package manager cache. Re-downloaded when needed.", true),
        ".gradle" => ("Gradle caches and wrappers. Re-downloaded when needed.", true),
        ".rustup" => ("Installed Rust toolchains. Remove unused ones with `rustup toolchain uninstall`.", false),
        ".cargo" => ("Cargo registry and installed binaries.", false),
        ".codex" => ("Codex CLI sessions and logs.", false),
        "worktrees" if lower.contains("/.claude/") => {
            ("Claude Code git worktrees. Remove the ones you no longer need from Smart scan.", false)
        }
        ".claude" => ("Claude Code sessions, worktrees and history.", false),
        ".lmstudio" => ("Language models downloaded by LM Studio.", false),
        ".ollama" => ("Language models downloaded by Ollama.", false),
        "Group Containers" => ("Data shared between an app and its extensions (Docker, Mail, Notes...).", false),
        "Containers" => ("Sandboxed app data.", false),
        "Application Support" => ("App databases, downloads and settings.", false),
        "Downloads" => ("Your Downloads folder.", false),
        "Movies" | "Pictures" | "Music" | "Documents" | "Desktop" => ("Your personal files.", false),
        _ => return None,
    })
}

/// Folder names that are regenerated on demand (DiskModel.cleanable). The treemap never splits these.
pub fn is_regenerated(name: &str) -> bool {
    [
        "node_modules",
        "DerivedData",
        "Caches",
        ".cache",
        ".npm",
        ".gradle",
        "target",
        ".next",
        ".build",
        "Pods",
        ".Trash",
        "__pycache__",
        ".venv",
        "Logs",
        "CoreSimulator",
    ]
    .contains(&name)
}

/// Sizes of every folder under `root` down to `depth`, like `du -x -d depth`.
pub fn sizes_to_depth(root: &Path, depth: usize) -> HashMap<PathBuf, u64> {
    let mut out: HashMap<PathBuf, u64> = HashMap::new();
    #[cfg(unix)]
    {
        let (_, text) = run_out("du", &["-xk", "-d", &depth.to_string(), &root.to_string_lossy()], None);
        for l in text.lines() {
            if let Some((kb, p)) = l.split_once('\t') {
                if let Ok(kb) = kb.trim().parse::<u64>() {
                    out.insert(PathBuf::from(p), kb * 1024);
                }
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    for e in walkdir::WalkDir::new(root).follow_links(false).into_iter().filter_map(|e| e.ok()) {
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            continue;
        }
        let sz = m.len();
        let mut p = e.path().parent();
        while let Some(d) = p {
            if let Ok(r) = d.strip_prefix(root) {
                if r.components().count() <= depth {
                    *out.entry(d.to_path_buf()).or_default() += sz;
                }
            } else {
                break;
            }
            if d == root {
                break;
            }
            p = d.parent();
        }
    }
    out
}

fn children_of(sizes: &HashMap<PathBuf, u64>) -> HashMap<PathBuf, Vec<PathBuf>> {
    let mut ch: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for p in sizes.keys() {
        if let Some(par) = p.parent() {
            if sizes.contains_key(par) && par != p {
                ch.entry(par.to_path_buf()).or_default().push(p.clone());
            }
        }
    }
    ch
}

pub fn map(home: &Path) -> MapResult {
    let sizes = sizes_to_depth(home, 4);
    let ch = children_of(&sizes);
    let home_total = sizes.get(home).copied().unwrap_or(0);
    let (mut dev, mut lib, mut dots, mut files, mut other) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let personal = ["Documents", "Desktop", "Downloads", "Movies", "Music", "Pictures", "Public", "Videos"];
    for p in ch.get(home).into_iter().flatten() {
        let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let s = sizes.get(p).copied().unwrap_or(0);
        if ["Developer", "Projects", "code", "src"].contains(&n.as_str()) {
            dev += s
        } else if n == "Library" || n == "AppData" {
            lib += s
        } else if n.starts_with('.') {
            dots += s
        } else if personal.contains(&n.as_str()) {
            files += s
        } else {
            other += s
        }
    }
    let apps = category_folders(home)
        .into_iter()
        .find(|c| c.0 == "apps")
        .map(|c| du_many(&c.2.into_iter().filter(|p| p.exists()).collect::<Vec<_>>()).iter().sum())
        .unwrap_or(0);
    let groups: Vec<Group> = vec![
        Group { id: "developer", name: "Developer", detail: "Your code and build output", bytes: dev },
        Group { id: "library", name: "Library", detail: "App data, caches and containers", bytes: lib },
        Group { id: "tools", name: "Tool folders", detail: ".cache, .codex, .rustup...", bytes: dots },
        Group { id: "files", name: "Your files", detail: "Documents, Downloads, Movies...", bytes: files + other },
        Group { id: "apps", name: "Applications", detail: "Installed apps", bytes: apps },
    ]
    .into_iter()
    .filter(|g| g.bytes > 0)
    .collect();

    // Hotspots: expand big folders until the pieces are small, stop at known rebuildable folders.
    let threshold = 5_000_000_000u64.max(home_total / 12);
    let mut leaves: Vec<(PathBuf, u64)> = vec![];
    fn visit(
        p: &Path,
        depth: usize,
        sizes: &HashMap<PathBuf, u64>,
        ch: &HashMap<PathBuf, Vec<PathBuf>>,
        threshold: u64,
        leaves: &mut Vec<(PathBuf, u64)>,
    ) {
        let size = sizes.get(p).copied().unwrap_or(0);
        let kids: Vec<&PathBuf> = ch.get(p).into_iter().flatten().filter(|k| sizes.get(*k).copied().unwrap_or(0) > 0).collect();
        let atomic = p.file_name().is_some_and(|n| is_regenerated(&n.to_string_lossy()));
        if depth >= 4 || atomic || kids.is_empty() || size < threshold {
            leaves.push((p.to_path_buf(), size));
            return;
        }
        for k in kids {
            visit(k, depth + 1, sizes, ch, threshold, leaves);
        }
    }
    for k in ch.get(home).into_iter().flatten() {
        visit(k, 1, &sizes, &ch, threshold, &mut leaves);
    }
    leaves.retain(|l| l.1 >= 1_000_000_000);
    leaves.sort_by(|a, b| b.1.cmp(&a.1));
    let hotspots = leaves
        .into_iter()
        .take(14)
        .map(|(p, s)| {
            let d = describe(&p);
            Hotspot {
                name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                parent: p.parent().map(|x| tilde(x, home)).unwrap_or_default(),
                path: p.to_string_lossy().into_owned(),
                bytes: s,
                hint: d.map(|d| d.0.to_string()),
                cleanable: d.is_some_and(|d| d.1),
            }
        })
        .collect();

    // Treemap tree: the biggest folders three levels down, with the small ones folded into one "Smaller folders" tile.
    fn node(p: &Path, sizes: &HashMap<PathBuf, u64>, ch: &HashMap<PathBuf, Vec<PathBuf>>, depth: usize, min: u64, home: &Path) -> Node {
        let bytes = sizes.get(p).copied().unwrap_or(0);
        let d = describe(p);
        let atomic = p.file_name().is_some_and(|n| is_regenerated(&n.to_string_lossy()));
        let mut kids: Vec<Node> = vec![];
        if depth < 3 && !atomic {
            let mut cs: Vec<&PathBuf> = ch.get(p).into_iter().flatten().collect();
            cs.sort_by_key(|c| std::cmp::Reverse(sizes.get(*c).copied().unwrap_or(0)));
            let mut rest = 0u64;
            for c in cs {
                let s = sizes.get(c).copied().unwrap_or(0);
                if s >= min && kids.len() < 14 {
                    kids.push(node(c, sizes, ch, depth + 1, min, home));
                } else {
                    rest += s;
                }
            }
            let direct = bytes.saturating_sub(kids.iter().map(|k| k.bytes).sum::<u64>()).max(rest);
            if !kids.is_empty() && direct >= min {
                kids.push(Node {
                    name: "Smaller items".into(),
                    path: String::new(),
                    bytes: direct,
                    hint: None,
                    cleanable: false,
                    children: vec![],
                });
            }
        }
        Node {
            name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| tilde(p, home)),
            path: p.to_string_lossy().into_owned(),
            bytes,
            hint: d.map(|d| d.0.to_string()),
            cleanable: d.is_some_and(|d| d.1) || atomic,
            children: kids,
        }
    }
    let tree = node(home, &sizes, &ch, 0, (home_total / 150).max(1), home);
    MapResult { groups, hotspots, tree, home_total, apps }
}

// ---- Free-space history and the guard --------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sample {
    pub t: i64,
    pub free: u64,
    pub used: u64,
}

static RECENT: Mutex<Vec<Sample>> = Mutex::new(Vec::new());
static LAST_ALERT: Mutex<Vec<(String, i64)>> = Mutex::new(Vec::new());

pub fn samples() -> Vec<Sample> {
    load("disk-samples.json").unwrap_or_default()
}

/// Record free space: fine-grained history stays in memory (fast-drop detection); the saved history is 5-minute resolution for 14 days.
pub fn sample(d: &DiskInfo, now: i64) {
    if d.total == 0 {
        return;
    }
    let mut r = RECENT.lock().unwrap();
    if r.last().is_none_or(|l| now - l.t >= 55) {
        r.push(Sample { t: now, free: d.free, used: d.used });
    }
    r.retain(|s| now - s.t <= 30 * 60);
    drop(r);
    let mut all = samples();
    if all.last().is_none_or(|l| now - l.t >= 295) {
        all.push(Sample { t: now, free: d.free, used: d.used });
        all.retain(|s| now - s.t <= 14 * 86_400);
        save("disk-samples.json", &all);
    }
}

pub fn downsample(pts: &[Sample], limit: usize) -> Vec<Sample> {
    if pts.len() <= limit || limit == 0 {
        return pts.to_vec();
    }
    let step = pts.len() as f64 / limit as f64;
    let mut v: Vec<Sample> = (0..limit).map(|i| pts[((i as f64 * step) as usize).min(pts.len() - 1)].clone()).collect();
    v.push(pts[pts.len() - 1].clone());
    v
}

#[derive(Debug, Clone, Serialize)]
pub struct Alert {
    pub kind: String,
    pub title: String,
    pub message: String,
}

fn cooled(key: &str, hours: f64, now: i64) -> bool {
    let mut l = LAST_ALERT.lock().unwrap();
    if let Some((_, t)) = l.iter().find(|(k, _)| k == key) {
        if ((now - t) as f64) < hours * 3600.0 {
            return false;
        }
    }
    l.retain(|(k, _)| k != key);
    l.push((key.into(), now));
    true
}

/// Alerts for a low floor and for free space falling fast. `build_bytes` is what clearing build folders would give back.
pub fn alerts(d: &DiskInfo, st: &super::settings::Settings, build_bytes: u64, now: i64) -> Vec<Alert> {
    let mut out = vec![];
    let floor = (st.floor_gb * 1e9) as u64;
    if d.total > 0 && d.free < floor && cooled("low", 6.0, now) {
        out.push(Alert {
            kind: "low".into(),
            title: "Low disk space".into(),
            message: format!(
                "Only {} free.{}",
                crate::disk::fmt_bytes(d.free),
                if build_bytes > 0 {
                    format!(" Clean build folders to get {} back.", crate::disk::fmt_bytes(build_bytes))
                } else {
                    String::new()
                }
            ),
        });
    }
    let drop_limit = (st.rate_gb * 1e9) as u64;
    let r = RECENT.lock().unwrap();
    if let Some(then) = r.iter().rev().find(|s| now - s.t >= 540) {
        let fell = then.free.saturating_sub(d.free);
        if fell >= drop_limit && drop_limit > 0 {
            drop(r);
            if cooled("rapid", 0.5, now) {
                out.push(Alert {
                    kind: "rapid".into(),
                    title: "Disk filling fast".into(),
                    message: format!("Free space fell {} in about 10 minutes.", crate::disk::fmt_bytes(fell)),
                });
            }
        }
    }
    out
}

/// Bytes gained per tracked folder since a snapshot at least ~20h old. Port of Store.growth.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SizeSnapshot {
    pub t: i64,
    pub sizes: HashMap<String, u64>,
}

pub fn record_snapshot(sizes: HashMap<String, u64>, now: i64) {
    let mut v: Vec<SizeSnapshot> = load("sizes.json").unwrap_or_default();
    v.push(SizeSnapshot { t: now, sizes });
    let n = v.len();
    if n > 60 {
        v.drain(0..n - 60);
    }
    save("sizes.json", &v);
}

pub fn growers(current: &HashMap<String, u64>, now: i64) -> Vec<(String, u64)> {
    let snaps: Vec<SizeSnapshot> = load("sizes.json").unwrap_or_default();
    let cutoff = now - 20 * 3600;
    let base = snaps.iter().rev().find(|s| s.t <= cutoff).or(if snaps.len() > 1 { snaps.first() } else { None });
    let Some(base) = base.filter(|b| now - b.t > 1800) else { return vec![] };
    let mut out: Vec<(String, u64)> = current
        .iter()
        .filter_map(|(p, now_b)| {
            let old = *base.sizes.get(p)?;
            (*now_b >= old + 1_000_000_000).then(|| (p.clone(), now_b - old))
        })
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out.truncate(3);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn downsample_keeps_the_last_point_and_a_bounded_count() {
        let pts: Vec<Sample> = (0..1000).map(|i| Sample { t: i, free: i as u64, used: 0 }).collect();
        let d = downsample(&pts, 240);
        assert_eq!(d.len(), 241);
        assert_eq!(d.last().unwrap().t, 999);
        assert_eq!(downsample(&pts[..10], 240).len(), 10);
    }
    #[test]
    fn map_finds_the_big_folder_in_a_fixture_home() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        std::fs::create_dir_all(home.join("Movies")).unwrap();
        std::fs::create_dir_all(home.join("Developer/x/target")).unwrap();
        std::fs::write(home.join("Movies/big.mov"), vec![0u8; 3_000_000]).unwrap();
        std::fs::write(home.join("Developer/x/target/o"), vec![0u8; 1_000_000]).unwrap();
        let m = map(&home);
        assert!(m.home_total >= 4_000_000);
        assert!(m.groups.iter().any(|g| g.id == "files" && g.bytes >= 3_000_000));
        assert!(m.groups.iter().any(|g| g.id == "developer"));
        assert!(m.tree.children.iter().any(|c| c.name == "Movies"));
    }
    #[test]
    fn describe_marks_rebuildable_folders() {
        assert_eq!(describe(Path::new("/h/p/node_modules")).map(|d| d.1), Some(true));
        assert_eq!(describe(Path::new("/h/.rustup")).map(|d| d.1), Some(false));
        assert!(describe(Path::new("/h/misc")).is_none());
    }
}
