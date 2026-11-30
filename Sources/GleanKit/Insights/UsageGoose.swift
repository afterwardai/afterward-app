import Foundation
import SQLite3

/// Reads sessions, messages and usage from Goose's local SQLite store at `~/.local/share/goose/sessions/sessions.db`.
///
/// Unlike OpenCode, Goose has a dedicated `usage_ledger` table where each turn's cost is written by the provider.
/// We use it as the source of truth for spend (`costOverride`) and fall back to token-based estimation only for the
/// rows that have usage recorded but no cost (which happens for providers that don't publish per-request prices).
///
/// Goose stores timestamps as Unix seconds (ledger) and as ISO strings (sessions table); both are handled below.
enum GooseUsage {
    static let dbPath = "\(home)/.local/share/goose/sessions/sessions.db"

    static func load() -> ([UsageRow], [SessionInfo]) {
        guard FileManager.default.fileExists(atPath: dbPath) else { return ([], []) }
        var db: OpaquePointer?
        guard sqlite3_open_v2(dbPath, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else { return ([], []) }
        defer { sqlite3_close(db) }

        // Sessions. `working_dir` holds the cwd at session start; provider+model are recorded separately from each
        // ledger row, so we keep whichever shows up in the ledger as more authoritative when the two disagree.
        struct GSession { var id = "", name = "", workingDir = "", provider = "", model = "" }
        var sess: [String: GSession] = [:]
        let sessSQL = """
        SELECT id, COALESCE(name, ''), working_dir, COALESCE(provider_name, ''), COALESCE(model_config_json, '')
        FROM sessions
        """
        var stmt: OpaquePointer?
        if sqlite3_prepare_v2(db, sessSQL, -1, &stmt, nil) == SQLITE_OK {
            while sqlite3_step(stmt) == SQLITE_ROW {
                var g = GSession()
                g.id = text(stmt, 0); g.name = text(stmt, 1); g.workingDir = text(stmt, 2); g.provider = text(stmt, 3)
                // model_config_json is a small object with a `model_name` field; pull it out cheaply.
                let configJSON = text(stmt, 4)
                if let data = configJSON.data(using: .utf8),
                   let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                   let name = obj["model_name"] as? String {
                    g.model = name
                }
                sess[g.id] = g
            }
        }
        sqlite3_finalize(stmt); stmt = nil

        // Prompts, for titles. The first `user` text that isn't a Goose turn-context wrapper is the title.
        var titleByID: [String: String] = [:]
        var firstByID: [String: Date] = [:], lastByID: [String: Date] = [:]
        let msgSQL = """
        SELECT session_id, role, content_json, created_timestamp
        FROM messages
        ORDER BY session_id, id
        """
        if sqlite3_prepare_v2(db, msgSQL, -1, &stmt, nil) == SQLITE_OK {
            while sqlite3_step(stmt) == SQLITE_ROW {
                let sid = text(stmt, 0), role = text(stmt, 1)
                let ts = Date(timeIntervalSince1970: TimeInterval(sqlite3_column_int64(stmt, 3)))
                firstByID[sid] = min(firstByID[sid] ?? .distantFuture, ts)
                lastByID[sid] = max(lastByID[sid] ?? .distantPast, ts)
                guard role == "user", titleByID[sid] == nil else { continue }
                // content_json is `[{"type":"text","text":"..."}]`. Pull the first text block.
                let payload = text(stmt, 2)
                if let data = payload.data(using: .utf8),
                   let arr = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]],
                   let text = arr.first(where: { $0["type"] as? String == "text" })?["text"] as? String {
                    var t = text.trimmingCharacters(in: .whitespacesAndNewlines)
                    // Goose prefixes each prompt with a `<turn-context>` block; skip those and keep real user text.
                    guard !t.hasPrefix("<"), let clean = UsageParser.cleanTitle(&t) else { continue }
                    titleByID[sid] = clean
                }
            }
        }
        sqlite3_finalize(stmt); stmt = nil

        // Usage ledger. One row per LLM call with model, tokens and (optionally) cost. Goose's own CLI uses this table
        // for its "/cost" command, so taking it as ground truth matches what the user sees there.
        var rows: [UsageRow] = []
        var costByID: [String: Double] = [:], tokensByID: [String: Int] = [:]
        let ledgerSQL = """
        SELECT session_id, created_timestamp, COALESCE(model, ''), COALESCE(input_tokens, 0), COALESCE(output_tokens, 0),
               COALESCE(cache_read_tokens, 0), COALESCE(cache_write_tokens, 0), cost
        FROM usage_ledger
        WHERE COALESCE(is_compaction, 0) = 0
        """
        if sqlite3_prepare_v2(db, ledgerSQL, -1, &stmt, nil) == SQLITE_OK {
            while sqlite3_step(stmt) == SQLITE_ROW {
                let sid = text(stmt, 0)
                let ts = Date(timeIntervalSince1970: TimeInterval(sqlite3_column_int64(stmt, 1)))
                let model = text(stmt, 2)
                let input = Int(sqlite3_column_int64(stmt, 3)), output = Int(sqlite3_column_int64(stmt, 4))
                let cr = Int(sqlite3_column_int64(stmt, 5)), cw = Int(sqlite3_column_int64(stmt, 6))
                let cost = sqlite3_column_type(stmt, 7) == SQLITE_NULL ? 0 : sqlite3_column_double(stmt, 7)
                guard input + output + cr + cw > 0 else { continue }

                let provider = sess[sid]?.provider ?? ""
                let dir = sess[sid]?.workingDir ?? ""
                let fullModel = provider.isEmpty || model.contains("/") ? model : "\(provider)/\(model)"

                firstByID[sid] = min(firstByID[sid] ?? .distantFuture, ts)
                lastByID[sid] = max(lastByID[sid] ?? .distantPast, ts)

                let row = UsageRow(
                    agent: .goose,
                    day: Calendar.current.startOfDay(for: ts),
                    model: fullModel,
                    project: UsageParser.project(from: dir),
                    session: sid,
                    input: input, output: output, cacheRead: cr, cacheWrite: cw,
                    costOverride: cost > 0 ? cost : nil)
                rows.append(row)
                costByID[sid, default: 0] += row.cost
                tokensByID[sid, default: 0] += row.tokens
            }
        }
        sqlite3_finalize(stmt)

        let dbSize = ((try? FileManager.default.attributesOfItem(atPath: dbPath)[.size]) as? Int64) ?? 0
        let totalSessions = max(sess.count, 1)
        var out: [SessionInfo] = []
        for (id, g) in sess {
            guard let first = firstByID[id], let last = lastByID[id] else { continue }
            out.append(SessionInfo(
                file: "\(dbPath)#\(id)",
                sessionID: id,
                agent: .goose,
                title: titleByID[id] ?? (g.name.isEmpty ? "Goose session" : g.name),
                cwd: g.workingDir,
                project: UsageParser.project(from: g.workingDir),
                first: first, last: last,
                cost: costByID[id] ?? 0,
                tokens: tokensByID[id] ?? 0,
                bytes: Int64(Double(dbSize) / Double(totalSessions))))
        }
        return (rows, out)
    }

    private static func text(_ stmt: OpaquePointer?, _ col: Int32) -> String {
        guard let c = sqlite3_column_text(stmt, col) else { return "" }
        return String(cString: c)
    }
}

enum GooseAdapter: AgentAdapter {
    static let id = "goose"
    static var signaturePath: String? { GooseUsage.dbPath }
    static func load() -> ([UsageRow], [SessionInfo]) { GooseUsage.load() }
}
