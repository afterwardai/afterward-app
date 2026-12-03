import Foundation
import SQLite3

/// Reads Oh My Pi's local stores under `~/.omp`.
///
/// OMP has two layouts and a user can have both:
///   A) per-profile: `~/.omp/profiles/<profile>/agent/` — one agent folder per profile (this machine has "liquid");
///   B) global:      `~/.omp/agent/`.
/// Each agent folder may contain `agent.db` (token/cost ledger) and `history.db` (prompt history + session titles).
/// We enumerate the profiles, add the global folder, dedupe by resolved path and read every pair we find.
///
/// `agent.db` holds:
///   - `client_usage(recorded_at, install_id, app, provider, model, requests, input_tokens, output_tokens,
///     cache_read_tokens, cache_write_tokens, cost_usd)` — the real token ledger, and the only table with spend.
///   - `model_usage(model_key, last_used_at)` — last-use timestamps only, no counts. Deliberately not read: a
///     timestamp cannot become a usage row without inventing tokens for it.
///   - `usage_history(...)` — subscription limit snapshots (`used_fraction`, `resets_at`), not token usage. Ignored.
/// On this machine `client_usage` is empty (this install never wrote the ledger), so the happy path is covered by a
/// synthetic database in `OMPSessionParserTests`. The schema is not guessed: it was read from `.schema`.
///
/// `history.db` holds `history(prompt, created_at, cwd, session_id, use_count)`, `session_titles(session_id, title)`
/// and `session_recaps(...)`. This is the human-visible activity: one `SessionInfo` per `session_id`, titled from
/// `session_titles` and timed from the `created_at` range of that session's prompts.
///
/// Honest numbers: `client_usage` has no session id, so its rows cannot be attributed to a session. Sessions are
/// therefore emitted with zero cost and zero tokens rather than a fabricated share of the ledger. The ledger rows
/// become `UsageRow`s keyed by a model+day bucket, which is the only grouping the table actually supports.
///
/// Timestamps: `history.db` stores Unix seconds. `agent.db` writes seconds in some versions and milliseconds in
/// others, so every timestamp goes through `date(from:)`, which picks the unit by magnitude. Without that, a
/// millisecond value read as seconds lands the whole session list in 1970.
enum OMPUsage {
    /// Roots the adapter walks when no test hook overrides them. Tests point this at a fixture tree.
    static var ompRoot: String { OMPUsageTestHook.overrideRoot ?? "\(home)/.omp" }

    /// The `agent` folders we would read, deduped by resolved path. Per-profile folders first (they are the ones a
    /// user with profiles actually writes), then the global folder. A profile that symlinks to the global folder
    /// collapses to one entry here.
    static func agentDirs() -> [String] {
        let fm = FileManager.default
        let root = ompRoot
        var out: [String] = []
        var seen = Set<String>()

        func add(_ dir: String) {
            var isDir: ObjCBool = false
            guard fm.fileExists(atPath: dir, isDirectory: &isDir), isDir.boolValue else { return }
            let key = URL(fileURLWithPath: dir).resolvingSymlinksInPath().path
            guard seen.insert(key).inserted else { return }
            out.append(dir)
        }

        if let profiles = try? fm.contentsOfDirectory(atPath: "\(root)/profiles") {
            for profile in profiles.sorted() { add("\(root)/profiles/\(profile)/agent") }
        }
        add("\(root)/agent")
        return out
    }

    static func load() -> ([UsageRow], [SessionInfo]) {
        var rows: [UsageRow] = []
        var sessions: [SessionInfo] = []
        for dir in agentDirs() {
            // The ledger contributes rows only; it has no session id, so it adds no sessions (see readUsage).
            rows += readUsage("\(dir)/agent.db")
            sessions += readHistory("\(dir)/history.db")
        }
        // Deterministic output: the same store parsed twice must give the same order.
        sessions.sort { ($0.last, $0.sessionID) > ($1.last, $1.sessionID) }
        return (rows, sessions)
    }

