import SwiftUI

enum AgentKind: String, CaseIterable {
    case claude = "Claude Code", codex = "Codex", gemini = "Gemini CLI", aider = "Aider"
    case cursor = "Cursor Agent", opencode = "OpenCode", mcp = "MCP server"
    case pi = "Pi", zcode = "ZCode", goose = "Goose"
    case copilot = "Copilot CLI", deepseek = "DeepSeek Harness", cline = "Cline"
    case omp = "Oh My Pi", factory = "Factory Droid", crush = "Crush"
    case openhands = "OpenHands", zed = "Zed", qwen = "Qwen Code"
    case kimi = "Kimi CLI", openclaw = "OpenClaw", roo = "Roo Code"
    case kilo = "Kilo Code", continueAgent = "Continue"

    /// Matches a ToolCatalog id; nil for MCP servers, which are never filtered out.
    var toolID: String? {
        switch self {
        case .claude: "claude"
        case .codex: "codex"
        case .gemini: "gemini"
        case .aider: "aider"
        case .cursor: "cursor"
        case .opencode: "opencode"
        case .pi: "pi"
        case .zcode: "zcode"
        case .goose: "goose"
        case .copilot: "copilot"
        case .deepseek: "deepseek"
        case .cline: "cline"
        case .omp: "omp"
        case .factory: "factory"
        case .crush: "crush"
        case .openhands: "openhands"
        case .zed: "zed"
        case .qwen: "qwen"
        case .kimi: "kimi"
        case .openclaw: "openclaw"
        case .roo: "roo"
        case .kilo: "kilo"
        case .continueAgent: "continue"
        case .mcp: nil
        }
    }

    var symbol: String { self == .mcp ? "puzzlepiece.extension" : "terminal" }
    var color: Color {
        switch self {
        case .claude: Brand.reclaim
        case .codex: Color(red: 0.20, green: 0.25, blue: 0.33)
        case .gemini: .blue
        case .aider: .purple
        case .cursor: .teal
        case .opencode: .pink
        case .mcp: .gray
        case .pi: .indigo
        case .zcode: .cyan
        case .goose: .brown
        case .copilot, .deepseek, .cline, .omp, .factory, .crush, .openhands, .zed, .qwen, .kimi, .openclaw, .roo, .kilo, .continueAgent: .secondary
        }
    }
}

struct AgentProc: Identifiable, Hashable {
    var id: Int32 { pid }
    let pid: Int32
    let ppid: Int32
    let kind: AgentKind
    let elapsed: TimeInterval
    let cpu: Double
    let rssBytes: Int64
    var cwd: String?
    let command: String
    var busyChildren = false
    var state: AgentState = .unknown
    var title: String?
    var cost: Double?
    var sessionFile: String?
    var lastEvent: Date?

    /// MCP server whose parent is launchd: its client died, nothing is using it.
    var orphaned: Bool { kind == .mcp && ppid == 1 }
    var isActive: Bool { cpu >= 2 }
}

enum AgentScanner {
    static func scan() -> [AgentProc] {
        let procs = ProcTable.all()
        var found: [AgentProc] = []
        var table: [Int32: (ppid: Int32, cpu: Double)] = [:]
        let me = getpid(), now = Date()
        for p in procs where p.pid != me {
            table[p.pid] = (p.ppid, p.cpu)
            guard let kind = classify(p.command) else { continue }
            found.append(AgentProc(
                pid: p.pid, ppid: p.ppid, kind: kind, elapsed: now.timeIntervalSince(p.started),
                cpu: p.cpu, rssBytes: p.rss, command: p.command))
        }
        guard !found.isEmpty else { return [] }
        for i in found.indices { found[i].cwd = ProcTable.cwd(found[i].pid) }
        // CPU used by an agent's child processes (builds, tests) means it is working even if its own CPU is low.
        var kids: [Int32: [Int32]] = [:]
        for (p, v) in table { kids[v.ppid, default: []].append(p) }
        func descendantCPU(_ p: Int32, depth: Int = 0) -> Double {
            guard depth < 6 else { return 0 }
            return (kids[p] ?? []).reduce(0) { $0 + (table[$1]?.cpu ?? 0) + descendantCPU($1, depth: depth + 1) }
        }
        for i in found.indices { found[i].busyChildren = descendantCPU(found[i].pid) >= 5 }
        return found.sorted { ($0.kind == .mcp ? 1 : 0, -$0.cpu) < ($1.kind == .mcp ? 1 : 0, -$1.cpu) }
    }

