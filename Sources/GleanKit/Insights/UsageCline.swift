import Foundation

/// Reads Cline's session store at `~/.cline/data/sessions/<session_id>/`.
///
/// Verified against a real Cline CLI 3.0.70 install. Each session is a directory with two JSON files:
///
///   * `<session_id>.json` — the session record. Fields we use: `started_at` / `ended_at` (ISO8601 strings),
///     `cwd` / `workspace_root`, `model`, `prompt`, and `metadata.{title,totalCost,usage,aggregateUsage}`.
///     `usage` is the lead agent's own counters; `aggregateUsage` folds in any child agents it spawned. Both hold
///     `inputTokens`, `outputTokens`, `cacheReadTokens`, `cacheWriteTokens` and a `totalCost` in USD.
///   * `<session_id>.messages.json` — the transcript: `messages[]` of `{role, content:[{type,text}], ts (epoch ms)}`,
///     wrapped in an envelope that also carries a multi-kilobyte `system_prompt`. We only use it for a title
///     fallback and for a last-activity timestamp when the transcript outlives `ended_at`.
///
/// Token honesty: the session record's schema does carry token counters, so a session whose counters are non-zero
/// emits exactly one `UsageRow` (a session is aggregated, so one row per session is all the day breakdown can
/// honestly carry). A session whose counters are all zero — every run that failed before its first request, which
/// includes the sample on this machine — emits only a `SessionInfo`: it appears in Sessions and the activity
/// timeline, contributes nothing to spend, and we never estimate tokens from message text. `metadata.totalCost`
/// becomes the row's `costOverride` only when it is positive; otherwise spend falls back to `ModelPricing` like the
/// other adapters.
///
/// Honours `ToolSettings.enabled("cline")`.
enum ClineUsage {
    /// Where Cline writes session directories. Tests redirect this through `ClineUsageTestHook.overrideRoot` so they
    /// can point the parser at a synthetic tree without touching the user's real `~/.cline`.
    static var sessionsRoot: String { ClineUsageTestHook.overrideRoot ?? "\(home)/.cline/data/sessions" }

    /// Cline writes one directory per run. This cap is far above what a person accumulates but keeps a pathological
    /// store from hanging the background parse.
    private static let maxSessions = 5000

    static func load() -> ([UsageRow], [SessionInfo]) {
        let fm = FileManager.default
        guard let ids = try? fm.contentsOfDirectory(atPath: sessionsRoot), !ids.isEmpty else { return ([], []) }

        var rows: [UsageRow] = []
        var sessions: [SessionInfo] = []
        // Sorted so the same store parsed twice yields the same order.
        for id in ids.sorted().prefix(maxSessions) {
            let dir = "\(sessionsRoot)/\(id)"
            var isDir: ObjCBool = false
            guard fm.fileExists(atPath: dir, isDirectory: &isDir), isDir.boolValue else { continue }
            guard let parsed = parse(sessionDir: dir, directoryName: id) else { continue }
            sessions.append(parsed.session)
            if let row = parsed.row { rows.append(row) }
        }
        return (rows, sessions)
    }

    private struct Parsed { let session: SessionInfo; let row: UsageRow? }

    /// Parse one session directory. Returns nil when the record is missing or is not a JSON object — there is then
    /// nothing honest to report, and a directory with no record is not a session.
    private static func parse(sessionDir dir: String, directoryName: String) -> Parsed? {
        guard let path = recordPath(dir: dir, directoryName: directoryName),
              let data = try? Data(contentsOf: URL(fileURLWithPath: path)),
              let record = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }

