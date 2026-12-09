import Foundation
import SQLite3
import Testing
@testable import AfterwardKit

/// Point the Factory parser at a fixture tree. The suite is `.serialized` because this mutates process-wide statics.
private func withFactoryRoots<T>(index: String, sessions: String, _ body: () -> T) -> T {
    FactoryUsageTestHook.overrideIndexPath = index
    FactoryUsageTestHook.overrideSessionsRoot = sessions
    defer {
        FactoryUsageTestHook.overrideIndexPath = nil
        FactoryUsageTestHook.overrideSessionsRoot = nil
    }
    return body()
}

/// Builds a throwaway `~/.factory`-shaped tree: `cache/session-index/index.db` plus `sessions/`.
private struct FactoryFixture {
    let root: String

    init() throws {
        root = URL(fileURLWithPath: NSTemporaryDirectory())
            .appendingPathComponent("factory-test-\(UUID().uuidString)").path
        try FileManager.default.createDirectory(atPath: sessionsRoot, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(
            atPath: (indexPath as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
    }

    var sessionsRoot: String { "\(root)/sessions" }
    var indexPath: String { "\(root)/cache/session-index/index.db" }

    /// Write an index.db whose `sessions` table matches the real schema closely enough for the reader: the columns
    /// it selects must exist with the right affinity, and the extra real columns are included so a query change that
    /// depends on them fails here rather than in production.
    func writeIndex(rows: [IndexRow]) throws {
        var statements = [
            """
            CREATE TABLE sessions (
                session_id TEXT PRIMARY KEY, project_key TEXT NOT NULL, cwd TEXT, title TEXT,
                org_id TEXT, owner TEXT, parent TEXT, calling_session_id TEXT, calling_tool_use_id TEXT,
                mission TEXT, tags BLOB NOT NULL DEFAULT (jsonb('{}')), has_user_visible_messages INTEGER,
                archived_at TEXT, first_event_at INTEGER, last_event_at INTEGER,
                messages_count INTEGER NOT NULL DEFAULT 0, host_id TEXT, worktree TEXT, artifacts TEXT,
                settings_write_seq INTEGER)
            """
        ]
        for r in rows {
            func q(_ s: String?) -> String { s.map { "'" + $0.replacingOccurrences(of: "'", with: "''") + "'" } ?? "NULL" }
            statements.append("""
            INSERT INTO sessions (session_id, project_key, cwd, title, first_event_at, last_event_at,
                                  messages_count, has_user_visible_messages, archived_at)
            VALUES (\(q(r.sessionID)), \(q(r.projectKey)), \(q(r.cwd)), \(q(r.title)),
                    \(r.firstMs), \(r.lastMs), \(r.messagesCount), \(r.visible.map(String.init) ?? "NULL"), \(q(r.archivedAt)))
            """)
        }
        try makeDatabase(at: indexPath, statements: statements)
    }

    /// Where the adapter looks for a transcript, mirroring the `project_key` convention in the DB's schema comment.
    func transcriptPath(sessionID: String, projectKey: String) -> String {
        projectKey.isEmpty ? "\(sessionsRoot)/\(sessionID).jsonl" : "\(sessionsRoot)/\(projectKey)/\(sessionID).jsonl"
    }

    @discardableResult
    func writeTranscript(sessionID: String, projectKey: String, lines: [String]) throws -> String {
        let path = transcriptPath(sessionID: sessionID, projectKey: projectKey)
        try FileManager.default.createDirectory(atPath: (path as NSString).deletingLastPathComponent,
                                               withIntermediateDirectories: true)
        try lines.joined(separator: "\n").write(toFile: path, atomically: true, encoding: .utf8)
        return path
    }

    func load() -> ([UsageRow], [SessionInfo]) {
        withFactoryRoots(index: indexPath, sessions: sessionsRoot) { FactoryUsage.load() }
    }

    func remove() { try? FileManager.default.removeItem(atPath: root) }

    struct IndexRow {
        var sessionID: String
        var projectKey: String = "-Users-tester"
        var cwd: String? = "/Users/tester/repo"
        var title: String? = "New Session"
        var firstMs: Int64 = 1_795_228_454_150
        var lastMs: Int64 = 1_795_228_454_150
        var messagesCount: Int = 0
        var visible: Int?
        var archivedAt: String?
    }
}

/// Minimal read-write SQLite fixture writer. These are throwaway databases in a temp folder, never a real agent store.
private func makeDatabase(at path: String, statements: [String]) throws {
    var db: OpaquePointer?
    guard sqlite3_open(path, &db) == SQLITE_OK else {
        let msg = db.map { String(cString: sqlite3_errmsg($0)) } ?? "unknown"
        if let db { sqlite3_close(db) }
        throw FixtureFailure("open \(path): \(msg)")
    }
    defer { sqlite3_close(db) }
    for sql in statements {
        var err: UnsafeMutablePointer<CChar>?
        if sqlite3_exec(db, sql, nil, nil, &err) != SQLITE_OK {
            let msg = err.map { String(cString: $0) } ?? "unknown"
            sqlite3_free(err)
            throw FixtureFailure("exec \(sql): \(msg)")
        }
    }
}

private struct FixtureFailure: Error { let message: String; init(_ m: String) { message = m } }

@Suite("Factory Droid session parser reads the index and probes transcripts", .serialized)
struct FactorySessionParserTests {
    // The transcript line schema is unverified: every transcript on the development machine was empty. The fixtures
    // below encode the shapes the adapter probes for (Anthropic-style snake_case and camelCase counters), plus the
    // negative cases that matter — a transcript with no recognisable usage must yield a session and no tokens.

    @Test func readsIndexRowWithoutTokensAsSessionOnly() throws {
        // The exact row found on the real machine: a scratch session, zero messages, no transcript, zero tokens.
        let fixture = try FactoryFixture()
        defer { fixture.remove() }
        try fixture.writeIndex(rows: [.init(sessionID: "798c2805-0773-4a12-88af-acd1fda8908d", title: "New Session",
                                            messagesCount: 0, visible: 0)])

        let (rows, sessions) = fixture.load()
        #expect(rows.isEmpty)
        // No transcript and a zero-message, user-invisible row is an empty scratch session: skipped.
        #expect(sessions.isEmpty)
    }

    @Test func keepsVisibleSessionsWithNoTranscriptAtAll() throws {
        let fixture = try FactoryFixture()
        defer { fixture.remove() }
        try fixture.writeIndex(rows: [.init(sessionID: "a", title: "Refactor the parser", messagesCount: 4)])

        let (rows, sessions) = fixture.load()
        #expect(rows.isEmpty)
        #expect(sessions.count == 1)
        let s = try #require(sessions.first)
        #expect(s.agent == .factory)
        #expect(s.sessionID == "a")
        #expect(s.title == "Refactor the parser")
        #expect(s.cwd == "/Users/tester/repo")
        #expect(s.project == "repo")
        #expect(s.tokens == 0)
        // DB-backed identity: "<db>#<session_id>" so the reveal action opens the index.
        #expect(s.file.hasSuffix("#a"))
        #expect(s.file.contains("index.db"))
        #expect(s.bytes == 0)
    }

    @Test func sumsAnthropicStyleUsageFromTranscript() throws {
        let fixture = try FactoryFixture()
        defer { fixture.remove() }
        try fixture.writeIndex(rows: [.init(sessionID: "b", title: "Port the tool", messagesCount: 2)])
        try fixture.writeTranscript(sessionID: "b", projectKey: "-Users-tester", lines: [
            #"{"type":"message","message":{"role":"assistant","model":"claude-sonnet-4-5","# +
            #""timestamp":"2026-11-21T09:34:14.150Z","usage":{"input_tokens":100,"output_tokens":40,"# +
            #""cache_read_input_tokens":900,"cache_creation_input_tokens":50}}}"#,
            #"{"type":"message","message":{"role":"assistant","model":"claude-sonnet-4-5","# +
            #""timestamp":"2026-11-21T09:35:00.000Z","usage":{"input_tokens":10,"output_tokens":5,"# +
            #""cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}"#,
            #"{"type":"message","message":{"role":"user","content":"hello"}}"#,
        ])

        let (rows, sessions) = fixture.load()
        #expect(rows.count == 1)
        let r = try #require(rows.first)
        #expect(r.agent == .factory)
        #expect(r.model == "claude-sonnet-4-5")
        #expect(r.input == 110)
        #expect(r.output == 45)
        #expect(r.cacheRead == 900)
        #expect(r.cacheWrite == 50)
        #expect(r.session == "b")

        let s = try #require(sessions.first)
        #expect(s.tokens == 110 + 45 + 900 + 50)
        #expect(s.cost > 0)
        // With a transcript present the session points at it, not at the synthetic DB id.
        #expect(s.file.hasSuffix("sessions/-Users-tester/b.jsonl"))
        #expect(s.bytes > 0)
    }

    @Test func sumsCamelCaseUsageAndRecordsCostOverride() throws {
        let fixture = try FactoryFixture()
        defer { fixture.remove() }
        try fixture.writeIndex(rows: [.init(sessionID: "c", title: "Costly run", messagesCount: 1)])
        try fixture.writeTranscript(sessionID: "c", projectKey: "-Users-tester", lines: [
            #"{"ts":1795228454150,"modelId":"gpt-5","usage":{"inputTokens":200,"outputTokens":80,"# +
            #""cacheReadTokens":20,"totalCost":0.05}}"#,
        ])

        let (rows, sessions) = fixture.load()
        let r = try #require(rows.first)
        #expect(r.model == "gpt-5")
        #expect(r.input == 200)
        #expect(r.output == 80)
        #expect(r.cacheRead == 20)
        #expect(abs((r.costOverride ?? 0) - 0.05) < 1e-9)
        #expect(abs((sessions.first?.cost ?? 0) - r.cost) < 1e-9)
    }

    @Test func transcriptWithoutRecognisableUsageEmitsNoTokens() throws {
        // The honest case: a transcript exists, but nothing in it looks like a usage block. The session appears, the
        // spend stays at zero, and no tokens are guessed from message text.
        let fixture = try FactoryFixture()
        defer { fixture.remove() }
        try fixture.writeIndex(rows: [.init(sessionID: "d", title: "Plain transcript", messagesCount: 3)])
        try fixture.writeTranscript(sessionID: "d", projectKey: "btw", lines: [
            #"{"type":"message","role":"user","content":"do the thing","timestamp":"2026-11-21T09:34:14.150Z"}"#,
            #"{"type":"message","role":"assistant","content":"done","model":"gpt-5"}"#,
            "not json at all",
            "",
        ])

        let (rows, sessions) = fixture.load()
        #expect(rows.isEmpty)
        #expect(sessions.count == 1)
        #expect(sessions.first?.tokens == 0)
        #expect(sessions.first?.cost == 0)
    }

    @Test func resolvesGlobalRootAndBtwProjectKeys() throws {
        // `project_key == ''` is the global root (`sessions/<id>.jsonl`); 'btw' is `sessions/btw/<id>.jsonl`.
        let fixture = try FactoryFixture()
        defer { fixture.remove() }
        try fixture.writeIndex(rows: [
            .init(sessionID: "global", projectKey: "", title: "Global", messagesCount: 1),
            .init(sessionID: "fork", projectKey: "btw", title: "Fork", messagesCount: 1),
        ])
        try fixture.writeTranscript(sessionID: "global", projectKey: "", lines: [
            #"{"message":{"model":"claude-sonnet-4-5","usage":{"input_tokens":7,"output_tokens":3}}}"#,
        ])
        try fixture.writeTranscript(sessionID: "fork", projectKey: "btw", lines: [
            #"{"message":{"model":"claude-sonnet-4-5","usage":{"input_tokens":11,"output_tokens":4}}}"#,
        ])

        let (rows, sessions) = fixture.load()
        #expect(sessions.count == 2)
        #expect(rows.reduce(0) { $0 + $1.input } == 18)
        #expect(Set(rows.map(\.session)) == ["global", "fork"])
        #expect(sessions.contains { $0.sessionID == "global" && $0.file.hasSuffix("sessions/global.jsonl") })
        #expect(sessions.contains { $0.sessionID == "fork" && $0.file.hasSuffix("sessions/btw/fork.jsonl") })
    }

    @Test func keepsArchivedSessionsButSkipsEmptyInvisibleOnes() throws {
        let fixture = try FactoryFixture()
        defer { fixture.remove() }
        try fixture.writeIndex(rows: [
            .init(sessionID: "archived", title: "Old work", messagesCount: 5, archivedAt: "2026-11-01T00:00:00.000Z"),
            .init(sessionID: "scratch", title: "Scratch", messagesCount: 0, visible: 0),
        ])
        let (_, sessions) = fixture.load()
        #expect(sessions.map(\.sessionID) == ["archived"])
    }

    @Test func missingIndexReturnsNothing() {
        let root = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("factory-none-\(UUID().uuidString)").path
        let (rows, sessions) = withFactoryRoots(index: "\(root)/cache/session-index/index.db", sessions: "\(root)/sessions") {
            FactoryUsage.load()
        }
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func outputOrderIsStableAcrossParses() throws {
        let fixture = try FactoryFixture()
        defer { fixture.remove() }
        try fixture.writeIndex(rows: [
            .init(sessionID: "z", title: "Z", lastMs: 1_795_228_454_100, messagesCount: 2),
            .init(sessionID: "a", title: "A", lastMs: 1_795_228_454_300, messagesCount: 2),
            .init(sessionID: "m", title: "M", lastMs: 1_795_228_454_200, messagesCount: 2),
        ])
        let first = fixture.load().1.map(\.sessionID)
        let second = fixture.load().1.map(\.sessionID)
        // Newest first, per the query's ORDER BY; identical across runs.
        #expect(first == ["a", "m", "z"])
        #expect(first == second)
    }
}