    /// Picks seconds vs milliseconds by magnitude. Real values sit near 1.79e9 for seconds and 1.79e12 for millis,
    /// so anything at or above 1e11 cannot be a plausible second count for this century.
    static func date(from value: Int64) -> Date? {
        guard value > 0 else { return nil }
        let seconds = value >= 100_000_000_000 ? Double(value) / 1000 : Double(value)
        // Reject anything outside a sane window rather than turning it into a 1970 or year-56000 session.
        guard seconds > 946_684_800, seconds < 4_102_444_800 else { return nil }
        return Date(timeIntervalSince1970: seconds)
    }

    // MARK: - agent.db

    /// One `UsageRow` per `client_usage` row that carries tokens. The table has no session id, so the row's `session`
    /// is the model+day bucket it belongs to: that keeps it stable and honest instead of pretending we know which
    /// conversation spent it. `cost_usd` is OMP's own figure, so it rides along as `costOverride`.
    private static func readUsage(_ path: String) -> [UsageRow] {
        guard FileManager.default.fileExists(atPath: path) else { return [] }
        var db: OpaquePointer?
        guard sqlite3_open_v2(path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else { return [] }
        defer { sqlite3_close(db) }

        let sql = """
        SELECT recorded_at, provider, model, input_tokens, output_tokens,
               cache_read_tokens, cache_write_tokens, cost_usd
        FROM client_usage
        """
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK else { return [] }
        defer { sqlite3_finalize(stmt) }

        var rows: [UsageRow] = []
        while sqlite3_step(stmt) == SQLITE_ROW {
            guard sqlite3_column_type(stmt, 0) != SQLITE_NULL,
                  let when = date(from: sqlite3_column_int64(stmt, 0)) else { continue }
            let provider = text(stmt, 1), model = text(stmt, 2)
            let input = Int(sqlite3_column_int64(stmt, 3))
            let output = Int(sqlite3_column_int64(stmt, 4))
            let cacheRead = Int(sqlite3_column_int64(stmt, 5))
            let cacheWrite = Int(sqlite3_column_int64(stmt, 6))
            // Zero-token rows carry no spend signal (OMP writes them for failed or cached-only calls); skipping them
            // keeps the token charts free of empty bars.
            guard input + output + cacheRead + cacheWrite > 0 else { continue }
            let cost = sqlite3_column_type(stmt, 7) == SQLITE_NULL ? 0 : sqlite3_column_double(stmt, 7)
            let day = Calendar.current.startOfDay(for: when)

            // The table records provider and model separately; keep both so ModelPricing can match the family and the
            // model-mix breakdown can tell liquid/auto from a direct provider.
            let fullModel = provider.isEmpty || model.contains("/") ? model : "\(provider)/\(model)"
            rows.append(UsageRow(
                agent: .omp,
                day: day,
                model: fullModel.isEmpty ? "omp" : fullModel,
                // `client_usage` has no cwd, so there is no project to attribute. Empty, not "unknown": the chart's
                // project breakdown should show a gap rather than a fake folder name.
                project: "",
                session: "omp-\(model)-\(Int(day.timeIntervalSince1970))",
                input: input, output: output, cacheRead: cacheRead, cacheWrite: cacheWrite,
                costOverride: cost > 0 ? cost : nil))
        }
        rows.sort { ($0.day, $0.model) < ($1.day, $1.model) }
        return rows
    }

    // MARK: - history.db

    /// One `SessionInfo` per `session_id` in `history`. Titles come from `session_titles` and fall back to the first
    /// prompt of the session; cwd comes from the session's own prompts. Cost and tokens stay at zero: nothing on disk
    /// links a `client_usage` row to a session id, so any per-session spend here would be invented.
    private static func readHistory(_ path: String) -> [SessionInfo] {
        guard FileManager.default.fileExists(atPath: path) else { return [] }
        var db: OpaquePointer?
        guard sqlite3_open_v2(path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else { return [] }
        defer { sqlite3_close(db) }

        struct AC {
            var cwd = ""
            var first: Date?
            var last: Date?
            var firstPrompt = ""
        }
        var bySession: [String: AC] = [:]

        // `history` rows are the prompts. A NULL or empty session_id is a prompt we cannot attribute; skipping it is
        // better than bucketing unrelated prompts under one fake session.
        var stmt: OpaquePointer?
        let sql = "SELECT COALESCE(session_id, ''), COALESCE(prompt, ''), created_at, COALESCE(cwd, '') FROM history"
        if sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK {
            while sqlite3_step(stmt) == SQLITE_ROW {
                let sid = text(stmt, 0)
                guard !sid.isEmpty, let when = date(from: sqlite3_column_int64(stmt, 2)) else { continue }
                let prompt = text(stmt, 1), cwd = text(stmt, 3)
                var acc = bySession[sid] ?? AC()
                if acc.cwd.isEmpty, !cwd.isEmpty { acc.cwd = cwd }
                // Keep the earliest prompt as the fallback title. The query has no ORDER BY, so compare timestamps
                // rather than trusting row order.
                if acc.firstPrompt.isEmpty || (acc.first.map { when < $0 } ?? true) { acc.firstPrompt = prompt }
                acc.first = min(acc.first ?? when, when)
                acc.last = max(acc.last ?? when, when)
                bySession[sid] = acc
            }
        }
        sqlite3_finalize(stmt); stmt = nil
        guard !bySession.isEmpty else { return [] }

        // Titles are the name OMP shows in its own picker, so they beat the first prompt when both exist.
        var titles: [String: String] = [:]
        if sqlite3_prepare_v2(db, "SELECT session_id, title FROM session_titles", -1, &stmt, nil) == SQLITE_OK {
            while sqlite3_step(stmt) == SQLITE_ROW {
                let sid = text(stmt, 0), title = text(stmt, 1)
                guard !sid.isEmpty, !title.isEmpty else { continue }
                titles[sid] = title
            }
        }
        sqlite3_finalize(stmt)

        // Per-session share of the DB, so the Sessions page's storage column is not all zeroes. It is a share of the
        // file, not a measurement of one session; the same approach the other DB-backed adapters use.
        let dbSize = ((try? FileManager.default.attributesOfItem(atPath: path)[.size]) as? Int64) ?? 0
        let share = Int64(Double(dbSize) / Double(max(bySession.count, 1)))

        var out: [SessionInfo] = []
        out.reserveCapacity(bySession.count)
        for (sid, acc) in bySession {
            guard let first = acc.first, let last = acc.last else { continue }
            var title = titles[sid] ?? ""
            if title.isEmpty, var p = acc.firstPrompt.isEmpty ? nil : acc.firstPrompt {
                p = p.trimmingCharacters(in: .whitespacesAndNewlines)
                if !p.hasPrefix("<") { title = UsageParser.cleanTitle(&p) ?? "" }
            }
            out.append(SessionInfo(
                file: "\(path)#\(sid)",
                sessionID: sid,
                agent: .omp,
                title: title.isEmpty ? "Oh My Pi session" : title,
                cwd: acc.cwd,
                project: UsageParser.project(from: acc.cwd),
                first: first, last: last,
                // Nothing on disk attributes tokens or spend to a session id. Zero here is the honest value.
                cost: 0,
                tokens: 0,
                bytes: share))
        }
        return out
    }

    private static func text(_ stmt: OpaquePointer?, _ col: Int32) -> String {
        guard sqlite3_column_type(stmt, col) != SQLITE_NULL, let c = sqlite3_column_text(stmt, col) else { return "" }
        return String(cString: c)
    }
}

enum OMPAdapter: AgentAdapter {
    static let id = "omp"
    /// Several databases across profiles and the global folder; no single file's mtime represents the store.
    static var signaturePath: String? { nil }
    static func load() -> ([UsageRow], [SessionInfo]) { OMPUsage.load() }
}

/// Testing hook: lets tests point `OMPUsage.ompRoot` at a fixture tree. Not used outside tests.
enum OMPUsageTestHook {
    nonisolated(unsafe) static var overrideRoot: String?
}
