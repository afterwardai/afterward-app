import Foundation

/// Reads GitHub Copilot CLI sessions from `~/.copilot/session-state/<session-uuid>/`.
///
/// A session is a directory, not a file:
///   - `workspace.yaml` — a small flat YAML with `id`, `cwd`, `client_name`, `name` (the session title, may be a bare
///     "hi" or empty), `user_named`, `created_at` and `updated_at` (ISO8601 with milliseconds, e.g.
///     `2026-11-10T07:02:03.576Z`). No YAML parser is linked into the app, so this is read with a line scanner for
///     `key: value` pairs; nested maps are ignored rather than half-understood.
///   - `events.jsonl` — one JSON envelope per line, `{"type": …, "data": {…}, "id": …, "timestamp": <ISO8601>,
///     "parentId": …}`. The events that matter:
///       * `session.start` — `data.sessionId`, `data.selectedModel`, `data.context.cwd`, `data.startTime`.
///       * `session.model_change` — `data.newModel`; the model can change mid-session.
///       * `session.usage_record` — one record per API request and the billing source of truth: `data.usage` carries
///         `model`, `inputTokens`, `outputTokens`, `cacheReadTokens`, `cacheWriteTokens`, `reasoningTokens`, `cost`,
///         `apiCallId`, … The envelope `timestamp` is when the request finished.
///       * `user.message` — `data.content`, the prompt (used for the title when `workspace.yaml` has no name).
///       * `session.shutdown` / `abort` — end of session.
///   - `session.db` — SQLite holding only `todos` and `todo_deps`; skipped, it has no usage in it.
///
/// Token accounting: Copilot's `inputTokens` is the WHOLE prompt, cached part included — it is not an uncached figure.
/// Measured on a real session, `cacheReadTokens` is on average 99.6% of `inputTokens` (256 of 267 records exceed half),
/// so emitting both unmodified would count the same prompt twice and overstate spend by roughly 30×. `UsageRow.input`
/// is documented as *uncached prompt tokens*, so the cached share is subtracted:
/// `input = max(0, inputTokens - cacheReadTokens)`. This is the same contract the Codex parser follows
/// (`Usage.swift`, `parseCodex`: `input: max(0, a.inp - a.cached)`) and it keeps `input + cacheRead == inputTokens`.
/// `reasoningTokens` is already inside `outputTokens` for the OpenAI-compatible providers Copilot talks to, so it is not
/// added again.
///
/// Cost: Copilot writes a per-request `cost` into the usage record. When it is greater than zero it is authoritative and
/// passed through as `costOverride`. A BYOK or custom OpenAI-compatible route commonly reports `cost: 0.0` together with
/// `isByok: true`, which means "this route does not report dollars", not "free" — those rows leave `costOverride` nil so
/// `ModelPricing` estimates the spend and the UI can mark it estimated.
///
/// Honours `ToolSettings.enabled("copilot")` via the adapter registry, which only calls `load()` for enabled tools.
enum CopilotUsage {
    /// Where Copilot keeps session folders. Tests redirect this through `CopilotUsageTestHook.overrideRoot`.
    static var sessionsRoot: String { CopilotUsageTestHook.overrideRoot ?? "\(home)/.copilot/session-state" }

    /// A pathological store should not hang the background parse. Real installs hold one folder per session.
    private static let maxSessions = 2000
    /// An events log this large is not a normal session; skip it rather than spend seconds of CPU on it.
    private static let maxEventBytes: Int64 = 64 << 20

    static func load() -> ([UsageRow], [SessionInfo]) {
        let fm = FileManager.default
        guard let entries = try? fm.contentsOfDirectory(atPath: sessionsRoot), !entries.isEmpty else { return ([], []) }

        var rows: [UsageRow] = []
        var sessions: [SessionInfo] = []

        // Sorted, because directory order is whatever the filesystem hands back: the same store must parse to the same
        // arrays on every reload.
        for name in entries.sorted().prefix(maxSessions) {
            let dir = "\(sessionsRoot)/\(name)"
            var isDir: ObjCBool = false
            guard fm.fileExists(atPath: dir, isDirectory: &isDir), isDir.boolValue else { continue }
            let eventsPath = "\(dir)/events.jsonl"
            guard fm.fileExists(atPath: eventsPath) else { continue }   // a lock or snapshot folder, not a session
            let parsed = parse(sessionDir: dir, eventsPath: eventsPath, folderID: name)
            rows.append(contentsOf: parsed.rows)
            sessions.append(parsed.session)
        }

        // One row per request; rows keep their in-file order, but sort so a future change to the walk order cannot
        // reorder them either.
        rows.sort { ($0.session, $0.day, $0.model, $0.input) < ($1.session, $1.day, $1.model, $1.input) }
        sessions.sort { $0.sessionID < $1.sessionID }
        return (rows, sessions)
    }

