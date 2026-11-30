import Foundation

/// Reads Google's Gemini CLI session transcripts under `~/.gemini/tmp/<project-hash>/chats/*.jsonl`.
///
/// Gemini CLI writes a JSONL per-session chat log (feature off by default in some versions; on by default in others).
/// Each line is a message record with a role, timestamp, optional token usage and model id. The exact field names
/// vary across Gemini CLI releases — we probe the common variants and ignore lines we don't recognise so the parser
/// doesn't crash when the format drifts.
///
/// Honours `ToolSettings.enabled("gemini")`.
enum GeminiUsage {
    static let tmpRoot = "\(home)/.gemini/tmp"

    static func load() -> ([UsageRow], [SessionInfo]) {
        let fm = FileManager.default
        guard let hashes = try? fm.contentsOfDirectory(atPath: tmpRoot), !hashes.isEmpty else { return ([], []) }

        var rows: [UsageRow] = []
        var sessions: [SessionInfo] = []
        for hash in hashes {
            let chatsDir = "\(tmpRoot)/\(hash)/chats"
            guard let files = try? fm.contentsOfDirectory(atPath: chatsDir) else { continue }
            for f in files where f.hasSuffix(".jsonl") || f.hasSuffix(".json") {
                let path = "\(chatsDir)/\(f)"
                guard let parsed = parse(path: path, projectHash: hash) else { continue }
                rows.append(contentsOf: parsed.rows)
                sessions.append(parsed.session)
            }
        }
        return (rows, sessions)
    }

    private struct Parsed { let session: SessionInfo; let rows: [UsageRow] }

    private static func parse(path: String, projectHash: String) -> Parsed? {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path), options: .mappedIfSafe) else { return nil }
        var title = ""
        var cwd = ""
        var model = "gemini"
        var first = Date.distantFuture, last = Date.distantPast
        var perDay: [Date: (input: Int, output: Int)] = [:]
        var sessionIDFromFile = (path as NSString).lastPathComponent
        if let dot = sessionIDFromFile.firstIndex(of: ".") { sessionIDFromFile = String(sessionIDFromFile[..<dot]) }

        // Scan line by line; each JSON object may be a single message (JSONL) or an array wrapping many (JSON). Try
        // JSONL first (the common case) and fall back to a single JSON blob.
        Lines.each(data) { line in
            guard let o = try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any] else { return }
            ingest(o, &title, &cwd, &model, &first, &last, &perDay)
        }
        // If no per-line records were seen, try the whole file as one JSON object or array (older Gemini variant).
        if first == .distantFuture, let o = try? JSONSerialization.jsonObject(with: data) {
            if let arr = o as? [[String: Any]] {
                for rec in arr { ingest(rec, &title, &cwd, &model, &first, &last, &perDay) }
            } else if let dict = o as? [String: Any] {
                // Object with a `messages` or `turns` array: iterate it.
                for key in ["messages", "turns", "events", "chat"] {
                    if let arr = dict[key] as? [[String: Any]] {
                        for rec in arr { ingest(rec, &title, &cwd, &model, &first, &last, &perDay) }
                        break
                    }
                }
                // Title / cwd / model may live at the top level.
                ingest(dict, &title, &cwd, &model, &first, &last, &perDay)
            }
        }
        guard first != .distantFuture else { return nil }

        let proj = UsageParser.project(from: cwd)
        let rows = perDay.map { day, t in
            UsageRow(agent: .gemini, day: day, model: model, project: proj, session: sessionIDFromFile,
                     input: t.input, output: t.output, cacheRead: 0, cacheWrite: 0)
        }
        let bytes = ((try? FileManager.default.attributesOfItem(atPath: path)[.size]) as? Int64) ?? 0
        let session = SessionInfo(
            file: path, sessionID: sessionIDFromFile, agent: .gemini,
            title: title.isEmpty ? "Gemini session" : title,
            cwd: cwd, project: proj.isEmpty ? projectHash : proj,
            first: first, last: last,
            cost: rows.reduce(0) { $0 + $1.cost },
            tokens: rows.reduce(0) { $0 + $1.tokens },
            bytes: bytes)
        return Parsed(session: session, rows: rows)
    }

    /// Ingest one message/record. Tries the handful of field names Gemini CLI has used across releases: `model`,
    /// `modelId`, `role`, `parts[].text`, `usage.{promptTokenCount,candidatesTokenCount}`, `timestamp`, `createdAt`.
    private static func ingest(_ o: [String: Any], _ title: inout String, _ cwd: inout String, _ model: inout String,
                               _ first: inout Date, _ last: inout Date,
                               _ perDay: inout [Date: (input: Int, output: Int)]) {
        if cwd.isEmpty, let c = o["cwd"] as? String { cwd = c }
        if let m = o["model"] as? String { model = m }
        else if let m = o["modelId"] as? String { model = m }

        // Earliest user message text becomes the title.
        if title.isEmpty, (o["role"] as? String) == "user" {
            var text: String?
            if let s = o["text"] as? String { text = s }
            else if let s = o["content"] as? String { text = s }
            else if let parts = o["parts"] as? [[String: Any]] {
                text = parts.compactMap { $0["text"] as? String }.joined(separator: " ")
            }
            if var t = text?.trimmingCharacters(in: .whitespacesAndNewlines), !t.isEmpty, !t.hasPrefix("<"),
               let clean = UsageParser.cleanTitle(&t) { title = clean }
        }

        // Timestamp.
        var when: Date?
        if let s = o["timestamp"] as? String { when = FastDate.parse(s) }
        else if let s = o["createdAt"] as? String { when = FastDate.parse(s) }
        else if let ms = o["timestamp"] as? Double { when = Date(timeIntervalSince1970: ms / 1000) }
        if let w = when { first = min(first, w); last = max(last, w) }

        // Token usage. Gemini's REST shape is `usageMetadata.{promptTokenCount, candidatesTokenCount,
        // totalTokenCount}`; the CLI sometimes nests it under `usage`.
        let usageDict = (o["usageMetadata"] as? [String: Any]) ?? (o["usage"] as? [String: Any])
        guard let u = usageDict else { return }
        let input = (u["promptTokenCount"] as? Int) ?? (u["prompt_tokens"] as? Int) ?? (u["input"] as? Int) ?? 0
        let output = (u["candidatesTokenCount"] as? Int) ?? (u["completion_tokens"] as? Int) ?? (u["output"] as? Int) ?? 0
        guard input + output > 0 else { return }
        let day = Calendar.current.startOfDay(for: when ?? Date())
        var acc = perDay[day] ?? (0, 0)
        acc.input += input; acc.output += output
        perDay[day] = acc
    }
}

enum GeminiAdapter: AgentAdapter {
    static let id = "gemini"
    /// Walks a small tree of per-project folders; no single file to sign.
    static var signaturePath: String? { nil }
    static func load() -> ([UsageRow], [SessionInfo]) { GeminiUsage.load() }
}
