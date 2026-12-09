import Foundation
import Testing
@testable import AfterwardKit

@Suite("Model pricing is provider-agnostic")
struct ModelPricingTests {
    // The family lookup has to ignore any provider prefix on the model string (OpenRouter, Architect Inference, BYOK,
    // LiteLLM-style `vendor:model`). If this regresses, every non-Anthropic provider in OpenCode will fall back to the
    // Sonnet-class estimate and spend cards will under- or over-count depending on what the user actually ran.

    @Test func stripsRoutingPrefixes() {
        #expect(ModelPricing.normalize("architect/claude-opus-5-5") == "claude-opus-5-5")
        #expect(ModelPricing.normalize("openrouter/anthropic/claude-sonnet-4") == "claude-sonnet-4")
        #expect(ModelPricing.normalize("byok-anthropic/claude-haiku-4") == "claude-haiku-4")
        #expect(ModelPricing.normalize("openai:gpt-4o-mini") == "gpt-4o-mini")
        #expect(ModelPricing.normalize("CLAUDE-SONNET") == "claude-sonnet")   // case fold
    }

    @Test func claudeFamiliesPricedByFamily() {
        // Different routes to the same model must yield the same price. Opus is the expensive one; getting it wrong
        // inflates spend by 5× and is the most common historical bug in this code path.
        let viaArchitect = ModelPricing.price(for: "architect/claude-opus-5-5")
        let viaOpenRouter = ModelPricing.price(for: "openrouter/anthropic/claude-opus-4")
        let viaDirect = ModelPricing.price(for: "claude-opus-4-20250514")
        #expect(viaArchitect == viaOpenRouter)
        #expect(viaArchitect == viaDirect)
        #expect(viaArchitect.family == "Opus")
        #expect(viaArchitect.input == 15)
        #expect(viaArchitect.output == 75)
        #expect(!viaArchitect.estimated)
    }

    @Test func openAIFamiliesPricedByFamily() {
        // GPT-5 and its coding-tuned alias must both resolve to GPT-5, not GPT-4 (older) or Unknown. The `codex`
        // keyword used to hijack this.
        let gpt5 = ModelPricing.price(for: "architect/gpt-5")
        let gpt5Codex = ModelPricing.price(for: "openai/gpt-5-codex")
        #expect(gpt5.family == "GPT-5")
        #expect(gpt5Codex.family == "GPT-5")
        #expect(gpt5 == gpt5Codex)

        let o4mini = ModelPricing.price(for: "openai/o4-mini")
        #expect(o4mini.family == "o-mini")
    }

    @Test func fallbackIsFlaggedAsEstimated() {
        // An unknown model gets a Sonnet-class estimate flagged `estimated = true`. Without the flag the UI cannot
        // tell the user the spend is a guess.
        let mystery = ModelPricing.price(for: "someprovider/future-model-zzz")
        #expect(mystery.estimated)
        #expect(mystery.input == 3)    // Sonnet fallback
        #expect(mystery.output == 15)
    }

    @Test func cacheReadUsesConfiguredMultiplier() {
        // A 90% cache-hit discount for Anthropic cache reads is the main reason users like cache-aware Claude runs.
        // UsageRow.costParts multiplies by `cacheReadMult * input`; if this changes to 1.0 silently, the "cache
        // savings" chart lies.
        let sonnet = ModelPricing.price(for: "claude-sonnet-4")
        #expect(sonnet.cacheReadMult == 0.1)
        #expect(sonnet.cacheWriteMult == 1.25)
    }

    @Test func rowCostSurvivesProviderPrefix() {
        // Full end-to-end: a UsageRow carrying a routed model must cost the same as one carrying the bare model.
        // This is the regression that would hide OpenCode spend from the dashboard.
        let bare = UsageRow(agent: .opencode, day: Date(), model: "claude-sonnet-4", project: "p", session: "s",
                            input: 1_000_000, output: 500_000, cacheRead: 0, cacheWrite: 0)
        let routed = UsageRow(agent: .opencode, day: Date(), model: "openrouter/anthropic/claude-sonnet-4", project: "p", session: "s",
                              input: 1_000_000, output: 500_000, cacheRead: 0, cacheWrite: 0)
        #expect(abs(bare.cost - routed.cost) < 1e-6)
        // Sanity-check the math: 1M input × $3 + 0.5M output × $15 = $10.50.
        #expect(abs(bare.cost - 10.5) < 1e-6)
    }

    @Test func reportedCostWins() {
        // When OpenCode or Goose wrote a per-message cost, UsageRow.costParts must honour it exactly instead of the
        // token estimate. The parts get scaled so the breakdown still makes sense.
        let row = UsageRow(agent: .opencode, day: Date(), model: "claude-sonnet-4", project: "p", session: "s",
                           input: 100_000, output: 100_000, cacheRead: 0, cacheWrite: 0, costOverride: 42)
        #expect(abs(row.cost - 42) < 1e-6)
        #expect(abs(row.costParts.total - 42) < 1e-6)
    }
}
