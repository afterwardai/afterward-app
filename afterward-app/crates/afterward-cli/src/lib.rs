//! `aw`: Afterward in the terminal. Every command reads through `afterward-core`'s `dispatch`, so the numbers match the app.
//! Nothing here changes your disk. `aw clean` only shows what the app's cleanup would do.
use chrono::{DateTime, Utc};
use serde_json::Value;

pub mod args;
mod commands;
pub mod fmt;

/// Where the data comes from. The real one is the core; tests use a fixed one.
pub trait Source {
    fn call(&self, module: &str, method: &str, args: Value) -> Result<Value, String>;
}

pub struct Core;
impl Source for Core {
    fn call(&self, module: &str, method: &str, args: Value) -> Result<Value, String> {
        afterward_core::dispatch(module, method, args)
    }
}

/// What went wrong: `Usage` is about how the command was typed (exit 2), `Run` is about reading the data (exit 1).
#[derive(Debug, PartialEq)]
pub enum Fail {
    Usage(String),
    Run(String),
}

impl Fail {
    pub fn code(&self) -> i32 {
        match self {
            Fail::Usage(_) => 2,
            Fail::Run(_) => 1,
        }
    }
    pub fn message(&self) -> &str {
        match self {
            Fail::Usage(m) | Fail::Run(m) => m,
        }
    }
}

pub const HELP: &str = "\
aw: Afterward in your terminal. Read-only: it never changes your disk.

Usage: aw <command> [options]

Commands:
  status                 Running agents and today's spend. --scan adds what is safe to clear
  sessions               List and search agent sessions
  trace <id>             One session: cost, time, what failed
  cost                   Spend by day, agent, project or model
  clean                  Show what Cleanup would move to the Trash (dry run)

Every command takes --json for output a script can read.

Options per command:
  sessions  --agent claude|codex|pi|opencode  --since 7d|24h|2w  --search TEXT  --limit N
  trace     --steps (every step, not only failures)  --all (every failure)
  cost      --since 30d  --by day|agent|project|model  --agent claude
  status    --scan (also read the disk: about a minute)
  clean     (no options: clearing happens in the app, after you review the list)

  -h, --help       Show this help
  -V, --version    Show the version
";

/// Run one command line (without the program name). Returns the text to print.
pub fn run(argv: &[String], src: &dyn Source, now: DateTime<Utc>) -> Result<String, Fail> {
    let Some(cmd) = argv.first().map(String::as_str) else { return Ok(HELP.to_string()) };
    let rest = &argv[1..];
    match cmd {
        "-h" | "--help" | "help" => Ok(HELP.to_string()),
        "-V" | "--version" | "version" => Ok(format!("aw {}\n", env!("CARGO_PKG_VERSION"))),
        "status" => commands::status(rest, src, now),
        "sessions" => commands::sessions(rest, src, now),
        "trace" => commands::trace(rest, src, now),
        "cost" => commands::cost(rest, src),
        "clean" => commands::clean(rest, src),
        other => Err(Fail::Usage(format!("unknown command \"{other}\". Run aw --help"))),
    }
}
