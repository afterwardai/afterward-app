import Foundation
import SQLite3
import Testing
@testable import AfterwardKit

/// OMP keeps two SQLite stores per profile: `agent.db` (the token/cost ledger) and `history.db` (prompts, titles).
/// On a real machine the ledger may be empty, so the happy path is exercised against synthetic databases built here
/// with the real schema. `.serialized` because the adapter reads a shared test hook.
@Suite("OMP reader over agent.db and history.db", .serialized)
struct OMPSessionParserTests {
    // Timestamps from a real history.db on this machine: seconds, around 1.79e9.
    private static let secA: Int64 = 1_791_801_860      // prompt 1 of session A
    private static let secA2: Int64 = 1_791_802_000     // prompt 2 of session A
    private static let secB: Int64 = 1_795_751_741      // the only prompt of session B
    /// The same instant as `secA` written the millisecond way, which is what some OMP builds write into client_usage.
    private static var millisA: Int64 { secA * 1000 }

    // MARK: happy path

    @Test func readsLedgerRowsAndHistorySessions() throws {
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        try Fixture.writeAgentDB(root, rows: [
            // Milliseconds on purpose: OMP writes epoch millis in some builds, and reading them as seconds is exactly
            // the bug that would put every row in 1970.
            (recordedAt: Self.millisA, provider: "liquid", model: "liquid.auto",
             input: 1000, output: 200, cacheRead: 5000, cacheWrite: 100, cost: 0.42),
            // Seconds, and no recorded cost, so the row must fall back to ModelPricing instead of claiming $0.
            (recordedAt: Self.secB, provider: "liquid", model: "claude-opus-4-8",
             input: 2000, output: 300, cacheRead: 0, cacheWrite: 0, cost: 0),
            // A row with no tokens at all must not become a chart bar.
            (recordedAt: Self.secB, provider: "liquid", model: "ghost-model",
             input: 0, output: 0, cacheRead: 0, cacheWrite: 0, cost: 0),
        ])
        try Fixture.writeHistoryDB(root,
            prompts: [
                (session: "sess-a", prompt: "summarize to me recent AX changes", at: Self.secA, cwd: "/Users/tester/code/alpha"),
                (session: "sess-a", prompt: "are there any significant PRs?", at: Self.secA2, cwd: "/Users/tester/code/alpha"),
                (session: "sess-b", prompt: "what is the diff between omp and pi", at: Self.secB, cwd: "/Users/tester/code/beta"),
                // A prompt with no session id cannot be attributed to anything; it must be skipped, not bucketed.
                (session: "", prompt: "orphan prompt", at: Self.secB, cwd: "/Users/tester/code/beta"),
            ],
            titles: [("sess-a", "HERDR: Guide herdr.dev usage")])

        let (rows, sessions) = withOverriddenRoot(root) { OMPUsage.load() }

        // Ledger: two token rows, one per distinct model/day.
        #expect(rows.count == 2)
        let first = try #require(rows.first)
        #expect(first.agent == .omp)
        #expect(first.model == "liquid/liquid.auto")
        #expect(first.input == 1000)
        #expect(first.output == 200)
        #expect(first.cacheRead == 5000)
        #expect(first.cacheWrite == 100)
        // OMP's own dollar figure rides along verbatim.
        #expect(first.costOverride == 0.42)
        #expect(first.day == Calendar.current.startOfDay(for: Date(timeIntervalSince1970: TimeInterval(Self.secA))))
        // The row is bucketed per model+day because client_usage has no session id; it must be stable between loads.
        #expect(first.session == "omp-liquid.auto-\(Int(first.day.timeIntervalSince1970))")

        let second = try #require(rows.last)
        #expect(second.model == "liquid/claude-opus-4-8")
        #expect(second.costOverride == nil, "no recorded cost must stay nil so the UI can estimate")
        #expect(second.day > first.day)

        // History: one session per session_id.
        #expect(sessions.count == 2)
        let newest = try #require(sessions.first)     // sorted by last activity, newest first
        #expect(newest.sessionID == "sess-b")
        #expect(newest.agent == .omp)
        // No session_titles row, so the first prompt is the fallback title.
        #expect(newest.title == "what is the diff between omp and pi")
        #expect(newest.cwd == "/Users/tester/code/beta")
        #expect(newest.project == "beta")
        #expect(newest.first == Date(timeIntervalSince1970: TimeInterval(Self.secB)))
        #expect(newest.last == newest.first)

        let older = try #require(sessions.last)
        #expect(older.sessionID == "sess-a")
        #expect(older.title == "HERDR: Guide herdr.dev usage", "session_titles wins over the prompt")
        #expect(older.project == "alpha")
        #expect(older.first == Date(timeIntervalSince1970: TimeInterval(Self.secA)))
        #expect(older.last == Date(timeIntervalSince1970: TimeInterval(Self.secA2)))
        // Nothing on disk links a ledger row to a session id, so per-session spend stays zero rather than guessed.
        #expect(older.cost == 0)
        #expect(older.tokens == 0)
        #expect(newest.cost == 0)
        #expect(newest.tokens == 0)
        // DB-backed sessions expose the database, not a per-session file.
        #expect(older.file == "\(root)/profiles/liquid/agent/history.db#sess-a")
        #expect(older.isDBBacked)
    }

