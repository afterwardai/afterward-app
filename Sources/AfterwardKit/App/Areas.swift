import SwiftUI

// The five places in the app. Each is one question; tabs hold the variations.
// Today: what needs me?  Sessions: what are my agents doing?  Insights: how do I work?
// Cleanup: what can I remove?  Agents: how is it set up?

enum Area: String, CaseIterable, Identifiable {
    case today = "Today", sessions = "Traces", insights = "Insights", cleanup = "Cleanup", agents = "Agents"
    var id: String { rawValue }

    var symbol: String {
        switch self {
        case .today: "sun.max"
        case .sessions: "text.justify.left"
        case .insights: "chart.bar.xaxis"
        case .cleanup: "trash"
        case .agents: "bolt.horizontal"
        }
    }

    var tabs: [Tab] {
        switch self {
        case .today: [.briefing]
        case .sessions: [.history, .prompts]
        case .insights: [.findings]                                    // one page; the rest open from its "Look deeper" list
        case .cleanup: [.clean, .apps, .files, .containers, .automate]
        case .agents: [.tools]
        }
    }
    var firstTab: Tab { tabs[0] }

    /// Every page in the area, including the ones reached from inside another page and not from a tab.
    var pages: [Tab] {
        switch self {
        case .insights: [.findings, .cost, .speed, .reliability, .context, .advisor, .machine]
        case .sessions: [.history, .prompts, .live, .logs]
        case .cleanup: [.overview, .clean, .apps, .files, .containers, .models, .optimize, .automate]
        case .agents: [.tools, .skills, .mcp, .hooks, .budgets]
        default: tabs
        }
    }
}

enum Tab: String, Hashable, Identifiable {
    case briefing = "Briefing"
    case history = "Sessions", live = "Live", logs = "Logs", prompts = "Prompts"
    case findings = "Findings", cost = "Cost", speed = "Speed", reliability = "Reliability", context = "Context", advisor = "Advisor", machine = "Machine"
    case overview = "Overview", clean = "Clean", apps = "Apps", files = "Files", containers = "Containers", models = "Models", optimize = "Optimize", automate = "Automate"
    case tools = "Tools", skills = "Skills", mcp = "MCP servers", hooks = "Hooks", budgets = "Budgets"
    var id: String { rawValue }

    /// One line under the title saying what the page is for.
    var subtitle: String {
        switch self {
        case .briefing: "What needs you, and what you can get back or save"
        case .history: "Every agent session on this Mac, searchable"
        case .live: "Agents running right now"
        case .logs: "What failed, what you declined and what was compacted, across recent sessions"
        case .prompts: "Every prompt you sent, and how long the agent worked on it"
        case .findings: "What to change, from your last 30 days of sessions"
        case .cost: "Estimated at public API list prices, from your local session logs"
        case .speed: "How long agents take, and where the time goes"
        case .reliability: "What fails, what loops, and what costs you retries"
        case .context: "How full the window gets, and what the cache saves"
        case .advisor: "What your own history says about which agent and tools to use"
        case .machine: "What agents cost this Mac"
        case .overview: "Your disk, and what you can clear"
        case .clean: "Junk, developer clutter and agent data, sorted by what losing it would cost"
        case .apps: "Uninstall apps, and everything they left behind"
        case .files: "Large and old files, duplicates and the folder map"
        case .containers: "Docker and OrbStack: images, stopped containers, volumes and build cache, one by one"
        case .models: "Local AI models and caches: what each costs, what is duplicated, what to move off this disk"
        case .optimize: "What starts with your Mac, and routine maintenance"
        case .automate: "Rules that run by themselves, and what they did"
        case .tools: "Every agent on this Mac"
        case .skills: "What your agents can load, checked for risky scripts"
        case .mcp: "What each server adds to every session, and whether it is used"
        case .hooks: "Commands that run around an agent's tool use"
        case .budgets: "Spend limits for you, then for each agent"
        }
    }
    /// The name shown in the sidebar and the page header.
    var label: String {
        switch self {
        case .history: "Sessions"
        case .overview: "Storage map"
        case .clean: "Smart scan"
        case .automate: "Automations"
        case .models: "Models"
        case .tools: "Agents"
        default: rawValue
        }
    }
    var action: String? {
        switch self { case .cost: "Export CSV"; default: nil }
    }

