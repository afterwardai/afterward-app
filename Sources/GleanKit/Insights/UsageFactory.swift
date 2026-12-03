import Foundation
import SQLite3

/// Reads Factory Droid sessions from its local index and transcripts.
///
/// Two sources:
///
///   1. `~/.factory/cache/session-index/index.db` — a SQLite index with one row per session. Verified on this machine
///      (Droid's schema comments included): `session_id`, `project_key`, `cwd`, `title`, `first_event_at` and
///      `last_event_at` (both epoch **milliseconds**), `messages_count`, `has_user_visible_messages` (tri-state:
///      NULL means undetermined and should be treated as visible) and `archived_at`. We open it `SQLITE_OPEN_READONLY`
///      and fall back to an immutable URI when the plain open fails, because the database is in WAL mode: opening it
///      requires a `-shm` beside the file, which a read-only mount or a sandboxed host will not allow.
///   2. `~/.factory/sessions/<project_key>/<session_id>.jsonl` — the transcript. The schema comment on `project_key`
///      is what tells us the directory: `''` is the global root (`sessions/<id>.jsonl`), `'btw'` is a btw fork at
///      `sessions/btw/<id>.jsonl`, and anything else is a project directory (always beginning with `-`).
///
/// **The transcript line schema is unverified.** Every transcript on this machine was empty or absent, so this reader
/// is deliberately opportunistic: it scans lines, and for any line that decodes as a JSON object it probes the common
/// shapes for a usage block (Anthropic-style `input_tokens` / `output_tokens` / `cache_read_input_tokens` /
/// `cache_creation_input_tokens`, or camelCase `inputTokens` / `outputTokens` / `cacheReadTokens`), plus a model key
/// (`model`, `model_id`, `modelId`) and a timestamp key (`timestamp`, `ts`, `time`, `created_at`). A line with no
/// recognisable usage is skipped. If nothing at all is recognisable, the session emits only a `SessionInfo` and no
/// `UsageRow` — tokens are never invented. Per-line usage is summed, which is right for a message-per-line transcript
/// and would over-count a transcript that also writes a running total; the first real transcript we see should
/// settle which it is.
///
/// `signaturePath` is deliberately `nil`. The index DB alone cannot see a transcript change, and keying the cache on
/// it would hide new messages until the index happened to be rewritten. The index is tiny (one row here) and the
/// transcripts are bounded, so recomputing per reload is the honest trade.
///
/// Honours `ToolSettings.enabled("factory")`.
enum FactoryUsage {
    /// The two roots are computed rather than `let` so the test hook can point them at a fixture tree.
    static var indexDBPath: String { FactoryUsageTestHook.overrideIndexPath ?? "\(home)/.factory/cache/session-index/index.db" }
    static var sessionsRoot: String { FactoryUsageTestHook.overrideSessionsRoot ?? "\(home)/.factory/sessions" }

    /// Far above any real index, low enough that a pathological store cannot hang the background parse.
    private static let maxSessions = 5000
    /// Bound on lines inspected in one transcript. A real session is thousands of lines, not millions.
    private static let maxLinesPerTranscript = 200_000

