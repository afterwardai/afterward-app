import Foundation
import Testing
@testable import AfterwardKit

/// Point the Cline parser at a temp sessions root for the duration of a test. The suite is `.serialized` because this
/// mutates a process-wide static.
private func withClineRoot<T>(_ root: String, _ body: () -> T) -> T {
    ClineUsageTestHook.overrideRoot = root
    defer { ClineUsageTestHook.overrideRoot = nil }
    return body()
}

/// Builds `<tmp>/cline-test-<uuid>/sessions/<session_id>/` and returns the sessions root, which is what the adapter
/// is pointed at.
private struct ClineFixture {
    let root: String
    let sessionID: String

    init(sessionID: String) throws {
        self.sessionID = sessionID
        root = ClineFixture.makeRoot()
        try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
    }

    var dir: String { "\(root)/\(sessionID)" }

    func writeRecord(_ json: String) throws {
        try json.write(toFile: "\(dir)/\(sessionID).json", atomically: true, encoding: .utf8)
    }

    func writeMessages(_ json: String) throws {
        try json.write(toFile: "\(dir)/\(sessionID).messages.json", atomically: true, encoding: .utf8)
    }

    func load() -> ([UsageRow], [SessionInfo]) { withClineRoot(root) { ClineUsage.load() } }

    func remove() { try? FileManager.default.removeItem(atPath: root) }

    static func makeRoot() -> String {
        URL(fileURLWithPath: NSTemporaryDirectory())
            .appendingPathComponent("cline-test-\(UUID().uuidString)").appendingPathComponent("sessions").path
    }
}

@Suite("Cline session parser reads the session record and transcript", .serialized)
struct ClineSessionParserTests {
    // Cline writes one directory per run under `~/.cline/data/sessions/<session_id>/`: a session record
    // (`<id>.json`) plus the transcript (`<id>.messages.json`). These fixtures reproduce the shape verified on a real
    // 3.0.70 install, including the case that install actually showed: a session that failed before its first
    // request, with every token counter at zero.

    @Test func readsTitleTokensAndAggregateUsage() throws {
        let fixture = try ClineFixture(sessionID: "1791806893620_t1z11")
        defer { fixture.remove() }
        try fixture.writeRecord("""
        {
          "version": 1,
          "session_id": "1791806893620_t1z11",
          "started_at": "2026-10-12T12:08:27.958Z",
          "ended_at": "2026-10-12T12:08:39.712Z",
          "provider": "openai-compatible",
          "model": "liquid.auto",
          "cwd": "/Users/tester/Developer/inferx",
          "workspace_root": "/Users/tester/Developer/inferx",
          "prompt": "<user_input mode=act>hello</user_input>",
          "metadata": {
            "title": "hello",
            "totalCost": 0.42,
            "usage":          {"inputTokens": 100, "outputTokens": 20, "cacheReadTokens": 10, "cacheWriteTokens": 0,
                               "totalCost": 0.1},
            "aggregateUsage": {"inputTokens": 900, "outputTokens": 200, "cacheReadTokens": 300,
                               "cacheWriteTokens": 40, "totalCost": 0.42}
          }
        }
        """)
        try fixture.writeMessages("""
        {"version":1,"sessionId":"1791806893620_t1z11","messages":[
          {"role":"user","content":[{"type":"text","text":"hello"}],"ts":1791806909788},
          {"role":"assistant","content":[{"type":"text","text":"done"}],"ts":1791806920000,
           "modelInfo":{"id":"liquid.auto","provider":"openai-compatible"}}
        ]}
        """)

        let (rows, sessions) = fixture.load()
        #expect(sessions.count == 1)
        let s = try #require(sessions.first)
        #expect(s.agent == .cline)
        #expect(s.sessionID == "1791806893620_t1z11")
        #expect(s.title == "hello")
        #expect(s.cwd == "/Users/tester/Developer/inferx")
        #expect(s.project == "inferx")
        // `aggregateUsage` is larger than `usage`, so the child-agent-inclusive numbers win.
        #expect(s.tokens == 1440)
        #expect(abs(s.cost - 0.42) < 1e-9)
        #expect(s.bytes > 0)
        // The transcript outlives `ended_at`, so last activity comes from the final message timestamp.
        #expect(s.last > s.first)

        #expect(rows.count == 1)
        let r = try #require(rows.first)
        #expect(r.agent == .cline)
        #expect(r.input == 900)
        #expect(r.output == 200)
        #expect(r.cacheRead == 300)
        #expect(r.cacheWrite == 40)
        #expect(r.model == "liquid.auto")
        #expect(r.session == "1791806893620_t1z11")
        #expect(abs((r.costOverride ?? 0) - 0.42) < 1e-9)
    }