    var symbol: String {
        switch self {
        case .briefing: "sun.max"
        default: ""
        }
    }
}

/// Where the user is, and the state of the filters that used to be separate pages.
@MainActor @Observable
final class NavState {
    var area: Area = .today { didSet { remember() } }
    var tab: [Area: Tab] = Dictionary(uniqueKeysWithValues: Area.allCases.map { ($0, $0.firstTab) }) { didSet { remember() } }

    // scripts/dev.sh relaunches the app after every rebuild. With AFTERWARD_DEV set, it comes back on the page you were on.
    private static let devFile: URL? = ProcessInfo.processInfo.environment["AFTERWARD_DEV"] != nil ? Persist.dir.appendingPathComponent("dev-nav.txt") : nil
    private func remember() { if let f = Self.devFile { try? "\(area.rawValue)|\(currentTab.rawValue)".write(to: f, atomically: true, encoding: .utf8) } }
    init() {
        guard let f = Self.devFile, let s = try? String(contentsOf: f, encoding: .utf8) else { return }
        let p = s.split(separator: "|").map(String.init)
        if p.count == 2, let a = Area(rawValue: p[0]), let t = Tab(rawValue: p[1]), a.pages.contains(t) { area = a; tab[a] = t }
    }
    var workspaceFilter: WorkspaceFilter = .all   // all, deprecated, or one tool
    var cleanMode: CleanMode = .review
    var filesMode: FilesMode = .large
    var autoMode: AutoMode = .rules
    var showBasket = false                   // the confirm sheet behind the sidebar's Reclaim button
    var showPalette = false
    /// A first scan is running with its sheet closed ("Run in background"): shows the progress pill that reopens it.
    var showFirstRunProgress = false
    /// The session whose full trace is open, in place of the Traces lists.
    var openTrace: SessionInfo?
    /// The agent filter at the top of the sidebar. nil means all agents.
    var scope: String?

    var currentTab: Tab { tab[area] ?? area.firstTab }

    func open(_ a: Area, _ t: Tab? = nil) {
        openTrace = nil
        area = a
        // Storage is a mode of Smart scan now, not a page of its own.
        if a == .cleanup && t == .overview { cleanMode = .storage; tab[a] = .clean; return }
        if let t { tab[a] = t }
    }
}

// MARK: Layout helpers shared by the area pages

private struct EmbeddedKey: EnvironmentKey { static let defaultValue = false }
extension EnvironmentValues {
    /// True when a page sits under an area's tab strip, which already clears the toolbar.
    var embeddedInArea: Bool { get { self[EmbeddedKey.self] } set { self[EmbeddedKey.self] = newValue } }
}

private struct ChromeKey: EnvironmentKey { static let defaultValue: AnyView? = nil }
extension EnvironmentValues {
    /// Header and tab strip, handed to pages whose drawer must run the full window height.
    var areaChrome: AnyView? { get { self[ChromeKey.self] } set { self[ChromeKey.self] = newValue } }
}

private struct ToolbarClearance: ViewModifier {
    @Environment(\.embeddedInArea) private var embedded
    func body(content: Content) -> some View {
        content.safeAreaInset(edge: .top, spacing: 0) { Color.clear.frame(height: embedded ? 0 : 62) }   // keep the first row clear of the glass toolbar
    }
}
extension View { func toolbarClearance() -> some View { modifier(ToolbarClearance()) } }

/// The tab strip: a soft pill group, the open tab raised. Areas with a single page do not show one.
struct TabStrip: View {
    let tabs: [Tab]
    @Binding var selection: Tab
    var body: some View {
        HStack(spacing: 0) {
            Seg(tabs.map { ($0.rawValue, $0) }, selection: $selection)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 28).padding(.bottom, 8)
    }
}

/// One area: the title is set by the window, the tab strip sits under the toolbar, and the page fills the rest.
struct AreaView: View {
    @Environment(Store.self) private var store
    @Environment(NavState.self) private var nav
    let area: Area

