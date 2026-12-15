//! The kept totals, one file per month, so a month survives its logs.
use super::aggregate::{mark, month_key, Cleanup, Month};
use crate::base::{paths::data_dir, store};
use chrono::NaiveDate;
use std::collections::BTreeMap;

fn dir() -> std::path::PathBuf {
    data_dir().join("wrapped")
}

fn saved() -> BTreeMap<String, Month> {
    let Ok(files) = std::fs::read_dir(dir()) else { return Default::default() };
    files
        .flatten()
        .filter_map(|f| serde_json::from_slice::<Month>(&std::fs::read(f.path()).ok()?).ok())
        .filter(|m| super::aggregate::month_bounds(&m.month).is_some())
        .map(|m| (m.month.clone(), m))
        .collect()
}

fn keep(m: &Month) {
    let mut m = m.clone();
    if let Some(r) = &mut m.longest_run {
        r.prompt.clear();
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&m) {
        if std::fs::create_dir_all(dir()).is_ok() {
            let _ = store::write_atomic(&dir().join(format!("{}.json", m.month)), &bytes);
        }
    }
}

/// Logs only ever lose history, so for each month the larger count of the two is the truer one.
/// Cleanup history is never pruned and is always taken from today's reading.
pub fn merge(fresh: Vec<Month>, today: NaiveDate) -> Vec<Month> {
    let mut all = saved();
    for m in all.values_mut() {
        m.cleanup = Cleanup::default();
    }
    for mut m in fresh {
        match all.get(&m.month) {
            Some(old) if old.tokens.total() > m.tokens.total() => {
                let mut old = old.clone();
                old.cleanup = m.cleanup;
                all.insert(old.month.clone(), old);
            }
            old => {
                // Coverage seen once stays true after the early logs are gone.
                if let Some(seen) = old.and_then(|o| o.logs_from.clone()) {
                    m.logs_from = Some(m.logs_from.map_or(seen.clone(), |now| now.min(seen)));
                }
                if m.tokens.total() > 0 {
                    keep(&m);
                }
                all.insert(m.month.clone(), m);
            }
        }
    }
    all.into_values()
        .rev()
        .filter(|m| m.month <= month_key(today) && (m.tokens.total() > 0 || m.cleanup.runs > 0))
        .map(|mut m| {
            mark(&mut m, today);
            m
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::aggregate::{Run, Tokens};
    use super::*;

    fn month(key: &str, tokens: u64, through: &str) -> Month {
        Month {
            month: key.into(),
            tokens: Tokens { input: tokens, ..Default::default() },
            logs_from: Some(format!("{key}-01")),
            counted_through: through.into(),
            longest_run: Some(Run { seconds: 60.0, prompt: "secret plan".into(), ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn a_month_outlives_its_logs_and_prompts_are_never_written() {
        let t = tempfile::tempdir().unwrap();
        let _own = crate::base::paths::own_data_dir(t.path().to_path_buf());
        let day = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();

        let first = merge(vec![month("2026-11", 500, "2026-11-30")], day("2026-11-30"));
        assert_eq!(first[0].longest_run.as_ref().unwrap().prompt, "secret plan");
        let file = std::fs::read_to_string(t.path().join("wrapped/2026-11.json")).unwrap();
        assert!(!file.contains("secret plan"));

        // Later, most of November's logs are gone: the kept count stands.
        let later = merge(vec![month("2026-11", 20, "2027-01-15")], day("2027-01-15"));
        assert_eq!(later[0].tokens.total(), 500);
        assert!(!later[0].partial && !later[0].in_progress);

        // All gone: still listed.
        assert_eq!(merge(vec![], day("2027-03-01"))[0].tokens.total(), 500);
    }

    #[test]
    fn a_month_counted_only_part_way_is_partial_once_over() {
        let t = tempfile::tempdir().unwrap();
        let _own = crate::base::paths::own_data_dir(t.path().to_path_buf());
        let day = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let now = merge(vec![month("2026-12", 10, "2026-12-03")], day("2026-12-03"));
        assert!(now[0].in_progress && !now[0].partial);
        assert!(merge(vec![], day("2027-02-01"))[0].partial);
    }
}
