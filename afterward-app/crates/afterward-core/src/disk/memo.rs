//! What the last scan measured, kept with the folders each answer depends on, so the next scan only measures again what
//! changed. Changes come from the system's own record of file activity (FSEvents on macOS), replayed from the moment the
//! last scan started. Anything doubtful (no record, a gap in it, another disk) means measuring everything again.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FILE: &str = "scan-memo.json";

/// A folder an answer depends on. A change inside it, except under `except`, makes the answer stale.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Dep {
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub except: Vec<PathBuf>,
}
impl Dep {
    pub fn on(p: &Path) -> Dep {
        Dep { path: real(p), except: vec![] }
    }
    pub fn except(p: &Path, except: &[&str]) -> Dep {
        let path = real(p);
        Dep { except: except.iter().map(|e| path.join(e)).collect(), path }
    }
}

/// The record names real paths; ours may go through a link.
fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Item {
    deps: Vec<Dep>,
    value: serde_json::Value,
}

/// Where the record stood when a scan started.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Mark {
    pub id: u64,
    /// Changes when the system starts its record over; then old ids mean nothing.
    pub volume: String,
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct Stored {
    mark: Mark,
    items: HashMap<String, Item>,
}

/// Answers from the last scan that are still good, plus the answers this scan gives, to keep for the next one.
#[derive(Default)]
pub struct Memo {
    old: HashMap<String, Item>,
    new: Mutex<HashMap<String, Item>>,
    pub reused: std::sync::atomic::AtomicUsize,
}

impl Memo {
    /// The stored answers whose folders did not change since the last scan. Empty when that cannot be known.
    pub fn load(home: &Path) -> Memo {
        let Some(st) = crate::base::cleanup_store::load::<Stored>(FILE) else { return Memo::default() };
        let Some(ch) = changes_since(&st.mark, home) else { return Memo::default() };
        let old = keep_unchanged(st.items, &ch);
        Memo { old, ..Default::default() }
    }

    /// A stored answer, or a fresh one from `f`, kept for next time with the folders it depends on.
    pub fn get<T: Serialize + DeserializeOwned>(&self, key: &str, deps: impl FnOnce() -> Vec<Dep>, f: impl FnOnce() -> T) -> T {
        if let Some(it) = self.old.get(key) {
            if let Ok(v) = serde_json::from_value::<T>(it.value.clone()) {
                self.new.lock().unwrap().insert(key.to_string(), it.clone());
                self.reused.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return v;
            }
        }
        let v = f();
        if let Ok(value) = serde_json::to_value(&v) {
            self.new.lock().unwrap().insert(key.to_string(), Item { deps: deps(), value });
        }
        v
    }

    /// Keep this scan's answers, valid from `mark` (taken before the scan read anything).
    pub fn save(self, mark: Mark) {
        let items = self.new.into_inner().unwrap_or_default();
        crate::base::cleanup_store::save(FILE, &Stored { mark, items });
    }
}

/// Folders where something changed, from the system's record.
#[derive(Debug, Default)]
pub struct Changes {
    /// A folder whose own entries changed.
    pub dirs: Vec<PathBuf>,
    /// A folder the record lost track of: anything under it may have changed.
    pub whole: Vec<PathBuf>,
}

fn keep_unchanged(items: HashMap<String, Item>, ch: &Changes) -> HashMap<String, Item> {
    // Deps by folder, so each change is matched by walking up its own parents rather than against every dep.
    let mut by: HashMap<&Path, Vec<(&str, &Dep)>> = HashMap::new();
    for (k, it) in &items {
        for d in &it.deps {
            by.entry(d.path.as_path()).or_default().push((k.as_str(), d));
        }
    }
    let mut stale: HashSet<&str> = HashSet::new();
    for c in &ch.dirs {
        for a in c.ancestors() {
            for (k, d) in by.get(a).into_iter().flatten() {
                if !d.except.iter().any(|x| c.starts_with(x)) {
                    stale.insert(k);
                }
            }
        }
    }
    for w in &ch.whole {
        for (k, it) in &items {
            // Lost track above the dep, or inside it: either way the dep may have changed.
            if it.deps.iter().any(|d| d.path.starts_with(w) || w.starts_with(&d.path)) {
                stale.insert(k);
            }
        }
    }
    let stale: HashSet<String> = stale.into_iter().map(String::from).collect();
    items.into_iter().filter(|(k, _)| !stale.contains(k)).collect()
}

