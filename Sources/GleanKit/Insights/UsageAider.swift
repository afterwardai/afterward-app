import Foundation

/// Reads Aider's per-repo `.aider.chat.history.md` files.
///
/// Aider writes a human-readable Markdown transcript into the repo being worked on, and after every assistant turn
/// it appends a `> Tokens: … sent, … received.` line and a `> Cost: $X message, $Y session.` line. Those footers are
/// the source of truth for per-session spend — Aider computes cost via litellm so it is as accurate as what the tool
/// itself shows the user.
///
/// We walk the user's configured project roots (from `ToolSettings.roots`) rather than crawling all of `$HOME`, then
/// look for `.aider.chat.history.md` at the top of each repo. One session per file: Aider doesn't rotate the history,
/// so the whole file is one evolving conversation per repo.
///
/// Honours `ToolSettings.enabled("aider")`.
enum AiderUsage {
    static let historyName = ".aider.chat.history.md"

    static func load() -> ([UsageRow], [SessionInfo]) {
        let fm = FileManager.default
        var paths = [String]()
        // Walk one level deep under each configured project root: `~/Developer/<repo>/.aider.chat.history.md`.
        // Two levels is enough for the common layouts (`~/code/github/user/repo/`) at a bounded cost.
        for root in ToolSettings.roots {
            guard let entries = try? fm.contentsOfDirectory(atPath: root) else { continue }
            for e in entries {
                let direct = "\(root)/\(e)/\(historyName)"
                if fm.fileExists(atPath: direct) { paths.append(direct); continue }
                // Second level (user/org layer): `~/root/user/repo/.aider.chat.history.md`.
                if let sub = try? fm.contentsOfDirectory(atPath: "\(root)/\(e)") {
                    for s in sub {
                        let p = "\(root)/\(e)/\(s)/\(historyName)"
                        if fm.fileExists(atPath: p) { paths.append(p) }
                    }
                }
            }
        }
        var sessions: [SessionInfo] = []
        var rows: [UsageRow] = []
        for path in paths {
            if let parsed = parse(path: path) {
                sessions.append(parsed.session)
                rows.append(contentsOf: parsed.rows)
            }
        }
        return (rows, sessions)
    }

    struct Parsed { let session: SessionInfo; let rows: [UsageRow] }

