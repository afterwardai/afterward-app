import Foundation
import Testing
@testable import AfterwardKit

/// Crush has no global database: `~/.local/share/crush/projects.json` lists projects, and each project keeps its own
/// store under its `.crush` folder. The inner schema is undocumented and version-dependent, so the reader probes it
/// rather than assuming column positions. These tests cover the registry, a project whose folder is gone, and a
/// database whose schema is nothing like the guess. `.serialized` because the adapter reads a shared test hook.
@Suite("Crush reader probes the project registry and stores", .serialized)
struct CrushSessionParserTests {
    // MARK: registry

    @Test func missingRegistryReturnsNothing() throws {
        let root = NSTemporaryDirectory() + "/crush-absent-\(UUID().uuidString)"
        let (rows, sessions) = withOverriddenRoot(root) { CrushUsage.load() }
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func malformedRegistryReturnsNothing() throws {
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        try Data("{ this is not json".utf8).write(to: URL(fileURLWithPath: "\(root)/projects.json"))
        let (rows, sessions) = withOverriddenRoot(root) { CrushUsage.load() }
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func projectWhoseFolderIsGoneIsSkipped() throws {
        // This is the state of the one real Crush install on the test machine: the registry points at a worktree that
        // has since been deleted, so there is nothing to read and nothing to claim.
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        try Fixture.writeRegistry(root, projects: [
            (path: "/Users/tester/Developer/gone",
             dataDir: "/Users/tester/Developer/gone/.crush",
             lastAccessed: "2026-11-03T03:50:32.825546Z"),
        ])
        let (rows, sessions) = withOverriddenRoot(root) { CrushUsage.load() }
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    // MARK: fallback when nothing is recognisable

    @Test func existingProjectWithNoStoreStillAppears() throws {
        // A project folder that exists but holds no database we can read: the user should still see that Crush worked
        // in this project, dated by `last_accessed`. No tokens and no spend are invented.
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        let project = "\(root)/checkout/my-app"
        try FileManager.default.createDirectory(atPath: "\(project)/.crush", withIntermediateDirectories: true)
        try Data("{}".utf8).write(to: URL(fileURLWithPath: "\(project)/.crush/config.json"))
        try Fixture.writeRegistry(root, projects: [
            (path: project, dataDir: "\(project)/.crush", lastAccessed: "2026-11-03T03:50:32.825546Z"),
        ])

        let (rows, sessions) = withOverriddenRoot(root) { CrushUsage.load() }
        #expect(rows.isEmpty, "Crush has no verified token or cost storage")
        let s = try #require(sessions.first)
        #expect(sessions.count == 1)
        #expect(s.agent == .crush)
        #expect(s.title == "my-app")
        #expect(s.cwd == project)
        #expect(s.project == "my-app")
        #expect(s.first == s.last)
        #expect(s.tokens == 0)
        #expect(s.cost == 0)
        // The date comes from last_accessed, not from 1970.
        #expect(Calendar.current.component(.year, from: s.first) == 2026)
        #expect(s.bytes > 0)
    }

    // MARK: defensive schema probe

    @Test func databaseWithUnexpectedSchemaDoesNotCrashOrInventUsage() throws {
        // A database with tables that are nothing like a session store. The probe must survive it and produce no
        // usage rows. It may still surface the project itself (the documented fallback), but never tokens or spend.
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        let project = "\(root)/checkout/odd"
        let dataDir = "\(project)/.crush"
        try FileManager.default.createDirectory(atPath: dataDir, withIntermediateDirectories: true)
        try SQLite.make(at: "\(dataDir)/crush.db", statements: [
            "CREATE TABLE kv (key TEXT PRIMARY KEY, value BLOB)",
            "INSERT INTO kv (key, value) VALUES ('theme', X'00')",
            "CREATE TABLE events (at INTEGER, payload TEXT)",
            "INSERT INTO events (at, payload) VALUES (1795751741, 'tick')",
        ])
        try Fixture.writeRegistry(root, projects: [
            (path: project, dataDir: dataDir, lastAccessed: "2026-11-03T03:50:32.825546Z"),
        ])

        let (rows, sessions) = withOverriddenRoot(root) { CrushUsage.load() }
        #expect(rows.isEmpty)
        // No table had a session shape, so the only possible entry is the project fallback, with zeroed usage.
        #expect(sessions.count <= 1)
        for s in sessions {
            #expect(s.tokens == 0)
            #expect(s.cost == 0)
            #expect(s.agent == .crush)
        }
    }

    @Test func readsSessionsTableByColumnName() throws {
        // A plausible future/other Crush shape: a `sessions` table whose columns are not in any guaranteed order.
        // The reader picks them by name, so a reordered or partly different schema still reads.
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        let project = "\(root)/checkout/probed"
        let dataDir = "\(project)/.crush"
        try FileManager.default.createDirectory(atPath: dataDir, withIntermediateDirectories: true)
        try SQLite.make(at: "\(dataDir)/crush.db", statements: [
            """
            CREATE TABLE sessions (
                id TEXT PRIMARY KEY, updated_at TEXT, cwd TEXT, title TEXT, created_at TEXT)
            """,
            """
            INSERT INTO sessions (id, updated_at, cwd, title, created_at) VALUES
              ('sess-1', '2026-11-03T04:10:00Z', '/Users/tester/code/probed', 'Fix the flaky deploy',
               '2026-11-03T03:50:32Z')
            """,
        ])
        try Fixture.writeRegistry(root, projects: [
            (path: project, dataDir: dataDir, lastAccessed: "2026-11-03T03:50:32.825546Z"),
        ])

        let (rows, sessions) = withOverriddenRoot(root) { CrushUsage.load() }
        #expect(rows.isEmpty)
        let s = try #require(sessions.first)
        #expect(sessions.count == 1)
        #expect(s.agent == .crush)
        #expect(s.sessionID == "sess-1")
        #expect(s.title == "Fix the flaky deploy")
        #expect(s.cwd == "/Users/tester/code/probed")
        #expect(s.project == "probed")
        #expect(s.tokens == 0)
        #expect(s.cost == 0)
        // Real timestamps were read, not the fallback date.
        #expect(s.first < s.last)
        #expect(Calendar.current.component(.year, from: s.first) == 2026)
    }

    @Test func unreadableDatabaseFallsBackToProject() throws {
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        let project = "\(root)/checkout/broken"
        let dataDir = "\(project)/.crush"
        try FileManager.default.createDirectory(atPath: dataDir, withIntermediateDirectories: true)
        // A file named like the database, containing no SQLite header.
        try Data("not a database".utf8).write(to: URL(fileURLWithPath: "\(dataDir)/crush.db"))
        try Fixture.writeRegistry(root, projects: [
            (path: project, dataDir: dataDir, lastAccessed: "2026-11-03T03:50:32.825546Z"),
        ])
        let (rows, sessions) = withOverriddenRoot(root) { CrushUsage.load() }
        #expect(rows.isEmpty)
        #expect(sessions.count == 1)
        #expect(sessions.first?.title == "broken")
    }

    @Test func dedupesProjectsPointingAtTheSameStore() throws {
        let root = try Fixture.make()
        defer { try? FileManager.default.removeItem(atPath: root) }
        let project = "\(root)/checkout/dup"
        let dataDir = "\(project)/.crush"
        try FileManager.default.createDirectory(atPath: dataDir, withIntermediateDirectories: true)
        try Fixture.writeRegistry(root, projects: [
            (path: project, dataDir: dataDir, lastAccessed: "2026-11-03T03:50:32.825546Z"),
            (path: project, dataDir: dataDir, lastAccessed: "2026-11-03T03:50:32.825546Z"),
        ])
        let (_, sessions) = withOverriddenRoot(root) { CrushUsage.load() }
        #expect(sessions.count == 1)
    }

    // MARK: fixtures

    private func withOverriddenRoot<T>(_ root: String, _ body: () -> T) -> T {
        CrushUsageTestHook.overrideRoot = root
        defer { CrushUsageTestHook.overrideRoot = nil }
        return body()
    }

    private enum Fixture {
        static func make() throws -> String {
            let root = URL(fileURLWithPath: NSTemporaryDirectory())
                .appendingPathComponent("crush-test-\(UUID().uuidString)").path
            try FileManager.default.createDirectory(atPath: root, withIntermediateDirectories: true)
            return root
        }

        /// Writes `projects.json` in the real shape: a top-level `projects` array of path/data_dir/last_accessed.
        static func writeRegistry(_ root: String,
                                  projects: [(path: String, dataDir: String, lastAccessed: String)]) throws {
            let entries = projects.map { p in
                """
                {"path":"\(p.path)","data_dir":"\(p.dataDir)","last_accessed":"\(p.lastAccessed)"}
                """
            }
            let json = "{\"projects\":[\(entries.joined(separator: ","))]}"
            try Data(json.utf8).write(to: URL(fileURLWithPath: "\(root)/projects.json"))
        }
    }
}
