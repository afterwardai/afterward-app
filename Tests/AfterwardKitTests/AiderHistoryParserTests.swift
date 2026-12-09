import Foundation
import Testing
@testable import AfterwardKit

@Suite("Aider history parser handles the real footer formats")
struct AiderHistoryParserTests {
    // These are the exact string shapes aider emits into .aider.chat.history.md after every assistant turn,
    // taken from aider/coders/base_coder.py (the `tokens_report` and `cost_report` f-strings). If upstream
    // changes them, these tests will break — which is exactly what we want so we notice the drift instead of
    // silently reporting $0 for every Aider session.

    @Test func parsesTokenLineWithPlainNumbers() {
        let (sent, received) = AiderUsage.parseTokenLine("> Tokens: 1,234 sent, 567 received.")
        #expect(sent == 1234)
        #expect(received == 567)
    }

    @Test func parsesTokenLineWithKAndMAbbreviations() {
        let (sent, received) = AiderUsage.parseTokenLine("> Tokens: 5.4k sent, 2.1M received.")
        #expect(sent == 5_400)
        #expect(received == 2_100_000)
    }

    @Test func parsesTokenLineWithCacheWriteAndHit() {
        // Real line from aider when caching is on. Middle fields ("cache write", "cache hit") must not confuse
        // the sent/received picks.
        let line = "> Tokens: 5.2k sent, 180 cache write, 1.4k cache hit, 320 received."
        let (sent, received) = AiderUsage.parseTokenLine(line)
        #expect(sent == 5_200)
        #expect(received == 320)
    }

    @Test func parsesCostLine() {
        let (msg, session) = AiderUsage.parseCostLine("> Cost: $0.42 message, $12.34 session.")
        #expect(abs(msg - 0.42) < 1e-9)
        #expect(abs(session - 12.34) < 1e-9)
    }

    @Test func parsesCostLineWithFractionalFormatter() {
        // When the message cost is under $0.01, aider's format_cost() switches to extra decimals.
        let (msg, session) = AiderUsage.parseCostLine("> Cost: $0.0048 message, $0.34 session.")
        #expect(abs(msg - 0.0048) < 1e-12)
        #expect(abs(session - 0.34) < 1e-9)
    }

    @Test func expandsCountSuffixes() {
        #expect(AiderUsage.expandCount("123") == 123)
        #expect(AiderUsage.expandCount("5.4k") == 5_400)
        #expect(AiderUsage.expandCount("2.1m") == 2_100_000)
        #expect(AiderUsage.expandCount("2.1M") == 2_100_000)
        #expect(AiderUsage.expandCount("0") == 0)
    }

    @Test func endToEndParseOfASyntheticHistory() throws {
        // A realistic .aider.chat.history.md: a header, one user prompt, one assistant reply, one footer pair.
        // The parser should pull out the title, model, tokens and session cost in one pass.
        let tmp = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("aider-test-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }
        let path = tmp.appendingPathComponent(AiderUsage.historyName).path
        let body = """
        # aider chat started at 2026-11-24 10:12 with model gpt-5

        #### Rewrite the retry logic to use exponential backoff

        Here is the plan I propose:

        - update retry() in src/retry.rs
        - add a unit test

        > Tokens: 5.2k sent, 180 cache write, 1.4k cache hit, 320 received.
        > Cost: $0.42 message, $12.34 session.
        """
        try body.write(toFile: path, atomically: true, encoding: .utf8)

        let parsed = try #require(AiderUsage.parse(path: path))
        #expect(parsed.session.title == "Rewrite the retry logic to use exponential backoff")
        #expect(parsed.session.agent == .aider)
        #expect(parsed.rows.count == 1)
        let row = parsed.rows[0]
        #expect(row.model == "gpt-5")
        #expect(row.input == 5_200)
        #expect(row.output == 320)
        // Session cost from the footer wins over token-estimated cost (costOverride).
        #expect(abs(row.cost - 12.34) < 1e-9)
    }

    @Test func ignoresFilesWithNoFooter() throws {
        // A history file that was never written to (empty or header-only) should produce a SessionInfo so the user
        // still sees the repo listed, but no UsageRow (zero tokens should not inflate the token chart).
        let tmp = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("aider-empty-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }
        let path = tmp.appendingPathComponent(AiderUsage.historyName).path
        try "# aider chat started at 2026-11-24 10:12 with model gpt-5\n".write(toFile: path, atomically: true, encoding: .utf8)

        let parsed = try #require(AiderUsage.parse(path: path))
        #expect(parsed.rows.isEmpty)
        #expect(parsed.session.tokens == 0)
    }
}
