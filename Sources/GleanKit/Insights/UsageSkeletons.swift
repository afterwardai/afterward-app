import Foundation

// MARK: - Skeleton adapters for agents we recognise but do not yet parse.
//
// Each skeleton below documents the format the agent uses on disk so that filling in a `load()` body is a focused,
// one-file job later. They are intentionally NOT registered in `AgentAdapters.all` yet — registering an empty adapter
// would add noise to `--tools` output and hide the fact that they're placeholders. When you implement one, move it to
// its own `Usage<Name>.swift` file, add an `AgentTool` case + color, and register it in `AgentAdapters.all`.

// Deepseek Harness — https://github.com/deepseek-ai/deepseek-harness
//
// Storage: `<DSH_SESSIONS_ROOT>/-<normalized-cwd>--/<encoded-session-id>/` with append-only JSONL event logs. Default
// physical encoding is zstandard-compressed JSONL (`.jsonl.zst`) with a plain-JSONL fallback; the session subsystem
// doc calls it "the single source of truth for an agent's whole interaction history."
// What to read:
//   - `session.jsonl[.zst]` → `SessionEvent` log; derive turns, token usage, and model id.
//   - `metadata.json` → cwd, title, created-at.
// Tokens + cost: per-event; sum per day. No provider cost field — estimate via `ModelPricing`.
// Caveat: `.zst` decode needs libzstd (not in the stdlib). Either link zstd, or restrict to the plain JSONL case and
// warn when a `.zst` is seen so the user knows to decode it first.
enum DeepseekHarnessAdapter {
    static let id = "deepseek-harness"
    static let sessionsRoot = "\(home)/.ds-harness/sessions"      // confirm via DSH_SESSIONS_ROOT env var at parse time
}

// Qwen Code — https://github.com/QwenLM/qwen-code
//
// Storage: `~/.qwen/` with per-project chat-history directories. The repo's `packages/core/src/config/storage.ts`
// documents a sanitiser for session ids and notes the chat-history dir is the same one scanned for live sessions.
// What to read: JSONL transcripts under the chat-history subtree.
// Tokens + cost: Qwen Code records token usage per turn but does not persist cost; estimate via `ModelPricing` with
// the Qwen family entry.
enum QwenCodeAdapter {
    static let id = "qwen"
    static let root = "\(home)/.qwen"
}

// Crush — https://crush.charm.land / https://github.com/charmbracelet/crush
//
// Storage: per-project SQLite under `<project>/.crush/`. A registry at `~/.local/share/crush/projects.json` lists
// every project Crush knows about; iterating it is cheaper than walking the file system looking for `.crush` folders.
// What to read:
//   - `~/.local/share/crush/projects.json` → list of project data_dirs.
//   - For each `<data_dir>/session.db`, run `SELECT id, title, cwd, created_at, updated_at, …` on the sessions table.
// Tokens + cost: Crush persists LLM usage inline on message rows; sum per session.
enum CrushAdapter {
    static let id = "crush"
    static let registryPath = "\(home)/.local/share/crush/projects.json"
}

// Mods — https://github.com/panjie/mods (also charm)
//
// Storage: `$XDG_DATA_HOME/mods/sessions/`, defaulting to `~/.local/share/mods/sessions/`. Each session is a short
// file (last-N interactions kept for `/continue`). Transcript-oriented, not session-history oriented, so Mods probably
// shows up as a shallow list of named sessions with no token/cost data.
enum ModsAdapter {
    static let id = "mods"
    static var root: String {
        if let xdg = ProcessInfo.processInfo.environment["XDG_DATA_HOME"], !xdg.isEmpty { return "\(xdg)/mods/sessions" }
        return "\(home)/.local/share/mods/sessions"
    }
}

// Amp — https://ampcode.com (Sourcegraph)
//
// Storage: Amp is cloud-first. Threads sync to ampcode.com; the local CLI is a thin subprocess. There is no reliable
// local transcript to parse. If we want Amp coverage, the right path is to call Amp's API with the user's key (opt-in,
// network, auth) rather than crawl the FS. Leaving as a note so no one wastes a day looking for a local store.
enum AmpAdapter {
    static let id = "amp"
}

// ZCode — Z.ai's desktop agent.
//
// Storage: proprietary SQLite under `~/.zcode/`, format undocumented at the time of writing. The ToolCatalog already
// notes this. Skeleton kept here so the adapter list stays complete and grepping for "zcode" finds this comment.
enum ZCodeAdapter {
    static let id = "zcode"
    static let root = "\(home)/.zcode"
}
