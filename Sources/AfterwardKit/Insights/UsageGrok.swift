import Foundation

/// Reads xAI's Grok CLI session directory tree under `~/.grok/sessions/<encoded-project>/<uuidv7>/`.
///
/// Per the Grok CLI format (see daniel-farina/grokscope and termdeck.io's writeup), each session is a directory,
/// not a file, with these children:
///   - `summary.json` — authoritative session metadata: `info.cwd`, `info.title`, `info.model`, message counts.
///   - `updates.jsonl` — append-only running totals; the last row holds the final `totalTokens`.
///   - `events.jsonl` / `chat_history.jsonl` / `rewind_points.jsonl` / `signals.json` — turns, transcript, metadata.
///
/// We read just the two we need (`summary.json` and the last line of `updates.jsonl`): that's enough to populate a
/// `SessionInfo` with title, cwd, model and tokens, plus one `UsageRow` for the Insights page. Cost is estimated via
/// `ModelPricing` because Grok does not record USD cost on disk — tokens are authoritative, spend is estimated.
///
/// Honours `ToolSettings.enabled("grok")`.
enum GrokUsage {
    /// Where Grok writes session directories. Tests may redirect this via `GrokUsageTestHook.overrideRoot` so they can
    /// point the parser at a synthetic tree without touching the user's real `~/.grok`.
    static var sessionsRoot: String { GrokUsageTestHook.overrideRoot ?? "\(home)/.grok/sessions" }

    static func load() -> ([UsageRow], [SessionInfo]) {
        let fm = FileManager.default
        guard let projectDirs = try? fm.contentsOfDirectory(atPath: sessionsRoot), !projectDirs.isEmpty else { return ([], []) }

        var rows: [UsageRow] = []
        var sessions: [SessionInfo] = []

        for project in projectDirs {
            let projectPath = "\(sessionsRoot)/\(project)"
            // Skip stray files; Grok lays out directories only.
            var isDir: ObjCBool = false
            guard fm.fileExists(atPath: projectPath, isDirectory: &isDir), isDir.boolValue else { continue }
            guard let ids = try? fm.contentsOfDirectory(atPath: projectPath) else { continue }
            for id in ids {
                let dir = "\(projectPath)/\(id)"
                let summaryPath = "\(dir)/summary.json"
                guard fm.fileExists(atPath: summaryPath) else { continue }
                guard let info = parse(sessionDir: dir, sessionID: id) else { continue }
                sessions.append(info.session)
                if let row = info.row { rows.append(row) }
            }
        }
        return (rows, sessions)
    }

    private struct Parsed { let session: SessionInfo; let row: UsageRow? }

    /// Parse one session directory. Returns `nil` when the summary is unreadable or missing the fields we rely on.
    /// A session with zero tokens still produces a `SessionInfo` (activity timestamp + title); the `UsageRow` is only
    /// emitted when `totalTokens > 0` so empty sessions don't pollute token totals.
    private static func parse(sessionDir dir: String, sessionID: String) -> Parsed? {
        guard let summaryData = try? Data(contentsOf: URL(fileURLWithPath: "\(dir)/summary.json")),
              let summary = try? JSONSerialization.jsonObject(with: summaryData) as? [String: Any] else { return nil }

        // summary.json shape, from Grok's own code: `{ "info": { "cwd": ..., "title": ..., "model": ..., ... }, ... }`.
        // Fall back to top-level keys for older session files that stored metadata without the `info` wrapper.
        let info = (summary["info"] as? [String: Any]) ?? summary
        let cwd = (info["cwd"] as? String) ?? ""
        let title = (info["title"] as? String) ?? ""
        let model = (info["model"] as? String) ?? "grok"

        // Session timestamps: prefer explicit createdAt/updatedAt; otherwise fall back to directory + summary mtimes.
        // Grok stores these as ISO strings in some versions and epoch ms in others — try both.
        func date(_ any: Any?) -> Date? {
            if let s = any as? String, let d = FastDate.parse(s) { return d }
            if let ms = any as? Double { return Date(timeIntervalSince1970: ms / 1000) }
            if let ms = any as? Int { return Date(timeIntervalSince1970: TimeInterval(ms) / 1000) }
            return nil
        }
        let first = date(info["createdAt"] ?? info["created_at"] ?? info["startedAt"])
            ?? mtime("\(dir)/summary.json") ?? Date()
        let last = date(info["updatedAt"] ?? info["updated_at"] ?? info["lastActivityAt"])
            ?? mtime("\(dir)/updates.jsonl") ?? mtime(dir) ?? first

        // Token count: the last line of updates.jsonl holds the running `totalTokens`. We don't need the whole file.
        let totalTokens = lastTotalTokens(at: "\(dir)/updates.jsonl")

        // Folder-wide bytes: sum the session directory contents. Cheap because a Grok session is typically small.
        let bytes = folderBytes(dir)

        let project = UsageParser.project(from: cwd)
        let session = SessionInfo(
            file: "\(dir)/summary.json",
            sessionID: sessionID,
            agent: .grok,
            title: title.isEmpty ? "Grok session" : title,
            cwd: cwd,
            project: project.isEmpty ? "unknown" : project,
            first: first, last: last,
            // Estimate cost from tokens + model via ModelPricing. UsageRow.cost (derived below) is the same figure.
            cost: tokenCost(model: model, totalTokens: totalTokens),
            tokens: totalTokens,
            bytes: bytes)

        // One usage row per session. We don't have the per-turn breakdown (that lives in events.jsonl) so this is
        // billed as a single aggregate call on the day the session last updated. Fine for aggregate charts; the
        // inspector's deep-trace view is Claude-only for now so no per-step detail is expected.
        let row: UsageRow? = totalTokens > 0 ? UsageRow(
            agent: .grok,
            day: Calendar.current.startOfDay(for: last),
            model: model,
            project: project,
            session: sessionID,
            // Treat the whole sum as input tokens for the pricing math. Grok's updates don't split input/output in
            // the running total, so this is a conservative lower-bound on the input price; for a strictly accurate
            // breakdown we'd parse events.jsonl, which is a bigger lift.
            input: totalTokens, output: 0, cacheRead: 0, cacheWrite: 0) : nil
        return Parsed(session: session, row: row)
    }

