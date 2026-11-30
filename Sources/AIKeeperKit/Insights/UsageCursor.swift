import Foundation
import SQLite3

/// Reads Cursor Agent chats from `~/.cursor/chats/<project>/<agentID>/store.db`.
///
/// Cursor's on-disk format is an append-only CRDT: meta row 0 holds JSON with the agent's name, model and createdAt,
/// and each chat turn is stored inside `blobs` as a protobuf payload we can't safely decode without their shim. For
/// this app we extract everything that's cheap and reliable from the meta row (title, model, createdAt, agentId) and
/// use the store.db modification time as the last-activity timestamp. Tokens and cost aren't recorded on disk by Cursor
/// so each session shows zero spend and the inspector is honest about the gap.
///
/// Honours `ToolSettings.enabled("cursor")`.
enum CursorUsage {
    static let chatsDir = "\(home)/.cursor/chats"

    static func load() -> ([UsageRow], [SessionInfo]) {
        let fm = FileManager.default
        guard let groups = try? fm.contentsOfDirectory(atPath: chatsDir), !groups.isEmpty else { return ([], []) }

        // We already know some worker→cwd mappings from the Cursor CLI's state file. The mapping covers the terminal
        // targets the user attached from; it does not always include every agent. When there's no match we fall back
        // to the project folder name from the chats path.
        let workerCwd = workerDirectoryMap()

        var sessions: [SessionInfo] = []
        for project in groups {
            let projectDir = "\(chatsDir)/\(project)"
            guard let agents = try? fm.contentsOfDirectory(atPath: projectDir) else { continue }
            for agent in agents {
                let dbPath = "\(projectDir)/\(agent)/store.db"
                guard fm.fileExists(atPath: dbPath) else { continue }
                guard let info = parseChat(path: dbPath, projectHash: project, workerCwd: workerCwd) else { continue }
                sessions.append(info)
            }
        }
        // No rows; Cursor does not expose per-call token or cost accounting. Sessions still populate the history list,
        // the activity chart counts them, and the per-agent stat strip shows how many ran.
        return ([], sessions)
    }

    private static func parseChat(path: String, projectHash: String, workerCwd: [String: String]) -> SessionInfo? {
        var db: OpaquePointer?
        guard sqlite3_open_v2(path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else { return nil }
        defer { sqlite3_close(db) }
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(db, "SELECT value FROM meta WHERE key = '0'", -1, &stmt, nil) == SQLITE_OK else { return nil }
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_step(stmt) == SQLITE_ROW, let c = sqlite3_column_text(stmt, 0) else { return nil }
        let hex = String(cString: c)
        guard let data = Data(hexEncoded: hex),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }

        let agentID = obj["agentId"] as? String ?? (path as NSString).deletingLastPathComponent.components(separatedBy: "/").last ?? ""
        let name = (obj["name"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let createdMs = (obj["createdAt"] as? Double) ?? (obj["createdAt"] as? Int).map(Double.init) ?? 0
        let created = createdMs > 0 ? Date(timeIntervalSince1970: createdMs / 1000) : Date()
        let modelID = obj["lastUsedModel"] as? String ?? ""

        let attrs = try? FileManager.default.attributesOfItem(atPath: path)
        let size = (attrs?[.size] as? Int64) ?? 0
        let modified = (attrs?[.modificationDate] as? Date) ?? created

        // Best-effort cwd: try worker map first, then fall back to a readable project key.
        let cwd = workerCwd[agentID] ?? ""
        let project = cwd.isEmpty ? projectHash : UsageParser.project(from: cwd)
        let title = name.isEmpty ? "Cursor session" : name
        _ = modelID   // Reserved for when the inspector gains a Cursor-aware section.

        return SessionInfo(
            file: "\(path)#\(agentID)",
            sessionID: agentID,
            agent: .cursor,
            title: title,
            cwd: cwd,
            project: project,
            first: created,
            last: modified,
            cost: 0,
            tokens: 0,
            bytes: size)
    }

    /// `~/.cursor/agent-cli-state.json` has `workerIdsByDisplayName`, mapping cwd-ish display names to agent ids.
    /// We invert it so a chat's `agentId` maps back to its working directory (with `~` expanded).
    private static func workerDirectoryMap() -> [String: String] {
        let path = "\(home)/.cursor/agent-cli-state.json"
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path)),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let dict = obj["workerIdsByDisplayName"] as? [String: String] else { return [:] }
        var out: [String: String] = [:]
        for (display, id) in dict {
            // Display name looks like "~/Developer/foo @ Machine Name". Strip the host suffix if present.
            var p = display
            if let atIdx = p.range(of: " @ ") { p = String(p[..<atIdx.lowerBound]) }
            if p.hasPrefix("~/") { p = home + String(p.dropFirst(1)) }
            out[id] = p
        }
        return out
    }
}

private extension Data {
    /// Cursor stores its meta rows as hex-encoded JSON (text), so `Data.init(hexEncoded:)` turns it back into bytes.
    init?(hexEncoded s: String) {
        let clean = s.lowercased()
        guard clean.count % 2 == 0 else { return nil }
        var bytes = [UInt8](); bytes.reserveCapacity(clean.count / 2)
        var i = clean.startIndex
        while i < clean.endIndex {
            let j = clean.index(i, offsetBy: 2)
            guard let b = UInt8(clean[i..<j], radix: 16) else { return nil }
            bytes.append(b); i = j
        }
        self.init(bytes)
    }
}

enum CursorAdapter: AgentAdapter {
    static let id = "cursor"
    /// Cursor stores one DB per chat; no single file to sign. Walking the small chats tree per reload is cheap.
    static var signaturePath: String? { nil }
    static func load() -> ([UsageRow], [SessionInfo]) { CursorUsage.load() }
}
