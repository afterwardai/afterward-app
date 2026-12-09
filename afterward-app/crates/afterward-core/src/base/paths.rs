//! Where things live.
use std::path::{Path, PathBuf};

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// Where Afterward keeps its own data. `AFTERWARD_DATA_DIR` or `AFTERWARD_DATA` replaces it (tests and the example binaries use that).
pub fn data_dir() -> PathBuf {
    if let Some(p) = ["AFTERWARD_DATA_DIR", "AFTERWARD_DATA"].iter().find_map(|v| std::env::var_os(v).filter(|p| !p.is_empty())) {
        return PathBuf::from(p);
    }
    // Tests never read or write the real folder.
    if cfg!(test) {
        return std::env::temp_dir().join("afterward-test-data");
    }
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("Afterward")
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
