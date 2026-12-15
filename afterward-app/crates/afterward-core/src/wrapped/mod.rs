//! Monthly Wrapped: one month of agent work and cleanup, from the logs the agents already write.
//!
//! Agents delete their own logs (Claude Code after about 30 days), so each month's totals are kept in
//! `<data>/wrapped/YYYY-MM.json`. Those files hold numbers and project names, never prompt text.
mod aggregate;
mod image;
mod store;

use crate::base::parallel::{cores, par_map};
use crate::insights::trace;
use crate::insights::usage::{self, LoadOpts};
use crate::traces::index;
use serde_json::Value;

pub use aggregate::{aggregate, Input, Month, SessionFacts};

/// A year and a bit, so the same month last year is still there if the logs are.
const DAYS: i64 = 400;

pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    match method {
        "months" => crate::json(months()),
        "save_image" => image::save(args),
        _ => Err(format!("wrapped.{method} is not implemented")),
    }
}

/// Every month with something to show, newest first.
pub fn months() -> Vec<Month> {
    let input = read_machine();
    let fresh = aggregate(&input);
    store::merge(fresh, input.today)
}

fn read_machine() -> Input {
    let (usage, facts) = std::thread::scope(|s| {
        let t = s.spawn(session_facts);
        (usage::load(&LoadOpts { days: DAYS, ..Default::default() }), t.join().unwrap_or_default())
    });
    Input { rows: usage.rows, sessions: facts, cleanups: crate::disk::log::records(), today: usage::today() }
}

fn session_facts() -> Vec<SessionFacts> {
    let home = crate::base::paths::home().to_string_lossy().into_owned();
    let sessions = index::load(&index::Roots::real(), DAYS as u64);
    par_map(&sessions, cores(), |s| {
        let mut f = SessionFacts::from(s);
        // Only Claude Code logs say how large each tool's output was, and the exact size of the first request.
        if s.agent() == "Claude" {
            let path = std::path::Path::new(&s.sum.file);
            let t = usage::cached("trace", path, usage::file_sig(path), || trace::parse_file(path, &home));
            f.result_chars = t.result_chars.clone();
            f.start_context = t.first_context;
        }
        f
    })
}
