import Foundation
import Testing
@testable import AfterwardKit

@Suite("DeepSeek Harness transcript parser reads session.v4 JSONL", .serialized)
struct DeepSeekSessionParserTests {
    // dsh writes one folder per session under ~/.dsh/sessions/<encoded-project>/<session-folder>/ holding a
    // `session.v4.jsonl.zstd` transcript: a session header line, then an event log where `assistant/message` events carry
    // the token usage. The fixtures below reproduce the real shapes. Most tests use the uncompressed `session.v4.jsonl`
    // variant so they do not depend on a zstd binary being installed; the compressed path has its own test that runs
    // only when the machine has one, plus a test that pins the graceful "no zstd" degradation.

    @Test func readsUsageAndMetadataFromATranscript() throws {
        let fixture = try Fixture(sessions: [
            .init(folder: "session-63707ba2-b557-420b-b5e8-d3f16161289b",
                  project: "--Users-tester-code-ai-keeper--",
                  lines: [
                    header(id: "session-63707ba2-b557-420b-b5e8-d3f16161289b",
                           cwd: "/Users/tester/code/ai-keeper", createdAt: 1_796_311_947_166),
                    // Not the human's turn: dsh files context echoes as user/message too, and they must not title.
                    userMessage(kind: "working-directory",
                                text: #"The working directory changed from "/a" to "/b"."#, at: 1_796_311_947_180),
                    userMessage(kind: "user",
                                text: "Add the Copilot and DeepSeek adapters", at: 1_796_312_016_185),
                    assistantMessage(model: "deepseek-v4.1-flash-1017", input: 5943, output: 322, cacheRead: 11520,
                                     at: 1_796_312_018_935),
                    assistantMessage(model: "deepseek-v4.1-flash-1017", input: 1078, output: 250, cacheRead: 17408,
                                     at: 1_796_312_023_578),
                  ]),
        ])
        defer { fixture.remove() }

        let (rows, sessions) = fixture.load()
        #expect(rows.count == 2)
        let session = try #require(sessions.first)
        #expect(sessions.count == 1)
        #expect(session.agent == .deepseek)
        // The full `session-<uuid>` id is kept: that is what the header says and what `dsh resume <id>` takes.
        #expect(session.sessionID == "session-63707ba2-b557-420b-b5e8-d3f16161289b")
        #expect(session.title == "Add the Copilot and DeepSeek adapters")
        #expect(session.cwd == "/Users/tester/code/ai-keeper")
        #expect(session.project == "ai-keeper")
        #expect(session.tokens == 5943 + 322 + 11520 + 1078 + 250 + 17408)
        #expect(session.cost > 0)   // estimated through ModelPricing, dsh records no USD
        #expect(session.file.hasSuffix("/session.v4.jsonl"))
        #expect(session.bytes > 0)
        #expect(session.first == Date(timeIntervalSince1970: 1_796_311_947.166))
        #expect(session.last == Date(timeIntervalSince1970: 1_796_312_023.578))

        // Rows come back sorted, so pick by the token counts rather than by position.
        let first = try #require(rows.first { $0.input == 5943 })
        #expect(first.output == 322)
        #expect(first.cacheRead == 11520)   // dsh reports it separately, so input excludes it
        #expect(first.model == "deepseek-v4.1-flash-1017")
        #expect(first.project == "ai-keeper")
        #expect(first.session == "session-63707ba2-b557-420b-b5e8-d3f16161289b")
        #expect(first.costOverride == nil)   // no fabricated per-row USD
        #expect(first.day == Calendar.current.startOfDay(for: Date(timeIntervalSince1970: 1_796_312_018.935)))
    }

    @Test func modelFallsBackToTheServedResponseModel() throws {
        // `source.model` is the requested id; `source.replayState.response.responseModel` is what actually served it.
        let fixture = try Fixture(sessions: [
            .init(folder: "s1", project: "--p--", lines: [
                header(id: "session-11111111-1111-1111-1111-111111111111", cwd: "/tmp/p", createdAt: 1_796_000_000_000),
                assistantMessage(model: nil, servedModel: "deepseek-v4-pro", input: 100, output: 20, cacheRead: 0,
                                 at: 1_796_000_010_000),
            ]),
        ])
        defer { fixture.remove() }

        let (rows, _) = fixture.load()
        #expect(rows.first?.model == "deepseek-v4-pro")
    }

    @Test func zeroUsageEventsDoNotBecomeRows() throws {
        // `assistant/attempt` retries carry all-zero usage chunks; a failed request costs nothing and must not be billed.
        let fixture = try Fixture(sessions: [
            .init(folder: "s2", project: "--p--", lines: [
                header(id: "session-22222222-2222-2222-2222-222222222222", cwd: "/tmp/p", createdAt: 1_796_000_000_000),
                userMessage(kind: "user", text: "try something", at: 1_796_000_005_000),
                assistantMessage(model: "deepseek-v4", input: 0, output: 0, cacheRead: 0, at: 1_796_000_010_000),
                attemptZeroUsage(at: 1_796_000_011_000),
                assistantMessage(model: "deepseek-v4", input: 500, output: 50, cacheRead: 0, at: 1_796_000_020_000),
            ]),
        ])
        defer { fixture.remove() }

        let (rows, sessions) = fixture.load()
        #expect(rows.count == 1)
        #expect(rows.first?.input == 500)
        #expect(sessions.first?.tokens == 550)
    }

    @Test func missingStoreYieldsNothing() {
        DeepSeekUsageTestHook.overrideRoot = "/nonexistent/dsh-sessions-\(UUID().uuidString)"
        DeepSeekUsageTestHook.overrideProjCacheRoot = nil
        defer { DeepSeekUsageTestHook.overrideRoot = nil }
        let (rows, sessions) = DeepSeekUsage.load()
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func folderWithoutATranscriptIsNotASession() throws {
        let fixture = try Fixture(sessions: [])
        defer { fixture.remove() }
        let stray = fixture.root + "/--p--/session-lock-only"
        try FileManager.default.createDirectory(atPath: stray, withIntermediateDirectories: true)
        try "".write(toFile: stray + "/session.lock", atomically: true, encoding: .utf8)

        let (rows, sessions) = fixture.load()
        #expect(rows.isEmpty)
        #expect(sessions.isEmpty)
    }

    @Test func garbageLineDoesNotStopTheParse() throws {
        let fixture = try Fixture(sessions: [
            .init(folder: "s3", project: "--p--", lines: [
                header(id: "session-33333333-3333-3333-3333-333333333333", cwd: "/tmp/p", createdAt: 1_796_000_000_000),
                userMessage(kind: "user", text: "half a log", at: 1_796_000_005_000),
                #"{"type":"assistant/message","seq":9,"time":1796000010000,"data":{"usage":{"input"#,
                "not json at all",
                "{}",
                assistantMessage(model: "deepseek-v4", input: 300, output: 30, cacheRead: 0, at: 1_796_000_020_000),
            ]),
        ])
        defer { fixture.remove() }

        let (rows, sessions) = fixture.load()
        #expect(rows.count == 1)
        #expect(sessions.count == 1)
        #expect(sessions.first?.tokens == 330)
    }

    @Test func withoutZstdBinarySessionsAreStillListedWithoutUsage() throws {
        // A compressed transcript we cannot read must degrade to "session known, no spend" — never invented tokens.
        let fixture = try Fixture(sessions: [
            .init(folder: "session-44444444-4444-4444-4444-444444444444", project: "--p--", lines: [
                header(id: "session-44444444-4444-4444-4444-444444444444", cwd: "/tmp/compressed",
                       createdAt: 1_796_000_000_000),
                userMessage(kind: "user", text: "unreadable history", at: 1_796_000_005_000),
                assistantMessage(model: "deepseek-v4", input: 1000, output: 100, cacheRead: 0, at: 1_796_000_010_000),
            ], compressed: true),
        ])
        defer { fixture.remove() }

        DeepSeekUsageTestHook.zstdPathOverride = ""   // behave as if no zstd binary is installed
        defer { DeepSeekUsageTestHook.zstdPathOverride = nil }
        DeepSeekUsageTestHook.overrideRoot = fixture.root
        DeepSeekUsageTestHook.overrideProjCacheRoot = fixture.projCacheRoot
        defer {
            DeepSeekUsageTestHook.overrideRoot = nil
            DeepSeekUsageTestHook.overrideProjCacheRoot = nil
        }

        let (rows, sessions) = DeepSeekUsage.load()
        #expect(rows.isEmpty)
        #expect(sessions.count == 1)
        let session = try #require(sessions.first)
        #expect(session.title == "DeepSeek session")
        // cwd comes from the project cache fallback when the transcript cannot be read.
        #expect(session.cwd == "/tmp/compressed")
        #expect(session.file.hasSuffix("/session.v4.jsonl.zstd"))
        #expect(session.tokens == 0)
        #expect(session.cost == 0)
    }

    @Test func compressedTranscriptIsDecodedThroughTheZstdBinary() throws {
        let zstd = ["/opt/homebrew/bin/zstd", "/usr/bin/zstd", "/usr/local/bin/zstd"]
            .first { FileManager.default.isExecutableFile(atPath: $0) }
        // No zstd on this machine: the compressed path is covered by the degradation test above instead.
        let binary = try #require(zstd, "no system zstd to exercise the compressed path")

        let fixture = try Fixture(sessions: [
            .init(folder: "session-55555555-5555-5555-5555-555555555555", project: "--p--", lines: [
                header(id: "session-55555555-5555-5555-5555-555555555555", cwd: "/tmp/gzip", createdAt: 1_796_000_000_000),
                userMessage(kind: "user", text: "read me through zstd", at: 1_796_000_005_000),
                assistantMessage(model: "deepseek-v4.1-flash-1017", input: 400, output: 40, cacheRead: 800,
                                 at: 1_796_000_010_000),
            ], compressed: true),
        ])
        defer { fixture.remove() }

        DeepSeekUsageTestHook.zstdPathOverride = binary
        DeepSeekUsageTestHook.overrideRoot = fixture.root
        DeepSeekUsageTestHook.overrideProjCacheRoot = fixture.projCacheRoot
        defer {
            DeepSeekUsageTestHook.zstdPathOverride = nil
            DeepSeekUsageTestHook.overrideRoot = nil
            DeepSeekUsageTestHook.overrideProjCacheRoot = nil
        }

        let (rows, sessions) = DeepSeekUsage.load()
        #expect(sessions.count == 1)
        #expect(try #require(sessions.first).cwd == "/tmp/gzip")
        #expect(sessions.first?.tokens == 1240)
        let row = try #require(rows.first)
        #expect(row.input == 400)
        #expect(row.cacheRead == 800)
        #expect(row.output == 40)
    }

    @Test func repeatedLoadIsIdentical() throws {
        let fixture = try Fixture(sessions: [
            .init(folder: "b", project: "--p--", lines: [
                header(id: "session-bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb", cwd: "/tmp/b", createdAt: 1_796_000_000_000),
                userMessage(kind: "user", text: "beta work", at: 1_796_000_005_000),
                assistantMessage(model: "deepseek-v4", input: 10, output: 5, cacheRead: 0, at: 1_796_000_010_000),
            ]),
            .init(folder: "a", project: "--p--", lines: [
                header(id: "session-aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa", cwd: "/tmp/a", createdAt: 1_796_000_000_000),
                userMessage(kind: "user", text: "alpha work", at: 1_796_000_005_000),
                assistantMessage(model: "deepseek-v4", input: 10, output: 5, cacheRead: 0, at: 1_796_000_010_000),
            ]),
        ])
        defer { fixture.remove() }

        let one = fixture.load()
        let two = fixture.load()
        #expect(one.1.map(\.sessionID) == [
            "session-aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
            "session-bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
        ])
        #expect(one.0.map(\.session) == two.0.map(\.session))
        #expect(one.1.map(\.file) == two.1.map(\.file))
    }

