import Foundation

/// Reads DeepSeek Harness (dsh) session transcripts under `~/.dsh/sessions/`.
///
/// Layout, verified against a real install:
///   `~/.dsh/sessions/<encoded-project>/<session-folder>/session.v4.jsonl.zstd`
/// each folder is one session; `<encoded-project>` is the cwd with `/` replaced by `-` surrounded by `--`
/// (`/Users/me/code/app` → `--Users-me-code-app--`). The transcript is a ZSTD-compressed stream of JSONL, so the real
/// filename on disk is `session.v4.jsonl.zstd`; a plain `session.v4.jsonl` is the uncompressed variant of the same data.
///
/// First line is the session header:
///   `{"type":"session","version":4,"id":"session-<uuid>","createdAt":<epoch ms>,"cwd":"/path",
///     "isSeeded":false,"delegationDepth":0,"agentPreset":"standard"}`
/// Then a flat event log, one JSON object per line, `{"type": …, "seq": N, "time": <epoch ms>, "data": {…}}`:
///   - `user/message` — `data.content` is an array of blocks (text, image); `data.source.kind` says who wrote it
///     (`"user"`, `"time-context"`, `"working-directory"`, `"agent-instructions"`, …). Only kind `"user"` is the human's
///     prompt, so that is the only one allowed to become the session title.
///   - `assistant/message` — one completed model response. `data.usage` carries
///     `{inputTokens, outputTokens, totalTokens, cacheReadTokens, cacheWriteTokens}` and `data.message.source.model` is
///     the model id. This is the only place usage is recorded: `assistant/attempt` events carry zeroed usage chunks for
///     requests that failed, so they are ignored.
///   - `session/title` — an optional short title the harness generated later; not used, the first prompt is the title.
///   - `tool/call`, `tool/result`, `step/start`, `step/end`, `turn/start`, `turn/end`, … — not needed here.
///   `~/.dsh/storages/session_projcache/sessions/<uuid>.json` is a derived cache with the same cwd/createdAt; it is only
///   read as a fallback when the transcript itself cannot be decoded.
///
/// Modes and cost: dsh does not record USD cost, so `costOverride` stays nil and spend is estimated through
/// `ModelPricing`. Tokens are whatever the harness recorded per response; nothing is inferred from message text.
/// dsh's `inputTokens` already excludes cache reads (it reports `cacheReadTokens` separately, and
/// `input + output + cacheRead + cacheWrite == totalTokens` holds on every real record), so the mapping is direct.
///
/// Decompression: ZSTD is not in the Swift standard library and this target has no third-party dependencies, so the
/// system `zstd` binary is shelled out to via `Shell.runData`. Without that binary the transcripts stay compressed and
/// unpriceable; sessions are then still listed from their folder name and the project cache, with no usage rows — an
/// honest empty rather than invented tokens. Each file is capped at `maxCompressedBytes` so one runaway transcript cannot
/// wedge the background parse.
///
/// Honours `ToolSettings.enabled("deepseek")` via the adapter registry, which only calls `load()` for enabled tools.
enum DeepSeekUsage {
    /// Where dsh keeps sessions. Tests redirect this through `DeepSeekUsageTestHook.overrideRoot`.
    static var sessionsRoot: String { DeepSeekUsageTestHook.overrideRoot ?? "\(home)/.dsh/sessions" }
    /// The derived per-session metadata cache, read only when a transcript cannot be decoded.
    static var projCacheRoot: String { DeepSeekUsageTestHook.overrideProjCacheRoot ?? "\(home)/.dsh/storages/session_projcache/sessions" }

    /// A pathological store must not hang the background parse; a real install has tens of sessions.
    private static let maxSessions = 5000
    /// Compressed transcript cap. A session this large is abnormal, and decompressing it would dominate the reload.
    private static let maxCompressedBytes: Int64 = 64 << 20

