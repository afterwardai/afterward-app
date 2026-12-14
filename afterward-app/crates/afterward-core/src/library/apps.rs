//! Installed apps and every file each one leaves in ~/Library. Port of Cleanup/AppScanner.swift and Apps.swift.
//! macOS only: on other systems the scan returns an empty list. Reading never changes anything; `remove` is a dry run
//! unless `confirm` is true, and only moves to the Trash.
use super::trust::{leftover_holds_data, leftover_tier, Tier};
use super::*;
use crate::base::parallel::par_map;
use base64::Engine;
use regex::Regex;
use std::collections::{BTreeMap, HashMap};

#[derive(Serialize, Clone, Debug)]
pub struct Leftover {
    pub kind: String,
    pub path: String,
    pub bytes: u64,
    pub holds_data: bool,
    pub tier: Tier,
}

#[derive(Serialize, Clone, Debug)]
pub struct App {
    pub name: String,
    pub path: String,
    pub bundle_id: String,
    pub version: String,
    /// "App Store", "Homebrew" or "Download"
    pub source: String,
    pub cask: String,
    pub bytes: u64,
    pub last_opened: Option<String>,
    pub days_unused: Option<i64>,
    pub leftovers: Vec<Leftover>,
    pub leftover_bytes: u64,
    pub total_bytes: u64,
    pub removable: bool,
    pub developer_tool: bool,
    pub running: bool,
    /// The app's own icon as a `data:` URL, when its icon file holds a PNG. Only a full scan fills it in.
    pub icon: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Orphan {
    pub bundle_id: String,
    pub leftovers: Vec<Leftover>,
    pub bytes: u64,
    pub holds_data: bool,
}

#[derive(Serialize, Debug)]
pub struct Scan {
    pub supported: bool,
    pub apps: Vec<App>,
    pub orphans: Vec<Orphan>,
    pub orphan_bytes: u64,
}

/// Where a scan looks. Tests point this at a tempdir.
pub struct Env {
    pub roots: Vec<PathBuf>,
    pub library: PathBuf,
    pub running: Vec<PathBuf>,
    pub caskrooms: Vec<PathBuf>,
}
impl Env {
    pub fn real() -> Env {
        let h = home();
        Env {
            roots: vec![PathBuf::from("/Applications"), h.join("Applications")],
            library: h.join("Library"),
            running: running_exes(),
            caskrooms: vec![PathBuf::from("/opt/homebrew/Caskroom"), PathBuf::from("/usr/local/Caskroom")],
        }
    }
}

fn running_exes() -> Vec<PathBuf> {
    use sysinfo::{ProcessesToUpdate, System};
    let mut s = System::new();
    s.refresh_processes(ProcessesToUpdate::All, true);
    s.processes().values().filter_map(|p| p.exe().map(Path::to_path_buf)).collect()
}

fn is_running(app: &Path, env: &Env) -> bool {
    env.running.iter().any(|e| e.starts_with(app))
}

pub fn scan() -> Scan {
    if !cfg!(target_os = "macos") {
        return Scan { supported: false, apps: vec![], orphans: vec![], orphan_bytes: 0 };
    }
    scan_in(&Env::real(), SystemTime::now())
}

pub fn scan_in(env: &Env, now: SystemTime) -> Scan {
    let list = list_apps(env);
    let mut apps = par_map(&list, 6, |a| {
        let mut a = a.clone();
        a.bytes = du(Path::new(&a.path));
        let opened = last_opened(Path::new(&a.path));
        a.days_unused = opened.map(|t| days_since(Some(t), now).unwrap_or(0));
        a.last_opened = iso(opened);
        a.leftovers = leftovers_for(&a, &env.library);
        a.leftover_bytes = a.leftovers.iter().map(|l| l.bytes).sum();
        a.total_bytes = a.bytes + a.leftover_bytes;
        a.icon = icon_of(Path::new(&a.path));
        a
    });
    apps.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
    let orphans = orphans(&list, &env.library, now);
    let orphan_bytes = orphans.iter().map(|o| o.bytes).sum();
    Scan { supported: true, apps, orphans, orphan_bytes }
}

/// Parse the string entries of an Info.plist. XML plists are read directly; binary ones go through `plutil` on macOS.
pub fn plist_strings(path: &Path) -> Option<HashMap<String, String>> {
    let data = fs::read(path).ok()?;
    let text = if data.starts_with(b"bplist") {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let r = run("/usr/bin/plutil", &["-convert", "xml1", "-o", "-", &path.to_string_lossy()], Duration::from_secs(5));
        if !r.ok {
            return None;
        }
        r.out
    } else {
        String::from_utf8_lossy(&data).into_owned()
    };
    let rx = Regex::new(r"<key>([^<]+)</key>\s*<string>([^<]*)</string>").ok()?;
    let mut m = HashMap::new();
    for c in rx.captures_iter(&text) {
        let un = |s: &str| s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
        m.entry(un(&c[1])).or_insert_with(|| un(&c[2]));
    }
    Some(m)
}

/// The icon named by the app's Info.plist, from inside its own Resources folder.
fn icon_of(app: &Path) -> Option<String> {
    let p = plist_strings(&app.join("Contents/Info.plist"))?;
    let name = Path::new(p.get("CFBundleIconFile")?).file_name()?;
    let mut file = app.join("Contents/Resources").join(name);
    if file.extension().is_none() {
        file.set_extension("icns");
    }
    let png = icns_png(&fs::read(file).ok()?)?.to_vec();
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

/// An `.icns` file is a list of `type, length, data` blocks, and the larger sizes are plain PNGs.
/// Takes the one closest to what a list row needs on a Retina screen.
fn icns_png(data: &[u8]) -> Option<&[u8]> {
    const WANTED: [&[u8; 4]; 9] = [b"ic12", b"icp6", b"ic07", b"ic13", b"ic08", b"ic11", b"icp5", b"ic09", b"ic14"];
    if !data.starts_with(b"icns") {
        return None;
    }
    let mut blocks: HashMap<&[u8], &[u8]> = HashMap::new();
    let mut at = 8;
    while at + 8 <= data.len() {
        let len = u32::from_be_bytes(data[at + 4..at + 8].try_into().ok()?) as usize;
        if len < 8 || len > data.len() - at {
            break;
        }
        let body = &data[at + 8..at + len];
        if body.starts_with(b"\x89PNG") {
            blocks.insert(&data[at..at + 4], body);
        }
        at += len;
    }
    WANTED.iter().find_map(|k| blocks.get(&k[..]).copied())
}

fn source_of(path: &Path, name: &str, env: &Env) -> (&'static str, String) {
    let slug = name.to_lowercase().replace(' ', "-");
    if path.join("Contents/_MASReceipt").exists() {
        return ("App Store", slug);
    }
    if env.caskrooms.iter().any(|c| c.join(&slug).exists()) {
        return ("Homebrew", slug);
    }
    ("Download", slug)
}

/// Every app bundle directly inside the application folders, without sizes. Fast.
pub fn list_apps(env: &Env) -> Vec<App> {
    let mut out = vec![];
    for root in &env.roots {
        let Ok(rd) = fs::read_dir(root) else { continue };
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            let Some(stem) = file.strip_suffix(".app") else { continue };
            let path = e.path();
            let Some(p) = plist_strings(&path.join("Contents/Info.plist")) else { continue };
            let Some(id) = p.get("CFBundleIdentifier").cloned() else { continue };
            let name = p.get("CFBundleDisplayName").or_else(|| p.get("CFBundleName")).cloned().unwrap_or_else(|| stem.to_string());
            let (source, cask) = source_of(&path, stem, env);
            let removable = !id.starts_with("com.apple.") || source == "App Store";
            let k = format!("{id} {name}").to_lowercase();
            let developer_tool = [
                "com.apple.dt",
                "docker",
                "jetbrains",
                "visualstudio",
                "vscode",
                "iterm",
                "postman",
                "tableplus",
                "sublime",
                "android",
                "xcode",
                "github",
                "orbstack",
                "warp",
                "cursor",
            ]
            .iter()
            .any(|d| k.contains(d));
            out.push(App {
                name,
                path: path.to_string_lossy().into_owned(),
                bundle_id: id,
                version: p.get("CFBundleShortVersionString").cloned().unwrap_or_default(),
                source: source.into(),
                cask,
                bytes: 0,
                last_opened: None,
                days_unused: None,
                leftovers: vec![],
                leftover_bytes: 0,
                total_bytes: 0,
                removable,
                developer_tool,
                running: is_running(&path, env),
                icon: None,
            });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

#[cfg(target_os = "macos")]
fn last_opened(path: &Path) -> Option<SystemTime> {
    let r = run("/usr/bin/mdls", &["-raw", "-name", "kMDItemLastUsedDate", &path.to_string_lossy()], Duration::from_secs(5));
    let s = r.out.trim();
    if !r.ok || s.is_empty() || s == "(null)" {
        return None;
    }
    chrono::DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S %z").ok().map(|d| d.into())
}
#[cfg(not(target_os = "macos"))]
fn last_opened(_: &Path) -> Option<SystemTime> {
    None
}

/// The paths this app's files can live at, by bundle id and by name. Only those that exist are returned.
pub fn leftover_paths(bundle_id: &str, name: &str, library: &Path) -> Vec<(String, PathBuf)> {
    let l = |p: &str| library.join(p);
    let mut c: Vec<(&str, PathBuf)> = vec![
        ("Application Support", l(&format!("Application Support/{name}"))),
        ("Application Support", l(&format!("Application Support/{bundle_id}"))),
        ("Caches", l(&format!("Caches/{bundle_id}"))),
        ("Caches", l(&format!("Caches/{name}"))),
        ("Preferences", l(&format!("Preferences/{bundle_id}.plist"))),
        ("Saved state", l(&format!("Saved Application State/{bundle_id}.savedState"))),
        ("Containers", l(&format!("Containers/{bundle_id}"))),
        ("Logs", l(&format!("Logs/{name}"))),
        ("Web data", l(&format!("HTTPStorages/{bundle_id}"))),
        ("Web data", l(&format!("WebKit/{bundle_id}"))),
        ("Web data", l(&format!("Cookies/{bundle_id}.binarycookies"))),
        ("Scripts", l(&format!("Application Scripts/{bundle_id}"))),
    ];
    for (kind, dir) in [("Group Containers", "Group Containers"), ("Launch agent", "LaunchAgents"), ("Preferences", "Preferences/ByHost")] {
        if let Ok(rd) = fs::read_dir(library.join(dir)) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().contains(bundle_id) {
                    c.push((kind, e.path()));
                }
            }
        }
    }
    let mut seen = HashSet::new();
    c.into_iter().filter(|(_, p)| fs::symlink_metadata(p).is_ok() && seen.insert(p.clone())).map(|(k, p)| (k.to_string(), p)).collect()
}

fn leftover(kind: &str, path: &Path) -> Leftover {
    Leftover {
        kind: kind.into(),
        path: path.to_string_lossy().into_owned(),
        bytes: du(path),
        holds_data: leftover_holds_data(kind),
        tier: leftover_tier(kind),
    }
}

/// Unmeasured leftover candidates of an app, keyed by path.
fn leftover_candidates(app: &App, library: &Path) -> BTreeMap<String, String> {
    let file_stem = Path::new(&app.path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut m = BTreeMap::new();
    let mut names = vec![file_stem.clone()];
    if app.name != file_stem {
        names.push(app.name.clone());
    }
    for n in names {
        for (k, p) in leftover_paths(&app.bundle_id, &n, library) {
            m.insert(p.to_string_lossy().into_owned(), k);
        }
    }
    m
}

pub fn leftovers_for(app: &App, library: &Path) -> Vec<Leftover> {
    let cands: Vec<(String, String)> = leftover_candidates(app, library).into_iter().collect();
    let mut v: Vec<Leftover> = cands.iter().map(|(p, k)| leftover(k, Path::new(p))).collect();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    v
}

fn vendor(id: &str) -> String {
    id.split('.').take(2).collect::<Vec<_>>().join(".").to_lowercase()
}

const ORPHAN_DIRS: [(&str, &str); 7] = [
    ("Caches", "Caches"),
    ("Application Support", "Application Support"),
    ("Saved state", "Saved Application State"),
    ("Containers", "Containers"),
    ("Web data", "HTTPStorages"),
    ("Web data", "WebKit"),
    ("Preferences", "Preferences"),
];

/// Library folders named like a bundle id, unmeasured. Conservative on purpose: Apple's, anything touched in the last two
/// weeks, and anything that shares its first two id parts with an installed app are skipped.
fn orphan_candidates(installed: &[App], library: &Path, now: SystemTime) -> BTreeMap<String, Vec<(String, PathBuf)>> {
    let vendors: HashSet<String> = installed.iter().map(|a| vendor(&a.bundle_id)).collect();
    let mut groups: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();
    for (kind, dir) in ORPHAN_DIRS {
        let Ok(rd) = fs::read_dir(library.join(dir)) else { continue };
        for e in rd.flatten() {
            let entry = e.file_name().to_string_lossy().into_owned();
            let mut id = entry.as_str();
            for suffix in [".plist", ".savedState", ".binarycookies"] {
                if let Some(s) = id.strip_suffix(suffix) {
                    id = s;
                }
            }
            let parts: Vec<&str> = id.split('.').collect();
            if parts.len() < 3 || !["com", "org", "io", "net", "app", "co", "dev"].contains(&parts[0].to_lowercase().as_str()) {
                continue;
            }
            if id.to_lowercase().starts_with("com.apple.") || vendors.contains(&vendor(id)) {
                continue;
            }
            let recent = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|m| now.duration_since(m).ok())
                .map(|d| d.as_secs() < 14 * 86_400)
                .unwrap_or(false);
            if recent {
                continue;
            }
            groups.entry(id.to_string()).or_default().push((kind.to_string(), e.path()));
        }
    }
    groups
}

pub fn orphans(installed: &[App], library: &Path, now: SystemTime) -> Vec<Orphan> {
    let groups: Vec<(String, Vec<(String, PathBuf)>)> = orphan_candidates(installed, library, now).into_iter().collect();
    let mut v: Vec<Orphan> = par_map(&groups, 6, |(id, paths)| {
        let leftovers: Vec<Leftover> = paths.iter().map(|(k, p)| leftover(k, p)).collect();
        let bytes = leftovers.iter().map(|l| l.bytes).sum();
        Orphan { bundle_id: id.clone(), holds_data: leftovers.iter().any(|l| l.holds_data), leftovers, bytes }
    })
    .into_iter()
    .filter(|o| o.bytes > 0)
    .collect();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    v
}

/// `{ apps: [{ path, include_bundle, leftovers?: [path] }], orphans: [bundle_id], confirm }`
pub fn remove(args: &Value) -> Result<Value, String> {
    if !cfg!(target_os = "macos") {
        return Err("Removing apps is only available on macOS.".into());
    }
    let o = remove_with(args, &Env::real(), &Guard::real(), SystemTime::now());
    crate::json(o)
}

pub fn remove_with(args: &Value, env: &Env, guard: &Guard, now: SystemTime) -> Outcome {
    let mut out = Outcome::new(arg_bool(args, "confirm"));
    let installed = list_apps(env);
    for req in args.get("apps").and_then(Value::as_array).cloned().unwrap_or_default() {
        let Some(path) = req.get("path").and_then(Value::as_str) else { continue };
        let Some(app) = installed.iter().find(|a| a.path == path) else {
            out.skip(path, "Not an app in the Applications folders.");
            continue;
        };
        if !app.removable || Path::new(&app.path).starts_with("/System") {
            out.skip(path, "macOS includes this app, so Afterward leaves it alone.");
            continue;
        }
        let include_bundle = req.get("include_bundle").and_then(Value::as_bool).unwrap_or(false);
        if include_bundle && app.running {
            out.skip(path, format!("{} is open. Quit it, then try again.", app.name));
            continue;
        }
        if include_bundle {
            out.items.push(Planned {
                name: app.name.clone(),
                path: app.path.clone(),
                kind: "App".into(),
                bytes: du(Path::new(&app.path)),
                command: None,
            });
        }
        let found = leftover_candidates(app, &env.library);
        let wanted: Option<Vec<String>> =
            req.get("leftovers").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect());
        let chosen: Vec<String> = match wanted {
            None => found.keys().cloned().collect(),
            Some(w) => {
                for p in &w {
                    if !found.contains_key(p) {
                        out.skip(p.clone(), "Not a leftover of this app.");
                    }
                }
                w.into_iter().filter(|p| found.contains_key(p)).collect()
            }
        };
        for p in chosen {
            let kind = found[&p].clone();
            out.items.push(Planned { name: format!("{}, {}", app.name, kind), bytes: du(Path::new(&p)), path: p, kind, command: None });
        }
    }
    let ids = arg_strings(args, "orphans");
    if !ids.is_empty() {
        let cands = orphan_candidates(&installed, &env.library, now);
        for id in ids {
            let Some(paths) = cands.get(&id) else {
                out.skip(id, "Not a leftover of a removed app.");
                continue;
            };
            for (kind, p) in paths {
                out.items.push(Planned {
                    name: format!("{id}, {kind}"),
                    path: p.to_string_lossy().into_owned(),
                    kind: kind.clone(),
                    bytes: du(p),
                    command: None,
                });
            }
        }
    }
    // Everything removed here lives in an application folder or in ~/Library. Nothing else is ever accepted.
    let inside = |p: &str| {
        let p = Path::new(p);
        env.roots.iter().any(|r| p.starts_with(r)) || p.starts_with(&env.library)
    };
    let (ok, bad): (Vec<_>, Vec<_>) = std::mem::take(&mut out.items).into_iter().partition(|i| inside(&i.path));
    out.items = ok;
    for b in bad {
        out.skip(b.path, "Outside the Applications folders and ~/Library.");
    }
    out.settle(guard);
    out.execute(guard, arg_bool(args, "permanent"));
    out
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;
    use serde_json::json;

    const PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.figma.Desktop</string>
<key>CFBundleName</key><string>Figma</string>
<key>CFBundleShortVersionString</key><string>124.3</string></dict></plist>"#;

    fn fixture(t: &Path) -> Env {
        let apps = t.join("Applications");
        let lib = t.join("Library");
        write(&apps.join("Figma.app/Contents/Info.plist"), PLIST.as_bytes());
        write(&apps.join("Figma.app/Contents/MacOS/Figma"), &vec![1u8; 20_000]);
        write(
            &apps.join("Mail.app/Contents/Info.plist"),
            PLIST.replace("com.figma.Desktop", "com.apple.mail").replace("Figma", "Mail").as_bytes(),
        );
        write(&apps.join("NotAnApp.app/readme"), b"x");
        write(&lib.join("Application Support/Figma/db"), &vec![2u8; 30_000]);
        write(&lib.join("Caches/com.figma.Desktop/c"), &vec![3u8; 10_000]);
        write(&lib.join("Preferences/com.figma.Desktop.plist"), b"p");
        write(&lib.join("Group Containers/ABC.com.figma.Desktop/g"), b"g");
        // Another vendor's folders: orphans, because no installed app shares the vendor.
        write(&lib.join("Application Support/com.gone.oldapp/data"), &vec![4u8; 40_000]);
        write(&lib.join("Caches/com.gone.oldapp/c"), &vec![5u8; 8_000]);
        write(&lib.join("Caches/com.apple.mail/c"), b"apple");
        write(&lib.join("Caches/com.figma.Other/c"), b"same vendor as an installed app");
        Env { roots: vec![apps], library: lib, running: vec![], caskrooms: vec![] }
    }

    #[test]
    fn lists_apps_and_finds_leftovers() {
        let t = tempfile::tempdir().unwrap();
        let env = fixture(t.path());
        let list = list_apps(&env);
        assert_eq!(list.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Figma", "Mail"]);
        let figma = &list[0];
        assert_eq!(figma.bundle_id, "com.figma.Desktop");
        assert_eq!(figma.version, "124.3");
        assert!(figma.removable && !list[1].removable, "Apple apps that macOS ships are never removable");
        let l = leftovers_for(figma, &env.library);
        let kinds: HashSet<&str> = l.iter().map(|x| x.kind.as_str()).collect();
        assert_eq!(kinds, HashSet::from(["Application Support", "Caches", "Preferences", "Group Containers"]));
        assert!(l.windows(2).all(|w| w[0].bytes >= w[1].bytes), "largest first");
        assert!(l.iter().find(|x| x.kind == "Application Support").unwrap().holds_data);
        assert!(!l.iter().find(|x| x.kind == "Caches").unwrap().holds_data);
    }

    fn icns(blocks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut body = vec![];
        for (kind, data) in blocks {
            body.extend_from_slice(*kind);
            body.extend_from_slice(&(data.len() as u32 + 8).to_be_bytes());
            body.extend_from_slice(data);
        }
        [b"icns".to_vec(), (body.len() as u32 + 8).to_be_bytes().to_vec(), body].concat()
    }

    #[test]
    fn icon_comes_from_the_png_closest_to_row_size() {
        let big: &[u8] = b"\x89PNG-512";
        let small: &[u8] = b"\x89PNG-64";
        let file = icns(&[(b"ic09", big), (b"ic04", b"old format"), (b"ic12", small)]);
        assert_eq!(icns_png(&file), Some(small));
        assert_eq!(icns_png(&icns(&[(b"ic09", big)])), Some(big));
        assert_eq!(icns_png(&icns(&[(b"il32", b"not a png")])), None);
        // A damaged length must not read past the end or loop.
        let mut broken = file.clone();
        broken[12..16].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(icns_png(&broken), None);
        assert_eq!(icns_png(b"icns"), None);

        let t = tempfile::tempdir().unwrap();
        let app = t.path().join("Figma.app");
        write(
            &app.join("Contents/Info.plist"),
            PLIST.replace("</dict>", "<key>CFBundleIconFile</key><string>../../icon</string></dict>").as_bytes(),
        );
        assert_eq!(icon_of(&app), None, "no icon file yet");
        write(&app.join("Contents/Resources/icon.icns"), &file);
        assert!(icon_of(&app).unwrap().starts_with("data:image/png;base64,"), "the name is taken without its folders");
    }

    #[test]
    fn orphans_skip_apple_installed_vendors_and_recent_folders() {
        let t = tempfile::tempdir().unwrap();
        let env = fixture(t.path());
        let list = list_apps(&env);
        let future = SystemTime::now() + Duration::from_secs(30 * 86_400);
        let o = orphans(&list, &env.library, future);
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].bundle_id, "com.gone.oldapp");
        assert_eq!(o[0].leftovers.len(), 2);
        assert!(o[0].holds_data && o[0].bytes > 40_000);
        // Everything was just written, so nothing is old enough yet.
        assert!(orphans(&list, &env.library, SystemTime::now()).is_empty());
    }