    // MARK: fixtures

    private struct Session {
        let folder: String
        let project: String
        let lines: [String]
        var compressed = false
    }

    /// Builds `<tmp>/sessions/<project>/<folder>/session.v4.jsonl[.zstd]` plus a project cache beside it, and points the
    /// adapter at `<tmp>/sessions`. The `.zstd` variant is produced by compressing the JSONL with the system binary, so
    /// the fixture is a real zstd stream rather than a placeholder.
    private struct Fixture {
        let base: String
        let root: String
        let projCacheRoot: String

        init(sessions: [Session]) throws {
            let tmp = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("dsh-test-\(UUID().uuidString)")
            base = tmp.path
            root = tmp.appendingPathComponent("sessions").path
            projCacheRoot = tmp.appendingPathComponent("projcache").path
            try FileManager.default.createDirectory(atPath: root, withIntermediateDirectories: true)
            try FileManager.default.createDirectory(atPath: projCacheRoot, withIntermediateDirectories: true)

            for s in sessions {
                let dir = root + "/" + s.project + "/" + s.folder
                try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
                try "".write(toFile: dir + "/session.lock", atomically: true, encoding: .utf8)
                let jsonl = s.lines.joined(separator: "\n") + "\n"
                if s.compressed {
                    let plain = (base as NSString).appendingPathComponent("tmp-\(UUID().uuidString).jsonl")
                    try jsonl.write(toFile: plain, atomically: true, encoding: .utf8)
                    defer { try? FileManager.default.removeItem(atPath: plain) }
                    // `zstd -q -f -o <out> <in>` keeps stdout clean; the adapter never sees the fixture's own path.
                    let out = dir + "/session.v4.jsonl.zstd"
                    let r = Shell.run(zstdBinary() ?? "/usr/bin/false", ["-q", "-f", "-o", out, plain])
                    try #require(r.status == 0, "could not compress the fixture transcript")
                } else {
                    try jsonl.write(toFile: dir + "/session.v4.jsonl", atomically: true, encoding: .utf8)
                }
                // The derived metadata cache is what a compressed transcript falls back to for cwd/createdAt.
                try writeProjCache(id: s.folder, cwd: cwdOf(s.lines), createdAt: createdAtOf(s.lines))
            }
        }