    static func load() -> ([UsageRow], [SessionInfo]) {
        let fm = FileManager.default
        guard let projects = try? fm.contentsOfDirectory(atPath: sessionsRoot), !projects.isEmpty else { return ([], []) }

        var rows: [UsageRow] = []
        var sessions: [SessionInfo] = []
        var budget = maxSessions
        var live = Set<String>()
        // Probe once per load: shelling out per session to find the binary would be wasteful.
        let zstd = zstdPath()

        // Sorted, because directory order is whatever the filesystem hands back and the same store must produce the
        // same arrays on every reload.
        for project in projects.sorted() where budget > 0 {
            let projectPath = "\(sessionsRoot)/\(project)"
            var isDir: ObjCBool = false
            guard fm.fileExists(atPath: projectPath, isDirectory: &isDir), isDir.boolValue else { continue }
            guard let entries = try? fm.contentsOfDirectory(atPath: projectPath) else { continue }
            for name in entries.sorted() where budget > 0 {
                let dir = "\(projectPath)/\(name)"
                var isSessionDir: ObjCBool = false
                guard fm.fileExists(atPath: dir, isDirectory: &isSessionDir), isSessionDir.boolValue else { continue }
                guard let transcript = transcriptPath(dir) else { continue }   // lock files and stray dirs
                budget -= 1
                live.insert(transcript)
                let parsed = cachedParse(transcript: transcript, sessionDir: dir, folderName: name, zstd: zstd)
                rows.append(contentsOf: parsed.rows)
                sessions.append(parsed.session)
            }
        }

        pruneCache(keeping: live)
        rows.sort { ($0.session, $0.day, $0.model, $0.input) < ($1.session, $1.day, $1.model, $1.input) }
        sessions.sort { $0.sessionID < $1.sessionID }
        return (rows, sessions)
    }

    private struct Parsed { var rows: [UsageRow]; var session: SessionInfo }

    /// Parsing one transcript means decompressing it and decoding thousands of JSON lines, which measured ~3.2s for a
    /// 69 MB corpus with 83 sessions. `load()` runs on every reload — the budget check refreshes usage every five
    /// minutes — so doing that work unconditionally would spend seconds of CPU repeatedly for numbers that cannot have
    /// changed. Keyed on the transcript's mtime+size, exactly like `UsageParser.sqliteCached` does for the built-in
    /// agents: an idle store re-parses nothing, and only the session that is being written is read again.
    ///
    /// A dsh transcript is append-only, so mtime+size identifies its content; a live session changes both as it grows.
    private struct CacheEntry { var sig: String; var parsed: Parsed }
    private static let cacheLock = NSLock()
    private nonisolated(unsafe) static var cache: [String: CacheEntry] = [:]

    private static func signature(_ path: String) -> String {
        guard let a = try? FileManager.default.attributesOfItem(atPath: path) else { return "" }
        let m = (a[.modificationDate] as? Date)?.timeIntervalSince1970 ?? 0
        let size = (a[.size] as? NSNumber)?.int64Value ?? 0
        return "\(m)|\(size)"
    }

    private static func cachedParse(transcript: String, sessionDir dir: String, folderName: String, zstd: String?) -> Parsed {
        let sig = signature(transcript)
        cacheLock.lock(); let hit = cache[transcript]; cacheLock.unlock()
        if let hit, !sig.isEmpty, hit.sig == sig { return hit.parsed }
        let parsed = parse(transcript: transcript, sessionDir: dir, folderName: folderName, zstd: zstd)
        if !sig.isEmpty { cacheLock.lock(); cache[transcript] = CacheEntry(sig: sig, parsed: parsed); cacheLock.unlock() }
        return parsed
    }

    /// Drop entries for transcripts that are gone or rotated away, so a long-running app does not hold every session it
    /// has ever seen. Called once per load with the files actually found.
    private static func pruneCache(keeping live: Set<String>) {
        cacheLock.lock(); defer { cacheLock.unlock() }
        guard cache.keys.contains(where: { !live.contains($0) }) else { return }
        cache = cache.filter { live.contains($0.key) }
    }

    /// The transcript file, preferring the compressed one that dsh actually writes.
    private static func transcriptPath(_ dir: String) -> String? {
        let fm = FileManager.default
        let zstd = "\(dir)/session.v4.jsonl.zstd"
        if fm.fileExists(atPath: zstd) { return zstd }
        let plain = "\(dir)/session.v4.jsonl"
        if fm.fileExists(atPath: plain) { return plain }
        return nil
    }

