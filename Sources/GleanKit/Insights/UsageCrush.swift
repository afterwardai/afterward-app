import Foundation
import SQLite3

/// Reads Crush's per-project stores, discovered through its registry at `~/.local/share/crush/projects.json`.
///
/// Crush does not keep one global database. `~/.local/share/crush/` holds `providers.json`, `hyper.json` and
/// `projects.json`; the transcripts live in each project's own folder. `projects.json` looks like:
///
///   {"projects":[{"path":"/abs/project","data_dir":"/abs/project/.crush",
///                 "last_accessed":"2026-11-03T03:50:32.825546Z"}]}
///
/// **The inner schema is unverified.** On this machine the one registered project points at a directory that no
/// longer exists, so there was nothing real to read and the shape below cannot be confirmed against live data. Crush's
/// format is also documented as version-dependent. The reader is therefore a defensive probe rather than a fixed
/// query: it lists the tables in each project's database, looks for one with a plausible session shape, and picks
/// columns by name from `PRAGMA table_info` instead of assuming positions. When a real Crush store exists and keeps
/// `sessions`/`messages` shaped roughly as guessed here, this should pick it up without a code change; when it does
/// not, the project still shows up as a session instead of being silently dropped.
///
/// No `UsageRow` is ever produced. Crush's usage columns, if they exist at all, are unknown and version-dependent, so
/// emitting tokens or cost would be a guess. Sessions carry zero spend; the catalog note says so.
enum CrushUsage {
    static var shareRoot: String { CrushUsageTestHook.overrideRoot ?? "\(home)/.local/share/crush" }

    /// Registry file listing the projects Crush knows about.
    static var registryPath: String { "\(shareRoot)/projects.json" }

    /// A project entry from `projects.json`. `dataDir` is where Crush writes its own files for that project.
    struct Project {
        let path: String
        let dataDir: String
        let lastAccessed: Date?
    }

