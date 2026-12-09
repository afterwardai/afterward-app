import Foundation
import Testing
@testable import AfterwardKit

@Suite("Copilot session parser reads workspace.yaml + events.jsonl", .serialized)
struct CopilotSessionParserTests {
    // Copilot CLI writes one directory per session under ~/.copilot/session-state: a flat `workspace.yaml` with the
    // metadata and an `events.jsonl` where `session.usage_record` lines are the billing source of truth. The fixtures
    // below reproduce the shapes seen in a real install, including the BYOK case where `cost` comes back as 0.0.

    @Test func readsUsageRecordsIntoRowsAndOneSession() throws {
        let fixture = try Fixture(sessions: [
            .init(id: "a1228d32-0c9c-417e-bcb7-a4284e09dc28",
                  workspace: """
                  id: a1228d32-0c9c-417e-bcb7-a4284e09dc28
                  cwd: /Users/tester/code/demo
                  client_name: github/cli
                  name: Rename the deploy job
                  user_named: true
                  created_at: 2026-11-10T07:02:03.576Z
                  updated_at: 2026-11-10T09:45:38.745Z
                  """,
                  events: [
                    copilotEvent("session.start", """
                    {"sessionId":"a1228d32-0c9c-417e-bcb7-a4284e09dc28","selectedModel":"gpt-5.1-codex",
                     "context":{"cwd":"/Users/tester/code/demo"},"startTime":"2026-11-10T07:02:03.576Z"}
                    """, "2026-11-10T07:02:03.590Z"),
                    copilotEvent("user.message", #"{"content":"hi","messageId":"m1"}"#, "2026-11-10T07:02:19.079Z"),
                    // inputTokens is the whole prompt, cached part included. cacheReadTokens is reported separately, so
                    // the adapter must split it out: `input` is the uncached remainder, `cacheRead` the cached share.
                    usageRecord(model: "gpt-5.1-codex", input: 17461, output: 95, cacheRead: 0, cacheWrite: 0,
                                cost: 0.0, at: "2026-11-10T07:02:28.655Z"),
                    usageRecord(model: "gpt-5.1-codex", input: 19218, output: 44, cacheRead: 19072, cacheWrite: 0,
                                cost: 0.0, at: "2026-11-10T07:04:49.184Z"),
                    copilotEvent("session.shutdown", "{}", "2026-11-10T09:45:38.745Z"),
                  ]),
        ])
        defer { fixture.remove() }

        let (rows, sessions) = fixture.load()
        #expect(rows.count == 2)
        let session = try #require(sessions.first)
        #expect(sessions.count == 1)
        #expect(session.agent == .copilot)
        #expect(session.sessionID == "a1228d32-0c9c-417e-bcb7-a4284e09dc28")
        #expect(session.title == "Rename the deploy job")
        #expect(session.cwd == "/Users/tester/code/demo")
        #expect(session.project == "demo")
        // inputTokens counts the cached prompt once (19218 includes the 19072 cached), so the session total is the
        // prompt sizes plus completions — NOT prompt + cacheRead, which would count the cached text twice.
        #expect(session.tokens == 17461 + 95 + 19218 + 44)
        // Cost is estimated, because a 0.0 `cost` is "not reported" rather than free.
        #expect(session.cost > 0)
        #expect(session.file.hasSuffix("/events.jsonl"))
        #expect(session.bytes > 0)

        let first = try #require(rows.first { $0.input == 17461 })
        #expect(first.input == 17461)
        #expect(first.cacheRead == 0)
        #expect(first.output == 95)
        #expect(first.model == "gpt-5.1-codex")
        #expect(first.project == "demo")
        #expect(first.session == "a1228d32-0c9c-417e-bcb7-a4284e09dc28")
        #expect(first.costOverride == nil)   // never a fabricated 0

        let cached = try #require(rows.first { $0.cacheRead > 0 })
        #expect(cached.cacheRead == 19072)
        // The prompt is split, not duplicated: 19218 total prompt, 19072 of it served from cache, 146 uncached.
        // `UsageRow.input` is documented as *uncached* prompt tokens, and `input + cacheRead` must equal the prompt.
        #expect(cached.input == 19218 - 19072)
        #expect(cached.input + cached.cacheRead == 19218)
        #expect(cached.day == Calendar.current.startOfDay(for: try #require(FastDate.parse("2026-11-10T07:04:49.184Z"))))
    }

    @Test func reportedCostBecomesCostOverride() throws {
        let fixture = try Fixture(sessions: [
            .init(id: "paid-session",
                  workspace: "id: paid-session\ncwd: /Users/tester/code/billed\nname: Fix the build\n",
                  events: [usageRecord(model: "claude-sonnet-5", input: 1200, output: 300, cacheRead: 0, cacheWrite: 0,
                                       cost: 0.0421, at: "2026-11-11T09:00:00.000Z")]),
        ])
        defer { fixture.remove() }

        let (rows, sessions) = fixture.load()
        let row = try #require(rows.first)
        #expect(row.costOverride == 0.0421)
        #expect(abs(row.cost - 0.0421) < 1e-9)   // the reported number is authoritative, not a ModelPricing guess
        #expect(try #require(sessions.first).cost == 0.0421)
    }

    @Test func titleFallsBackToFirstPromptThenToALabel() throws {
        // No `name` in workspace.yaml: the first user message titles the session (cleaned of skill noise).
        let fixture = try Fixture(sessions: [
            .init(id: "unnamed",
                  workspace: "id: unnamed\ncwd: /Users/tester/code/demo\nname:\n",
                  events: [
                    copilotEvent("user.message", #"{"content":"ARGUMENTS: tighten the retry budget\nsecond line"}"#,
                                 "2026-11-12T08:00:00.000Z"),
                    usageRecord(model: "gpt-5", input: 10, output: 5, cacheRead: 0, cacheWrite: 0, cost: 0,
                                at: "2026-11-12T08:00:10.000Z"),
                  ]),
            .init(id: "silent",
                  workspace: "id: silent\ncwd: /Users/tester/code/demo\n",
                  events: [usageRecord(model: "gpt-5", input: 7, output: 3, cacheRead: 0, cacheWrite: 0, cost: 0,
                                       at: "2026-11-12T09:00:00.000Z")]),
        ])
        defer { fixture.remove() }

        let (_, sessions) = fixture.load()
        let byID = Dictionary(uniqueKeysWithValues: sessions.map { ($0.sessionID, $0) })
        // `cleanTitle` drops the `ARGUMENTS:` prefix and flattens the newline into a space.
        #expect(byID["unnamed"]?.title == "tighten the retry budget second line")
        #expect(byID["silent"]?.title == "Copilot session")
    }

    @Test func missingStoreYieldsNothing() {
        CopilotUsageTestHook.overrideRoot = "/nonexistent/copilot-\(UUID().uuidString)"
        defer { CopilotUsageTestHook.overrideRoot = nil }
        let (rows, sessions) = CopilotUsage.load()
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func folderWithoutEventsLogIsSkipped() throws {
        // ~/.copilot/session-state also holds lock folders that have no transcript. They are not sessions.
        let fixture = try Fixture(sessions: [])
        defer { fixture.remove() }
        let stray = fixture.root + "/not-a-session"
        try FileManager.default.createDirectory(atPath: stray, withIntermediateDirectories: true)
        try "id: x\n".write(toFile: stray + "/workspace.yaml", atomically: true, encoding: .utf8)

        let (rows, sessions) = fixture.load()
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func garbageLineDoesNotStopTheParse() throws {
        // A truncated or half-written line must be skipped, not abort the session.
        let fixture = try Fixture(sessions: [
            .init(id: "garbage",
                  workspace: "id: garbage\ncwd: /Users/tester/code/demo\nname: Half written\n",
                  events: [
                    usageRecord(model: "gpt-5", input: 100, output: 20, cacheRead: 0, cacheWrite: 0, cost: 0,
                                at: "2026-11-13T10:00:00.000Z"),
                    #"{"type":"session.usage_record","data":{"usage":{"model":"gpt-5","in"#,
                    "not json at all",
                    "{}",
                    usageRecord(model: "gpt-5", input: 200, output: 40, cacheRead: 0, cacheWrite: 0, cost: 0,
                                at: "2026-11-13T10:05:00.000Z"),
                  ]),
        ])
        defer { fixture.remove() }

        let (rows, sessions) = fixture.load()
        #expect(rows.count == 2)
        #expect(sessions.count == 1)
        #expect(sessions.first?.tokens == 360)
    }

    @Test func usageRecordWithoutTokensProducesNoRowButKeepsTheSession() throws {
        let fixture = try Fixture(sessions: [
            .init(id: "empty",
                  workspace: "id: empty\ncwd: /Users/tester/code/demo\ncreated_at: 2026-11-14T11:00:00.000Z\n",
                  events: [usageRecord(model: "gpt-5", input: 0, output: 0, cacheRead: 0, cacheWrite: 0, cost: 0,
                                       at: "2026-11-14T11:00:05.000Z")]),
        ])
        defer { fixture.remove() }

        let (rows, sessions) = fixture.load()
        #expect(rows.isEmpty)
        #expect(sessions.count == 1)
        #expect(sessions.first?.tokens == 0)
        #expect(sessions.first?.cost == 0)
    }

    @Test func repeatedLoadIsIdentical() throws {
        let fixture = try Fixture(sessions: [
            .init(id: "b-session", workspace: "id: b-session\ncwd: /Users/tester/code/beta\nname: B\n",
                  events: [usageRecord(model: "gpt-5", input: 5, output: 5, cacheRead: 0, cacheWrite: 0, cost: 0,
                                       at: "2026-11-15T10:00:00.000Z")]),
            .init(id: "a-session", workspace: "id: a-session\ncwd: /Users/tester/code/alpha\nname: A\n",
                  events: [usageRecord(model: "gpt-5", input: 5, output: 5, cacheRead: 0, cacheWrite: 0, cost: 0,
                                       at: "2026-11-15T11:00:00.000Z")]),
        ])
        defer { fixture.remove() }

        let one = fixture.load()
        let two = fixture.load()
        #expect(one.1.map(\.sessionID) == ["a-session", "b-session"])   // sorted, not directory order
        #expect(one.0.count == two.0.count)
        #expect(one.0.map(\.session) == two.0.map(\.session))
        #expect(one.1.map(\.file) == two.1.map(\.file))
    }

    // MARK: fixtures

    private struct Session {
        let id: String
        let workspace: String
        let events: [String]
    }

    /// Builds `<tmp>/session-state/<id>/{workspace.yaml, events.jsonl}` and points the adapter at `<tmp>/session-state`.
    private struct Fixture {
        let root: String

        init(sessions: [Session]) throws {
            let tmp = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("copilot-test-\(UUID().uuidString)")
            root = tmp.appendingPathComponent("session-state").path
            try FileManager.default.createDirectory(atPath: root, withIntermediateDirectories: true)
            for s in sessions {
                let dir = root + "/" + s.id
                try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
                try s.workspace.write(toFile: dir + "/workspace.yaml", atomically: true, encoding: .utf8)
                try (s.events.joined(separator: "\n") + "\n").write(toFile: dir + "/events.jsonl", atomically: true, encoding: .utf8)
            }
        }

        func load() -> ([UsageRow], [SessionInfo]) {
            CopilotUsageTestHook.overrideRoot = root
            defer { CopilotUsageTestHook.overrideRoot = nil }
            return CopilotUsage.load()
        }

        func remove() { try? FileManager.default.removeItem(atPath: (root as NSString).deletingLastPathComponent) }
    }

    private func usageRecord(model: String, input: Int, output: Int, cacheRead: Int, cacheWrite: Int,
                             cost: Double, at timestamp: String) -> String {
        // One line on purpose: events.jsonl is line-delimited, so a pretty-printed record is not a valid fixture.
        let data = #"{"usage":{"model":"\#(model)","inputTokens":\#(input),"outputTokens":\#(output),"cacheReadTokens":\#(cacheRead),"cacheWriteTokens":\#(cacheWrite),"reasoningTokens":0,"cost":\#(cost),"apiCallId":"chatcmpl-test","isByok":true,"providerType":"openai"}}"#
        return copilotEvent("session.usage_record", data, timestamp)
    }

    /// One event envelope, matching the real `{type, data, id, timestamp, parentId}` shape.
    private func copilotEvent(_ type: String, _ data: String, _ timestamp: String) -> String {
        #"{"type":"\#(type)","data":\#(data),"id":"\#(UUID().uuidString)","timestamp":"\#(timestamp)","parentId":null}"#
    }
}