    private struct Parsed { var rows: [UsageRow]; var session: SessionInfo }

    /// Parse one session folder. Never fails: a folder with a readable name but a drifted log still becomes a session so
    /// that the history is not silently missing.
    private static func parse(sessionDir dir: String, eventsPath: String, folderID: String) -> Parsed {
        let meta = workspaceYAML(at: "\(dir)/workspace.yaml")
        var sessionID = (meta["id"].flatMap { $0.isEmpty ? nil : $0 }) ?? folderID
        var cwd = meta["cwd"] ?? ""
        var model = ""
        var title = ""
        var first = isoDate(meta["created_at"]) ?? .distantFuture
        var last = isoDate(meta["updated_at"]) ?? .distantPast
        var rows: [UsageRow] = []

        let size = fileSize(eventsPath)
        if size <= maxEventBytes, let data = try? Data(contentsOf: URL(fileURLWithPath: eventsPath), options: .mappedIfSafe) {
            let usageKey = Array("\"session.usage_record\"".utf8)
            let userKey = Array("\"user.message\"".utf8)
            let startKey = Array("\"session.start\"".utf8)
            let modelKey = Array("\"session.model_change\"".utf8)

            Lines.each(data) { line in
                let isUsage = Lines.contains(line, usageKey)
                let isUser = title.isEmpty && Lines.contains(line, userKey)
                let isStart = Lines.contains(line, startKey)
                let isModel = Lines.contains(line, modelKey)
                guard isUsage || isUser || isStart || isModel,
                      let o = try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any],
                      let d = o["data"] as? [String: Any] else { return }

                if let when = (o["timestamp"] as? String).flatMap({ FastDate.parse($0) }) {
                    first = min(first, when)
                    last = max(last, when)
                }

                if isStart {
                    if let id = d["sessionId"] as? String, !id.isEmpty { sessionID = id }
                    if let c = (d["context"] as? [String: Any])?["cwd"] as? String, !c.isEmpty { cwd = c }
                    if model.isEmpty { model = d["selectedModel"] as? String ?? "" }
                }
                if isModel, let m = d["newModel"] as? String, !m.isEmpty { model = m }
                if isUser, let t = promptText(d["content"]) { title = t }
                guard isUsage, let u = d["usage"] as? [String: Any] else { return }

                // `inputTokens` covers the cached prompt too, so split it: the cached share becomes `cacheRead` and only
                // the remainder is uncached input. Adding them unmodified would bill the cached prompt twice.
                let promptTokens = integer(u["inputTokens"])
                let cacheRead = min(integer(u["cacheReadTokens"]), promptTokens)
                let input = max(0, promptTokens - cacheRead)
                let output = integer(u["outputTokens"])
                let cacheWrite = integer(u["cacheWriteTokens"])
                guard promptTokens + output + cacheWrite > 0 else { return }

                let rowModel = (u["model"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? (model.isEmpty ? "copilot" : model)
                let reported = double(u["cost"])
                let when = (o["timestamp"] as? String).flatMap { FastDate.parse($0) }
                    ?? Date(timeIntervalSince1970: 0)
                rows.append(UsageRow(
                    agent: .copilot,
                    day: Calendar.current.startOfDay(for: when),
                    model: rowModel,
                    project: UsageParser.project(from: cwd),
                    session: sessionID,
                    input: input, output: output, cacheRead: cacheRead, cacheWrite: cacheWrite,
                    // Zero means "not reported" (BYOK / custom OpenAI-compatible route), not "free".
                    costOverride: reported > 0 ? reported : nil))
            }
        }

        // Title: Copilot's own `name` first (it is what `copilot --resume` lists and what a user rename writes), then the
        // first prompt, then a label so the row is never blank.
        let project = UsageParser.project(from: cwd)
        let now = mtime(eventsPath)
        let named = (meta["name"] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let info = SessionInfo(
            file: eventsPath,
            sessionID: sessionID,
            agent: .copilot,
            title: !named.isEmpty ? named : (!title.isEmpty ? title : "Copilot session"),
            cwd: cwd,
            project: project,
            first: first == .distantFuture ? (now ?? Date()) : first,
            last: last == .distantPast ? (now ?? Date()) : last,
            cost: rows.reduce(0) { $0 + $1.cost },
            tokens: rows.reduce(0) { $0 + $1.tokens },
            bytes: folderBytes(dir))
        return Parsed(rows: rows, session: info)
    }

    /// The prompt text out of a `user.message` payload: either a plain string or an array of `{type:"text", text:…}`
    /// blocks (which may lead with image blocks). Cleaned through `UsageParser.cleanTitle` like every other adapter.
    private static func promptText(_ content: Any?) -> String? {
        var text: String?
        if let s = content as? String { text = s }
        else if let blocks = content as? [[String: Any]] { text = blocks.first { $0["type"] as? String == "text" }?["text"] as? String }
        guard var t = text?.trimmingCharacters(in: .whitespacesAndNewlines), !t.isEmpty, !t.hasPrefix("<") else { return nil }
        return UsageParser.cleanTitle(&t)
    }

    /// `workspace.yaml` is flat `key: value` lines. Values may contain colons (paths, titles), so only the first one
    /// separates. Quoted values are unquoted; nested (indented) lines are skipped rather than mistaken for top-level keys.
    private static func workspaceYAML(at path: String) -> [String: String] {
        guard let text = try? String(contentsOfFile: path, encoding: .utf8) else { return [:] }
        var out: [String: String] = [:]
        for raw in text.split(separator: "\n", omittingEmptySubsequences: true) {
            guard raw.first != " ", raw.first != "\t", raw.first != "#",
                  let sep = raw.firstIndex(of: ":") else { continue }
            let key = String(raw[raw.startIndex..<sep]).trimmingCharacters(in: .whitespaces)
            guard !key.isEmpty else { continue }
            var value = String(raw[raw.index(after: sep)...]).trimmingCharacters(in: .whitespaces)
            if value.count >= 2, (value.hasPrefix("\"") && value.hasSuffix("\"")) || (value.hasPrefix("'") && value.hasSuffix("'")) {
                value = String(value.dropFirst().dropLast())
            }
            out[key] = value
        }
        return out
    }

    private static func isoDate(_ s: String?) -> Date? {
        guard let s, !s.isEmpty else { return nil }
        return FastDate.parse(s)
    }

    private static func integer(_ v: Any?) -> Int {
        if let i = v as? Int { return i }
        if let d = v as? Double { return Int(d.rounded()) }
        return 0
    }

    private static func double(_ v: Any?) -> Double {
        if let d = v as? Double { return d }
        if let i = v as? Int { return Double(i) }
        return 0
    }

    private static func fileSize(_ path: String) -> Int64 {
        ((try? FileManager.default.attributesOfItem(atPath: path))?[.size] as? NSNumber)?.int64Value ?? 0
    }

    private static func mtime(_ path: String) -> Date? {
        (try? FileManager.default.attributesOfItem(atPath: path)[.modificationDate]) as? Date
    }

    /// Total size of the session folder (the transcript plus checkpoints, rewinds and snapshots Copilot keeps beside it).
    private static func folderBytes(_ path: String) -> Int64 {
        let fm = FileManager.default
        guard let walker = fm.enumerator(at: URL(fileURLWithPath: path),
                                        includingPropertiesForKeys: [.fileSizeKey, .isRegularFileKey]) else { return 0 }
        var total: Int64 = 0
        for case let url as URL in walker {
            let v = try? url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey])
            if v?.isRegularFile == true { total += Int64(v?.fileSize ?? 0) }
        }
        return total
    }
}

enum CopilotAdapter: AgentAdapter {
    static let id = "copilot"
    /// No single file carries the whole state; the sessions root is a directory tree, so this recomputes per reload.
    static var signaturePath: String? { nil }
    static func load() -> ([UsageRow], [SessionInfo]) { CopilotUsage.load() }
}

/// Testing hook: points `CopilotUsage.sessionsRoot` at a synthetic tree. Not used outside tests.
enum CopilotUsageTestHook {
    nonisolated(unsafe) static var overrideRoot: String?
}
