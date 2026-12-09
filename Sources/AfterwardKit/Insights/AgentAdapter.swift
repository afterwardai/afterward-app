import Foundation

/// A small protocol so each tracked agent lives in one file instead of leaking into `UsageParser.load()`.
///
/// Any adapter that produces data appends two kinds of records:
///   * `UsageRow`s — one per billable message / turn, used by the cost and token charts.
///   * `SessionInfo`s — one per conversation, used by the Sessions history list and the inspector.
///
/// Adapters MUST be safe to call when the agent is not installed: `load()` should return `([], [])` rather than
/// throwing or logging. They MUST honour `ToolSettings.enabled(id)` upstream (the registry checks it for them).
/// They SHOULD be read-only against the agent's data store so that running a parse here never contends with the
/// agent's own writers.
///
/// Expensive adapters that walk a single file whose mtime changes should delegate caching to
/// `UsageParser.sqliteCached(path:key:load:)`; adapters that walk a directory tree can pass `isCheap = true` to
/// skip the signature cache (recomputing per reload is fine for small trees).
protocol AgentAdapter {
    /// The id used in ToolSettings, ToolCatalog and the CLI's `afterward tool enable <id>`. Must match a `ToolCatalog`
    /// entry, otherwise the agent will never be surfaced in onboarding.
    static var id: String { get }
    /// A single file whose mtime+size signature keys the signature cache. `nil` means "recompute every reload"
    /// and is the right choice for adapters that walk a directory of many small files.
    static var signaturePath: String? { get }
    /// Produce every row and session for this agent. Called on a background thread. May be slow; should be bounded
    /// by the size of what the agent actually wrote (no fallback walks of the whole home folder).
    static func load() -> ([UsageRow], [SessionInfo])
}

/// Registered adapters, in the order they're asked to load. The order has no observable effect on the UI (rows are
/// aggregated and sorted downstream) but keeping it stable makes `--tools` output predictable.
enum AgentAdapters {
    static let all: [any AgentAdapter.Type] = [
        OpenCodeAdapter.self,
        GooseAdapter.self,
        CursorAdapter.self,
        GrokAdapter.self,
        GeminiAdapter.self,
        AiderAdapter.self,
        CopilotAdapter.self,
        DeepSeekAdapter.self,
        ClineAdapter.self,
        OMPAdapter.self,
        FactoryAdapter.self,
        CrushAdapter.self,
    ]
}