        private func writeProjCache(id: String, cwd: String, createdAt: Int) throws {
            let json = #"{"version":7,"record":{"identity":{"formatVersion":4,"createdAt":\#(createdAt),"cwd":"\#(cwd)","isSeeded":false,"inheritedEventCount":0},"rows":{}}}"#
            try json.write(toFile: projCacheRoot + "/" + id + ".json", atomically: true, encoding: .utf8)
            // The cache is keyed by the bare uuid; write that form too so `session-<uuid>` folders resolve.
            if id.hasPrefix("session-") {
                let bare = String(id.dropFirst("session-".count))
                try json.write(toFile: projCacheRoot + "/" + bare + ".json", atomically: true, encoding: .utf8)
            }
        }

        private func cwdOf(_ lines: [String]) -> String {
            for line in lines where line.contains("\"cwd\"") {
                if let data = line.data(using: .utf8),
                   let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                   let cwd = o["cwd"] as? String { return cwd }
            }
            return ""
        }

        private func createdAtOf(_ lines: [String]) -> Int {
            for line in lines {
                if let data = line.data(using: .utf8),
                   let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                   let created = o["createdAt"] as? Int { return created }
            }
            return 0
        }

        func zstdBinary() -> String? {
            ["/opt/homebrew/bin/zstd", "/usr/bin/zstd", "/usr/local/bin/zstd"]
                .first { FileManager.default.isExecutableFile(atPath: $0) }
        }

