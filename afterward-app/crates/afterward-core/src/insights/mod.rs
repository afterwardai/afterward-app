//! Insights: cost, speed, reliability, context, advice and what agents cost this Mac.
//! Port of Insights/*.swift, Core/Metrics.swift and the trace aggregation in Traces/TraceIndex.swift.
//!
//! `usage` reads every agent's logs and is reusable by other modules; `trace` digs into Claude Code sessions.
use serde_json::Value;

pub mod advice;
pub mod config;
pub mod csv;
pub mod footprint;
pub mod harness;
pub mod machine;
pub mod trace;
pub mod trim;
pub mod usage;
mod views;
pub use views::model_name;

/// Estimated cost across every agent at list prices, for the last seven days.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Spend {
    pub today: f64,
    pub yesterday: f64,
    /// The last seven days, today included.
    pub week: f64,
    /// Today, by agent id.
    pub by_agent: std::collections::BTreeMap<String, f64>,
    /// Oldest first, today last.
    pub days: Vec<DaySpend>,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct DaySpend {
    pub date: String,
    pub cost: f64,
}

pub fn spend_week() -> Spend {
    // Only files touched lately are read; one spare day covers a session that crossed midnight.
    let data = usage::load(&usage::LoadOpts { days: 8, ..Default::default() });
    let v = views::summarize_cost(&data, 7, None, usage::today());
    let n = |k: &str| v[k].as_f64().unwrap_or(0.0);
    let days = v["daily"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| DaySpend { date: d["date"].as_str().unwrap_or("").into(), cost: d["cost"].as_f64().unwrap_or(0.0) })
        .collect();
    let by_agent = v["daily"]
        .as_array()
        .and_then(|d| d.last())
        .and_then(|d| d["by_agent"].as_object())
        .map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect())
        .unwrap_or_default();
    Spend { today: n("today"), yesterday: n("yesterday"), week: n("total"), by_agent, days }
}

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