    static func classify(_ command: String) -> AgentKind? {
        let c = command.lowercased()
        if c.contains("helper") || c.hasPrefix("ps ") || c.contains("afterward") || c.contains("ai-afterward") || c.contains("afterward") { return nil }
        func exe(_ name: String) -> Bool { c.range(of: "(^|/)\(name)( |$)", options: .regularExpression) != nil }
        if c.contains("claude-code") || exe("claude") {
            // Desktop app main binary is not an agent; the CLI bundled under claude-code is.
            if c.contains(".app/contents/macos/claude") && !c.contains("claude-code") { return nil }
            return .claude
        }
        if exe("codex") || c.contains("@openai/codex") { return .codex }
        if exe("gemini") || c.contains("gemini-cli") { return .gemini }
        if exe("aider") { return .aider }
        if c.contains("cursor-agent") { return .cursor }
        if exe("opencode") { return .opencode }
        if exe("pi") || c.contains("pi-coding-agent") { return .pi }
        if exe("goose") { return .goose }
        if exe("zcode") || c.contains("zcode-cli") || c.contains("/.zcode/runtime") { return .zcode }
        // Newer agents. Order matters: a more specific match must come before a broader one ("cline" is not "cline-viewer").
        if c.contains("github-copilot") || c.contains("/copilot") || c.contains("@github/copilot") { return .copilot }
        if c.contains("deepseek-harness") || c.contains("@deepseek-ai/dsh") || c.contains("/dsh/") || exe("dsh") { return .deepseek }
        if exe("cline") || c.contains("/.cline/") || c.contains("cline-cli") { return .cline }
        if c.contains("factory-cli") || exe("droid") || c.contains("/.factory/") { return .factory }
        if exe("omp") || c.contains("oh-my-pi") || c.contains("/.omp/") { return .omp }
        if exe("crush") || c.contains("charmbracelet") { return .crush }
        if exe("openhands") || c.contains("openhands-cli") { return .openhands }
        if c.contains("zed-agent") || c.contains("/zed.app/contents/macos/zed") { return .zed }
        if exe("qwen") || c.contains("qwen-code") { return .qwen }
        if exe("kimi") || c.contains("kimi-cli") { return .kimi }
        if exe("openclaw") || c.contains("openclaw-cli") { return .openclaw }
        if exe("roo") || c.contains("roo-code") { return .roo }
        if exe("kilo") || c.contains("kilo-code") { return .kilo }
        if exe("continue") || c.contains("continue-cli") { return .continueAgent }
        if c.contains("mcp"), !c.contains(".app/") { return .mcp }
        return nil
    }

    /// `[[dd-]hh:]mm:ss`
    static func parseElapsed(_ s: String) -> TimeInterval {
        var days = 0.0, rest = s
        if let dash = s.firstIndex(of: "-") { days = Double(s[..<dash]) ?? 0; rest = String(s[s.index(after: dash)...]) }
        let p = rest.split(separator: ":").compactMap { Double($0) }
        let secs = p.reversed().enumerated().reduce(0.0) { $0 + $1.element * pow(60, Double($1.offset)) }
        return days * 86_400 + secs
    }
}

extension TimeInterval {
    var shortDuration: String {
        let s = Int(self)
        if s >= 86_400 { return "\(s / 86_400)d \(s % 86_400 / 3600)h" }
        if s >= 3600 { return "\(s / 3600)h \(s % 3600 / 60)m" }
        return "\(s / 60)m \(s % 60)s"
    }
}

// MARK: - View

struct AgentsView: View {
    @Environment(Store.self) private var store
    @State private var selection = Set<Int32>()
    @State private var pendingKill: [AgentProc] = []
    @State private var force = false