    static func load() -> ([UsageRow], [SessionInfo]) {
        guard FileManager.default.fileExists(atPath: indexDBPath) else { return ([], []) }
        guard let db = openReadOnly(indexDBPath) else { return ([], []) }
        defer { sqlite3_close(db) }

        let sql = """
        SELECT session_id, COALESCE(project_key, ''), COALESCE(cwd, ''), COALESCE(title, ''),
               first_event_at, last_event_at, COALESCE(messages_count, 0), has_user_visible_messages
        FROM sessions
        ORDER BY last_event_at DESC
        LIMIT \(maxSessions)
        """
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK else { return ([], []) }
        defer { sqlite3_finalize(stmt) }

        var rows: [UsageRow] = []
        var sessions: [SessionInfo] = []
        while sqlite3_step(stmt) == SQLITE_ROW {
            let sessionID = text(stmt, 0)
            guard !sessionID.isEmpty else { continue }
            let projectKey = text(stmt, 1)
            let cwd = text(stmt, 2)
            let title = text(stmt, 3)
            let firstMs = sqlite3_column_int64(stmt, 4)
            let lastMs = sqlite3_column_int64(stmt, 5)
            let messageCount = Int(sqlite3_column_int64(stmt, 6))
            // NULL is "undetermined", and undetermined renders as visible, so only an explicit 0 hides a session.
            let visible: Int? = sqlite3_column_type(stmt, 7) == SQLITE_NULL ? nil : Int(sqlite3_column_int64(stmt, 7))

            let transcript = transcriptPath(sessionID: sessionID, projectKey: projectKey)
            let hasTranscript = FileManager.default.fileExists(atPath: transcript)

            // Skip empty scratch sessions: the index says nothing happened and there is no transcript to contradict
            // it. Rows that merely have no user-visible messages but do have a transcript are kept — the index can
            // lag behind the file, and the transcript is the better evidence.
            if !hasTranscript, messageCount == 0 || visible == 0 { continue }

            let scan = (hasTranscript ? scanTranscript(at: transcript) : nil) ?? TranscriptScan()
            let transcriptMtime = hasTranscript ? mtime(transcript) : nil

            let first = date(ms: firstMs) ?? scan.first ?? transcriptMtime ?? Date()
            let last = date(ms: lastMs) ?? scan.last ?? first
            let project = UsageParser.project(from: cwd)

            let sessionRows = scan.rows.map {
                UsageRow(agent: .factory, day: $0.day, model: $0.model, project: project, session: sessionID,
                         input: $0.input, output: $0.output, cacheRead: $0.cacheRead, cacheWrite: $0.cacheWrite,
                         costOverride: $0.cost > 0 ? $0.cost : nil)
            }
            rows += sessionRows
            sessions.append(SessionInfo(
                // A DB-backed session has no log of its own; the synthetic id both identifies it and names the file to
                // reveal. When the transcript exists we point at that instead, so the inspector can open it.
                file: hasTranscript ? transcript : "\(indexDBPath)#\(sessionID)",
                sessionID: sessionID,
                agent: .factory,
                title: title.isEmpty ? "Factory session" : title,
                cwd: cwd,
                project: project,
                first: first,
                last: last,
                cost: sessionRows.reduce(0) { $0 + $1.cost },
                tokens: sessionRows.reduce(0) { $0 + $1.tokens },
                bytes: hasTranscript ? fileSize(transcript) : 0))
        }
        return (rows, sessions)
    }

    // MARK: - Transcript

    private struct ScannedRow {
        let day: Date
        let model: String
        let input: Int, output: Int, cacheRead: Int, cacheWrite: Int
        let cost: Double
    }

    private struct TranscriptScan {
        var rows: [ScannedRow] = []
        var first: Date?
        var last: Date?
    }