    @Test func failedSessionWithZeroTokensEmitsSessionOnly() throws {
        // The shape actually found on this machine: the run died before the model answered, so all counters are zero.
        // The session must still be listed (the user did run something) but must not claim any spend or tokens.
        let fixture = try ClineFixture(sessionID: "1791806893620_t1z11")
        defer { fixture.remove() }
        try fixture.writeRecord("""
        {"version":1,"session_id":"1791806893620_t1z11","started_at":"2026-10-12T12:08:27.958Z",
         "ended_at":"2026-10-12T12:08:39.712Z","model":"liquid.auto","cwd":"/Users/tester/Developer/inferx",
         "prompt":"<user_input mode=act>hello</user_input>",
         "metadata":{"title":"hello","totalCost":0,
                     "usage":{"inputTokens":0,"outputTokens":0,"cacheReadTokens":0,"cacheWriteTokens":0,"totalCost":0},
                     "aggregateUsage":{"inputTokens":0,"outputTokens":0,"cacheReadTokens":0,"cacheWriteTokens":0,"totalCost":0}}}
        """)
        try fixture.writeMessages("""
        {"version":1,"sessionId":"1791806893620_t1z11","messages":[
          {"role":"user","content":[{"type":"text","text":"hello"}],"ts":1791806909788}]}
        """)

        let (rows, sessions) = fixture.load()
        #expect(rows.isEmpty)
        #expect(sessions.count == 1)
        #expect(sessions.first?.tokens == 0)
        #expect(sessions.first?.cost == 0)
        #expect(sessions.first?.title == "hello")
    }

    @Test func titleFallsBackToPromptThenFirstUserMessage() throws {
        // No `metadata.title`: the wrapped prompt is the next best title, and the `<user_input>` markup must go.
        let promptFirst = try ClineFixture(sessionID: "s-prompt")
        defer { promptFirst.remove() }
        try promptFirst.writeRecord("""
        {"session_id":"s-prompt","started_at":"2026-10-12T09:00:00.000Z","ended_at":"2026-10-12T09:01:00.000Z",
         "cwd":"/tmp/demo","prompt":"<user_input mode=act>Fix the flaky build</user_input>","metadata":{}}
        """)

        let messageFirst = try ClineFixture(sessionID: "s-message")
        defer { messageFirst.remove() }
        try messageFirst.writeRecord("""
        {"session_id":"s-message","started_at":"2026-10-12T09:00:00.000Z","ended_at":"2026-10-12T09:01:00.000Z","cwd":"/tmp/demo"}
        """)
        try messageFirst.writeMessages("""
        {"messages":[{"role":"assistant","content":[{"type":"text","text":"hi"}],"ts":1791806909788},
                     {"role":"user","content":[{"type":"text","text":"Rename the deploy script"}],"ts":1791806910000}]}
        """)

        #expect(promptFirst.load().1.first?.title == "Fix the flaky build")
        #expect(messageFirst.load().1.first?.title == "Rename the deploy script")
    }

    @Test func usesOwnUsageWhenNoAggregateAndLeavesCostToTheEstimator() throws {
        // Only `usage` present: use it. No recorded USD figure, so no override — ModelPricing estimates instead.
        let fixture = try ClineFixture(sessionID: "s-own")
        defer { fixture.remove() }
        try fixture.writeRecord("""
        {"session_id":"s-own","started_at":"2026-10-12T09:00:00.000Z","ended_at":"2026-10-12T09:01:00.000Z",
         "model":"gpt-5","cwd":"/tmp/demo",
         "metadata":{"usage":{"inputTokens":10,"outputTokens":5,"cacheReadTokens":0,"cacheWriteTokens":0,"totalCost":0}}}
        """)
        let (rows, _) = fixture.load()
        #expect(rows.first?.input == 10)
        #expect(rows.first?.output == 5)
        #expect(rows.first?.costOverride == nil)
        #expect(rows.first?.cost ?? 0 > 0)
    }

    @Test func ignoresMalformedAndRecordlessDirectories() throws {
        let root = ClineFixture.makeRoot()
        defer { try? FileManager.default.removeItem(atPath: root) }

        // A record that is not JSON.
        let garbage = "\(root)/garbage"
        try FileManager.default.createDirectory(atPath: garbage, withIntermediateDirectories: true)
        try "{ this is not json".write(toFile: "\(garbage)/garbage.json", atomically: true, encoding: .utf8)

        // A directory with only a transcript and no record: not a session.
        let recordless = "\(root)/recordless"
        try FileManager.default.createDirectory(atPath: recordless, withIntermediateDirectories: true)
        try #"{"messages":[]}"#.write(toFile: "\(recordless)/recordless.messages.json", atomically: true, encoding: .utf8)

        // A stray file at the root of the sessions tree.
        try "junk".write(toFile: "\(root)/stray.txt", atomically: true, encoding: .utf8)

        let (rows, sessions) = withClineRoot(root) { ClineUsage.load() }
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func missingStoreReturnsNothing() {
        let (rows, sessions) = withClineRoot("/nonexistent/afterward-cline-\(UUID().uuidString)") { ClineUsage.load() }
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func outputOrderIsStableAcrossParses() throws {
        let root = ClineFixture.makeRoot()
        defer { try? FileManager.default.removeItem(atPath: root) }
        for id in ["b-session", "a-session", "c-session"] {
            let dir = "\(root)/\(id)"
            try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
            try """
            {"session_id":"\(id)","started_at":"2026-10-12T09:00:00.000Z","ended_at":"2026-10-12T09:01:00.000Z",
             "cwd":"/tmp/demo","metadata":{"title":"\(id)"}}
            """.write(toFile: "\(dir)/\(id).json", atomically: true, encoding: .utf8)
        }
        let first = withClineRoot(root) { ClineUsage.load().1.map(\.sessionID) }
        let second = withClineRoot(root) { ClineUsage.load().1.map(\.sessionID) }
        #expect(first == ["a-session", "b-session", "c-session"])
        #expect(first == second)
    }
}