    @Test func readsBothProfileAndGlobalLayouts() throws {
        // Layout A: ~/.omp/profiles/<profile>/agent. Layout B: ~/.omp/agent. Both must contribute.
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        try Fixture.writeHistoryDB(root, prompts: [
            (session: "profile-session", prompt: "from a profile", at: Self.secA, cwd: "/Users/tester/code/alpha"),
        ], titles: [], profile: "liquid")
        try Fixture.writeHistoryDB(root, prompts: [
            (session: "global-session", prompt: "from the global agent folder", at: Self.secB, cwd: "/Users/tester/code/beta"),
        ], titles: [], profile: nil)

        let (_, sessions) = withOverriddenRoot(root) { OMPUsage.load() }
        #expect(Set(sessions.map(\.sessionID)) == ["profile-session", "global-session"])
    }

    @Test func dedupesProfileAndGlobalPointingAtTheSameFolder() throws {
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        // A symlinked profile folder resolves to the global one, so the same DB must not be read twice.
        let global = try Fixture.writeHistoryDB(root, prompts: [
            (session: "only-session", prompt: "one prompt", at: Self.secA, cwd: "/Users/tester/code/alpha"),
        ], titles: [], profile: nil)
        let link = "\(root)/profiles/linked/agent"
        try FileManager.default.createDirectory(atPath: (link as NSString).deletingLastPathComponent,
                                                withIntermediateDirectories: true)
        let target = (global as NSString).deletingLastPathComponent
        try FileManager.default.createSymbolicLink(atPath: link, withDestinationPath: target)

        let (_, sessions) = withOverriddenRoot(root) { OMPUsage.load() }
        #expect(sessions.count == 1)
    }

    // MARK: empty / missing stores

