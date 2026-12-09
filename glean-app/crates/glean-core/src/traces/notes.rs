//! Your own judgement on a trace, kept on this Mac: a star, a good or bad verdict, tags and a note.
//! Port of Traces/TraceNotes.swift. Saved as one JSON file in the app data folder.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Note {
    #[serde(default)]
    pub starred: bool,
    /// 1 good, -1 bad, 0 not judged.
    #[serde(default)]
    pub verdict: i32,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub text: String,
}

impl Note {
    pub fn is_empty(&self) -> bool {
        !self.starred && self.verdict == 0 && self.tags.is_empty() && self.text.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct NoteStore {
    path: PathBuf,
    pub notes: BTreeMap<String, Note>,
}

impl NoteStore {
    pub fn open(path: &Path) -> NoteStore {
        let notes = std::fs::read(path).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        NoteStore { path: path.to_path_buf(), notes }
    }
    pub fn get(&self, id: &str) -> Note {
        self.notes.get(id).cloned().unwrap_or_default()
    }
    /// Apply a change. An empty note is removed, so the file never fills with blanks.
    pub fn update(&mut self, id: &str, change: impl FnOnce(&mut Note)) -> Result<Note, String> {
        let mut n = self.get(id);
        change(&mut n);
        n.verdict = n.verdict.clamp(-1, 1);
        n.tags.retain(|t| !t.trim().is_empty());
        let mut seen = std::collections::HashSet::new();
        n.tags.retain(|t| seen.insert(t.clone()));
        if n.is_empty() {
            self.notes.remove(id);
        } else {
            self.notes.insert(id.to_string(), n.clone());
        }
        self.save()?;
        Ok(n)
    }
    fn save(&self) -> Result<(), String> {
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.notes).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
    pub fn all_tags(&self) -> Vec<String> {
        let mut t: Vec<String> =
            self.notes.values().flat_map(|n| n.tags.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        t.sort();
        t
    }
}

fn global() -> &'static Mutex<NoteStore> {
    static G: OnceLock<Mutex<NoteStore>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(NoteStore::open(&super::index::data_dir().join("trace-notes.json"))))
}

pub fn with<R>(f: impl FnOnce(&mut NoteStore) -> R) -> R {
    f(&mut global().lock().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes_persist_and_empty_ones_vanish() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("n.json");
        let mut s = NoteStore::open(&p);
        s.update("a", |n| {
            n.starred = true;
            n.tags = vec!["slow".into(), "slow".into(), " ".into()];
            n.verdict = 5
        })
        .unwrap();
        let again = NoteStore::open(&p);
        assert_eq!(again.get("a"), Note { starred: true, verdict: 1, tags: vec!["slow".into()], text: String::new() });
        assert_eq!(again.all_tags(), vec!["slow"]);
        let mut s2 = again.clone();
        s2.update("a", |n| *n = Note::default()).unwrap();
        assert!(NoteStore::open(&p).notes.is_empty());
    }
    #[test]
    fn corrupt_file_starts_empty() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("n.json");
        std::fs::write(&p, "{ nope").unwrap();
        assert!(NoteStore::open(&p).notes.is_empty());
    }
}