/// The record's position now. Taken before a scan reads the disk, so a change during the scan shows up next time.
pub fn mark(home: &Path) -> Option<Mark> {
    fsevents::mark(home)
}

fn changes_since(m: &Mark, home: &Path) -> Option<Changes> {
    if m.id == 0 || fsevents::mark(home)?.volume != m.volume {
        return None;
    }
    fsevents::since(m.id, home)
}

#[cfg(target_os = "macos")]
mod fsevents {
    use super::{Changes, Mark};
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::path::{Path, PathBuf};

    type CFRef = *const c_void;
    const UTF8: u32 = 0x0800_0100;
    // Event flags.
    const MUST_SCAN_SUBDIRS: u32 = 0x1;
    const USER_DROPPED: u32 = 0x2;
    const KERNEL_DROPPED: u32 = 0x4;
    const IDS_WRAPPED: u32 = 0x8;
    const HISTORY_DONE: u32 = 0x10;
    const ROOT_CHANGED: u32 = 0x20;

    #[repr(C)]
    struct Context {
        version: isize,
        info: *mut c_void,
        retain: *const c_void,
        release: *const c_void,
        describe: *const c_void,
    }

    type Callback = extern "C" fn(CFRef, *mut c_void, usize, *const *const c_char, *const u32, *const u64);

    #[link(name = "CoreServices", kind = "framework")]
    extern "C" {
        fn FSEventsGetCurrentEventId() -> u64;
        fn FSEventsCopyUUIDForDevice(dev: i32) -> CFRef;
        fn FSEventStreamCreate(a: CFRef, cb: Callback, ctx: *const Context, paths: CFRef, since: u64, latency: f64, flags: u32) -> CFRef;
        fn FSEventStreamScheduleWithRunLoop(s: CFRef, rl: CFRef, mode: CFRef);
        fn FSEventStreamStart(s: CFRef) -> u8;
        fn FSEventStreamStop(s: CFRef);
        fn FSEventStreamInvalidate(s: CFRef);
        fn FSEventStreamRelease(s: CFRef);
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: CFRef;
        static kCFTypeArrayCallBacks: c_void;
        fn CFRunLoopGetCurrent() -> CFRef;
        fn CFRunLoopRunInMode(mode: CFRef, secs: f64, once: u8) -> i32;
        fn CFStringCreateWithCString(a: CFRef, s: *const c_char, enc: u32) -> CFRef;
        fn CFStringGetCString(s: CFRef, buf: *mut c_char, len: isize, enc: u32) -> u8;
        fn CFUUIDCreateString(a: CFRef, uuid: CFRef) -> CFRef;
        fn CFArrayCreate(a: CFRef, values: *const CFRef, n: isize, cb: *const c_void) -> CFRef;
        fn CFRelease(r: CFRef);
    }

    pub fn mark(home: &Path) -> Option<Mark> {
        use std::os::unix::fs::MetadataExt;
        let dev = std::fs::metadata(home).ok()?.dev() as i32;
        // SAFETY: plain CoreServices calls; every object created here is released before returning.
        unsafe {
            let uuid = FSEventsCopyUUIDForDevice(dev);
            if uuid.is_null() {
                return None;
            }
            let s = CFUUIDCreateString(std::ptr::null(), uuid);
            CFRelease(uuid);
            let mut buf = [0 as c_char; 64];
            let ok = CFStringGetCString(s, buf.as_mut_ptr(), buf.len() as isize, UTF8) != 0;
            CFRelease(s);
            ok.then(|| Mark { id: FSEventsGetCurrentEventId(), volume: CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned() })
        }
    }

    struct Seen {
        events: Vec<(PathBuf, u32)>,
        done: bool,
    }

    extern "C" fn on_events(_: CFRef, info: *mut c_void, n: usize, paths: *const *const c_char, flags: *const u32, _: *const u64) {
        // SAFETY: `info` is the `Seen` that `since` owns for the life of the stream; the arrays hold `n` items.
        let seen = unsafe { &mut *(info as *mut Seen) };
        for i in 0..n {
            let (p, f) = unsafe { (CStr::from_ptr(*paths.add(i)), *flags.add(i)) };
            if f & HISTORY_DONE != 0 {
                seen.done = true;
                continue;
            }
            seen.events.push((PathBuf::from(p.to_string_lossy().into_owned()), f));
        }
    }