        func load() -> ([UsageRow], [SessionInfo]) {
            DeepSeekUsageTestHook.overrideRoot = root
            DeepSeekUsageTestHook.overrideProjCacheRoot = projCacheRoot
            DeepSeekUsageTestHook.zstdPathOverride = nil
            defer {
                DeepSeekUsageTestHook.overrideRoot = nil
                DeepSeekUsageTestHook.overrideProjCacheRoot = nil
            }
            return DeepSeekUsage.load()
        }

        func remove() { try? FileManager.default.removeItem(atPath: base) }
    }

    // MARK: synthetic event lines

    private func header(id: String, cwd: String, createdAt: Int) -> String {
        #"{"type":"session","version":4,"id":"\#(id)","createdAt":\#(createdAt),"cwd":"\#(cwd)","isSeeded":false,"delegationDepth":0,"agentPreset":"standard"}"#
    }

    private func userMessage(kind: String, text: String, at time: Int) -> String {
        #"{"type":"user/message","seq":1,"time":\#(time),"data":{"content":[{"type":"text","text":"\#(escape(text))"}],"source":{"kind":"\#(kind)"},"role":"user"}}"#
    }

    private func assistantMessage(model: String?, servedModel: String? = nil, input: Int, output: Int,
                                  cacheRead: Int, at time: Int) -> String {
        // `source.model` is the requested id; `replayState.response.responseModel` is what actually served the request.
        var fields: [String] = [#""kind":"model","provider":"architect""#]
        if let model { fields.append(#""model":"\#(model)""#) }
        if let servedModel {
            fields.append(#""replayState":{"response":{"responseModel":"\#(servedModel)"}}"#)
        } else {
            fields.append(#""replayState":{"response":{}}"#)
        }
        let source = fields.joined(separator: ",")
        let usage = #""usage":{"inputTokens":\#(input),"outputTokens":\#(output),"totalTokens":\#(input + output + cacheRead),"cacheReadTokens":\#(cacheRead)}"#
        return #"{"type":"assistant/message","seq":2,"time":\#(time),"data":{"turn":1,"step":1,"message":{"role":"assistant","content":[{"type":"text","text":"ok"}],"source":{\#(source)}},\#(usage)}}"#
    }

    private func attemptZeroUsage(at time: Int) -> String {
        #"{"type":"assistant/attempt","seq":3,"time":\#(time),"data":{"turn":1,"step":1,"stream":[{"type":"chunk","time":\#(time),"chunk":{"type":"usage","usage":{"inputTokens":0,"outputTokens":0,"totalTokens":0}}}]}}"#
    }

    private func escape(_ s: String) -> String {
        s.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
    }

    // MARK: - Parse cache

    /// The parse cache is what keeps a reload cheap: dsh's corpus on a real machine measured ~3.2s of decompression and
    /// JSON work, and `UsageParser.load()` runs on every reload (the budget check refreshes usage every five minutes).
    /// These tests pin the two properties the cache must have — it must not change the answer, and it must notice a
    /// change. They live in this suite rather than their own because they drive the same process-wide test hook, and two
    /// separately serialised suites still run concurrently with each other.
    @Test func repeatedLoadsReturnTheSameResult() throws {
        let transcript = """
        {"type":"session","version":4,"id":"session-cache-1","createdAt":1792407313646,"cwd":"/Users/tester/code/demo","isSeeded":false,"delegationDepth":0,"agentPreset":"standard"}
        {"type":"user/message","seq":1,"time":1792407313700,"data":{"source":{"kind":"user"},"content":[{"type":"text","text":"Fix the cache"}]}}
        {"type":"assistant/message","seq":2,"time":1792407327958,"data":{"message":{"source":{"model":"deepseek-v4.1"}},"usage":{"inputTokens":1000,"outputTokens":50,"totalTokens":1050,"cacheReadTokens":200}}}
        """
        let root = try cacheFixture(transcript)
        defer { try? FileManager.default.removeItem(atPath: root) }

        let first = overRoot(root) { DeepSeekAdapter.load() }
        // The second call is served from the in-memory cache: it must be the same answer, not a second parse.
        let second = overRoot(root) { DeepSeekAdapter.load() }
        #expect(first.1.map(\.sessionID) == second.1.map(\.sessionID))
        #expect(first.1.map(\.tokens) == second.1.map(\.tokens))
        #expect(first.0.map(\.tokens) == second.0.map(\.tokens))
        #expect(first.0.count == 1)
        #expect(second.0.count == 1)
        #expect(second.1.first?.title == "Fix the cache")
    }

    @Test func anAppendedTranscriptIsReparsed() throws {
        let header = """
        {"type":"session","version":4,"id":"session-cache-2","createdAt":1792407313646,"cwd":"/Users/tester/code/demo","isSeeded":false,"delegationDepth":0,"agentPreset":"standard"}
        """
        let firstEvent = """
        {"type":"assistant/message","seq":2,"time":1792407327958,"data":{"message":{"source":{"model":"deepseek-v4.1"}},"usage":{"inputTokens":1000,"outputTokens":50,"totalTokens":1050,"cacheReadTokens":0}}}
        """
        let root = try cacheFixture(header + "\n" + firstEvent + "\n")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let before = overRoot(root) { DeepSeekAdapter.load() }
        #expect(before.0.count == 1)

        // A live session grows: appending must invalidate the entry, or the app would show stale totals forever.
        let more = """
        {"type":"assistant/message","seq":3,"time":1792407350000,"data":{"message":{"source":{"model":"deepseek-v4.1"}},"usage":{"inputTokens":500,"outputTokens":25,"totalTokens":525,"cacheReadTokens":0}}}
        """
        try appendToTranscript(root, more + "\n")
        let after = overRoot(root) { DeepSeekAdapter.load() }
        #expect(after.0.count == 2, "an appended response must be picked up, not served from cache")
        #expect(after.1.first!.tokens > before.1.first!.tokens)
    }

    /// Points the adapter at a fixture root for the duration of `body`, then restores the real home.
    private func overRoot(_ root: String, _ body: () -> ([UsageRow], [SessionInfo])) -> ([UsageRow], [SessionInfo]) {
        DeepSeekUsageTestHook.overrideRoot = root
        DeepSeekUsageTestHook.overrideProjCacheRoot = "/nonexistent/\(UUID().uuidString)"
        defer {
            DeepSeekUsageTestHook.overrideRoot = nil
            DeepSeekUsageTestHook.overrideProjCacheRoot = nil
        }
        return body()
    }

    /// `<root>/<project>/<session>/session.v4.jsonl` — the plain, uncompressed form the parser also accepts.
    private func cacheFixture(_ transcript: String) throws -> String {
        let tmp = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("dsh-cache-\(UUID().uuidString)")
        let dir = tmp.appendingPathComponent("project").appendingPathComponent("session-cache")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try transcript.write(to: dir.appendingPathComponent("session.v4.jsonl"), atomically: true, encoding: .utf8)
        return tmp.path
    }

    private func appendToTranscript(_ root: String, _ text: String) throws {
        let path = "\(root)/project/session-cache/session.v4.jsonl"
        let h = try FileHandle(forWritingTo: URL(fileURLWithPath: path))
        defer { try? h.close() }
        try h.seekToEnd()
        try h.write(contentsOf: Data(text.utf8))
    }
}