    /// Parse one chat history markdown file. Extracts:
    ///   - the first user prompt (lines following `#### ` / `# aider chat started …` header) → title
    ///   - the model from the `# aider chat started …` header footer (or a fallback)
    ///   - per-day totals for tokens and cost, aggregated from each turn's `> Tokens:` / `> Cost:` lines
    static func parse(path: String) -> Parsed? {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path), options: .mappedIfSafe),
              let text = String(data: data, encoding: .utf8) else { return nil }
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        let fm = FileManager.default
        let attrs = (try? fm.attributesOfItem(atPath: path)) ?? [:]
        let mtime = (attrs[.modificationDate] as? Date) ?? Date()

        var title = ""
        var model = "aider"
        var sessionTotalTokensSent = 0
        var sessionTotalTokensReceived = 0
        var sessionTotalCost = 0.0
        var lastMessageCost = 0.0

        // Walk the file once. Aider's turn footer lines always start with `> Tokens:` or `> Cost:`. The user prompts
        // are preceded by `#### ` (Aider's own convention). Model + session restart markers look like
        // `# aider chat started at 2026-11-24 10:12 with model gpt-5`.
        for i in 0..<lines.count {
            let line = lines[i]
            if title.isEmpty, line.hasPrefix("#### ") {
                let t = String(line.dropFirst(5)).trimmingCharacters(in: .whitespaces)
                if !t.isEmpty, !t.hasPrefix("/") { title = String(t.prefix(100)) }
            }
            if line.hasPrefix("# aider chat started") {
                // Model follows `with model `. Take the trailing token.
                if let r = line.range(of: "with model ") {
                    let rest = String(line[r.upperBound...]).trimmingCharacters(in: .whitespaces)
                    if !rest.isEmpty { model = rest }
                }
            }
            if line.hasPrefix("> Tokens:") || line.hasPrefix("> **Tokens:**") {
                let (sent, received) = parseTokenLine(line)
                sessionTotalTokensSent = max(sessionTotalTokensSent, sent)       // session-wide, from litellm counters
                sessionTotalTokensReceived = max(sessionTotalTokensReceived, received)
            }
            if line.hasPrefix("> Cost:") || line.hasPrefix("> **Cost:**") {
                let (msg, session) = parseCostLine(line)
                if msg > 0 { lastMessageCost = msg }
                if session > 0 { sessionTotalCost = max(sessionTotalCost, session) }
            }
        }

        // The repo folder is `path` minus `/.aider.chat.history.md`.
        let cwd = (path as NSString).deletingLastPathComponent
        let project = (cwd as NSString).lastPathComponent
        let first = (attrs[.creationDate] as? Date) ?? mtime
        let last = mtime

        let totalTokens = sessionTotalTokensSent + sessionTotalTokensReceived
        let session = SessionInfo(
            file: path,
            sessionID: "aider-\(project)",
            agent: .aider,
            title: title.isEmpty ? "Aider chat in \(project)" : title,
            cwd: cwd,
            project: project,
            first: first, last: last,
            cost: sessionTotalCost,
            tokens: totalTokens,
            bytes: (attrs[.size] as? Int64) ?? 0)

        // One UsageRow carrying the whole session's totals, dated at the last activity day. Aider doesn't persist
        // per-day splits in the history markdown; the Insights charts will bucket this session into one day, which is
        // what the Aider UI itself shows under "session cost".
        let row = UsageRow(
            agent: .aider,
            day: Calendar.current.startOfDay(for: last),
            model: model,
            project: project,
            session: "aider-\(project)",
            input: sessionTotalTokensSent,
            output: sessionTotalTokensReceived,
            cacheRead: 0, cacheWrite: 0,
            // Aider's reported session cost is authoritative when present; fall back to the per-message figure.
            costOverride: sessionTotalCost > 0 ? sessionTotalCost : (lastMessageCost > 0 ? lastMessageCost : nil))

        return Parsed(session: session, rows: totalTokens > 0 ? [row] : [])
    }

    /// Parse a line like `> Tokens: 5.4k sent, 180 cache write, 1.4k cache hit, 320 received.`
    /// Returns `(sent, received)` as integers. Numbers that look like "5.4k" or "2.1M" are expanded.
    static func parseTokenLine(_ line: String) -> (sent: Int, received: Int) {
        let sent = extractCount(line, before: "sent")
        let received = extractCount(line, before: "received")
        return (sent, received)
    }

    /// Parse a line like `> Cost: $0.42 message, $12.34 session.`
    /// Returns `(message, session)` in USD. Values are zero when the label isn't present.
    static func parseCostLine(_ line: String) -> (message: Double, session: Double) {
        let message = extractDollars(line, before: "message")
        let session = extractDollars(line, before: "session")
        return (message, session)
    }

    /// Find the number immediately preceding `label` in `line`. Accepts `5`, `5.4`, `5.4k`, `2.1M`, `1,234`.
    private static func extractCount(_ line: String, before label: String) -> Int {
        guard let r = line.range(of: label) else { return 0 }
        let prefix = line[..<r.lowerBound]
        // Walk back from r.lowerBound collecting digits, `.`, `,`, `k`/`K`/`m`/`M`.
        let chars = Array(prefix).reversed()
        var buf = [Character]()
        var sawDigit = false
        for c in chars {
            if c.isWhitespace || c == "," { if sawDigit, !buf.isEmpty { continue } ; if !buf.isEmpty { break } ; continue }
            if c.isNumber || c == "." || c == "k" || c == "K" || c == "m" || c == "M" {
                buf.append(c); sawDigit = sawDigit || c.isNumber
            } else if sawDigit { break }
        }
        let token = String(buf.reversed()).replacingOccurrences(of: ",", with: "")
        guard !token.isEmpty, let value = expandCount(token) else { return 0 }
        return value
    }

    private static func extractDollars(_ line: String, before label: String) -> Double {
        guard let r = line.range(of: label) else { return 0 }
        let prefix = line[..<r.lowerBound]
        // Find the last `$` before `label`, take the numeric chunk after it.
        guard let dollar = prefix.range(of: "$", options: .backwards) else { return 0 }
        let rest = prefix[dollar.upperBound...]
        let numChars = rest.prefix { $0.isNumber || $0 == "." }
        return Double(numChars) ?? 0
    }

    /// Expand "5.4k" → 5400, "2.1M" → 2100000, plain "123" → 123.
    static func expandCount(_ token: String) -> Int? {
        let lower = token.lowercased()
        if lower.hasSuffix("k") {
            if let v = Double(lower.dropLast()) { return Int(v * 1_000) }
        } else if lower.hasSuffix("m") {
            if let v = Double(lower.dropLast()) { return Int(v * 1_000_000) }
        }
        if let v = Int(lower) { return v }
        if let v = Double(lower) { return Int(v) }
        return nil
    }
}

enum AiderAdapter: AgentAdapter {
    static let id = "aider"
    /// Walks project roots; no single file to sign. Each history file is small so the walk is cheap.
    static var signaturePath: String? { nil }
    static func load() -> ([UsageRow], [SessionInfo]) { AiderUsage.load() }
}