    var body: some View {
        if area == .sessions, let s = nav.openTrace { TraceDetailView(session: s).id(s.id) } else { lists }
    }

    /// Pages reached from inside another page, not from the sidebar: they get a way back.
    private var parentPage: Tab? {
        switch (area, nav.currentTab) {
        case (.insights, let t) where t != .findings: .findings
        case (.sessions, .live), (.sessions, .logs): .history
        case (.cleanup, .models): .files
        case (.cleanup, .optimize): .automate
        case (.agents, .skills), (.agents, .mcp), (.agents, .hooks), (.agents, .budgets): .tools
        default: nil
        }
    }

    private var headerBar: some View {
        // One bar: the page you are on, what it is for, and its one action. Navigation lives in the sidebar.
        HStack(spacing: 10) {
            if let parent = parentPage {
                Button { nav.tab[area] = parent } label: { HStack(spacing: 4) { Image(systemName: "chevron.left").font(.system(size: 10, weight: .semibold)); Text(parent.label) }.font(.brand(13, .medium)) }
                    .buttonStyle(.plain).foregroundStyle(Brand.primaryText)
                Text("/").foregroundStyle(.tertiary)
                Text(nav.currentTab.label).font(.brand(17, .semibold)).tracking(-0.2)
            } else {
                Text(area.tabs.count > 1 ? nav.currentTab.label : area.rawValue).font(.brand(17, .semibold)).tracking(-0.2)
            }
            Text(nav.currentTab.subtitle).font(.bCaption).foregroundStyle(.secondary).lineLimit(1).layoutPriority(-1)
            Spacer(minLength: 8)
            if area == .sessions && nav.currentTab == .history {
                // Labels while there is room, icons when the window is narrow.
                ViewThatFits(in: .horizontal) {
                    sessionActions(labels: true)
                    sessionActions(labels: false)
                }
            }
            if let a = nav.currentTab.action { Button(a) { UsageExport.save(store.usage) }.buttonStyle(.brandOutline).controlSize(.small) }
        }
        .padding(.horizontal, 24).frame(height: 56)
        .overlay(alignment: .bottom) { Rectangle().fill(Brand.edge).frame(height: 1) }
    }

    @ViewBuilder private var tabBar: some View { EmptyView() }

    private func sessionActions(labels: Bool) -> some View {
        HStack(spacing: 8) {
            Button { Task { await TraceExport.saveGoodRuns(store.sessions, summaries: store.traceBySession) } } label: { if labels { Label("Export good runs", systemImage: "square.and.arrow.up") } else { Image(systemName: "square.and.arrow.up") } }
                .help("Export good runs")
            Button { nav.tab[.sessions] = .live } label: { if labels { Label("Running now", systemImage: "dot.radiowaves.left.and.right") } else { Image(systemName: "dot.radiowaves.left.and.right") } }
                .help("Running now")
            Button { nav.tab[.sessions] = .logs } label: { if labels { Label("Failures", systemImage: "exclamationmark.triangle") } else { Image(systemName: "exclamationmark.triangle") } }
                .help("Failures")
        }.buttonStyle(.brandOutline).controlSize(.small).fixedSize()
    }

