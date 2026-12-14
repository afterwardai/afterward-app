//! Where things live.
use std::path::{Path, PathBuf};

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// Where Afterward keeps its own data. `AFTERWARD_DATA_DIR` or `AFTERWARD_DATA` replaces it (the example binaries use that).
#[cfg(not(test))]
pub fn data_dir() -> PathBuf {
    if let Some(p) = ["AFTERWARD_DATA_DIR", "AFTERWARD_DATA"].iter().find_map(|v| std::env::var_os(v).filter(|p| !p.is_empty())) {
        return PathBuf::from(p);
    }
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("Afterward")
}

/// Tests never read or write the real folder: one scratch folder per test run, or the calling test's own (`own_data_dir`).
/// The environment is not consulted, because it is shared by every test thread: one test changing it would move
/// another's data mid-run.
#[cfg(test)]
pub fn data_dir() -> PathBuf {
    let own = OWN_DATA_DIR.with(|d| d.borrow().clone());
    own.unwrap_or_else(|| std::env::temp_dir().join(format!("afterward-test-{}", std::process::id())))
}

#[cfg(test)]
thread_local!(static OWN_DATA_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) });

/// Gives the current test thread its own data folder until the returned guard is dropped.
#[cfg(test)]
pub fn own_data_dir(dir: PathBuf) -> impl Drop {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            OWN_DATA_DIR.with(|d| *d.borrow_mut() = None);
        }
    }
    OWN_DATA_DIR.with(|d| *d.borrow_mut() = Some(dir));
    Reset
}

/// Cleanup's own files: a `cleanup` folder inside the data folder, so it never shares file names with the Swift app's
/// files (cleanups.json, rules.json, sizes.json...) in the same place.
pub fn cleanup_dir() -> PathBuf {
    let d = data_dir().join("cleanup");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// A path as people write it: "~/x" for a folder in the home folder.
pub fn tilde(p: &Path, home: &Path) -> String {
    match p.strip_prefix(home) {
        Ok(r) if r.as_os_str().is_empty() => "~".into(),
        Ok(r) => format!("~/{}", r.display()),
        Err(_) => p.display().to_string(),
    }
}
