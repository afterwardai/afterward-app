//! Reads this Mac's real agent logs through the traces module and prints what the Traces pages would show.
//! Usage: cargo run -p afterward-core --example traces -- [history|detail|prompts|logs|live]
use serde_json::{json, Value};
use std::time::Instant;

fn call(m: &str, a: Value) -> Value {
    let t = Instant::now();
    let r = afterward_core::traces::call(m, &a);
    eprintln!("-- traces.{m}: {} ms", t.elapsed().as_millis());
    match r {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            Value::Null
        }
    }
}

fn main() {
    std::env::set_var("AFTERWARD_DATA", std::env::temp_dir().join("afterward-traces-example"));
    let what = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    let all = what == "all";
    if all || what == "history" {
        let v = call("history", json!({ "limit": 5, "period": 7 }));
        println!("sessions total={} shown={} bytes={}", v["total"], v["shown"], v["bytes"]);
        println!("stats(7d) = {}", serde_json::to_string(&v["stats"]).unwrap().chars().take(400).collect::<String>());
        for r in v["rows"].as_array().into_iter().flatten() {
            println!(
                "  {} | {} | {} | ${:.2} | {} tok | prompts={} tools={} err={}",
                r["agent"],
                r["project"],
                r["title"].as_str().unwrap_or("").chars().take(60).collect::<String>(),
                r["cost"].as_f64().unwrap_or(0.0),
                r["tokens"],
                r["trace"]["prompts"],
                r["trace"]["tool_calls"],
                r["trace"]["tool_errors"]
            );
        }
        let again = call("history", json!({ "limit": 1, "query": "retry" }));
        println!("search 'retry' (title + raw logs): shown={}", again["shown"]);
        if let Some(f) = v["rows"][0]["id"].as_str() {
            let d = call("detail", json!({ "file": f }));
            println!(
                "detail: readable={} turns={} tool_calls={} failed={} cost=${:.2}",
                d["readable"],
                d["detail"]["turns"].as_array().map_or(0, |t| t.len()),
                d["detail"]["tool_calls"],
                d["detail"]["failed"],
                d["detail"]["cost"].as_f64().unwrap_or(0.0)
            );
            if let Some(t) = d["detail"]["turns"].get(0) {
                println!(
                    "  turn 1: prompt={:?} spans={} out_tok={} in_tok={} cost=${:.3}",
                    t["prompt"].as_str().unwrap_or("").chars().take(60).collect::<String>(),
                    t["spans"].as_array().map_or(0, |s| s.len()),
                    t["out_tokens"],
                    t["in_tokens"],
                    t["cost"].as_f64().unwrap_or(0.0)
                );
            }
        }
    }
    if all || what == "prompts" {
        let v = call("prompts", json!({ "sort": "longest", "limit": 3 }));
        println!("prompts total={} pattern={}", v["total"], v["pattern"]);
        for r in v["rows"].as_array().into_iter().flatten() {
            println!(
                "  {:?} worked {:.0}s replies={} cost=${:.2}",
                r["text"].as_str().unwrap_or("").chars().take(60).collect::<String>(),
                r["seconds"].as_f64().unwrap_or(0.0),
                r["turns"],
                r["cost"].as_f64().unwrap_or(0.0)
            );
        }
    }
    if all || what == "logs" {
        let v = call("logs", json!({ "days": 7 }));
        println!("logs total={} errors={} problems={}", v["total"], v["errors"], v["found"]);
        for l in v["lines"].as_array().into_iter().flatten() {
            println!("  {} {} {}", l["level"], l["project"], l["message"].as_str().unwrap_or("").chars().take(90).collect::<String>());
        }
    }
    if all || what == "live" {
        let v = call("live", json!({ "record": true }));
        println!(
            "live: agents={} mcp={} working={} needs_input={} mem {}/{}",
            v["agents"].as_array().map_or(0, |a| a.len()),
            v["mcp"].as_array().map_or(0, |a| a.len()),
            v["working"],
            v["needs_input"],
            v["machine"]["memory_used"],
            v["machine"]["memory_total"]
        );
        for a in v["agents"].as_array().into_iter().flatten() {
            println!(
                "  pid {} {} {:?} cpu {:.1} rss {} MB cwd {} title {:?} git {}",
                a["pid"],
                a["kind"],
                a["state"],
                a["cpu"].as_f64().unwrap_or(0.0),
                a["rss"].as_u64().unwrap_or(0) >> 20,
                a["cwd"],
                a["title"],
                a["git"]["summary"]
            );
        }
        for g in v["groups"].as_array().into_iter().take(3).flatten() {
            println!("  group {} x{} {} MB", g["name"], g["processes"], g["rss"].as_u64().unwrap_or(0) >> 20);
        }
    }
}