    /// Replay the record under `root` from `id` to now. None when it cannot be trusted.
    pub fn since(id: u64, root: &Path) -> Option<Changes> {
        let c = CString::new(root.to_string_lossy().as_bytes()).ok()?;
        let mut seen = Seen { events: vec![], done: false };
        // SAFETY: the stream is created, run on this thread's run loop and fully torn down before `seen` goes away.
        unsafe {
            let path = CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), UTF8);
            let arr = CFArrayCreate(std::ptr::null(), &path, 1, &kCFTypeArrayCallBacks as *const c_void);
            CFRelease(path);
            let ctx = Context {
                version: 0,
                info: &mut seen as *mut Seen as *mut c_void,
                retain: std::ptr::null(),
                release: std::ptr::null(),
                describe: std::ptr::null(),
            };
            let stream = FSEventStreamCreate(std::ptr::null(), on_events, &ctx, arr, id, 0.0, 0);
            CFRelease(arr);
            if stream.is_null() {
                return None;
            }
            FSEventStreamScheduleWithRunLoop(stream, CFRunLoopGetCurrent(), kCFRunLoopDefaultMode);
            if FSEventStreamStart(stream) != 0 {
                let start = std::time::Instant::now();
                while !seen.done && start.elapsed().as_secs() < 10 {
                    CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, 1);
                }
                FSEventStreamStop(stream);
            }
            FSEventStreamInvalidate(stream);
            FSEventStreamRelease(stream);
        }
        if !seen.done {
            return None;
        }
        let mut ch = Changes::default();
        for (p, f) in seen.events {
            if f & (USER_DROPPED | KERNEL_DROPPED | IDS_WRAPPED | ROOT_CHANGED) != 0 {
                return None;
            }
            if f & MUST_SCAN_SUBDIRS != 0 {
                ch.whole.push(p);
            } else {
                ch.dirs.push(p);
            }
        }
        Some(ch)
    }
}

#[cfg(not(target_os = "macos"))]
mod fsevents {
    use super::{Changes, Mark};
    use std::path::Path;
    pub fn mark(_: &Path) -> Option<Mark> {
        None
    }
    pub fn since(_: u64, _: &Path) -> Option<Changes> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(deps: &[(&str, Dep)]) -> HashMap<String, Item> {
        deps.iter().map(|(k, d)| (k.to_string(), Item { deps: vec![d.clone()], value: serde_json::Value::Null })).collect()
    }
    fn keys(m: &HashMap<String, Item>) -> Vec<String> {
        let mut v: Vec<String> = m.keys().cloned().collect();
        v.sort();
        v
    }

    #[test]
    fn only_answers_under_a_changed_folder_go_stale() {
        let p = |s: &str| PathBuf::from(s);
        let dep = |s: &str| Dep { path: p(s), except: vec![] };
        let all = items(&[("a", dep("/w/a")), ("b", dep("/w/b")), ("repo", Dep { path: p("/r"), except: vec![p("/r/.claude")] })]);
        // A file inside a; a new sibling under /w (only the parent's listing changed); activity in an excepted folder.
        let ch = Changes { dirs: vec![p("/w/a/src/"), p("/w"), p("/r/.claude/worktrees/x")], whole: vec![] };
        assert_eq!(keys(&keep_unchanged(all.clone(), &ch)), vec!["b", "repo"]);
        // Lost track of /w: everything under it is stale. Inside the repo: the repo is stale.
        let ch = Changes { dirs: vec![p("/r/src")], whole: vec![p("/w")] };
        assert!(keep_unchanged(all, &ch).is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_record_sees_a_change_made_after_the_mark() {
        let t = tempfile::tempdir().unwrap();
        let root = real(t.path());
        let Some(m) = mark(&root) else { return };
        std::fs::create_dir_all(root.join("ws/src")).unwrap();
        std::fs::write(root.join("ws/src/a.txt"), "x").unwrap();
        // The record is written a moment later; give it up to a few seconds.
        for _ in 0..40 {
            let ch = fsevents::since(m.id, &root).expect("record readable");
            if ch.dirs.iter().chain(&ch.whole).any(|d| d.starts_with(root.join("ws"))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("the change was never reported");
    }
}
