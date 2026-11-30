import Foundation

/// Public-list prices for a model, in $ per million tokens. Set by matching the model's family (Opus, Sonnet, GPT-5, Gemini Pro, …)
/// against the lowercased model name after any provider prefix is stripped. The point is to stay neutral across providers:
/// OpenRouter, Architect Inference, Anthropic direct, OpenAI direct and BYOK keys all route the same families and should
/// yield the same estimate here. A provider that reports its own cost per message overrides this entirely via `costOverride`.
///
/// The spend figures the app shows are estimates. When the agent did not report a price we fall through to Sonnet-class,
/// which is the most common thing this tool is routed to, and mark the row as `estimated` so the UI can note it.
struct ModelPrice: Equatable {
    /// Display name for the family, e.g. "Sonnet", "GPT-5", "Gemini Pro".
    let family: String
    /// $/MTok for uncached input tokens.
    let input: Double
    /// $/MTok for output tokens.
    let output: Double
    /// Cache-read multiplier applied to `input`. Anthropic bills a cache read at 0.1×; most others don't surface a cache tier.
    let cacheReadMult: Double
    /// Cache-write multiplier applied to `input`. Anthropic bills a cache write at 1.25×.
    let cacheWriteMult: Double
    /// True when we fell back to a default family because the model string did not match anything known.
    let estimated: Bool
}

/// Map a raw model string (from any provider) to a `ModelPrice`. The lookup is pure and side-effect free.
enum ModelPricing {
    /// Strip provider prefixes like `architect/`, `openrouter/anthropic/`, `byok-anthropic/`, `provider:model`, `vendor.model`.
    /// What remains is just the model family slug, e.g. `claude-opus-5-5` from `byok-anthropic/claude-opus-5-5`.
    static func normalize(_ model: String) -> String {
        var s = model.lowercased()
        // Everything before the final slash is a routing/provider prefix; the model name is the last segment.
        if let r = s.lastIndex(of: "/") { s = String(s[s.index(after: r)...]) }
        // Some providers use `provider:model` (eg LiteLLM) or `vendor.model`.
        if let r = s.lastIndex(of: ":") { s = String(s[s.index(after: r)...]) }
        return s.trimmingCharacters(in: .whitespaces)
    }

    /// Look up a price. Never returns nil: an unknown model gets the Sonnet-class fallback with `estimated = true`.
    static func price(for model: String) -> ModelPrice {
        let m = normalize(model)

        // Anthropic — Claude family. These are the only models with a meaningful cache-write price on the public list.
        if m.contains("opus") { return .init(family: "Opus", input: 15, output: 75, cacheReadMult: 0.1, cacheWriteMult: 1.25, estimated: false) }
        if m.contains("haiku") { return .init(family: "Haiku", input: 0.8, output: 4, cacheReadMult: 0.1, cacheWriteMult: 1.25, estimated: false) }
        if m.contains("sonnet") { return .init(family: "Sonnet", input: 3, output: 15, cacheReadMult: 0.1, cacheWriteMult: 1.25, estimated: false) }

        // OpenAI — GPT and o-series. Includes codex-* model ids that OpenAI's coding CLIs use.
        if m.contains("gpt-5") || m.contains("gpt5") { return .init(family: "GPT-5", input: 1.25, output: 10, cacheReadMult: 0.1, cacheWriteMult: 0, estimated: false) }
        if m.contains("o4-mini") || m.contains("o3-mini") || m.contains("o1-mini") { return .init(family: "o-mini", input: 1.1, output: 4.4, cacheReadMult: 0.25, cacheWriteMult: 0, estimated: false) }
        if m.contains("o4") || m.contains("o3") || m.contains("o1") { return .init(family: "o-series", input: 15, output: 60, cacheReadMult: 0.25, cacheWriteMult: 0, estimated: false) }
        if m.contains("gpt-4o-mini") || m.contains("4o-mini") { return .init(family: "GPT-4o mini", input: 0.15, output: 0.6, cacheReadMult: 0.5, cacheWriteMult: 0, estimated: false) }
        if m.contains("gpt-4o") || m.contains("4o") { return .init(family: "GPT-4o", input: 2.5, output: 10, cacheReadMult: 0.5, cacheWriteMult: 0, estimated: false) }
        if m.contains("gpt-4") || m.contains("codex") { return .init(family: "GPT-4", input: 10, output: 30, cacheReadMult: 0.5, cacheWriteMult: 0, estimated: false) }

        // Google Gemini.
        if m.contains("gemini-2.5-pro") || m.contains("gemini-2-5-pro") || (m.contains("gemini") && m.contains("pro")) {
            return .init(family: "Gemini Pro", input: 1.25, output: 10, cacheReadMult: 0.25, cacheWriteMult: 0, estimated: false)
        }
        if m.contains("gemini") && m.contains("flash") { return .init(family: "Gemini Flash", input: 0.3, output: 2.5, cacheReadMult: 0.25, cacheWriteMult: 0, estimated: false) }
        if m.contains("gemini") { return .init(family: "Gemini", input: 1.25, output: 10, cacheReadMult: 0.25, cacheWriteMult: 0, estimated: false) }

        // Open-weights and challenger providers. List prices quoted here track the biggest host at the time of writing;
        // they're estimates by nature because the same family is sold at different prices on different providers.
        if m.contains("deepseek") { return .init(family: "DeepSeek", input: 0.27, output: 1.1, cacheReadMult: 0.37, cacheWriteMult: 0, estimated: true) }
        if m.contains("grok") { return .init(family: "Grok", input: 3, output: 15, cacheReadMult: 0.25, cacheWriteMult: 0, estimated: false) }
        if m.contains("qwen") { return .init(family: "Qwen", input: 0.4, output: 1.2, cacheReadMult: 0.25, cacheWriteMult: 0, estimated: true) }
        if m.contains("llama") { return .init(family: "Llama", input: 0.9, output: 0.9, cacheReadMult: 1, cacheWriteMult: 0, estimated: true) }
        if m.contains("mistral") || m.contains("mixtral") { return .init(family: "Mistral", input: 2, output: 6, cacheReadMult: 0.25, cacheWriteMult: 0, estimated: true) }
        if m.contains("kimi") { return .init(family: "Kimi", input: 0.6, output: 2.5, cacheReadMult: 0.25, cacheWriteMult: 0, estimated: true) }

        // Anything we don't recognise — Sonnet-class fallback, clearly flagged.
        return .init(family: "Unknown", input: 3, output: 15, cacheReadMult: 0.1, cacheWriteMult: 0, estimated: true)
    }
}