    private var lists: some View {
        Group {
            if area == .sessions && nav.currentTab == .history {
                // The session list owns the whole window height: its drawer runs from the top edge to the bottom.
                SessionHistoryView(chrome: AnyView(VStack(spacing: 0) { headerBar; tabBar }))
                    .environment(\.embeddedInArea, true)
                    .buttonStyle(.brandOutline)
                    .id(nav.currentTab)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if nav.currentTab == .apps || nav.currentTab == .files || nav.currentTab == .models {
                page(nav.currentTab)
                    .environment(\.areaChrome, AnyView(VStack(spacing: 0) { headerBar; tabBar }))
                    .environment(\.embeddedInArea, true)
                    .buttonStyle(.brandOutline)
                    .id(nav.currentTab)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                VStack(spacing: 0) {
                    headerBar
                    tabBar
                    page(nav.currentTab)
                        .environment(\.embeddedInArea, true)
                        .buttonStyle(.brandOutline)   // the quiet secondary button, unless a view asks for another
                        .id(nav.currentTab)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
        }
        .background(Brand.background)
    }

    @ViewBuilder private func page(_ t: Tab) -> some View {
        switch t {
        case .briefing: TodayHome()
        case .findings: InsightsHome()
        case .history: SessionHistoryView()
        case .live: AgentsView()
        case .logs: LogsView()
        case .prompts: PromptsView()
        case .cost: CostView()
        case .speed: SpeedView()
        case .reliability: ReliabilityView()
        case .context: ContextView()
        case .advisor: AdvisorView()
        case .machine: SystemView()
        case .overview: StorageOverview()
        case .clean: CleanTab()
        case .apps: AppsTab()
        case .files: FilesTab()
        case .containers: DockerView()
        case .models: ModelsTab()
        case .optimize: OptimizeTab()
        case .automate: AutomateHub()
        case .tools: AgentsPage()
        case .skills: SkillsView()
        case .mcp: MCPView()
        case .hooks: HooksView()
        case .budgets: BudgetsView()
        }
    }
}

/// Workspaces: the old All, Deprecated and By tool pages are one list with a filter.
struct WorkspacesTab: View {
    @Environment(Store.self) private var store
    @Environment(NavState.self) private var nav

    private var tools: [Source] { ToolCatalog.all.filter { store.enabledTools.contains($0.id) && $0.workspaces }.compactMap(\.source) + [.git] }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Seg([("All", 0), ("Safe to remove", 1), ("By tool", 2)], selection: Binding(
                    get: { nav.workspaceFilter == .deprecated ? 1 : (nav.workspaceFilter == .all ? 0 : 2) },
                    set: { nav.workspaceFilter = $0 == 1 ? .deprecated : ($0 == 0 ? .all : (tools.first.map { WorkspaceFilter.tool($0) } ?? WorkspaceFilter.all)) }))
                if case .tool(let cur) = nav.workspaceFilter {
                    Menu {
                        ForEach(tools, id: \.self) { s in Button(s.rawValue) { nav.workspaceFilter = .tool(s) } }
                    } label: { Label(cur.rawValue, systemImage: "line.3.horizontal.decrease") }.fixedSize()
                }
                Spacer()
            }
            .padding(.horizontal, 28).padding(.vertical, 10)
            EntryListView(filter: nav.workspaceFilter).id(nav.workspaceFilter)
        }
    }
}

/// Export CSV on Cost: one row per day, agent and model.
enum UsageExport {
    @MainActor static func save(_ rows: [UsageRow]) {
        let p = NSSavePanel(); p.nameFieldStringValue = "afterward-usage.csv"; p.allowedContentTypes = [.commaSeparatedText]
        guard p.runModal() == .OK, let url = p.url else { return }
        var acc: [String: (Int, Int, Int, Int, CostParts)] = [:]
        let f = DateFormatter(); f.dateFormat = "yyyy-MM-dd"
        for r in rows { let k = "\(f.string(from: r.day)),\(r.agent.rawValue),\(r.model)"; var x = acc[k] ?? (0, 0, 0, 0, CostParts()); x.0 += r.input; x.1 += r.output; x.2 += r.cacheRead; x.3 += r.cacheWrite; x.4 = x.4 + r.costParts; acc[k] = x }
        var out = "day,agent,model,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,input_cost_usd,output_cost_usd,cache_read_cost_usd,cache_write_cost_usd,estimated_cost_usd\n"
        for k in acc.keys.sorted() { let x = acc[k]!; out += "\(k),\(x.0),\(x.1),\(x.2),\(x.3),\(String(format: "%.4f,%.4f,%.4f,%.4f,%.4f", x.4.input, x.4.output, x.4.cacheRead, x.4.cacheWrite, x.4.total))\n" }
        try? out.write(to: url, atomically: true, encoding: .utf8)
    }
}

enum CleanMode: Hashable { case review, storage, agentData, allWorkspaces }
enum FilesMode: Hashable { case large, duplicates, models, folders, trustMap }
enum AutoMode: Hashable { case rules, history, snapshots, startup }