    #[test]
    fn removal_is_a_dry_run_until_confirmed_and_refuses_system_apps() {
        let t = tempfile::tempdir().unwrap();
        let env = fixture(t.path());
        let bin = t.path().join("bin");
        let trash = fake_trash(bin.clone());
        let g = Guard { protected: &never_protected, trash: &trash, erase: &crate::safety::erase_unchecked };
        let figma = t.path().join("Applications/Figma.app").to_string_lossy().into_owned();
        let mail = t.path().join("Applications/Mail.app").to_string_lossy().into_owned();
        let args = json!({ "apps": [{ "path": figma, "include_bundle": true }, { "path": mail, "include_bundle": true }, { "path": "/etc/passwd", "include_bundle": true }] });
        let now = SystemTime::now();
        let dry = remove_with(&args, &env, &g, now);
        assert!(!dry.confirm && dry.moved.is_empty());
        assert!(Path::new(&figma).exists(), "dry run must not touch anything");
        assert_eq!(dry.items.len(), 5, "the bundle plus four leftovers");
        assert_eq!(dry.skipped.len(), 2, "Mail and /etc/passwd refused");
        assert!(dry.bytes > 0 && dry.bytes == dry.items.iter().map(|i| i.bytes).sum::<u64>());
        let mut a2 = args.clone();
        a2["confirm"] = json!(true);
        let done = remove_with(&a2, &env, &g, now);
        assert_eq!(done.moved.len(), 5, "{:?}", done.failed);
        assert!(!Path::new(&figma).exists() && Path::new(&mail).exists());
        assert!(!env.library.join("Caches/com.figma.Desktop").exists());
    }

