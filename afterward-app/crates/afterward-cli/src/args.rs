//! A small argument reader: `aw <command> [words] [--flag value] [--switch]`. No dependencies, and it says what it did not understand.
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default, PartialEq)]
pub struct Parsed {
    pub words: Vec<String>,
    values: HashMap<String, String>,
    switches: HashSet<String>,
}

impl Parsed {
    pub fn value(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }
    pub fn on(&self, name: &str) -> bool {
        self.switches.contains(name)
    }
}

/// `takes` are flags that read a value (`--agent claude`, `--agent=claude`); `switches` stand alone (`--json`).
pub fn parse(args: &[String], takes: &[&str], switches: &[&str]) -> Result<Parsed, String> {
    let mut out = Parsed::default();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        i += 1;
        let Some(flag) = a.strip_prefix("--") else {
            out.words.push(a.clone());
            continue;
        };
        let (name, inline) = match flag.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (flag, None),
        };
        if switches.contains(&name) {
            if inline.is_some() {
                return Err(format!("--{name} does not take a value"));
            }
            out.switches.insert(name.to_string());
        } else if takes.contains(&name) {
            let v = match inline {
                Some(v) => v,
                None => {
                    let v = args.get(i).filter(|n| !n.starts_with("--")).ok_or_else(|| format!("--{name} needs a value"))?;
                    i += 1;
                    v.clone()
                }
            };
            out.values.insert(name.to_string(), v);
        } else {
            return Err(format!("unknown option --{name}"));
        }
    }
    Ok(out)
}

/// "24h", "7d", "2w", "30" (days). Returns whole days, at least 1, because the app's windows are in days.
pub fn days(text: &str) -> Result<u32, String> {
    let t = text.trim();
    let bad = || format!("cannot read \"{text}\" as a time span. Try 24h, 7d or 2w");
    let (num, unit) = match t.char_indices().find(|(_, c)| !c.is_ascii_digit()) {
        Some((i, _)) => t.split_at(i),
        None => (t, "d"),
    };
    let n: u32 = num.parse().map_err(|_| bad())?;
    let d = match unit {
        "h" => n.div_ceil(24),
        "d" => n,
        "w" => n.checked_mul(7).ok_or_else(bad)?,
        _ => return Err(bad()),
    };
    if d == 0 || d > 3650 {
        return Err(bad());
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_words_values_and_switches() {
        let p = parse(&v(&["abc", "--agent", "claude", "--json", "--limit=5"]), &["agent", "limit"], &["json"]).unwrap();
        assert_eq!(p.words, ["abc"]);
        assert_eq!(p.value("agent"), Some("claude"));
        assert_eq!(p.value("limit"), Some("5"));
        assert!(p.on("json"));
        assert!(!p.on("steps"));
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        assert!(parse(&v(&["--nope"]), &[], &[]).unwrap_err().contains("unknown option --nope"));
        assert!(parse(&v(&["--agent"]), &["agent"], &[]).unwrap_err().contains("needs a value"));
        assert!(parse(&v(&["--agent", "--json"]), &["agent"], &["json"]).unwrap_err().contains("needs a value"));
        assert!(parse(&v(&["--json=1"]), &[], &["json"]).unwrap_err().contains("does not take a value"));
    }

    #[test]
    fn spans_become_days() {
        assert_eq!(days("24h").unwrap(), 1);
        assert_eq!(days("25h").unwrap(), 2);
        assert_eq!(days("7d").unwrap(), 7);
        assert_eq!(days("2w").unwrap(), 14);
        assert_eq!(days("30").unwrap(), 30);
        for bad in ["", "d", "0d", "-1d", "7x", "99999d"] {
            assert!(days(bad).is_err(), "{bad}");
        }
    }
}