    @Test func missingRootReturnsNothing() throws {
        let root = NSTemporaryDirectory() + "/omp-absent-\(UUID().uuidString)"
        let (rows, sessions) = withOverriddenRoot(root) { OMPUsage.load() }
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func emptyDatabasesReturnNothing() throws {
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        // Real schema, zero rows: exactly this machine's state.
        try Fixture.writeAgentDB(root, rows: [])
        try Fixture.writeHistoryDB(root, prompts: [], titles: [])
        let (rows, sessions) = withOverriddenRoot(root) { OMPUsage.load() }
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func garbageDatabaseIsIgnored() throws {
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        let dir = "\(root)/profiles/liquid/agent"
        try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        // Not a database at all: the read-only open or the first prepare must fail without throwing or crashing.
        try Data("this is not sqlite".utf8).write(to: URL(fileURLWithPath: "\(dir)/agent.db"))
        try Data("neither is this".utf8).write(to: URL(fileURLWithPath: "\(dir)/history.db"))
        let (rows, sessions) = withOverriddenRoot(root) { OMPUsage.load() }
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    // MARK: the timestamp unit helper

    @Test func timestampHelperPicksSecondsOrMillisecondsByMagnitude() throws {
        let expected = Date(timeIntervalSince1970: TimeInterval(Self.secA))
        #expect(OMPUsage.date(from: Self.secA) == expected)
        #expect(OMPUsage.date(from: Self.millisA) == expected)
        // Both units land in 2026: not 1970 (millis read as seconds) and not the year 56000 (the reverse).
        let millis = try #require(OMPUsage.date(from: Self.millisA))
        let seconds = try #require(OMPUsage.date(from: Self.secA))
        #expect(Calendar.current.component(.year, from: millis) == 2026)
        #expect(Calendar.current.component(.year, from: seconds) == 2026)
    }

    @Test func timestampHelperRejectsNonsense() {
        #expect(OMPUsage.date(from: 0) == nil)
        #expect(OMPUsage.date(from: -1) == nil)
        // Small integers are neither a plausible second count nor a millisecond one.
        #expect(OMPUsage.date(from: 12_345) == nil)
    }

    // MARK: fixtures

    private func withOverriddenRoot<T>(_ root: String, _ body: () -> T) -> T {
        OMPUsageTestHook.overrideRoot = root
        defer { OMPUsageTestHook.overrideRoot = nil }
        return body()
    }

    private enum Fixture {
        /// Create an empty `~/.omp`-shaped tree with one profile, "liquid", and return its root.
        static func make() throws -> String {
            let root = URL(fileURLWithPath: NSTemporaryDirectory())
                .appendingPathComponent("omp-test-\(UUID().uuidString)").path
            try FileManager.default.createDirectory(atPath: agentDir(root, profile: "liquid"),
                                                    withIntermediateDirectories: true)
            return root
        }

        static func agentDir(_ root: String, profile: String?) -> String {
            if let profile { return "\(root)/profiles/\(profile)/agent" }
            return "\(root)/agent"
        }

        /// The real `client_usage` schema, so a column rename would fail here rather than silently in production.
        static func writeAgentDB(_ root: String, profile: String? = "liquid",
                                 rows: [(recordedAt: Int64, provider: String, model: String,
                                         input: Int, output: Int, cacheRead: Int, cacheWrite: Int, cost: Double)]) throws {
            let dir = agentDir(root, profile: profile)
            try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
            try SQLite.make(at: "\(dir)/agent.db", statements: [
                """
                CREATE TABLE client_usage (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, recorded_at INTEGER NOT NULL, install_id TEXT NOT NULL,
                    app TEXT NOT NULL DEFAULT '', provider TEXT NOT NULL, model TEXT NOT NULL,
                    requests INTEGER NOT NULL, input_tokens INTEGER NOT NULL, output_tokens INTEGER NOT NULL,
                    cache_read_tokens INTEGER NOT NULL, cache_write_tokens INTEGER NOT NULL,
                    cost_usd REAL NOT NULL DEFAULT 0)
                """,
                // Present on real installs and deliberately ignored by the reader; kept so the fixture matches.
                "CREATE TABLE model_usage (model_key TEXT PRIMARY KEY, last_used_at INTEGER NOT NULL)",
                """
                CREATE TABLE usage_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, recorded_at INTEGER NOT NULL, provider TEXT NOT NULL,
                    account_key TEXT NOT NULL, email TEXT, account_id TEXT, limit_id TEXT NOT NULL,
                    label TEXT NOT NULL, window_label TEXT, used_fraction REAL, status TEXT, resets_at INTEGER)
                """,
                // A limit snapshot with no token columns: must not leak into usage rows.
                """
                INSERT INTO usage_history (recorded_at, provider, account_key, limit_id, label)
                VALUES (\(OMPSessionParserTests.millisA), 'liquid', 'acct', 'weekly', 'Weekly')
                """,
                """
                INSERT INTO model_usage (model_key, last_used_at)
                VALUES ('liquid/liquid.auto', \(OMPSessionParserTests.millisA))
                """,
            ] + rows.map { r in
                """
                INSERT INTO client_usage (recorded_at, install_id, provider, model, requests,
                    input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cost_usd)
                VALUES (\(r.recordedAt), 'install-1', '\(r.provider)', '\(r.model)', 1,
                    \(r.input), \(r.output), \(r.cacheRead), \(r.cacheWrite), \(r.cost))
                """
            })
        }

        /// `history.db` exactly as `.schema` reported it, including the FTS shadow tables the reader must skip.
        @discardableResult
        static func writeHistoryDB(_ root: String, prompts: [(session: String, prompt: String, at: Int64, cwd: String)],
                                   titles: [(String, String)], profile: String? = "liquid") throws -> String {
            let dir = agentDir(root, profile: profile)
            try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
            let path = "\(dir)/history.db"
            try SQLite.make(at: path, statements: [
                """
                CREATE TABLE history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, prompt TEXT NOT NULL UNIQUE,
                    created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)),
                    cwd TEXT, session_id TEXT, use_count INTEGER NOT NULL DEFAULT 1)
                """,
                """
                CREATE TABLE session_titles (
                    session_id TEXT PRIMARY KEY, title TEXT NOT NULL,
                    updated_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)))
                """,
                """
                CREATE TABLE session_recaps (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, cwd TEXT NOT NULL,
                    recap TEXT NOT NULL, created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)))
                """,
                "CREATE VIRTUAL TABLE history_fts USING fts5(prompt, content='history', content_rowid='id')",
            ] + prompts.map { p in
                """
                INSERT INTO history (prompt, created_at, cwd, session_id)
                VALUES ('\(p.prompt.replacingOccurrences(of: "'", with: "''"))', \(p.at), '\(p.cwd)', '\(p.session)')
                """
            } + titles.map { t in
                """
                INSERT INTO session_titles (session_id, title)
                VALUES ('\(t.0)', '\(t.1.replacingOccurrences(of: "'", with: "''"))')
                """
            })
            return path
        }
    }
}

/// Minimal SQLite fixture writer. Opens read-write and runs DDL/DML, which is fine here: these are throwaway
/// databases in a temp folder, never the agent's real store.
enum SQLite {
    enum Failure: Error { case open(String), exec(String) }

    static func make(at path: String, statements: [String]) throws {
        var db: OpaquePointer?
        guard sqlite3_open(path, &db) == SQLITE_OK else {
            let msg = db.map { String(cString: sqlite3_errmsg($0)) } ?? "unknown"
            if let db { sqlite3_close(db) }
            throw Failure.open("\(path): \(msg)")
        }
        defer { sqlite3_close(db) }
        for sql in statements {
            var err: UnsafeMutablePointer<CChar>?
            if sqlite3_exec(db, sql, nil, nil, &err) != SQLITE_OK {
                let msg = err.map { String(cString: $0) } ?? "unknown"
                sqlite3_free(err)
                throw Failure.exec("\(sql): \(msg)")
            }
        }
    }
}