    #[test]
    fn running_apps_are_skipped_and_unrelated_leftovers_rejected() {
        let t = tempfile::tempdir().unwrap();
        let mut env = fixture(t.path());
        let figma = t.path().join("Applications/Figma.app");
        env.running = vec![figma.join("Contents/MacOS/Figma")];
        let bin = t.path().join("bin");
        let trash = fake_trash(bin);
        let g = Guard { protected: &never_protected, trash: &trash, erase: &crate::safety::erase_unchecked };
        let outside = t.path().join("precious.txt");
        write(&outside, b"mine");
        let args = json!({ "apps": [{ "path": figma.to_string_lossy(), "include_bundle": true }] });
        let r = remove_with(&args, &env, &g, SystemTime::now());
        assert!(r.items.is_empty() && r.skipped[0].reason.contains("open"));
        let args = json!({ "confirm": true, "apps": [{ "path": figma.to_string_lossy(), "include_bundle": false, "leftovers": [outside.to_string_lossy(), env.library.join("Caches/com.figma.Desktop").to_string_lossy()] }] });
        let r = remove_with(&args, &env, &g, SystemTime::now());
        assert_eq!(r.moved.len(), 1);
        assert!(outside.exists(), "a path that is not this app's leftover is never touched");
    }

    #[test]
    fn orphan_removal_only_accepts_known_orphans() {
        let t = tempfile::tempdir().unwrap();
        let env = fixture(t.path());
        let trash = fake_trash(t.path().join("bin"));
        let g = Guard { protected: &never_protected, trash: &trash, erase: &crate::safety::erase_unchecked };
        let future = SystemTime::now() + Duration::from_secs(30 * 86_400);
        let args = json!({ "confirm": true, "orphans": ["com.gone.oldapp", "com.figma.Other", "com.apple.mail"] });
        let r = remove_with(&args, &env, &g, future);
        assert_eq!(r.moved.len(), 2);
        assert_eq!(r.skipped.len(), 2);
        assert!(env.library.join("Caches/com.figma.Other").exists() && env.library.join("Caches/com.apple.mail").exists());
    }
}
