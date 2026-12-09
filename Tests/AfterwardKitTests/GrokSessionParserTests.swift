import Foundation
import Testing
@testable import AfterwardKit

@Suite("Grok session parser reads summary + updates", .serialized)
struct GrokSessionParserTests {
    // Grok writes every session as a directory with `summary.json` (authoritative metadata) plus an `updates.jsonl`
    // whose last line holds the running `totalTokens`. We don't have a live Grok session on the test machine, so these
    // tests build the directory from known-good fixtures and exercise the public entry point.

    @Test func parsesSummaryAndUpdatesEndToEnd() throws {
        let fixture = try makeSession(summary: """
        {
          "info": {
            "cwd": "/Users/tester/code/demo",
            "title": "Investigate flaky deploy script",
            "model": "grok-4-fast",
            "createdAt": "2026-11-28T10:00:00.000Z",
            "updatedAt": "2026-11-28T11:12:34.000Z"
          }
        }
        """, updates: """
        {"totalTokens":120,"ts":"2026-11-28T10:01:00Z"}
        {"totalTokens":2450,"ts":"2026-11-28T10:30:00Z"}
        {"totalTokens":9876,"ts":"2026-11-28T11:12:00Z"}
        """)
        defer { try? FileManager.default.removeItem(atPath: fixture.root) }

        let (rows, sessions) = withOverriddenGrokRoot(fixture.root) { GrokUsage.load() }
        #expect(sessions.count == 1)
        let s = try #require(sessions.first)
        #expect(s.agent == .grok)
        #expect(s.title == "Investigate flaky deploy script")
        #expect(s.cwd == "/Users/tester/code/demo")
        #expect(s.project == "demo")
        #expect(s.tokens == 9876)
        // Spend is estimated from the model; non-zero because 9876 × Grok's input price per MTok is non-zero.
        #expect(s.cost > 0)

        #expect(rows.count == 1)
        let r = try #require(rows.first)
        #expect(r.model == "grok-4-fast")
        #expect(r.input == 9876)
    }

    @Test func ignoresSessionsWithoutSummary() throws {
        let fixture = try makeEmptySessionTree()
        defer { try? FileManager.default.removeItem(atPath: fixture.root) }
        let (rows, sessions) = withOverriddenGrokRoot(fixture.root) { GrokUsage.load() }
        #expect(sessions.isEmpty)
        #expect(rows.isEmpty)
    }

    @Test func handlesZeroTokenSessions() throws {
        // A Grok session that opened but didn't send anything should still appear in the sidebar (so the user knows it
        // happened) but must NOT contribute to token totals.
        let fixture = try makeSession(summary: """
        {"info":{"cwd":"/tmp/work","title":"empty","model":"grok-4","createdAt":"2026-11-28T10:00:00Z","updatedAt":"2026-11-28T10:00:01Z"}}
        """, updates: "")
        defer { try? FileManager.default.removeItem(atPath: fixture.root) }
        let (rows, sessions) = withOverriddenGrokRoot(fixture.root) { GrokUsage.load() }
        #expect(sessions.count == 1)
        #expect(sessions.first?.tokens == 0)
        #expect(rows.isEmpty)
    }

    // MARK: fixtures

    private struct Fixture { let root: String }

    /// Build `<tmp>/sessions/project/sid/{summary.json, updates.jsonl}` and return the path we'll point the adapter at.
    private func makeSession(summary: String, updates: String) throws -> Fixture {
        let tmp = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("grok-test-\(UUID().uuidString)")
        let sessionsRoot = tmp.appendingPathComponent("sessions")
        let projectDir = sessionsRoot.appendingPathComponent("project-encoded")
        let sessionDir = projectDir.appendingPathComponent("01957000-1111-7000-8000-000000000001")
        try FileManager.default.createDirectory(at: sessionDir, withIntermediateDirectories: true)
        try summary.write(to: sessionDir.appendingPathComponent("summary.json"), atomically: true, encoding: .utf8)
        try updates.write(to: sessionDir.appendingPathComponent("updates.jsonl"), atomically: true, encoding: .utf8)
        return Fixture(root: sessionsRoot.path)
    }

    private func makeEmptySessionTree() throws -> Fixture {
        let tmp = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("grok-empty-\(UUID().uuidString)")
        let root = tmp.appendingPathComponent("sessions")
        try FileManager.default.createDirectory(at: root.appendingPathComponent("project").appendingPathComponent("sid"), withIntermediateDirectories: true)
        return Fixture(root: root.path)
    }

    /// Point the Grok adapter at a temp root for the duration of a test. The adapter reads from a top-level static;
    /// swap it, run, swap back. Serialised on the main actor because Swift Testing runs tests concurrently.
    private func withOverriddenGrokRoot<T>(_ root: String, _ body: () -> T) -> T {
        GrokUsageTestHook.overrideRoot = root
        defer { GrokUsageTestHook.overrideRoot = nil }
        return body()
    }
}
