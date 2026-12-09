//! Read-only run of every Insights method against this machine. `cargo run -p afterward-core --release --example insights [method...]`
use serde_json::json;
use std::time::Instant;

fn main() {
    let which: Vec<String> = std::env::args().skip(1).collect();
    let calls = [
        ("agents", json!({})),
        ("cost", json!({"days": 30})),
        ("cost_csv", json!({"days": 30})),
        ("speed", json!({"days": 7})),
        ("reliability", json!({"days": 7})),
        ("context", json!({"days": 7})),
        ("findings", json!({})),
        ("advisor", json!({})),
        ("machine", json!({})),
        ("machine_energy", json!({})),
    ];
    for (m, args) in calls {
        if !which.is_empty() && !which.iter().any(|w| w == m) {
            continue;
        }
        let t = Instant::now();
        match afterward_core::dispatch("insights", m, args) {
            Ok(v) => {
                let mut s = serde_json::to_string_pretty(&v).unwrap();
                if m == "cost_csv" {
                    s = format!("{}\n{}", v["filename"], v["csv"].as_str().unwrap_or("").lines().take(6).collect::<Vec<_>>().join("\n"));
                }
                let cap = if which.is_empty() { 1800 } else { 400_000 };
                if s.len() > cap {
                    s.truncate(cap);
                    s.push_str("\n...");
                }
                println!("== {m} ({:.2}s)\n{s}\n", t.elapsed().as_secs_f64());
            }
            Err(e) => println!("== {m} ERROR {e}\n"),
        }
    }
}
