//! Plain-text formatting shared by the commands. Everything here is pure, so it is easy to test.
use chrono::{DateTime, Utc};
use serde_json::Value;

pub fn money(v: f64) -> String {
    if v.abs() >= 100.0 {
        format!("${v:.0}")
    } else {
        format!("${v:.2}")
    }
}

pub fn bytes(n: f64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (n.max(0.0), 0);
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 || v >= 100.0 {
        format!("{v:.0} {}", U[i])
    } else {
        format!("{v:.1} {}", U[i])
    }
}

pub fn count(n: f64) -> String {
    let n = n.max(0.0);
    if n >= 1e9 {
        format!("{:.1}B", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 1e4 {
        format!("{:.0}K", n / 1e3)
    } else if n >= 1e3 {
        format!("{:.1}K", n / 1e3)
    } else {
        format!("{n:.0}")
    }
}

pub fn duration(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{} min", s / 60),
        _ => {
            let (h, m) = (s / 3600, (s % 3600) / 60);
            if m == 0 {
                format!("{h} h")
            } else {
                format!("{h} h {m} min")
            }
        }
    }
}

/// "4 min ago", "3 h ago", "2 d ago". `now` is passed in so tests do not depend on the clock.
pub fn ago(iso: &str, now: DateTime<Utc>) -> String {
    let Ok(t) = DateTime::parse_from_rfc3339(iso) else { return "-".into() };
    let s = (now - t.with_timezone(&Utc)).num_seconds();
    match s {
        i64::MIN..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        _ => format!("{} d ago", s / 86_400),
    }
}

/// Cut to `max` characters on one line, with an ellipsis when something was left out.
pub fn clip(text: &str, max: usize) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        one
    } else {
        let mut s: String = one.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

/// Left-aligned columns; the cells in `right` are right-aligned (numbers). The last column is never padded.
pub fn table(head: &[&str], rows: &[Vec<String>], right: &[usize]) -> String {
    let n = head.len();
    let mut w: Vec<usize> = head.iter().map(|h| h.chars().count()).collect();
    for r in rows {
        for (i, c) in r.iter().enumerate().take(n) {
            w[i] = w[i].max(c.chars().count());
        }
    }
    let line = |cells: Vec<&str>| {
        let mut out = String::new();
        for (i, c) in cells.iter().enumerate() {
            let pad = w[i].saturating_sub(c.chars().count());
            if i > 0 {
                out.push_str("  ");
            }
            if right.contains(&i) {
                out.push_str(&" ".repeat(pad));
                out.push_str(c);
            } else {
                out.push_str(c);
                if i + 1 < n {
                    out.push_str(&" ".repeat(pad));
                }
            }
        }
        out.trim_end().to_string() + "\n"
    };
    let mut out = line(head.to_vec());
    for r in rows {
        out.push_str(&line(r.iter().map(String::as_str).collect()));
    }
    out
}

pub fn f(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}
pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}
pub fn arr<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_bytes_counts_and_durations() {
        assert_eq!(money(1.6), "$1.60");
        assert_eq!(money(443.14), "$443");
        assert_eq!(bytes(0.0), "0 B");
        assert_eq!(bytes(103e9), "103 GB");
        assert_eq!(bytes(1.5e6), "1.5 MB");
        assert_eq!(count(37_600_000.0), "37.6M");
        assert_eq!(count(2_140.0), "2.1K");
        assert_eq!(count(12.0), "12");
        assert_eq!(duration(45.0), "45s");
        assert_eq!(duration(1080.0), "18 min");
        assert_eq!(duration(12_600.0), "3 h 30 min");
        assert_eq!(duration(7200.0), "2 h");
    }

    #[test]
    fn relative_times() {
        let now = DateTime::parse_from_rfc3339("2026-12-11T12:00:00Z").unwrap().with_timezone(&Utc);
        assert_eq!(ago("2026-12-11T11:56:00Z", now), "4 min ago");
        assert_eq!(ago("2026-12-11T09:00:00Z", now), "3 h ago");
        assert_eq!(ago("2026-12-08T12:00:00Z", now), "3 d ago");
        assert_eq!(ago("2026-12-11T12:00:00Z", now), "just now");
        assert_eq!(ago("not a time", now), "-");
    }

    #[test]
    fn clips_on_one_line() {
        assert_eq!(clip("a  b\nc", 10), "a b c");
        assert_eq!(clip("abcdefghij", 5), "abcd…");
    }

    #[test]
    fn tables_align_and_do_not_pad_the_last_column() {
        let t = table(
            &["ID", "COST", "TITLE"],
            &[vec!["a1".into(), "$1.60".into(), "Fix it".into()], vec!["b22".into(), "$0.05".into(), "x".into()]],
            &[1],
        );
        assert_eq!(t, "ID    COST  TITLE\na1   $1.60  Fix it\nb22  $0.05  x\n");
    }
}
