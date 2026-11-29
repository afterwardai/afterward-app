import SwiftUI

// Agents: one page. Pick an agent on the left; its skills, MCP servers, hooks and budget are on the right.
// The full lists (every skill with its scan, every server, every hook) open from each card.

struct AgentsPage: View {
    @Environment(Store.self) private var store
    @Environment(NavState.self) private var nav
    @State private var selected = "all"
    @State private var showChoose = false
    @AppStorage(Period.key) private var periodRaw = Period.week.rawValue
    @State private var stats: [String: PeriodStats] = [:]      // by tool id, and "all"
    @AppStorage(Prefs.Key.budgetDaily) private var daily = 0.0
    @AppStorage(Prefs.Key.budgetWeekly) private var weekly = 0.0

    private struct Row: Identifiable { let id: String; let det: Detection; let running: Int; let spend: Double; let waiting: Int }

    private var rows: [Row] {
        store.detections.filter(\.found).map { d in
            let tool = AgentTool.allCases.first { $0.toolID == d.spec.id }
            let spend = tool.map { t in store.usage.filter { $0.agent == t && Calendar.current.isDateInToday($0.day) }.reduce(0) { $0 + $1.cost } } ?? 0
            let live = store.agents.filter { $0.kind.toolID == d.spec.id }
            return Row(id: d.id, det: d, running: live.count, spend: spend, waiting: live.filter { $0.state == .needsInput }.count)
        }.sorted { ($0.running, $0.spend) > ($1.running, $1.spend) }
    }

