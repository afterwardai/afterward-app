import Foundation
import SQLite3

/// Reads sessions, messages and usage from OpenCode's local SQLite store at `~/.local/share/opencode/opencode.db`.
///
/// Two things are produced:
///   1. `UsageRow`s, one per `assistant` message that has tokens, used by cost and token charts.
///   2. `SessionInfo`s, one per session, used by the Sessions history and the trace inspector.
///
/// Cost math: when OpenCode wrote a positive `cost` on the assistant row (some providers report per-message cost into
/// the OpenCode message blob), we pass it as the row's `costOverride` so the dashboard shows the provider's number. When
/// it is zero (common for Architect, Anthropic, OpenRouter, BYOK — OpenCode does not reliably persist cost there), we
/// estimate from model + tokens through `ModelPricing`, exactly like Claude and Codex rows already do.
///
/// Only one SQLite handle is opened per reload, read-only, with WAL ignored. The whole thing lives behind
/// `ToolSettings.enabled("opencode")`.
enum OpenCodeUsage {
    static let dbPath = "\(home)/.local/share/opencode/opencode.db"

    /// Reload is cheap enough to run on every `UsageParser.load()`: we read all of `session_v2` (small) and
    /// `session_message` (one flat scan, SQLite indexed on `session_id`). The disk cache keyed off DB mtime avoids
    /// re-reading an unchanged database on relaunch.
    struct CachedResult: Codable { let sig: String; let rows: [UsageRow]; let sessions: [SessionInfo] }

    /// `(mtime|size)` signature; cheap to compare without opening the DB.
    static func signature() -> String {
        let v = try? URL(fileURLWithPath: dbPath).resourceValues(forKeys: [.contentModificationDateKey, .fileSizeKey])
        return "\(v?.contentModificationDate?.timeIntervalSince1970 ?? 0)|\(v?.fileSize ?? 0)"
    }