    private var agents: [AgentProc] { store.agents.filter { $0.kind != .mcp } }
    private var mcp: [AgentProc] { store.agents.filter { $0.kind == .mcp } }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                StatStrip(items: [
                    .init(title: "Running agents", value: "\(agents.count)"),
                    .init(title: "Needs you", value: "\(agents.filter { $0.state == .needsInput }.count)", note: "waiting on approval"),
                    .init(title: "Memory", value: agents.reduce(Int64(0)) { $0 + $1.rssBytes }.bytesString),
                    .init(title: "MCP servers", value: "\(mcp.count)",
                          note: mcp.contains(where: \.orphaned) ? "\(mcp.filter(\.orphaned).count) orphaned" : nil),
                ])
                agentCards
                section("MCP servers", mcp, empty: "No MCP servers running.")
            }.padding(24)
        }
        .toolbarClearance()
        .confirmationDialog(
            "\(force ? "Force quit" : "Stop") \(pendingKill.count) process\(pendingKill.count == 1 ? "" : "es")?",
            isPresented: Binding(get: { !pendingKill.isEmpty }, set: { if !$0 { pendingKill = [] } }),
            titleVisibility: .visible
        ) {
            Button(force ? "Force quit" : "Stop", role: .destructive) {
                for a in pendingKill { kill(a.pid, force ? SIGKILL : SIGTERM) }
                pendingKill = []
                Task { try? await Task.sleep(for: .milliseconds(600)); await store.refreshAgents() }
            }
        } message: {
            Text(pendingKill.map { "\($0.kind.rawValue) · \($0.cwd.map { ($0 as NSString).lastPathComponent } ?? "pid \($0.pid)")" }
                .joined(separator: "\n") + "\nUnsaved agent work in these sessions will be lost.")
        }
    }

    /// One card per agent: its state, what it costs and how hard it is working. A waiting agent gets a peach ring.
    private var agentCards: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Agents").font(.bHeadline)
            if agents.isEmpty { Text("No coding agents running.").foregroundStyle(.secondary).padding(.vertical, 8) }
            else {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 300), spacing: 14, alignment: .top)], spacing: 14) {
                    ForEach(Array(agents.enumerated()), id: \.element.id) { i, a in card(a).reveal(i) }
                }
            }
        }
    }

    private func card(_ a: AgentProc) -> some View {
        let ws = store.workspace(for: a)
        let waiting = a.state == .needsInput
        let tint = waiting ? Brand.peach : a.state == .idle ? Brand.slate : AgentColor.of(a.kind.rawValue)
        let name = ws?.name ?? a.cwd.map { ($0 as NSString).lastPathComponent } ?? a.kind.rawValue
        return VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                GlyphTile(symbol: "cpu", tint: tint, size: 38)
                VStack(alignment: .leading, spacing: 1) {
                    Text(name).font(.bHeadline).lineLimit(1).help(name)
                    Text(a.kind.rawValue + (ws.map { " · " + $0.repoName } ?? "")).font(.bCaption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            HStack(spacing: 6) {
                LiveDot(color: tint, live: a.state != .idle)
                Text(stateText(a)).font(.bCallout.weight(.semibold))
                Spacer()
                Text(a.elapsed.shortDuration).font(.bCaption).foregroundStyle(.secondary).monospacedDigit()
                if let c = a.cost { Text(String(format: "$%.2f", c)).font(.bCallout.weight(.semibold)).monospacedDigit() }
            }
            VStack(spacing: 6) {
                meter("CPU", String(format: "%.1f%%", a.cpu), min(a.cpu / 100, 1), tint)
                meter("Memory", a.rssBytes.bytesString, min(Double(a.rssBytes) / 1_000_000_000, 1), tint)
            }
            if let t = a.title { Text(t).font(.bCaption).foregroundStyle(.secondary).lineLimit(2).frame(maxWidth: .infinity, alignment: .leading) }
            HStack(spacing: 8) {
                if let cwd = a.cwd { Button("Reveal") { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: cwd)]) }.buttonStyle(.brandOutline).controlSize(.small) }
                Button("Stop") { force = false; pendingKill = [a] }.buttonStyle(.brandOutline).controlSize(.small)
            }
        }
        .padding(18)
        .surface(Brand.card, radius: 22)
        .overlay(RoundedRectangle(cornerRadius: 22, style: .continuous).strokeBorder(Brand.peach, lineWidth: waiting ? 1.5 : 0))
        .contextMenu {
            if let cwd = a.cwd { Button("Reveal folder") { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: cwd)]) } }
            Button("Copy command") { NSPasteboard.general.clearContents(); NSPasteboard.general.setString(a.command, forType: .string) }
            Divider()
            Button("Stop") { force = false; pendingKill = [a] }
            Button("Force quit", role: .destructive) { force = true; pendingKill = [a] }
        }
    }

    private func stateText(_ a: AgentProc) -> String {
        switch a.state {
        case .needsInput: "Waiting on you"
        case .working: "Working"
        case .idle: a.lastEvent.map { "Idle \(Date().timeIntervalSince($0).shortDuration)" } ?? "Idle"
        case .unknown: a.isActive ? "Active" : "Idle"
        }
    }

    private func meter(_ label: String, _ value: String, _ f: Double, _ tint: Color) -> some View {
        HStack(spacing: 10) {
            Text(label).font(.bCaption).foregroundStyle(.secondary).frame(width: 52, alignment: .leading)
            JellyBar(fraction: f, tint: tint, height: 7)
            Text(value).font(.bCaption).monospacedDigit().frame(width: 62, alignment: .trailing)
        }
    }

    @ViewBuilder
    private func section(_ title: String, _ list: [AgentProc], empty: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.bHeadline)
            if list.isEmpty {
                Text(empty).foregroundStyle(.secondary).padding(.vertical, 8)
            } else {
                VStack(spacing: 0) {
                    ForEach(list) { a in
                        row(a)
                        if a.id != list.last?.id { Divider().padding(.leading, 48) }
                    }
                }
                .panel(14)
            }
        }
    }

    private func row(_ a: AgentProc) -> some View {
        let ws = store.workspace(for: a)
        return HStack(spacing: 12) {
            ToolIcon(id: a.kind.logoID, fallback: a.kind.symbol, size: 18).foregroundStyle(Brand.mutedForeground)
                .frame(width: 30, height: 30)
                .background(Brand.muted, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(a.kind.rawValue).fontWeight(.medium)
                    if a.orphaned { Pill(text: "Orphaned", color: Brand.reclaim) }
                    else if a.kind != .mcp { statePill(a) }
                }
                Text(ws.map { "\($0.repoName) · \($0.name)" } ?? a.cwd?.replacingOccurrences(of: home, with: "~") ?? a.command)
                    .font(.bCaption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                if let t = a.title { Text(t).font(.bCaption).foregroundStyle(.tertiary).lineLimit(1) }
            }
            Spacer()
            if let c = a.cost { stat(String(format: "$%.2f", c), "Session") }
            stat("\(String(format: "%.1f", a.cpu))%", "CPU")
            stat(a.rssBytes.bytesString, "Memory")
            stat(a.elapsed.shortDuration, "Uptime")
            Button { force = false; pendingKill = [a] } label: { Image(systemName: "stop.circle") }
                .buttonStyle(.borderless).help("Stop (SIGTERM)")
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .contextMenu {
            if let cwd = a.cwd { Button("Reveal folder") { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: cwd)]) } }
            Button("Copy command") {
                NSPasteboard.general.clearContents(); NSPasteboard.general.setString(a.command, forType: .string)
            }
            Divider()
            Button("Stop") { force = false; pendingKill = [a] }
            Button("Force quit", role: .destructive) { force = true; pendingKill = [a] }
        }
    }

    @ViewBuilder private func statePill(_ a: AgentProc) -> some View {
        switch a.state {
        case .needsInput: Pill(text: "Needs you", color: Brand.reclaim)
        case .working: Pill(text: "Working", color: Brand.accent)
        case .idle: Pill(text: a.lastEvent.map { "Idle \(Date().timeIntervalSince($0).shortDuration)" } ?? "Idle", color: .gray)
        case .unknown: Pill(text: a.isActive ? "Active" : "Idle", color: a.isActive ? Brand.accent : .gray)
        }
    }

    private func stat(_ v: String, _ label: String) -> some View {
        VStack(alignment: .trailing, spacing: 0) {
            Text(v).monospacedDigit().font(.bCallout)
            Text(label).font(.bCaption2).foregroundStyle(.tertiary)
        }.frame(width: 72, alignment: .trailing)
    }
}