    /// One pass over the JSONL. Each recognised line contributes a usage row; lines group by day and model so the
    /// cost and model-mix breakdowns downstream stay meaningful. Unrecognised lines are skipped without comment.
    private static func scanTranscript(at path: String) -> TranscriptScan? {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path), options: .mappedIfSafe) else { return nil }
        var scan = TranscriptScan()
        var grouped: [String: (day: Date, model: String, input: Int, output: Int, cacheRead: Int, cacheWrite: Int, cost: Double)] = [:]
        let usageNeedle = Array("\"usage\"".utf8)
        let fallbackDay = mtime(path) ?? Date()
        var lines = 0

        Lines.each(data) { line in
            lines += 1
            if lines > maxLinesPerTranscript { return }
            // Cheap pre-filter: a line that does not mention usage in any form cannot carry counters.
            guard Lines.contains(line, usageNeedle) || Lines.contains(line, Array("Tokens".utf8)),
                  let o = try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any] else { return }

            // Usage may sit on the line itself or inside the message/event envelope Factory wraps it in.
            guard let usage = usageBlock(o) else { return }
            let input = int(usage["input_tokens"] ?? usage["inputTokens"]) ?? 0
            let output = int(usage["output_tokens"] ?? usage["outputTokens"]) ?? 0
            let cacheRead = int(usage["cache_read_input_tokens"] ?? usage["cacheReadTokens"]) ?? 0
            let cacheWrite = int(usage["cache_creation_input_tokens"] ?? usage["cacheWriteTokens"]) ?? 0
            guard input + output + cacheRead + cacheWrite > 0 else { return }

            let cost = double(usage["cost_usd"] ?? usage["costUSD"] ?? usage["total_cost"] ?? usage["totalCost"]) ?? 0
            let model = modelName(o) ?? "factory"
            // A line without a timestamp still has counters. Charging it to "now" would put old spend on today's
            // chart every reload; the file's mtime is the closest honest guess available.
            let when = timestamp(o) ?? fallbackDay
            scan.first = min(scan.first ?? .distantFuture, when)
            scan.last = max(scan.last ?? .distantPast, when)

            let day = Calendar.current.startOfDay(for: when)
            let key = "\(day.timeIntervalSince1970)|\(model)"
            var acc = grouped[key] ?? (day, model, 0, 0, 0, 0, 0)
            acc.input += input; acc.output += output; acc.cacheRead += cacheRead; acc.cacheWrite += cacheWrite
            acc.cost += cost
            grouped[key] = (acc.day, acc.model, acc.input, acc.output, acc.cacheRead, acc.cacheWrite, acc.cost)
        }

        // Sorted by day then model so repeated parses agree on order.
        scan.rows = grouped.values
            .sorted { ($0.day, $0.model) < ($1.day, $1.model) }
            .map { ScannedRow(day: $0.day, model: $0.model, input: $0.input, output: $0.output,
                              cacheRead: $0.cacheRead, cacheWrite: $0.cacheWrite, cost: $0.cost) }
        return scan
    }

    /// Find the usage dictionary that actually carries counters. Usage may sit on the line, on its `message`,
    /// `event`, `data`, `response`, `result` or `payload` child, or on that child's own child. Taking the first
    /// non-empty candidate would be wrong: a `usage` object with only routing flags (a service tier, a request id)
    /// sits on some lines beside the real counters, so prefer a candidate that has a token key.
    private static func usageBlock(_ o: [String: Any]) -> [String: Any]? {
        var candidates: [[String: Any]?] = [o["usage"] as? [String: Any], o["usageMetadata"] as? [String: Any]]
        for key in ["message", "event", "data", "response", "result", "payload"] {
            guard let child = o[key] as? [String: Any] else { continue }
            candidates.append(child["usage"] as? [String: Any])
            candidates.append(child["usageMetadata"] as? [String: Any])
        }
        let blocks = candidates.compactMap { $0 }
        let tokenKeys = ["input_tokens", "output_tokens", "cache_read_input_tokens", "cache_creation_input_tokens",
                         "inputTokens", "outputTokens", "cacheReadTokens", "cacheWriteTokens"]
        return blocks.first { block in tokenKeys.contains { block[$0] != nil } } ?? blocks.first
    }

    /// Model name across the spellings we have seen in adjacent agent formats. A nested `{id, provider}` object is
    /// also handled, since that is how Cline (a similar shape) records it.
    private static func modelName(_ o: [String: Any]) -> String? {
        var scopes: [[String: Any]] = [o]
        for key in ["message", "event", "data", "response", "modelInfo"] {
            if let child = o[key] as? [String: Any] { scopes.append(child) }
        }
        for scope in scopes {
            for key in ["model", "model_id", "modelId"] {
                if let s = scope[key] as? String, !s.isEmpty { return s }
                if let nested = scope[key] as? [String: Any], let s = nested["id"] as? String, !s.isEmpty { return s }
            }
        }
        return nil
    }

    /// Timestamp across the spellings: ISO8601 string or epoch seconds/milliseconds number.
    private static func timestamp(_ o: [String: Any]) -> Date? {
        var scopes: [[String: Any]] = [o]
        for key in ["message", "event", "data", "response"] {
            if let child = o[key] as? [String: Any] { scopes.append(child) }
        }
        for scope in scopes {
            for key in ["timestamp", "ts", "time", "created_at", "createdAt", "created"] {
                guard let v = scope[key] else { continue }
                if let s = v as? String, let d = FastDate.parse(s) { return d }
                if let n = double(v) { return epoch(n) }
            }
        }
        return nil
    }

    // MARK: - Paths and SQLite

    /// Resolve a session's transcript from its index row. The `project_key` column is the transcript's directory
    /// relative to `sessions/`; the empty string means the global root.
    private static func transcriptPath(sessionID: String, projectKey: String) -> String {
        projectKey.isEmpty ? "\(sessionsRoot)/\(sessionID).jsonl" : "\(sessionsRoot)/\(projectKey)/\(sessionID).jsonl"
    }

    /// The index is in WAL mode, so a plain read-only open needs to create a `-shm` beside it. When the directory is
    /// not writable the open fails with "unable to open database file"; retrying as an immutable URI makes SQLite read
    /// the file without locks or scratch files. Immutable means "this file is not being written", so it is only a
    /// fallback — a live droid's index is preferred through the ordinary path.
    private static func openReadOnly(_ path: String) -> OpaquePointer? {
        var db: OpaquePointer?
        if sqlite3_open_v2(path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK { return db }
        sqlite3_close(db)
        db = nil
        let uri = "file:" + (path.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? path)
        if sqlite3_open_v2(uri + "?immutable=1", &db, SQLITE_OPEN_READONLY | SQLITE_OPEN_URI, nil) == SQLITE_OK {
            return db
        }
        sqlite3_close(db)
        return nil
    }

    private static func text(_ stmt: OpaquePointer?, _ col: Int32) -> String {
        guard let c = sqlite3_column_text(stmt, col) else { return "" }
        return String(cString: c)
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

    /// Index timestamps are epoch milliseconds. Anything small enough to be seconds is left alone rather than
    /// multiplied, because a wrong unit would move a session decades.
    private static func date(ms: Int64) -> Date? {
        guard ms > 0 else { return nil }
        return Date(timeIntervalSince1970: TimeInterval(ms) / 1000)
    }

    private static func epoch(_ v: Double) -> Date? {
        guard v > 0 else { return nil }
        return Date(timeIntervalSince1970: v > 1e11 ? v / 1000 : v)
    }

    private static func mtime(_ path: String) -> Date? {
        (try? FileManager.default.attributesOfItem(atPath: path)[.modificationDate]) as? Date
    }

    private static func fileSize(_ path: String) -> Int64 {
        ((try? FileManager.default.attributesOfItem(atPath: path)[.size]) as? Int64) ?? 0
    }
}

enum FactoryAdapter: AgentAdapter {
    static let id = "factory"
    /// `nil` on purpose: the index DB alone cannot see a transcript change, and keying the cache on it would hide new
    /// messages. Both the index and the transcripts are bounded, so a per-reload walk is cheap and always current.
    static var signaturePath: String? { nil }
    static func load() -> ([UsageRow], [SessionInfo]) { FactoryUsage.load() }
}

/// Testing hook: lets tests redirect the index and sessions root to a temporary tree. Not used outside tests.
/// Two overrides because the index and the transcripts live in sibling directories under `~/.factory`.
enum FactoryUsageTestHook {
    nonisolated(unsafe) static var overrideIndexPath: String?
    nonisolated(unsafe) static var overrideSessionsRoot: String?
}