    static func load() -> ([UsageRow], [SessionInfo]) {
        guard FileManager.default.fileExists(atPath: dbPath) else { return ([], []) }
        var db: OpaquePointer?
        guard sqlite3_open_v2(dbPath, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else { return ([], []) }
        defer { sqlite3_close(db) }

        // Sessions first, because messages reference them. Fields we skip (parent, fork, workspace) are only
        // interesting inside OpenCode itself.
        struct SessionRow { var id = "", slug = "", directory = "", title = "", agent = "", createdMs: Int64 = 0, updatedMs: Int64 = 0 }
        var sessionsByID: [String: SessionRow] = [:]
        let sessSQL = "SELECT id, slug, directory, COALESCE(title, ''), COALESCE(agent, ''), time_created, time_updated FROM session_v2"
        var stmt: OpaquePointer?
        if sqlite3_prepare_v2(db, sessSQL, -1, &stmt, nil) == SQLITE_OK {
            while sqlite3_step(stmt) == SQLITE_ROW {
                var r = SessionRow()
                r.id = text(stmt, 0); r.slug = text(stmt, 1); r.directory = text(stmt, 2)
                r.title = text(stmt, 3); r.agent = text(stmt, 4)
                r.createdMs = sqlite3_column_int64(stmt, 5); r.updatedMs = sqlite3_column_int64(stmt, 6)
                sessionsByID[r.id] = r
            }
        }
        sqlite3_finalize(stmt); stmt = nil

        // Messages. We read user messages for titles (first non-empty displayText / text) and assistant messages for
        // usage rows. `json_extract` keeps the Swift side free of per-row JSON parsing.
        //
        // `tokens.cache.read` and `tokens.cache.write` are nullable on OpenCode's assistant blob; COALESCE them to 0.
        // Providers that don't cache (OpenAI, most of OpenRouter) leave them unset; providers that do (Anthropic direct
        // and anything that passes Anthropic cache headers through) populate them.
        let msgSQL = """
        SELECT session_id, type, time_created,
               json_extract(data, '$.model.id'),
               json_extract(data, '$.model.providerID'),
               json_extract(data, '$.tokens.input'),
               json_extract(data, '$.tokens.output'),
               json_extract(data, '$.tokens.reasoning'),
               json_extract(data, '$.tokens.cache.read'),
               json_extract(data, '$.tokens.cache.write'),
               json_extract(data, '$.cost'),
               json_extract(data, '$.metadata.displayText'),
               json_extract(data, '$.text')
        FROM session_message
        WHERE type IN ('user', 'assistant')
        ORDER BY session_id, seq
        """
        var rows: [UsageRow] = []
        rows.reserveCapacity(sessionsByID.count * 10)
        var titleByID: [String: String] = [:]
        var firstByID: [String: Date] = [:], lastByID: [String: Date] = [:]
        var costByID: [String: Double] = [:], tokensByID: [String: Int] = [:]

        if sqlite3_prepare_v2(db, msgSQL, -1, &stmt, nil) == SQLITE_OK {
            while sqlite3_step(stmt) == SQLITE_ROW {
                let sid = text(stmt, 0), type = text(stmt, 1)
                let tsMs = sqlite3_column_int64(stmt, 2)
                let when = Date(timeIntervalSince1970: TimeInterval(tsMs) / 1000)
                firstByID[sid] = min(firstByID[sid] ?? .distantFuture, when)
                lastByID[sid] = max(lastByID[sid] ?? .distantPast, when)

                if type == "user" {
                    // Keep the earliest non-empty prompt as the session title. OpenCode shows `metadata.displayText`
                    // in its own UI (it is what the user actually typed); `text` is a fallback for the raw body.
                    if titleByID[sid] == nil {
                        let dt = text(stmt, 11), tx = text(stmt, 12)
                        var candidate = dt.isEmpty ? tx : dt
                        candidate = candidate.trimmingCharacters(in: .whitespacesAndNewlines)
                        if !candidate.isEmpty, !candidate.hasPrefix("<"), let clean = UsageParser.cleanTitle(&candidate) { titleByID[sid] = clean }
                    }
                    continue
                }

                // Assistant row: usage + optional provider-reported cost.
                let modelID = text(stmt, 3)
                let input = Int(sqlite3_column_int64(stmt, 5))
                let output = Int(sqlite3_column_int64(stmt, 6))
                let cacheRead = Int(sqlite3_column_int64(stmt, 8))
                let cacheWrite = Int(sqlite3_column_int64(stmt, 9))
                let providerCost = sqlite3_column_type(stmt, 10) == SQLITE_NULL ? 0 : sqlite3_column_double(stmt, 10)
                guard input + output + cacheRead + cacheWrite > 0 else { continue }

                let dir = sessionsByID[sid]?.directory ?? ""
                let provider = text(stmt, 4)
                // Keep the full provider/model tag in the row so the pricing table sees it and the model-mix breakdown
                // can show which family was used. Providerless models (some BYOK configs) still work — ModelPricing
                // strips any prefix before matching.
                let fullModel = provider.isEmpty ? modelID : "\(provider)/\(modelID)"

                let row = UsageRow(
                    agent: .opencode,
                    day: Calendar.current.startOfDay(for: when),
                    model: fullModel,
                    project: UsageParser.project(from: dir),
                    session: sid,
                    input: input, output: output, cacheRead: cacheRead, cacheWrite: cacheWrite,
                    costOverride: providerCost > 0 ? providerCost : nil)
                rows.append(row)
                costByID[sid, default: 0] += row.cost
                tokensByID[sid, default: 0] += row.tokens
            }
        }
        sqlite3_finalize(stmt)

        // Turn each session row into a SessionInfo. We drop sessions that have no messages: they are usually empty
        // scratch sessions OpenCode created and never used.
        let dbSize = ((try? FileManager.default.attributesOfItem(atPath: dbPath)[.size]) as? Int64) ?? 0
        let totalMessages = max(firstByID.count, 1)
        var out: [SessionInfo] = []; out.reserveCapacity(sessionsByID.count)
        for (id, s) in sessionsByID {
            guard let first = firstByID[id], let last = lastByID[id] else { continue }
            // Per-session bytes: proportional share of the whole DB. The number is only used for the "log size" label
            // and the storage total on the Sessions page, and it beats showing 0 KB everywhere.
            let bytes = Int64(Double(dbSize) / Double(totalMessages))
            out.append(SessionInfo(
                file: "\(dbPath)#\(id)",      // synthetic id; a stable key per session that also opens the DB when revealed
                sessionID: id,
                agent: .opencode,
                title: titleByID[id] ?? (s.title.isEmpty ? "OpenCode session" : s.title),
                cwd: s.directory,
                project: UsageParser.project(from: s.directory),
                first: first, last: last,
                cost: costByID[id] ?? 0,
                tokens: tokensByID[id] ?? 0,
                bytes: bytes))
        }
        return (rows, out)
    }

    /// Column text, treating NULL and empty bytes as "".
    private static func text(_ stmt: OpaquePointer?, _ col: Int32) -> String {
        guard let c = sqlite3_column_text(stmt, col) else { return "" }
        return String(cString: c)
    }
}

enum OpenCodeAdapter: AgentAdapter {
    static let id = "opencode"
    static var signaturePath: String? { OpenCodeUsage.dbPath }
    static func load() -> ([UsageRow], [SessionInfo]) { OpenCodeUsage.load() }
}
