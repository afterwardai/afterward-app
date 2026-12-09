//! Memory over time for running agents (stretch goal). While the Live page is open it records each agent's
//! resident memory to the app data folder, so a prompt can later show the most memory its agent held.
//! Only samples taken while the app was running exist; nothing is guessed for the time in between.
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Sample {
    pub t: i64,
    pub pid: u32,
    pub file: String,
    pub rss: u64,
}

const KEEP_SECS: i64 = 48 * 3600;
const MAX_BYTES: u64 = 4 << 20;
static LAST_WRITE: Mutex<Option<Instant>> = Mutex::new(None);

pub fn log_path() -> PathBuf {
    crate::base::paths::data_dir().join("agent-memory.jsonl")
}

/// Append samples, at most once every 8 seconds, and trim old ones when the file grows.
pub fn record(path: &Path, samples: &[Sample], force: bool) -> Result<bool, String> {
    if samples.is_empty() {
        return Ok(false);
    }
    {
        let mut last = LAST_WRITE.lock().unwrap();
        if !force {
            if let Some(t) = *last {
                if t.elapsed().as_secs() < 8 {
                    return Ok(false);
                }
            }
        }
        *last = Some(Instant::now());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(|e| e.to_string())?;
    for s in samples {
        writeln!(f, "{}", serde_json::to_string(s).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    if std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) > MAX_BYTES {
        trim(path, samples.iter().map(|s| s.t).max().unwrap_or(0))?;
    }
    Ok(true)
}

fn trim(path: &Path, now: i64) -> Result<(), String> {
    let keep: Vec<Sample> = read(path).into_iter().filter(|s| now - s.t <= KEEP_SECS).collect();
    let tmp = path.with_extension("jsonl.tmp");
    let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    for s in &keep {
        writeln!(f, "{}", serde_json::to_string(s).unwrap_or_default()).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn read(path: &Path) -> Vec<Sample> {
    let Ok(f) = std::fs::File::open(path) else { return vec![] };
    std::io::BufReader::new(f).lines().map_while(Result::ok).filter_map(|l| serde_json::from_str(&l).ok()).collect()
}

/// Largest memory seen for `file` between two instants (epoch seconds).
pub fn peak_between(samples: &[Sample], file: &str, from: i64, to: i64) -> Option<u64> {
    samples.iter().filter(|s| s.file == file && s.t >= from && s.t <= to).map(|s| s.rss).max()
}

/// The newest `n` readings for one session file, oldest first.
pub fn recent(samples: &[Sample], file: &str, n: usize) -> Vec<(i64, u64)> {
    let mut v: Vec<(i64, u64)> = samples.iter().filter(|s| s.file == file).map(|s| (s.t, s.rss)).collect();
    v.sort();
    let k = v.len().saturating_sub(n);
    v.split_off(k)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn records_reads_and_finds_peaks() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("m.jsonl");
        let s = |t, rss| Sample { t, pid: 1, file: "/a.jsonl".into(), rss };
        assert!(record(&p, &[s(100, 10), s(110, 30), s(120, 20)], true).unwrap());
        let all = read(&p);
        assert_eq!(all.len(), 3);
        assert_eq!(peak_between(&all, "/a.jsonl", 105, 125), Some(30));
        assert_eq!(peak_between(&all, "/a.jsonl", 200, 300), None);
        assert_eq!(peak_between(&all, "/b.jsonl", 0, 300), None);
        assert_eq!(recent(&all, "/a.jsonl", 2), vec![(110, 30), (120, 20)]);
    }
    #[test]
    fn trims_old_samples() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("m.jsonl");
        let mk = |t| Sample { t, pid: 1, file: "f".into(), rss: 1 };
        record(&p, &[mk(0), mk(10)], true).unwrap();
        trim(&p, KEEP_SECS + 5).unwrap();
        let left = read(&p);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].t, 10);
    }
    #[test]
    fn unreadable_log_is_empty() {
        assert!(read(Path::new("/no/such")).is_empty())
    }
}
