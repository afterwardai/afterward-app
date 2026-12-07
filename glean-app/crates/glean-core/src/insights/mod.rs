//! Insights: cost, speed, reliability, context, advice and what agents cost this Mac.
//! Port of Insights/*.swift, Core/Metrics.swift and the trace aggregation in Traces/TraceIndex.swift.
//!
//! `usage` reads every agent's logs and is reusable by other modules; `trace` digs into Claude Code sessions.
use serde_json::Value;

pub mod advice;
pub mod config;
pub mod csv;
pub mod machine;
pub mod pricing;
pub mod trace;
pub mod usage;
mod views;

pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    match method {
        "findings" => views::findings(args),
        "dismiss" => views::dismiss(args),
        "restore" => views::restore(args),
        "cost" => views::cost(args),
        "cost_csv" => views::cost_csv(args),
        "speed" => views::speed(args),
        "reliability" => views::reliability(args),
        "context" => views::context(args),
        "advisor" => views::advisor(args),
        "machine" => crate::json(machine::sample()),
        "machine_energy" => crate::json(machine::energy()),
        "machine_quit" => views::machine_quit(args),
        "agents" => views::agents(args),
        _ => Err(format!("insights.{method} is not implemented")),
    }
}