    /// Reads the registry and keeps only entries whose `data_dir` still exists, since a project that was deleted or
    /// moved has nothing left to read. A missing or malformed registry is not an error: it means Crush is not set up
    /// here, so there is nothing to report.
    static func projects() -> [Project] {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: registryPath)),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let entries = root["projects"] as? [[String: Any]] else { return [] }
        let fm = FileManager.default
        var out: [Project] = []
        var seen = Set<String>()
        for entry in entries {
            let path = (entry["path"] as? String) ?? ""
            let dataDir = (entry["data_dir"] as? String) ?? (path.isEmpty ? "" : "\(path)/.crush")
            guard !dataDir.isEmpty else { continue }
            var isDir: ObjCBool = false
            guard fm.fileExists(atPath: dataDir, isDirectory: &isDir), isDir.boolValue else { continue }
            let resolved = URL(fileURLWithPath: dataDir).resolvingSymlinksInPath().path
            guard seen.insert(resolved).inserted else { continue }
            let last = (entry["last_accessed"] as? String).flatMap { FastDate.parse($0) }
            out.append(Project(path: path.isEmpty ? dataDir : path, dataDir: dataDir, lastAccessed: last))
        }
        return out
    }

    static func load() -> ([UsageRow], [SessionInfo]) {
        var sessions: [SessionInfo] = []
        for project in projects() {
            let fromDB = readStore(project)
            if fromDB.isEmpty {
                // Nothing recognisable in the database (or there isn't one). Still surface the project so the user
                // sees Crush activity; it is the honest fallback, not a fabricated session.
                sessions += fallbackSessions(project)
            } else {
                sessions += fromDB
            }
        }
        sessions.sort { ($0.last, $0.sessionID) > ($1.last, $1.sessionID) }
        // No rows: Crush's token/cost storage is unverified, so spend is never invented here.
        return ([], sessions)
    }

    // MARK: - Defensive probe

    /// Candidate database filenames, most likely first. Crush's log is commonly `crush.db`; the rest are the names a
    /// SQLite-backed agent with a per-project folder plausibly uses. Probing a short list beats a recursive walk that
    /// might pick up a `.crush`-adjacent database belonging to something else.
    private static let dbNames = ["crush.db", "crush.sqlite", "crush.sqlite3", "sessions.db", "session.db", "data.db"]

    /// Tables that hold one row per message rather than one per session. A column-name probe would otherwise mistake
    /// them for the session list, because they carry `session_id` plus a timestamp — and every message would become a
    /// session.
    private static let childTableNames: Set<String> = [
        "messages", "message", "parts", "part", "events", "event", "turns", "turn", "blocks", "blobs", "files",
        "attachments", "usage", "usage_ledger", "logs", "history", "kv", "meta",
    ]

    /// Databases directly inside the project's data dir, plus one level down (some versions nest a store folder).
    private static func dbPaths(_ project: Project) -> [String] {
        let fm = FileManager.default
        var out: [String] = []
        for name in dbNames {
            let p = "\(project.dataDir)/\(name)"
            if fm.fileExists(atPath: p) { out.append(p) }
        }
        if let children = try? fm.contentsOfDirectory(atPath: project.dataDir) {
            for child in children.sorted() {
                let dir = "\(project.dataDir)/\(child)"
                var isDir: ObjCBool = false
                guard fm.fileExists(atPath: dir, isDirectory: &isDir), isDir.boolValue else { continue }
                for name in dbNames where fm.fileExists(atPath: "\(dir)/\(name)") { out.append("\(dir)/\(name)") }
            }
        }
        return out
    }

    /// Looks inside one project's store. Returns `[]` when there is no database, the database cannot be opened
    /// read-only, or no table has a session shape we recognise.
    private static func readStore(_ project: Project) -> [SessionInfo] {
        var out: [SessionInfo] = []
        for path in dbPaths(project) {
            guard let db = openReadOnly(path) else { continue }
            defer { sqlite3_close(db) }
            let tables = tableNames(db)
            // A table literally called `sessions` is the strong signal. Failing that, accept a session-shaped table
            // that is not one we already know to be a child table: anything carrying `session_id` is a *messages*
            // style table (many rows per session), so treating it as the session list would turn every message into
            // a separate session.
            let sessionTable = tables.first { $0.lowercased() == "sessions" }
                ?? tables.first { name in
                    guard !childTableNames.contains(name.lowercased()) else { return false }
                    return isSessionShaped(db, name) && !columns(db, name).contains("session_id")
                }
            if let sessionTable {
                out += readSessions(db, table: sessionTable, path: path, project: project)
            }
            if out.isEmpty, let messagesTable = tables.first(where: { $0.lowercased() == "messages" }) {
                out += sessionsFromMessages(db, table: messagesTable, path: path, project: project)
            }
            if !out.isEmpty { break }
        }
        return out
    }

    private static func openReadOnly(_ path: String) -> OpaquePointer? {
        var db: OpaquePointer?
        // Read-only, and never create: a live Crush owns this file. A missing file with READONLY fails cleanly.
        guard sqlite3_open_v2(path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else {
            if let db { sqlite3_close(db) }
            return nil
        }
        return db
    }

    private static func tableNames(_ db: OpaquePointer?) -> [String] {
        var stmt: OpaquePointer?
        let sql = "SELECT name FROM sqlite_master WHERE type = 'table'"
        guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK else { return [] }
        defer { sqlite3_finalize(stmt) }
        var names: [String] = []
        while sqlite3_step(stmt) == SQLITE_ROW {
            // Skip SQLite's own bookkeeping and the FTS shadow tables a full-text index leaves behind.
            guard let c = sqlite3_column_text(stmt, 0) else { continue }
            let name = String(cString: c)
            if name.hasPrefix("sqlite_") || name.contains("_fts") { continue }
            names.append(name)
        }
        return names
    }

    /// Column names of a table, lowercased, so callers can pick fields by name rather than by position.
    private static func columns(_ db: OpaquePointer?, _ table: String) -> Set<String> {
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(db, "PRAGMA table_info(\(quoted(table)))", -1, &stmt, nil) == SQLITE_OK else { return [] }
        defer { sqlite3_finalize(stmt) }
        var out = Set<String>()
        while sqlite3_step(stmt) == SQLITE_ROW {
            if let c = sqlite3_column_text(stmt, 1) { out.insert(String(cString: c).lowercased()) }
        }
        return out
    }

    /// A session table has an id and at least one of a title or a timestamp. That is deliberately loose: Crush's
    /// actual column names are unknown, and the point of the probe is to notice a table that behaves like sessions.
    private static func isSessionShaped(_ db: OpaquePointer?, _ table: String) -> Bool {
        let cols = columns(db, table)
        guard cols.contains("id") || cols.contains("session_id") else { return false }
        return cols.contains("title") || cols.contains("created_at") || cols.contains("created")
            || cols.contains("updated_at") || cols.contains("timestamp")
    }

    /// Reads a sessions-shaped table using whichever of the usual column names it has. Missing columns fall back to
    /// values derived from the session id and the project, never to invented numbers.
    private static func readSessions(_ db: OpaquePointer?, table: String, path: String, project: Project) -> [SessionInfo] {
        let cols = columns(db, table)
        func pick(_ candidates: [String]) -> String? { candidates.first { cols.contains($0) } }

        let idCol = pick(["id", "session_id", "sessionid", "uuid"])
        guard let idCol else { return [] }
        let titleCol = pick(["title", "name", "summary"])
        let cwdCol = pick(["cwd", "working_dir", "directory", "path", "project_path"])
        let createdCol = pick(["created_at", "created", "createdat", "started_at", "timestamp", "time"])
        let updatedCol = pick(["updated_at", "updated", "updatedat", "last_activity", "last_accessed", "modified_at"])

        // Build the projection with only the columns the table actually has; every expression COALESCEs to a string
        // so a NULL never reaches the Swift side as a missing column.
        var exprs = ["CAST(\(quoted(idCol)) AS TEXT)"]
        for col in [titleCol, cwdCol].compactMap({ $0 }) { exprs.append("COALESCE(CAST(\(quoted(col)) AS TEXT), '')") }
        for col in [createdCol, updatedCol].compactMap({ $0 }) { exprs.append("COALESCE(CAST(\(quoted(col)) AS TEXT), '')") }
        let sql = "SELECT \(exprs.joined(separator: ", ")) FROM \(quoted(table)) LIMIT 5000"

        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK else { return [] }
        defer { sqlite3_finalize(stmt) }

        let dbSize = ((try? FileManager.default.attributesOfItem(atPath: path)[.size]) as? Int64) ?? 0
        var out: [SessionInfo] = []
        var index = 1
        while sqlite3_step(stmt) == SQLITE_ROW {
            let id = text(stmt, 0)
            guard !id.isEmpty else { index += 1; continue }
            // Column 0 is the id; the rest follow in projection order, so only the columns actually selected may
            // consume a slot. Deriving the ordinal from the same optionals that built the projection keeps the two in
            // step even when a Crush version is missing one of these fields.
            var cursor: Int32 = 1
            func take(_ present: Bool) -> String {
                guard present else { return "" }
                defer { cursor += 1 }
                return text(stmt, cursor)
            }
            let title = take(titleCol != nil)
            let cwd = take(cwdCol != nil)
            let created = take(createdCol != nil)
            let updated = take(updatedCol != nil)

            let first = timestamp(created) ?? timestamp(updated) ?? project.lastAccessed ?? mtime(path) ?? Date()
            let last = timestamp(updated) ?? project.lastAccessed ?? first
            let dir = cwd.isEmpty ? project.path : cwd
            var name = title.trimmingCharacters(in: .whitespacesAndNewlines)
            if name.isEmpty { name = "Crush session \(index)" }
            out.append(SessionInfo(
                file: "\(path)#\(id)",
                sessionID: id,
                agent: .crush,
                title: String(name.prefix(100)),
                cwd: dir,
                project: UsageParser.project(from: dir),
                first: first, last: last,
                cost: 0, tokens: 0,      // no verified token storage; see the type comment
                bytes: Int64(Double(dbSize) / Double(max(1, index)))))
            index += 1
        }
        return out
    }

    /// Fallback for a store with `messages` but no sessions table: group messages by whichever session id column
    /// exists and summarise them. Only used when `readSessions` found nothing.
    private static func sessionsFromMessages(_ db: OpaquePointer?, table: String,
                                             path: String, project: Project) -> [SessionInfo] {
        let cols = columns(db, table)
        let idCandidates = ["session_id", "sessionid", "session", "chat_id"]
        guard let idCol = idCandidates.first(where: { cols.contains($0) }) else { return [] }
        let tsCol = ["created_at", "timestamp", "created", "time"].first { cols.contains($0) }
        let id = "CAST(\(quoted(idCol)) AS TEXT)"
        let sql = tsCol == nil
            ? "SELECT \(id), COUNT(*) FROM \(quoted(table)) GROUP BY 1 LIMIT 5000"
            : """
              SELECT \(id), COUNT(*), MIN(CAST(\(quoted(tsCol!)) AS TEXT)), MAX(CAST(\(quoted(tsCol!)) AS TEXT))
              FROM \(quoted(table)) GROUP BY 1 LIMIT 5000
              """
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK else { return [] }
        defer { sqlite3_finalize(stmt) }
        var out: [SessionInfo] = []
        while sqlite3_step(stmt) == SQLITE_ROW {
            let id = text(stmt, 0)
            guard !id.isEmpty else { continue }
            let first = stmtColumn(stmt, 2).flatMap(timestamp) ?? project.lastAccessed ?? mtime(path) ?? Date()
            let last = stmtColumn(stmt, 3).flatMap(timestamp) ?? first
            out.append(SessionInfo(
                file: "\(path)#\(id)", sessionID: id, agent: .crush,
                title: "Crush session",     // no title column on the messages table
                cwd: project.path,
                project: UsageParser.project(from: project.path),
                first: first, last: last, cost: 0, tokens: 0, bytes: 0))
        }
        return out
    }

    /// A session entry for a project whose store we could not read: the project itself, timed by `last_accessed`.
    private static func fallbackSessions(_ project: Project) -> [SessionInfo] {
        let when = project.lastAccessed ?? mtime(project.dataDir) ?? Date()
        let name = (project.path as NSString).lastPathComponent
        return [SessionInfo(
            file: "\(project.dataDir)#project",
            sessionID: project.path,
            agent: .crush,
            title: name.isEmpty ? "Crush project" : name,
            cwd: project.path,
            project: UsageParser.project(from: project.path),
            first: when, last: when,
            cost: 0, tokens: 0,
            bytes: folderBytes(project.dataDir))]
    }

    // MARK: - Helpers

    /// Timestamps arrive as either ISO strings or epoch numbers depending on the version, and epochs come in seconds
    /// or milliseconds. Try ISO first, then pick the unit by magnitude like `OMPUsage.date(from:)` does.
    private static func timestamp(_ s: String) -> Date? {
        let t = s.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty else { return nil }
        if let d = FastDate.parse(t) { return d }
        guard let v = Int64(t), v > 0 else { return nil }
        let seconds = v >= 100_000_000_000 ? Double(v) / 1000 : Double(v)
        guard seconds > 946_684_800, seconds < 4_102_444_800 else { return nil }
        return Date(timeIntervalSince1970: seconds)
    }

    private static func text(_ stmt: OpaquePointer?, _ col: Int32) -> String {
        guard sqlite3_column_type(stmt, col) != SQLITE_NULL, let c = sqlite3_column_text(stmt, col) else { return "" }
        return String(cString: c)
    }

    private static func stmtColumn(_ stmt: OpaquePointer?, _ col: Int32) -> String? {
        let s = text(stmt, col)
        return s.isEmpty ? nil : s
    }

    /// Identifier quoting for schema names read out of the database itself. Doubling embedded quotes keeps a hostile
    /// or merely odd table/column name from breaking (or injecting into) the probe query.
    private static func quoted(_ name: String) -> String {
        "\"\(name.replacingOccurrences(of: "\"", with: "\"\""))\""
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

enum CrushAdapter: AgentAdapter {
    static let id = "crush"
    /// One store per project, discovered through projects.json; no single file summarises them.
    static var signaturePath: String? { nil }
    static func load() -> ([UsageRow], [SessionInfo]) { CrushUsage.load() }
}

/// Testing hook: points `CrushUsage.shareRoot` at a fixture tree. Not used outside tests.
enum CrushUsageTestHook {
    nonisolated(unsafe) static var overrideRoot: String?
}
