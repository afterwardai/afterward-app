//! Cleanup's JSON files. An unreadable file is kept aside rather than replaced with defaults.
use super::{paths::cleanup_dir, store};
use serde::{de::DeserializeOwned, Serialize};

pub fn load<T: DeserializeOwned>(name: &str) -> Option<T> {
    let bytes = std::fs::read(cleanup_dir().join(name)).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(e) => {
            // Keep the unreadable file instead of letting the next save replace it with defaults.
            let _ = std::fs::write(cleanup_dir().join(format!("{name}.corrupt")), &bytes);
            eprintln!("Afterward: {name} could not be read ({e}). Kept a copy as {name}.corrupt.");
            None
        }
    }
}

pub fn save<T: Serialize>(name: &str, v: &T) {
    if let Ok(bytes) = serde_json::to_vec_pretty(v) {
        let _ = store::write_atomic(&cleanup_dir().join(name), &bytes);
    }
}