    /// Read only the final non-empty line of a JSONL file, cheaply. Falls back to 0 if the file is missing.
    private static func lastTotalTokens(at path: String) -> Int {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path), options: .mappedIfSafe), !data.isEmpty else { return 0 }
        // Scan backwards for the last newline; parse the suffix as JSON.
        var i = data.count - 1
        while i >= 0 {
            // skip trailing newlines
            while i >= 0, data[i] == 0x0A || data[i] == 0x0D { i -= 1 }
            let end = i + 1
            while i >= 0, data[i] != 0x0A { i -= 1 }
            let start = i + 1
            if start < end {
                let line = data.subdata(in: start..<end)
                if let obj = try? JSONSerialization.jsonObject(with: line) as? [String: Any] {
                    if let t = obj["totalTokens"] as? Int { return t }
                    if let t = obj["totalTokens"] as? Double { return Int(t) }
                    if let t = obj["total_tokens"] as? Int { return t }
                    if let t = obj["total_tokens"] as? Double { return Int(t) }
                }
            }
            if i < 0 { break }
            i -= 1
        }
        return 0
    }

    /// Spend estimate: `totalTokens` × model price. Uses `ModelPricing` so Grok is priced the same way every other
    /// non-Anthropic provider is (and we get a clearly-flagged fallback when the user's model string is unknown).
    private static func tokenCost(model: String, totalTokens: Int) -> Double {
        guard totalTokens > 0 else { return 0 }
        let p = ModelPricing.price(for: model)
        // Grok doesn't break the running total into input vs output; apply the input price, which under-counts for
        // output-heavy sessions and over-counts for prompt-heavy ones. The alternative (parsing events.jsonl) is
        // more expensive and only needed if the headline cost number here turns out to mislead.
        return Double(totalTokens) * p.input / 1e6
    }

    private static func mtime(_ path: String) -> Date? {
        (try? FileManager.default.attributesOfItem(atPath: path)[.modificationDate]) as? Date
    }

    private static func folderBytes(_ path: String) -> Int64 {
        let fm = FileManager.default
        guard let entries = try? fm.contentsOfDirectory(atPath: path) else { return 0 }
        var total: Int64 = 0
        for e in entries {
            if let size = (try? fm.attributesOfItem(atPath: "\(path)/\(e)")[.size]) as? Int64 { total += size }
        }
        return total
    }
}

enum GrokAdapter: AgentAdapter {
    static let id = "grok"
    /// No single file carries the whole state; walking the sessions root is the only way to see new sessions appear.
    static var signaturePath: String? { nil }
    static func load() -> ([UsageRow], [SessionInfo]) { GrokUsage.load() }
}

/// Testing hook: lets tests redirect `GrokUsage.sessionsRoot` to a temporary tree. Not used outside tests.
enum GrokUsageTestHook {
    nonisolated(unsafe) static var overrideRoot: String?
}