        let metadata = (record["metadata"] as? [String: Any]) ?? [:]
        let sessionID = (record["session_id"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? directoryName
        let cwd = (record["cwd"] as? String) ?? (record["workspace_root"] as? String) ?? ""
        let model = ((record["model"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let prompt = (record["prompt"] as? String) ?? ""

        // Transcript pass: title fallback, first-user text and the last message timestamp. The messages file is a few
        // hundred KB at most, so one decode is fine; the decoded object is not retained past this function.
        let messagesPath = transcriptPath(record: record, dir: dir, sessionID: sessionID)
        let scan = messagesPath.map(scanMessages) ?? MessageScan()

        let firstDate = date(record["started_at"]) ?? scan.earliest ?? mtime(path)
        guard let first = firstDate else { return nil }
        // A transcript can outlive `ended_at` (the messages file is written after the record), so take the later of
        // the two and never report a session that ended before it started.
        let last = max(date(record["ended_at"]) ?? first, scan.last ?? first)

        let tokens = tokenCounts(metadata)
        let recordedCost = double(metadata["totalCost"]) ?? tokens.cost
        let project = UsageParser.project(from: cwd)

        var title = (metadata["title"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if title.isEmpty { title = cleanTitleText(prompt) ?? cleanTitleText(scan.firstUserText) ?? "Cline session" }

        let row: UsageRow? = tokens.total > 0 ? UsageRow(
            agent: .cline,
            day: Calendar.current.startOfDay(for: last),
            model: model.isEmpty ? "cline" : model,
            project: project,
            session: sessionID,
            input: tokens.input, output: tokens.output, cacheRead: tokens.cacheRead, cacheWrite: tokens.cacheWrite,
            // Only when Cline recorded a positive USD figure; otherwise ModelPricing estimates and the UI marks it
            // as an estimate, which is what the honesty rule wants.
            costOverride: recordedCost > 0 ? recordedCost : nil) : nil

        let session = SessionInfo(
            file: path,
            sessionID: sessionID,
            agent: .cline,
            title: title,
            cwd: cwd,
            project: project,
            first: first,
            last: last,
            // If Cline recorded a cost but no tokens we still show the cost on the session: it is the agent's own
            // number. Such a session contributes no UsageRow, so it stays out of the spend charts either way.
            cost: row?.cost ?? (recordedCost > 0 ? recordedCost : 0),
            tokens: tokens.total,
            bytes: fileSize(path) + fileSize(messagesPath ?? ""))
        return Parsed(session: session, row: row)
    }

    // MARK: - Record fields

    private struct Tokens {
        var input = 0, output = 0, cacheRead = 0, cacheWrite = 0, cost = 0.0
        var total: Int { input + output + cacheRead + cacheWrite }
    }

    /// `usage` is the lead agent's own counters, `aggregateUsage` folds in child agents. Take whichever has more
    /// tokens — a session that spawned sub-agents should not report only the lead's share — and fall back to the
    /// other when a key is missing, because older records may carry only one of them.
    private static func tokenCounts(_ metadata: [String: Any]) -> Tokens {
        func read(_ any: Any?) -> Tokens? {
            guard let u = any as? [String: Any] else { return nil }
            var t = Tokens()
            t.input = int(u["inputTokens"] ?? u["input_tokens"]) ?? 0
            t.output = int(u["outputTokens"] ?? u["output_tokens"]) ?? 0
            t.cacheRead = int(u["cacheReadTokens"] ?? u["cache_read_input_tokens"]) ?? 0
            t.cacheWrite = int(u["cacheWriteTokens"] ?? u["cache_creation_input_tokens"]) ?? 0
            t.cost = double(u["totalCost"] ?? u["total_cost"]) ?? 0
            return t
        }
        let own = read(metadata["usage"]), aggregated = read(metadata["aggregateUsage"])
        switch (own, aggregated) {
        case let (o?, a?): return a.total >= o.total ? a : o
        case let (o?, nil): return o
        case let (nil, a?): return a
        default: return Tokens()
        }
    }

    // MARK: - Transcript

    private struct MessageScan {
        var firstUserText = ""
        var earliest: Date?
        var last: Date?
    }

    /// Pull the first real user text and the activity timestamps out of the transcript envelope. The file is a
    /// single pretty-printed JSON object, so it cannot be line-scanned; it is bounded and small enough to decode
    /// whole, and the decoded object is released when this returns.
    private static func scanMessages(at path: String) -> MessageScan {
        var out = MessageScan()
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path), options: .mappedIfSafe),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let messages = root["messages"] as? [[String: Any]] else { return out }
        for m in messages {
            if let d = date(m["ts"] ?? m["timestamp"]) {
                out.earliest = min(out.earliest ?? .distantFuture, d)
                out.last = max(out.last ?? .distantPast, d)
            }
            if out.firstUserText.isEmpty, (m["role"] as? String) == "user" {
                out.firstUserText = firstText(m["content"]) ?? ""
            }
        }
        return out
    }

    /// A message's `content` is `[{type:"text",text:"…"}]`, but very old records stored a plain string.
    private static func firstText(_ any: Any?) -> String? {
        if let s = any as? String { return s }
        guard let blocks = any as? [[String: Any]] else { return nil }
        if let text = blocks.first(where: { $0["type"] as? String == "text" })?["text"] as? String { return text }
        return blocks.compactMap { $0["text"] as? String }.first
    }

    /// Cline wraps whatever the user typed in `<user_input mode="act">…</user_input>`; the markup is noise in a title.
    private static func unwrapUserInput(_ text: String) -> String {
        var t = text
        if t.hasPrefix("<user_input"), let end = t.firstIndex(of: ">") { t = String(t[t.index(after: end)...]) }
        if let r = t.range(of: "</user_input>", options: .backwards) { t = String(t[..<r.lowerBound]) }
        return t
    }

    private static func cleanTitleText(_ text: String) -> String? {
        var t = unwrapUserInput(text).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty else { return nil }
        return UsageParser.cleanTitle(&t)
    }

    // MARK: - Paths

    /// The record is `<dir>/<session_id>.json`. Resolve the expected name first, then fall back to the first
    /// non-transcript JSON in the directory: the filename is derived from the id, and a session directory that was
    /// moved or renamed would otherwise be skipped silently.
    private static func recordPath(dir: String, directoryName: String) -> String? {
        let fm = FileManager.default
        let expected = "\(dir)/\(directoryName).json"
        if fm.fileExists(atPath: expected) { return expected }
        guard let entries = try? fm.contentsOfDirectory(atPath: dir) else { return nil }
        for e in entries.sorted() where e.hasSuffix(".json") && !e.hasSuffix(".messages.json") {
            return "\(dir)/\(e)"
        }
        return nil
    }

    /// The record names its own transcript in `messages_path`; that is authoritative because Cline may store the
    /// session directory elsewhere. Fall back to the conventional sibling name.
    private static func transcriptPath(record: [String: Any], dir: String, sessionID: String) -> String? {
        let fm = FileManager.default
        if let named = record["messages_path"] as? String, fm.fileExists(atPath: named) { return named }
        let conventional = "\(dir)/\(sessionID).messages.json"
        return fm.fileExists(atPath: conventional) ? conventional : nil
    }

    // MARK: - Small value helpers

    private static func int(_ any: Any?) -> Int? {
        if let v = any as? Int { return v }
        if let v = any as? Double { return Int(v) }
        if let v = any as? NSNumber { return v.intValue }
        return nil
    }

    private static func double(_ any: Any?) -> Double? {
        if let v = any as? Double { return v }
        if let v = any as? Int { return Double(v) }
        if let v = any as? NSNumber { return v.doubleValue }
        if let v = any as? String { return Double(v) }
        return nil
    }

    /// Record timestamps are ISO strings in 3.0.70, but epoch seconds and epoch milliseconds have both appeared in
    /// adjacent versions of the format; accept all three.
    private static func date(_ any: Any?) -> Date? {
        if let s = any as? String {
            if let d = FastDate.parse(s) { return d }
            if let v = Double(s) { return epoch(v) }
            return nil
        }
        if let v = double(any) { return epoch(v) }
        return nil
    }

    private static func epoch(_ v: Double) -> Date? {
        guard v > 0 else { return nil }
        return Date(timeIntervalSince1970: v > 1e11 ? v / 1000 : v)
    }

    private static func mtime(_ path: String) -> Date? {
        (try? FileManager.default.attributesOfItem(atPath: path)[.modificationDate]) as? Date
    }

    private static func fileSize(_ path: String) -> Int64 {
        path.isEmpty ? 0 : (((try? FileManager.default.attributesOfItem(atPath: path)[.size]) as? Int64) ?? 0)
    }
}

enum ClineAdapter: AgentAdapter {
    static let id = "cline"
    /// Sessions are directories of small files; no single file carries the whole state, so recompute per reload.
    static var signaturePath: String? { nil }
    static func load() -> ([UsageRow], [SessionInfo]) { ClineUsage.load() }
}

/// Testing hook: lets tests redirect `ClineUsage.sessionsRoot` to a temporary tree. Not used outside tests.
enum ClineUsageTestHook {
    nonisolated(unsafe) static var overrideRoot: String?
}