    /// Parse one session folder. Never fails: a session whose transcript cannot be decoded still yields a `SessionInfo`
    /// (title, dates, cwd when known) so the history is not silently missing, just without usage.
    private static func parse(transcript: String, sessionDir dir: String, folderName: String, zstd: String?) -> Parsed {
        let bytes = fileSize(transcript)
        var data: Data?
        if bytes > 0, bytes <= maxCompressedBytes { data = readTranscript(transcript, zstd: zstd) }

        var sessionID = folderName
        var cwd = ""
        var title = ""
        var model = ""
        var first = Date.distantFuture
        var last = Date.distantPast
        var rows: [UsageRow] = []

        if let data, !data.isEmpty {
            // Exact type strings, so the common events (tool results, step boundaries, request headers) never reach
            // JSONSerialization. A busy transcript is mostly tool traffic, so this is what keeps the parse cheap.
            let sessionKey = Array("\"type\":\"session\",".utf8)
            let assistantKey = Array("\"type\":\"assistant/message\"".utf8)
            let userKey = Array("\"type\":\"user/message\"".utf8)
            var sawHeader = false

            Lines.each(data) { line in
                let has = { (needle: [UInt8]) in Lines.contains(line, needle) }
                let isUsage = has(assistantKey)
                let isUser = title.isEmpty && has(userKey)
                let isHeader = !sawHeader && has(sessionKey)
                guard isUsage || isUser || isHeader,
                      let o = try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any],
                      let type = o["type"] as? String else { return }

                if type == "session" {
                    sawHeader = true
                    if let id = o["id"] as? String, !id.isEmpty { sessionID = id }
                    if let c = o["cwd"] as? String, !c.isEmpty { cwd = c }
                    if let created = msDate(o["createdAt"]) { first = min(first, created) }
                    return
                }

                if let when = msDate(o["time"]) {
                    first = min(first, when)
                    last = max(last, when)
                }

                let d = o["data"] as? [String: Any] ?? [:]

                if type == "user/message" {
                    let kind = (d["source"] as? [String: Any])?["kind"] as? String
                    // Only a human turn titles the session: dsh also files time-context, cwd-change and instruction
                    // echoes as user/message events, and those would all make identical, useless titles.
                    if kind == nil || kind == "user", let t = promptText(d["content"]) { title = t }
                    return
                }

                guard type == "assistant/message", let u = d["usage"] as? [String: Any] else { return }
                let input = integer(u["inputTokens"])
                let output = integer(u["outputTokens"])
                let cacheRead = integer(u["cacheReadTokens"])
                guard input + output + cacheRead > 0 else { return }

                let message = d["message"] as? [String: Any]
                let source = message?["source"] as? [String: Any]
                let served = ((source?["replayState"] as? [String: Any])?["response"] as? [String: Any])?["responseModel"] as? String
                let rowModel = (source?["model"] as? String).flatMap { $0.isEmpty ? nil : $0 }
                    ?? served.flatMap { $0.isEmpty ? nil : $0 } ?? "deepseek"
                if model.isEmpty { model = rowModel }

                let when = msDate(o["time"]) ?? first
                rows.append(UsageRow(
                    agent: .deepseek,
                    day: Calendar.current.startOfDay(for: when),
                    model: rowModel,
                    project: UsageParser.project(from: cwd),
                    session: sessionID,
                    input: input, output: output, cacheRead: cacheRead,
                    // dsh has no cache-write tier of its own; `cacheWriteTokens` is passed through when a provider
                    // reported one, and `ModelPricing` prices it at 0 unless the model is Anthropic.
                    cacheWrite: integer(u["cacheWriteTokens"])))
            }
        }

        // Fallbacks, in the order that costs least: the session header above, then the derived project cache, then the
        // file timestamps. cwd is left empty when nothing knows it; `UsageParser.project` then reports "unknown".
        var createdAt: Date?
        if cwd.isEmpty || first == .distantFuture {
            let cache = projCache(for: sessionID, folderName: folderName)
            if cwd.isEmpty { cwd = cache?.cwd ?? "" }
            createdAt = cache?.createdAt
        }
        let fallbackStart = createdAt ?? mtime("\(dir)/session.lock") ?? mtime(transcript) ?? Date()
        let start = first == .distantFuture ? fallbackStart : first
        let end = last == .distantPast ? (mtime(transcript) ?? start) : last

