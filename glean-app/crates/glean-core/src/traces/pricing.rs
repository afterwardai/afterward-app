//! Public list prices for a model, $ per million tokens. Port of Insights/ModelPricing.swift (kept private to this module).

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelPrice {
    pub family: &'static str,
    pub input: f64,
    pub output: f64,
    pub cache_read_mult: f64,
    pub cache_write_mult: f64,
    pub estimated: bool,
}

const fn p(family: &'static str, input: f64, output: f64, cr: f64, cw: f64, estimated: bool) -> ModelPrice {
    ModelPrice { family, input, output, cache_read_mult: cr, cache_write_mult: cw, estimated }
}

/// Strip routing prefixes (`openrouter/anthropic/`, `provider:model`) and lowercase.
pub fn normalize(model: &str) -> String {
    let mut s = model.to_lowercase();
    if let Some(i) = s.rfind('/') {
        s = s[i + 1..].to_string()
    }
    if let Some(i) = s.rfind(':') {
        s = s[i + 1..].to_string()
    }
    s.trim().to_string()
}

pub fn price_for(model: &str) -> ModelPrice {
    let m = normalize(model);
    let has = |x: &str| m.contains(x);
    if has("opus") {
        return p("Opus", 15.0, 75.0, 0.1, 1.25, false);
    }
    if has("haiku") {
        return p("Haiku", 0.8, 4.0, 0.1, 1.25, false);
    }
    if has("sonnet") {
        return p("Sonnet", 3.0, 15.0, 0.1, 1.25, false);
    }
    if has("gpt-5") || has("gpt5") {
        return p("GPT-5", 1.25, 10.0, 0.1, 0.0, false);
    }
    if has("o4-mini") || has("o3-mini") || has("o1-mini") {
        return p("o-mini", 1.1, 4.4, 0.25, 0.0, false);
    }
    if has("o4") || has("o3") || has("o1") {
        return p("o-series", 15.0, 60.0, 0.25, 0.0, false);
    }
    if has("gpt-4o-mini") || has("4o-mini") {
        return p("GPT-4o mini", 0.15, 0.6, 0.5, 0.0, false);
    }
    if has("gpt-4o") || has("4o") {
        return p("GPT-4o", 2.5, 10.0, 0.5, 0.0, false);
    }
    if has("gpt-4") || has("codex") {
        return p("GPT-4", 10.0, 30.0, 0.5, 0.0, false);
    }
    if has("gemini-2.5-pro") || has("gemini-2-5-pro") || (has("gemini") && has("pro")) {
        return p("Gemini Pro", 1.25, 10.0, 0.25, 0.0, false);
    }
    if has("gemini") && has("flash") {
        return p("Gemini Flash", 0.3, 2.5, 0.25, 0.0, false);
    }
    if has("gemini") {
        return p("Gemini", 1.25, 10.0, 0.25, 0.0, false);
    }
    if has("deepseek") {
        return p("DeepSeek", 0.27, 1.1, 0.37, 0.0, true);
    }
    if has("grok") {
        return p("Grok", 3.0, 15.0, 0.25, 0.0, false);
    }
    if has("qwen") {
        return p("Qwen", 0.4, 1.2, 0.25, 0.0, true);
    }
    if has("llama") {
        return p("Llama", 0.9, 0.9, 1.0, 0.0, true);
    }
    if has("mistral") || has("mixtral") {
        return p("Mistral", 2.0, 6.0, 0.25, 0.0, true);
    }
    if has("kimi") {
        return p("Kimi", 0.6, 2.5, 0.25, 0.0, true);
    }
    p("Unknown", 3.0, 15.0, 0.1, 0.0, true)
}

/// Estimated cost of one message at list prices. `input` is uncached input tokens.
pub fn cost(model: &str, input: u64, output: u64, cache_read: u64, cache_write: u64) -> f64 {
    let p = price_for(model);
    (input as f64 * p.input
        + output as f64 * p.output
        + cache_read as f64 * p.input * p.cache_read_mult
        + cache_write as f64 * p.input * p.cache_write_mult)
        / 1e6
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn families_and_prefixes() {
        assert_eq!(price_for("claude-opus-4-1").family, "Opus");
        assert_eq!(price_for("byok-anthropic/claude-sonnet-5-5").family, "Sonnet");
        assert!(price_for("mystery").estimated);
    }
    #[test]
    fn cost_math() {
        // 1M uncached input + 1M output on Sonnet = $3 + $15
        assert!((cost("claude-sonnet-5", 1_000_000, 1_000_000, 0, 0) - 18.0).abs() < 1e-9);
        // cache read is 0.1x input
        assert!((cost("claude-sonnet-5", 0, 0, 1_000_000, 0) - 0.3).abs() < 1e-9);
    }
}