    var body: some View {
        let rows = self.rows
        HStack(spacing: 0) {
            list(rows).frame(width: 292)
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if selected == "all" { overview(rows) } else if let r = rows.first(where: { $0.id == selected }) { detail(r) }
                }.padding(.horizontal, 24).padding(.vertical, 20).frame(maxWidth: 860, alignment: .leading)
            }
        }
        .task { if store.detections.isEmpty { await store.detectTools() } }
        .task(id: "\(periodRaw)|\(store.usage.count)|\(store.sessions.count)|\(store.traceBySession.count)") {
            let usage = store.usage, sessions = store.sessions, traces = store.traceBySession, since = (Period(rawValue: periodRaw) ?? .week).start
            stats = await Task.detached(priority: .userInitiated) { () -> [String: PeriodStats] in
                var out: [String: PeriodStats] = ["all": PeriodStats.compute(usage: usage, sessions: sessions, traces: traces, clean: [], since: since)]
                for t in AgentTool.allCases { out[t.toolID] = PeriodStats.compute(usage: usage, sessions: sessions, traces: traces, clean: [], since: since, agent: t) }
                return out
            }.value
        }
        .sheet(isPresented: $showChoose) { ToolsView().frame(minWidth: 720, minHeight: 520) }
    }

    // MARK: The list

    private func list(_ rows: [Row]) -> some View {
        ScrollView {
            VStack(spacing: 2) {
                listRow(id: "all") {
                    Image(systemName: "square.grid.2x2").font(.system(size: 13, weight: .medium)).foregroundStyle(Brand.mutedForeground).frame(width: 24)
                    VStack(alignment: .leading, spacing: 1) { Text("All agents").font(.bBody.weight(.medium)); Text("\(rows.count) on this Mac · \(rows.reduce(0) { $0 + $1.running }) running").font(.bCaption).foregroundStyle(.secondary) }
                }
                Divider().padding(.vertical, 6).padding(.horizontal, 10)
                ForEach(rows) { r in
                    listRow(id: r.id) {
                        ToolIcon(id: r.det.spec.id, fallback: r.det.spec.symbol, size: 22).frame(width: 24)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(r.det.spec.name).font(.bBody.weight(.medium)).lineLimit(1)
                            Text(r.waiting > 0 ? "Needs you" : r.running > 0 ? "\(r.running) running" : "Idle").font(.bCaption).foregroundStyle(r.waiting > 0 ? Brand.reclaimText : Color.secondary)
                        }
                        Spacer(minLength: 4)
                        Text(String(format: "$%.2f", r.spend)).font(.bCaption).monospacedDigit().foregroundStyle(.secondary)
                    }
                }
                Button { showChoose = true } label: { Label("Choose tools", systemImage: "slider.horizontal.3").font(.bCaption).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 10).frame(height: 30) }
                    .buttonStyle(.plain).foregroundStyle(Brand.primaryText).padding(.top, 8)
            }.padding(12)
        }
    }

    private func listRow<C: View>(id: String, @ViewBuilder _ content: () -> C) -> some View {
        let on = selected == id
        return Button { selected = id } label: {
            HStack(spacing: 10) { content() }
                .padding(.horizontal, 10).frame(height: 46).frame(maxWidth: .infinity, alignment: .leading)
                .background(on ? Brand.primaryTint : .clear, in: RoundedRectangle(cornerRadius: 8, style: .continuous)).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
    }

    // MARK: All agents

    private func overview(_ rows: [Row]) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack { Text("Last \((Period(rawValue: periodRaw) ?? .week).label)").font(.brand(13, .semibold)); Spacer(); PeriodPicker() }
            periodStrip(stats["all"] ?? PeriodStats(), ram: store.agents.reduce(Int64(0)) { $0 + $1.rssBytes })
            section("Activity by agent", note: "\(rows.filter { (stats[$0.det.spec.id]?.sessions ?? 0) > 0 }.count) active in this period") {
                HStack(spacing: 10) {
                    Text("Agent").frame(maxWidth: .infinity, alignment: .leading)
                    Text("Sessions").frame(width: 62, alignment: .trailing); Text("Tokens").frame(width: 66, alignment: .trailing)
                    Text("Spend").frame(width: 70, alignment: .trailing); Text("Tool calls").frame(width: 66, alignment: .trailing)
                    Text("Failed").frame(width: 52, alignment: .trailing); Text("Memory").frame(width: 70, alignment: .trailing)
                }.font(.brand(11, .medium)).foregroundStyle(.secondary).padding(.horizontal, 16).frame(height: 28).background(Brand.muted.opacity(0.5))
                let live = rows.filter { (stats[$0.det.spec.id]?.sessions ?? 0) > 0 || $0.running > 0 }
                ForEach(live) { r in activityRow(r) }
                if live.count < rows.count { Text("\(rows.count - live.count) more detected agents had no activity in this period.").font(.bCaption).foregroundStyle(.secondary).padding(.horizontal, 16).frame(height: 36).frame(maxWidth: .infinity, alignment: .leading).overlay(alignment: .top) { Divider() } }
            }
            AdaptiveRow(spacing: 16, minChild: 300) {
                limitCard("Daily budget", spent: store.spentToday, value: $daily, step: 5, max: 1000)
                limitCard("Weekly budget", spent: store.spentWeek, value: $weekly, step: 25, max: 5000)
            }
            section("By agent, today", note: "A daily limit for each agent") {
                ForEach(rows) { r in budgetRow(r) }
            }
            Note(text: "Budgets are a warning, not a block: the bar turns amber here, on Today and in Cost. AI Keeper never pauses an agent.")
        }
    }

    private func periodStrip(_ st: PeriodStats, ram: Int64? = nil) -> some View {
        StatStrip(items: [
            .init(title: "Sessions", value: "\(st.sessions)", note: st.activeSeconds > 0 ? "\(MetricFmt.duration(st.activeSeconds / Double(max(st.sessions, 1)))) average" : nil),
            .init(title: "Tokens", value: MetricFmt.tokens(st.tokens), note: "\(MetricFmt.tokens(st.output)) written"),
            .init(title: "Spend", value: MetricFmt.money(st.cost), note: "\(MetricFmt.money(st.avgCost)) a session"),
            .init(title: "Time working", value: MetricFmt.duration(st.activeSeconds), note: "\(st.toolCalls) tool calls"),
            .init(title: "Failed steps", value: st.toolCalls > 0 ? "\(Int((st.failRate * 100).rounded()))%" : "—", note: st.loops > 0 ? "\(st.loops) loop\(st.loops == 1 ? "" : "s")" : "no loops"),
            .init(title: "Memory in use", value: ram.map { $0.bytesString } ?? "—", note: "right now"),
        ])
    }

    private func activityRow(_ r: Row) -> some View {
        let st = stats[r.det.spec.id] ?? PeriodStats()
        let ram = store.agents.filter { $0.kind.toolID == r.det.spec.id }.reduce(Int64(0)) { $0 + $1.rssBytes }
        return Button { selected = r.id } label: {
            HStack(spacing: 10) {
                HStack(spacing: 8) { ToolIcon(id: r.det.spec.id, fallback: r.det.spec.symbol, size: 18).frame(width: 20); Text(r.det.spec.name).font(.bBody.weight(.medium)).lineLimit(1) }.frame(maxWidth: .infinity, alignment: .leading)
                Text("\(st.sessions)").frame(width: 62, alignment: .trailing)
                Text(MetricFmt.tokens(st.tokens)).frame(width: 66, alignment: .trailing)
                Text(MetricFmt.money(st.cost)).frame(width: 70, alignment: .trailing)
                Text("\(st.toolCalls)").frame(width: 66, alignment: .trailing)
                Text(st.toolCalls > 0 ? "\(Int((st.failRate * 100).rounded()))%" : "—").frame(width: 52, alignment: .trailing)
                Text(ram > 0 ? ram.bytesString : "—").frame(width: 70, alignment: .trailing)
            }.font(.bBody).monospacedDigit().foregroundStyle(st.sessions == 0 ? Color.secondary : Color.primary)
            .padding(.horizontal, 16).frame(minHeight: 40).contentShape(Rectangle())
        }.buttonStyle(.plain).overlay(alignment: .top) { Divider() }
    }

    private func limitCard(_ title: String, spent: Double, value: Binding<Double>, step: Double, max: Double) -> some View {
        let on = value.wrappedValue > 0, f = on ? min(spent / value.wrappedValue, 1) : 0
        return VStack(alignment: .leading, spacing: 10) {
            Text(title).font(.bCaption).foregroundStyle(.secondary)
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(String(format: "$%.2f", spent)).font(.system(size: 28, weight: .semibold)).tracking(-0.5).monospacedDigit()
                Text(on ? String(format: "of $%.0f", value.wrappedValue) : "no limit").font(.bBody).foregroundStyle(.secondary)
            }
            JellyBar(fraction: f, tint: f >= 1 ? Brand.destructive : f > 0.8 ? Brand.reclaim : Brand.accent, height: 8)
            Stepper(value: value, in: 0...max, step: step) { Text(on ? "Limit **\(String(format: "$%.0f", value.wrappedValue))**" : "Limit **off**").font(.bCaption) }
        }.padding(16).frame(maxWidth: .infinity, alignment: .leading).panel()
    }

    private func budgetRow(_ r: Row) -> some View {
        let tool = AgentTool.allCases.first { $0.toolID == r.det.spec.id }
        return HStack(spacing: 12) {
            ToolIcon(id: r.det.spec.id, fallback: r.det.spec.symbol, size: 20).frame(width: 22)
            Text(r.det.spec.name).font(.bBody.weight(.medium)).frame(width: 130, alignment: .leading)
            if let tool { BudgetBar(tool: tool, spent: r.spend) } else { Text(String(format: "$%.2f", r.spend)).font(.bCaption).foregroundStyle(.secondary).monospacedDigit(); Spacer(); Text("Not measured").font(.bCaption).foregroundStyle(.tertiary) }
        }.padding(.horizontal, 16).frame(minHeight: 44).overlay(alignment: .top) { Divider() }
    }

    // MARK: One agent

    private func detail(_ r: Row) -> some View {
        let name = r.det.spec.id == "claude" ? "Claude Code" : r.det.spec.id == "codex" ? "Codex" : r.det.spec.name
        let on = Binding(get: { store.enabledTools.contains(r.id) }, set: { v in if v { store.enabledTools.insert(r.id) } else { store.enabledTools.remove(r.id) } })
        let skills = store.skills.filter { $0.tools.contains(name) || $0.tools.contains("Shared") }
        let servers = store.mcpServers.filter { $0.agent == name }
        let tool = AgentTool.allCases.first { $0.toolID == r.det.spec.id }
        return VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 14) {
                ToolIcon(id: r.det.spec.id, fallback: r.det.spec.symbol, size: 36).frame(width: 40)
                VStack(alignment: .leading, spacing: 2) {
                    Text(r.det.spec.name).font(.brand(20, .semibold)).tracking(-0.2)
                    Text(r.det.spec.blurb).font(.bCaption).foregroundStyle(.secondary)
                }
                Spacer()
                if r.waiting > 0 { Tag(text: "Needs you", tone: .amber) }
                Tag(text: r.running > 0 ? "\(r.running) running" : "Idle", tone: r.running > 0 ? .green : .gray)
                Toggle("", isOn: on).labelsHidden().toggleStyle(.switch).controlSize(.small).help("Include this agent in totals")
            }
            HStack(spacing: 24) {
                fact("Found", r.det.evidence.isEmpty ? "—" : r.det.evidence)
                if let f = store.footprints[r.det.spec.id] { fact("On disk", f.bytesString) }
                fact("Spent today", String(format: "$%.2f", r.spend))
                Spacer()
                Button { if let p = r.det.dataPath { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: p)]) } } label: { Text("Open config folder") }
                    .buttonStyle(.brandOutline).controlSize(.small).disabled(r.det.dataPath == nil)
            }
            HStack { Text("Last \((Period(rawValue: periodRaw) ?? .week).label)").font(.brand(13, .semibold)); Spacer(); PeriodPicker() }
            periodStrip(stats[r.det.spec.id] ?? PeriodStats(), ram: store.agents.filter { $0.kind.toolID == r.det.spec.id }.reduce(Int64(0)) { $0 + $1.rssBytes })
            if let tool {
                section("Budget", note: "A warning, not a block") {
                    HStack(spacing: 12) { Text("Daily limit").frame(width: 130, alignment: .leading); BudgetBar(tool: tool, spent: r.spend) }
                        .font(.bBody).padding(.horizontal, 16).frame(minHeight: 48)
                }
            }
            section("Skills", note: "\(skills.count) loaded", open: ("See every skill", .skills)) {
                if skills.isEmpty { empty("No skills found in ~/.claude/skills or ~/.agents/skills.") }
                ForEach(skills.sorted { SkillLibrary.sortKey(SkillLibrary.verdict($0, store.skillScans)) < SkillLibrary.sortKey(SkillLibrary.verdict($1, store.skillScans)) }.prefix(5)) { s in
                    let v = SkillLibrary.verdict(s, store.skillScans)
                    HStack(spacing: 10) {
                        Text(s.name).font(.bBody.weight(.medium)).lineLimit(1)
                        Text(s.description).font(.bCaption).foregroundStyle(.secondary).lineLimit(1)
                        Spacer(minLength: 8)
                        Tag(text: ["Safe", "Check", "Risky", "Not scanned"][v.rawValue], tone: [Tone.green, .amber, .red, .gray][v.rawValue])
                    }.padding(.horizontal, 16).frame(minHeight: 40).overlay(alignment: .top) { Divider() }
                }
            }
            if r.det.spec.id == "claude" || r.det.spec.id == "codex" {
                let calls = store.advice.agg.mcp
                section("MCP servers", note: "\(servers.count) set up", open: ("See every server", .mcp)) {
                    if servers.isEmpty { empty("No MCP servers are set up for \(name).") }
                    ForEach(servers.prefix(5)) { s in
                        let n = name == "Claude Code" ? calls[s.name] ?? 0 : nil
                        HStack(spacing: 10) {
                            VStack(alignment: .leading, spacing: 1) { Text(s.name).font(.bBody.weight(.medium)); Text(s.scope).font(.bCaption).foregroundStyle(.secondary).lineLimit(1) }
                            Spacer(minLength: 8)
                            if let n { Tag(text: n == 0 ? "Unused in 30 days" : "\(n) calls", tone: n == 0 ? .amber : .gray) }
                        }.padding(.horizontal, 16).frame(minHeight: 44).overlay(alignment: .top) { Divider() }
                    }
                }
            }
            if r.det.spec.id == "claude" {
                section("Hooks", note: "\(store.hooks.count) set up", open: ("See every hook", .hooks)) {
                    if store.hooks.isEmpty { empty("No hooks in ~/.claude/settings.json.") }
                    ForEach(store.hooks.prefix(4)) { h in
                        HStack(spacing: 10) {
                            Text(h.event).font(.bBody.weight(.medium)); Text(h.matcher.isEmpty ? "everything" : "on \(h.matcher)").font(.bCaption).foregroundStyle(.secondary)
                            Spacer(minLength: 8)
                            Text(h.command).font(.code(11.5)).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle).frame(maxWidth: 260, alignment: .trailing)
                        }.padding(.horizontal, 16).frame(minHeight: 40).overlay(alignment: .top) { Divider() }
                    }
                }
            }
        }
    }

    // MARK: Pieces

    private func fact(_ k: String, _ v: String) -> some View {
        VStack(alignment: .leading, spacing: 1) { Text(k).font(.bCaption).foregroundStyle(.secondary); Text(v).font(.bBody).lineLimit(1) }
    }
    private func empty(_ t: String) -> some View { Text(t).font(.bCaption).foregroundStyle(.secondary).padding(16) }

    private func section<C: View>(_ title: String, note: String? = nil, open: (String, Tab)? = nil, @ViewBuilder _ content: () -> C) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text(title).font(.brand(13, .semibold))
                if let note { Text(note).font(.bCaption).foregroundStyle(.secondary) }
                Spacer()
                if let open { Button(open.0) { nav.tab[.agents] = open.1 }.buttonStyle(.plain).font(.bCaption.weight(.medium)).foregroundStyle(Brand.primaryText) }
            }.padding(.horizontal, 16).frame(height: 44)
            content()
        }.panel()
    }
}

/// A daily limit for one agent: how much is spent, a bar, and a stepper.
private struct BudgetBar: View {
    let tool: AgentTool
    let spent: Double
    @AppStorage private var budget: Double
    init(tool: AgentTool, spent: Double) { self.tool = tool; self.spent = spent; _budget = AppStorage(wrappedValue: 0, Prefs.Key.agentBudget(tool.toolID)) }
    var body: some View {
        let f = budget > 0 ? min(spent / budget, 1) : 0
        HStack(spacing: 12) {
            JellyBar(fraction: f, tint: f >= 1 ? Brand.destructive : f > 0.8 ? Brand.reclaim : AgentColor.of(tool.rawValue), height: 6)
            Text(budget > 0 ? String(format: "$%.2f of $%.0f", spent, budget) : String(format: "$%.2f · no limit", spent)).font(.bCaption).foregroundStyle(.secondary).monospacedDigit().frame(width: 128, alignment: .trailing)
            Stepper("", value: $budget, in: 0...500, step: 5).labelsHidden()
        }
    }
}