        let info = SessionInfo(
            file: transcript,
            // Keep the full `session-<uuid>` id: that is what the header says and what `dsh resume <id>` takes.
            sessionID: sessionID,
            agent: .deepseek,
            title: title.isEmpty ? "DeepSeek session" : title,
            cwd: cwd,
            project: UsageParser.project(from: cwd),
            first: start,
            last: end,
            cost: rows.reduce(0) { $0 + $1.cost },
            tokens: rows.reduce(0) { $0 + $1.tokens },
            bytes: bytes)
        return Parsed(rows: rows, session: info)
    }

    /// Bytes of the transcript, decompressing through the system `zstd` binary when the file is compressed.
    /// A non-zero exit means a truncated or corrupt stream; that is treated as "no readable transcript", not as an error
    /// worth logging, and the session is still listed.
    private static func readTranscript(_ path: String, zstd: String?) -> Data? {
        if path.hasSuffix(".zstd") {
            guard let zstd else { return nil }
            let r = Shell.runData(zstd, ["-dc", path])
            guard r.status == 0, !r.data.isEmpty else { return nil }
            return r.data
        }
        return try? Data(contentsOf: URL(fileURLWithPath: path), options: .mappedIfSafe)
    }

    /// The system zstd binary, or nil when none is installed. Checked in the order Homebrew and the system put it.
    private static func zstdPath() -> String? {
        if let override = DeepSeekUsageTestHook.zstdPathOverride {
            return override.isEmpty ? nil : override
        }
        for p in ["/opt/homebrew/bin/zstd", "/usr/bin/zstd", "/usr/local/bin/zstd"] where FileManager.default.isExecutableFile(atPath: p) {
            return p
        }
        return nil
    }

    /// `~/.dsh/storages/session_projcache/sessions/<uuid>.json`, which holds `record.identity.{cwd,createdAt}`.
    /// Only consulted when the transcript yielded no header, so a normal parse never pays for it.
    private static func projCache(for sessionID: String, folderName: String) -> (cwd: String, createdAt: Date?)? {
        // The cache is keyed by the bare uuid, while the session may be keyed `session-<uuid>`.
        let bare = sessionID.hasPrefix("session-") ? String(sessionID.dropFirst("session-".count)) : sessionID
        let candidates = ["\(projCacheRoot)/\(bare).json", "\(projCacheRoot)/\(folderName).json"]
        for path in candidates {
            guard let d = try? Data(contentsOf: URL(fileURLWithPath: path)),
                  let o = try? JSONSerialization.jsonObject(with: d) as? [String: Any],
                  let identity = (o["record"] as? [String: Any])?["identity"] as? [String: Any] else { continue }
            let cwd = (identity["cwd"] as? String) ?? ""
            let created = msDate(identity["createdAt"])
            if !cwd.isEmpty || created != nil { return (cwd, created) }
        }
        return nil
    }

    /// First text block of a `user/message` payload, cleaned like every other adapter's title.
    private static func promptText(_ content: Any?) -> String? {
        var text: String?
        if let s = content as? String { text = s }
        else if let blocks = content as? [[String: Any]] { text = blocks.first { $0["type"] as? String == "text" }?["text"] as? String }
        guard var t = text?.trimmingCharacters(in: .whitespacesAndNewlines), !t.isEmpty, !t.hasPrefix("<") else { return nil }
        return UsageParser.cleanTitle(&t)
    }

    private static func msDate(_ v: Any?) -> Date? {
        if let ms = v as? Int { return Date(timeIntervalSince1970: TimeInterval(ms) / 1000) }
        if let ms = v as? Double { return Date(timeIntervalSince1970: ms / 1000) }
        if let s = v as? String, let d = FastDate.parse(s) { return d }
        return nil
    }

    private static func integer(_ v: Any?) -> Int {
        if let i = v as? Int { return i }
        if let d = v as? Double { return Int(d.rounded()) }
        return 0
    }

    private static func fileSize(_ path: String) -> Int64 {
        ((try? FileManager.default.attributesOfItem(atPath: path))?[.size] as? NSNumber)?.int64Value ?? 0
    }

    private static func mtime(_ path: String) -> Date? {
        (try? FileManager.default.attributesOfItem(atPath: path)[.modificationDate]) as? Date
    }
}

enum DeepSeekAdapter: AgentAdapter {
    static let id = "deepseek"
    /// No single file carries the whole state; the sessions root is a directory tree, so this recomputes per reload.
    static var signaturePath: String? { nil }
    static func load() -> ([UsageRow], [SessionInfo]) { DeepSeekUsage.load() }
}

/// Testing hook: points `DeepSeekUsage` at a synthetic tree. `zstdPathOverride` is `nil` to use the real discovery
/// order, `""` to behave as if no zstd binary is installed, or a path to a specific binary. Not used outside tests.
enum DeepSeekUsageTestHook {
    nonisolated(unsafe) static var overrideRoot: String?
    nonisolated(unsafe) static var overrideProjCacheRoot: String?
    nonisolated(unsafe) static var zstdPathOverride: String?
}
