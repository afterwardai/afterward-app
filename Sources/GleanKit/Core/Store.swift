import AppKit
import SwiftUI

enum PlanMode { case removeWorkspaces, purgeArtifacts }

struct CleanupPlan: Identifiable {
    let id = UUID()
    let mode: PlanMode
    let entries: [Entry]
}

struct CleanupOptions {
    var vault = true
    var permanent = false
    var deleteMergedBranches = true
    var includeDanger = false
}

struct CleanupStatus {
    var label = ""
    var detail = ""
    var itemIndex = 1
    var itemTotal = 1
    var freed: Int64 = 0
    var total: Int64 = 1
    var started = Date()
    var cancelling = false

    var fraction: Double { min(1, Double(freed) / Double(max(total, 1))) }
    var elapsed: TimeInterval { Date().timeIntervalSince(started) }
    var speed: Double { elapsed > 1 ? Double(freed) / elapsed : 0 }
    var remaining: TimeInterval? { speed > 0 ? Double(max(total - freed, 0)) / speed : nil }
}

struct CleanupOutcome {
    var cancelled = false
    var freed: Int64 = 0
    var failures: [(name: String, error: String)] = []
}

@MainActor @Observable
final class Store {
    enum Phase: Equatable { case idle, discovering, measuring(done: Int, total: Int), done }

    /// The workspace currently being measured, for the first-run progress screen. Updated as the scan's task
    /// group hands out work; nil the rest of the time. Deliberately separate from `Phase` so views that only
    /// care about done/total don't re-render when the name changes. Settable for the screenshot harness.
    var measuringEntry: Entry?

    /// Every view reads totals from `stats`, computed once per change instead of re-filtering on each render.
    var entries: [Entry] = [] { didSet { refreshStats() } }
    private(set) var stats = Stats([])

    /// The home folder the cleanup safety rule measures against. A test sets its own fake home here, so fixtures under
    /// `/Users/test` are judged the same way a real scan is.
    @ObservationIgnored var safeHome: String = home

    /// Recomputed whenever the scan changes or the folders to keep do.
    func refreshStats() {
        stats = Stats(entries, keep: Prefs.keepFolders)
        reclaimItems = ReclaimPlanner.items(stats, home: safeHome)
    }
    /// What Cleanup can clear, grouped by trust tier. Worked out once per scan change, not on every redraw.
    private(set) var reclaimItems: [ReclaimItem] = []
    var phase: Phase = .idle
    var disk = DiskInfo()
    var lastScan: Date?
    /// When the running scan started, for elapsed-time display on the first-run progress screen. Settable for
    /// the screenshot harness.
    var scanStarted: Date?
    var plan: CleanupPlan?
    var jobs: [CleanupJob] = []
    var tasks: [BackgroundTask] = []
    @ObservationIgnored var jobRunner: Task<Void, Never>?
    nonisolated(unsafe) static weak var current: Store?
    var agents: [AgentProc] = []
    var usage: [UsageRow] = [] { didSet { refreshSpend() } }
    /// Spend today and over the last 7 days, worked out once when usage changes, not every time a page redraws.
    private(set) var spentToday = 0.0
    private(set) var spentWeek = 0.0
    var usageLoading = false
    var needsOnboarding = false
    var requestedSelection: String?   // lets screenshots and menu commands pick a row
    var requestedDestination: Destination?   // set by menu commands, consumed by RootView
    var prRefreshing = false
    var detections: [Detection] = []
    var footprints: [String: Int64] = [:]
    var toolsChanged = false
    var enabledTools: Set<String> = Set(ToolSettings.storedEnabled ?? ToolCatalog.all.map(\.id)) {
        didSet {
            if !Demo.enabled {
                UserDefaults.standard.set(enabledTools.sorted(), forKey: ToolSettings.enabledKey)
                // Every tool shown in the picker becomes "seen", so a later app version adding more agents still
                // opts the user in by default for the new ones.
                ToolSettings.markSeen(ToolCatalog.all.map(\.id))
            }
        }
    }
    var repoRoots: [String] = ToolSettings.roots {
        didSet { UserDefaults.standard.set(repoRoots, forKey: ToolSettings.rootsKey) }
    }
    var samples: [DiskSample] = Persist.load([DiskSample].self, "disk-samples.json") ?? []
    var alert: GuardAlert?
    var vault: [VaultItem] = []
    var sessions: [SessionInfo] = []
    /// What happened inside each recent Claude Code session (tool calls, failures, timings), read from its log.
    var traces: [TraceSummary] = [] { didSet { traceBySession = Dictionary(traces.map { ($0.sessionID, $0) }, uniquingKeysWith: { a, _ in a }); refreshAdvice() } }
    private(set) var traceBySession: [String: TraceSummary] = [:]
    /// Suggestions worked out from the sessions and logs above.
    var advice = Advice()
    var mcpServers: [MCPServerInfo] = []
    var hooks: [HookInfo] = []
    var traceProgress: (done: Int, total: Int)?
    @ObservationIgnored private var tracesLoading = false
    var skills: [SkillInfo] = []
    var skillScans: [String: SkillScan] = [:]
    var skillErrors: [String: String] = [:]
    var skillScanner: String?
    var skillScanProgress: (done: Int, total: Int, current: String)?
    var skillsLoaded = false
    var requestedSkill: String?
    var skillInstalling = false
    @ObservationIgnored var skillScanToken: SkillScanner.ScanToken?
    var quarantinedSkills: [QuarantinedSkill] = []
    var codexLimits: CodexLimits?
    @ObservationIgnored var agentStates: [Int32: AgentState] = [:]
    @ObservationIgnored var lastAgentKey: [String] = []
    @ObservationIgnored var recentSamples: [DiskSample] = []   // 1-minute resolution, last 30 min, for fast-drop detection only
    @ObservationIgnored var lastScanDate: Date?
    @ObservationIgnored var diskAtScan: Int64 = 0          // free space when the last scan finished, to notice a big drop
    @ObservationIgnored var agentsRunningBefore = 0
    var scanReason: String?                                // why the last automatic rescan happened, for the "Scanned" line
    @ObservationIgnored var hasCachedUsage = false
    @ObservationIgnored var workStarted: [Int32: Date] = [:]
    @ObservationIgnored var lastUsageLoad = Date.distantPast
    @ObservationIgnored var snapshots: [SizeSnapshot] = Persist.load([SizeSnapshot].self, "sizes.json") ?? []
    @ObservationIgnored var lastAlert: [String: Date] = [:]
    @ObservationIgnored var lastSampleSave = Date.distantPast
    let analyzer = DiskModel()
    let dedup = DedupModel()
    let basket = Basket()
    let sources = SourcesModel()
    let rules = RuleBook()
    let apps = AppModel()
    let files = FilesModel()
    let models = ModelsModel()
    let storage = StorageModel()
    @ObservationIgnored private var started = false

    init() {
        Store.current = self
        if let u = Persist.load(UsageData.self, "usage.json") {   // last known spend, shown instantly
            usage = u.rows; sessions = u.sessions; codexLimits = u.codex; hasCachedUsage = true
            lastUsageLoad = Date()   // the guard loop must not trigger a full reload on its first tick
        }
        entries = Persist.load([Entry].self, "scan.json") ?? []   // show last results instantly while rescanning
    }
    var staleDays: Int = {
        let v = UserDefaults.standard.integer(forKey: Prefs.Key.staleDays); return v == 0 ? 14 : v
    }() {
        didSet {
            UserDefaults.standard.set(staleDays, forKey: Prefs.Key.staleDays)
            reclassifyAll()
        }
    }

    var isScanning: Bool { phase == .discovering || { if case .measuring = phase { return true } else { return false } }() }

    // MARK: Derived numbers

    var workspaces: [Entry] { stats.workspaces }
    var deprecated: [Entry] { stats.deprecated }
    /// Everything that can hold rebuildable folders: worktrees and main checkouts.
    var buildHolders: [Entry] { stats.buildHolders }
    var removableWorkspaces: [Entry] { stats.removable }
    var orphanSessions: [Entry] { stats.orphans }
    var caches: [Entry] { stats.caches }

    func total(_ list: [Entry]) -> Int64 { list.reduce(0) { $0 + max($1.size ?? 0, 0) } }

    /// Rebuildable folders inside workspaces we're *keeping* (removed ones free them anyway).
    var keptArtifactBytes: Int64 { stats.keptArtifactBytes }
    var reclaimable: Int64 { stats.reclaimable }
    var managedBytes: Int64 { stats.managedBytes }
    /// False until at least one entry has real numbers, so the UI shows progress instead of "0 KB".
    var hasData: Bool { stats.measuredCount > 0 }

    // MARK: Startup, agents, usage

    /// Idempotent: the window can be closed and reopened from the menu bar.
    func bootstrap() async {
        guard !started else { return }
        started = true
        if Demo.enabled { loadDemo(); return }   // no scanning, polling or notifications in demo mode
        Vault.purgeExpired(days: Int(UserDefaults.standard.number(Prefs.Key.vaultDays, default: 30)))
        refreshVault()
        if ToolSettings.onboarded { Notifier.requestPermission() }
        // Poll every 5s only while the window is actually in front and visible; every 30s otherwise (the menu bar still updates).
        Task {
            var tick = 0
            while !Task.isCancelled {
                let watching = NSApp.isActive && NSApp.windows.contains { $0.isVisible && $0.occlusionState.contains(.visible) }
                if watching || tick % 6 == 0 { await refreshAgents() }
                tick += 1
                try? await Task.sleep(for: .seconds(5))
            }
        }
        Task { while !Task.isCancelled { await guardTick(); try? await Task.sleep(for: .seconds(30)) } }
        Task { while !Task.isCancelled { try? await Task.sleep(for: .seconds(1800)); await RuleEngine.tick(self); Digest.tick(self) } }   // rules and the weekly digest run between scans
        Task { while !Task.isCancelled { try? await Task.sleep(for: .seconds(300)); await scheduledScan() } }
        // Coming back to the app after a while: what you see should be current.
        NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in await self?.smartRescan("You came back to the app", minAge: 900) }
        }
        guard ToolSettings.onboarded, UserDefaults.standard.bool(forKey: "firstRunResultsSeen") else {
            // First launch, or the first scan was backgrounded and its results were never seen: re-offer
            // onboarding so the user lands on the results screen instead of silently skipping it.
            needsOnboarding = true
            await detectTools()
            return
        }
        // Cached spend is already on screen; refresh it quietly once the UI has settled.
        if hasCachedUsage { Task { try? await Task.sleep(for: .seconds(12)); loadUsage() } } else { loadUsage() }
        // A recent cache is good enough: re-measuring everything on each launch is what made startup heavy.
        // The Refresh button re-measures on demand.
        let scanAge = Persist.age("scan.json")
        if let scanAge, scanAge < 6 * 3600, !entries.isEmpty {
            lastScan = Date().addingTimeInterval(-scanAge); phase = .done
        } else { await scan() }
    }

    /// The last step of first run: remember the choices and scan. The first-run window stays open until the person finishes it.
    func startFirstScan() async {
        UserDefaults.standard.set(true, forKey: ToolSettings.onboardedKey)
        // The scan is now running and may outlive the onboarding sheet ("Run in background"). The results step
        // is owed until the user acts on it; a relaunch before that re-offers onboarding instead of skipping it.
        UserDefaults.standard.set(false, forKey: "firstRunResultsSeen")
        toolsChanged = false
        loadUsage()
        await rescan()
    }

    func completeOnboarding() {
        needsOnboarding = false
        UserDefaults.standard.set(true, forKey: "firstRunResultsSeen")
    }

    /// The user chose "Run in background" during the first scan: close the sheet, let the scan finish, but the
    /// results step is still owed. The progress pill in the sidebar reopens it (see RootView); if the app quits
    /// first, the next launch re-offers onboarding because the results were never confirmed.
    func completeOnboardingTemporarily() { needsOnboarding = false }

    private func refreshSpend() {
        let rows = usage
        Task.detached(priority: .utility) {
            let cal = Calendar.current
            let start = cal.startOfDay(for: Date()), weekStart = cal.date(byAdding: .day, value: -7, to: Date()) ?? Date()
            var today = 0.0, week = 0.0
            for r in rows { if r.day >= weekStart { let c = r.cost; week += c; if r.day >= start { today += c } } }
            let t = today, w = week
            await MainActor.run { self.spentToday = t; self.spentWeek = w }
        }
    }

    /// Look for installed tools, then measure their data folders in the background.
    func detectTools() async {
        await refreshAgents()
        let running = Dictionary(grouping: agents.filter { $0.kind != .mcp }, by: { $0.kind.toolID ?? "" }).mapValues(\.count)
        detections = await Task.detached { ToolCatalog.detect(runningToolIDs: running) }.value
        let paths = detections.compactMap { d in d.dataPath.map { (d.id, $0) } }
        Task {
            for (id, path) in paths {
                footprints[id] = await Task.detached(priority: .utility) { Shell.du(path) }.value
            }
        }
    }

    /// The "scan every N hours" setting: rescans when the last scan is older than that, unless the Mac is on battery and the user asked not to.
    func scheduledScan() async {
        let hours = Prefs.scanEveryHours
        guard hours > 0, !isScanning, ToolSettings.onboarded, !needsOnboarding else { return }
        guard Prefs.scanOnBattery || !Power.onBattery else { return }
        guard Date().timeIntervalSince(lastScan ?? .distantPast) >= Double(hours) * 3600 else { return }
        await rescan()
    }

    /// Rescans when something suggests the numbers moved: you came back to the app, an agent finished, or free space dropped.
    /// Throttled so it never runs back to back, and never while a scan or a cleanup is running.
    func smartRescan(_ reason: String, minAge: TimeInterval) async {
        guard !Demo.enabled, ToolSettings.onboarded, !needsOnboarding, !isScanning, activeJobs.isEmpty, runningTasks.isEmpty else { return }
        guard Prefs.scanOnBattery || !Power.onBattery else { return }
        guard Date().timeIntervalSince(lastScan ?? .distantPast) >= minAge else { return }
        scanReason = reason
        await scan()
    }

    /// Re-reads every workspace. (The old whole-home disk map is gone from the app: the Folders view measures on demand.)
    func rescan() async { scanReason = nil; await scan() }

    func refreshAgents() async {
        let list = await Task.detached(priority: .utility) { SessionPeek.assign(AgentScanner.scan()) }.value
        let shown = list.filter { $0.kind.toolID.map(ToolSettings.enabled) ?? true }.sorted { ($0.state == .needsInput ? 0 : 1) < ($1.state == .needsInput ? 0 : 1) }
        let key = shown.map(\.displayKey)
        // An agent session ended: it just finished building and writing, which is when the numbers change most.
        let working = list.filter { $0.kind != .mcp }.count
        if working < agentsRunningBefore { Task { try? await Task.sleep(for: .seconds(30)); await smartRescan("An agent finished", minAge: 300) } }
        agentsRunningBefore = working
        if key != lastAgentKey { lastAgentKey = key; agents = shown }   // CPU jitter alone shouldn't re-render every view
        trackTransitions(list)
    }

    func loadUsage() {
        guard !usageLoading else { return }
        usageLoading = true
        Task {
            let d = await Task.detached(priority: .background) { UsageParser.load() }.value
            usage = d.rows; sessions = d.sessions; codexLimits = d.codex
            Task.detached(priority: .background) { Persist.save(d, "usage.json") }
            usageLoading = false
            loadTraces()
        }
    }

    private func refreshAdvice() {
        let s = sessions, tr = traces
        Task {
            let (adv, servers, hooks) = await Task.detached(priority: .utility) { () -> (Advice, [MCPServerInfo], [HookInfo]) in
                let servers = AgentConfig.mcpServers()
                return (Advisor.compute(sessions: s, traces: tr, servers: servers), servers, AgentConfig.hooks())
            }.value
            advice = adv; mcpServers = servers; self.hooks = hooks
        }
    }

    /// The pull request for the workspace a session ran in, if that workspace is still known.
    func pr(forCwd cwd: String) -> PRInfo? { entries.first { $0.path == cwd }?.pr }

    /// Reads the session logs in the background. Summaries are cached, so only logs that changed are read again.
    func loadTraces() {
        guard !tracesLoading else { return }
        tracesLoading = true
        Task {
            let out = await Task.detached(priority: .utility) {
                TraceIndexer.load { done, total, partial in
                    Task { @MainActor in
                        self.traceProgress = (done, total)
                        if let partial { self.traces = partial }
                    }
                }
            }.value
            traces = out; traceProgress = nil; tracesLoading = false
        }
    }

    /// Longest workspace path containing the agent's working directory.
    func workspace(for a: AgentProc) -> Entry? {
        guard let cwd = a.cwd else { return nil }
        return workspaces.filter { cwd == $0.path || cwd.hasPrefix($0.path + "/") }.max { $0.path.count < $1.path.count }
    }

    func runningAgents(in e: Entry) -> [AgentProc] {
        agents.filter { $0.kind != .mcp && ($0.cwd == e.path || ($0.cwd?.hasPrefix(e.path + "/") ?? false)) }
    }

    // MARK: Scanning

    func scan() async {
        guard !isScanning else { return }
        scanStarted = Date()
        phase = .discovering
        measuringEntry = nil
        refreshDisk()
        let found = await Task.detached(priority: .userInitiated) { Discovery.all() }.value
        let cached = Dictionary(entries.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        entries = found.sorted { $0.name < $1.name }.map { f in
            var e = f
            if let c = cached[f.id] {   // keep last known numbers visible until re-measured
                e.size = c.size; e.artifacts = c.artifacts; e.git = c.git; e.measured = c.measured
                e.lastActivity = c.lastActivity ?? e.lastActivity
                Classifier.classify(&e, staleDays: staleDays)
            }
            return e
        }
        let todo = entries
        phase = .measuring(done: 0, total: todo.count)

        // Results arrive hundreds of times; publishing each one re-rendered every view. Batch them.
        var pending: [String: Entry] = [:]
        var lastFlush = Date.distantPast
        func flush(done: Int) {
            if !pending.isEmpty {
                var copy = entries
                let index = Dictionary(uniqueKeysWithValues: copy.enumerated().map { ($1.id, $0) })
                for (id, var e) in pending {
                    guard let i = index[id] else { continue }
                    Classifier.classify(&e, staleDays: staleDays)
                    copy[i] = e
                }
                entries = copy   // one publish for the whole batch
                pending = [:]
            }
            phase = .measuring(done: done, total: todo.count)
            lastFlush = Date()
        }

        await withTaskGroup(of: Entry.self) { group in
            var next = 0, done = 0
            let width = 3   // each worker spawns git and du; more in parallel only makes the rest of the Mac wait
            while next < min(width, todo.count) {
                let e = todo[next]
                measuringEntry = e
                next += 1
                group.addTask(priority: .background) { Enricher.enrich(e) }
            }
            while let result = await group.next() {
                pending[result.id] = result
                done += 1
                if Date().timeIntervalSince(lastFlush) > 0.3 { flush(done: done) }
                if next < todo.count {
                    let e = todo[next]
                    measuringEntry = e
                    next += 1
                    group.addTask(priority: .background) { Enricher.enrich(e) }
                }
            }
            measuringEntry = nil
            flush(done: done)
        }
        phase = .done
        lastScan = .now
        await fetchPRs()
        persistEntries()
        recordSnapshot()
        refreshDisk()
        diskAtScan = disk.available
        Task { await RuleEngine.tick(self) }
    }

    /// Encoding ~300 KB of JSON on the main thread is a visible hitch; do it in the background.
    func persistEntries() {
        let snapshot = entries
        Task.detached(priority: .utility) { Persist.save(snapshot, "scan.json") }
    }

    /// Replace one entry (used after a partial cleanup re-measures it).
    func replaceEntry(_ result: Entry) {
        guard let i = entries.firstIndex(where: { $0.id == result.id }) else { return }
        var e = result
        Classifier.classify(&e, staleDays: staleDays)
        entries[i] = e
    }

    private func reclassifyAll() {
        var copy = entries
        for i in copy.indices { Classifier.classify(&copy[i], staleDays: staleDays) }
        entries = copy
    }

    func refreshVault() { vault = Vault.list() }

    /// Look up PR state for every branch once per repo, then re-run the classifier.
    func fetchPRs() async {
        guard PRService.gh != nil, !prRefreshing else { return }
        prRefreshing = true
        defer { prRefreshing = false }
        let repos = Set(workspaces.compactMap(\.repoPath))
        for repo in repos {
            let prs = await Task.detached(priority: .utility) { PRService.fetch(repo: repo) }.value
            guard !prs.isEmpty else { continue }
            // Work on a copy and publish once per repo, not once per field per entry.
            var copy = entries
            for i in copy.indices where copy[i].repoPath == repo && copy[i].kind == .workspace {
                copy[i].pr = copy[i].branch.flatMap { prs[$0] }
                if let pr = copy[i].pr, pr.state == "MERGED", let m = pr.mergedAt, copy[i].exists {
                    let path = copy[i].path
                    copy[i].git?.unpushedAfterMerge = await Task.detached(priority: .utility) { PRService.commitsAfterMerge(path: path, mergedAt: m) }.value
                }
                Classifier.classify(&copy[i], staleDays: staleDays)
            }
            entries = copy
        }
        persistEntries()
    }

    func refreshDisk() {
        if Demo.enabled { return }
        let url = URL(fileURLWithPath: NSHomeDirectory())
        if let v = try? url.resourceValues(forKeys: [.volumeTotalCapacityKey, .volumeAvailableCapacityKey, .volumeAvailableCapacityForImportantUsageKey]) {
            let important = v.volumeAvailableCapacityForImportantUsage ?? 0
            let raw = Int64(v.volumeAvailableCapacity ?? 0)
            let next = DiskInfo(total: Int64(v.volumeTotalCapacity ?? 0), available: important, purgeable: max(0, important - raw))
            // Free space wobbles by a few KB constantly; only publish when it moved enough to matter.
            if abs(next.available - disk.available) > 50_000_000 || next.total != disk.total { disk = next }
            // Free space fell by 5 GB or more since the last scan: builds or downloads probably grew, so look again.
            if diskAtScan > 0, diskAtScan - next.available >= 5_000_000_000, lastScan != nil { Task { await smartRescan("Free space dropped", minAge: 600) } }
        }
    }

    // MARK: Cleanup

    func propose(_ mode: PlanMode, for list: [Entry]) {
        let chosen = mode == .purgeArtifacts
            ? list.filter { ($0.kind == .workspace || $0.kind == .repo) && !$0.artifacts.isEmpty }
            : list.filter { $0.kind != .repo }   // main checkouts are never removed
        guard !chosen.isEmpty else { return }
        plan = CleanupPlan(mode: mode, entries: chosen)
    }

    // MARK: Finder / Terminal

    func reveal(_ e: Entry) { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: e.path)]) }
    func openTerminal(_ e: Entry) {
        NSWorkspace.shared.open([URL(fileURLWithPath: e.path)],
                                withApplicationAt: URL(fileURLWithPath: "/System/Applications/Utilities/Terminal.app"),
                                configuration: NSWorkspace.OpenConfiguration())
    }
}

/// Everything derived from `entries`, computed in one pass.
struct Stats {
    var workspaces: [Entry] = []
    var buildHolders: [Entry] = []
    var deprecated: [Entry] = []
    var removable: [Entry] = []
    var orphans: [Entry] = []
    var caches: [Entry] = []
    var keptArtifactBytes: Int64 = 0
    var reclaimable: Int64 = 0
    /// The trust ladder: what losing it would cost. Rebuildable and On a remote are safe to clear; Only here is not.
    /// Folders the user keeps out of every cleanup. Entries inside them are listed but never offered for removal.
    var keep: [String] = []
    var rebuildBytes: Int64 = 0
    var remoteBytes: Int64 = 0
    var onlyHereBytes: Int64 = 0
    var safeBytes: Int64 { rebuildBytes + remoteBytes }
    var managedBytes: Int64 = 0
    var measuredCount = 0
    var staleCount = 0
    var bySource: [Source: Int64] = [:]
    var repoGroups: [RepoGroup] = []
    var biggestArtifact: (holder: String, label: String, bytes: Int64)?

    struct RepoGroup: Identifiable { var id: String { name }; let name: String; let total: Int64; let count: Int; let reclaim: Int64 }

    init(_ entries: [Entry], keep: [String] = []) {
        self.keep = keep
        var removableBytes: Int64 = 0, orphanBytes: Int64 = 0, cacheBytes: Int64 = 0
        var groups: [String: (total: Int64, count: Int, reclaim: Int64)] = [:]
        for e in entries {
            let size = max(e.size ?? 0, 0)
            managedBytes += size
            if e.measured { measuredCount += 1 }
            let kept = !keep.isEmpty && Prefs.isKept(e.path, keep: keep)
            switch e.kind {
            case .workspace, .repo:
                if !kept { buildHolders.append(e) }
                let removing = !kept && e.verdict == .deprecated && e.safety != .danger
                if e.kind == .workspace {
                    workspaces.append(e)
                    if e.verdict == .deprecated { deprecated.append(e) }
                    if removing { removable.append(e); removableBytes += size }
                    if removing && e.safety == .safe { remoteBytes += size } else if !kept && e.verdict == .deprecated { onlyHereBytes += size }
                }
                if e.verdict == .dangling { staleCount += 1 }
                let keeps = !removing && !kept && e.verdict != .dangling
                if keeps { keptArtifactBytes += e.artifactBytes }
                for s in e.sources { bySource[s, default: 0] += size }
                var g = groups[e.repoName] ?? (0, 0, 0)
                g.total += size; g.count += 1; g.reclaim += removing ? size : (e.verdict != .deprecated ? e.artifactBytes : 0)
                groups[e.repoName] = g
                if let a = e.artifacts.max(by: { $0.bytes < $1.bytes }), a.bytes > (biggestArtifact?.bytes ?? 0) {
                    biggestArtifact = (e.name, a.label, a.bytes)
                }
            case .sessionData: if !kept { orphans.append(e); orphanBytes += size; onlyHereBytes += size }
            case .cache: if !kept { caches.append(e); cacheBytes += size }
            }
        }
        rebuildBytes = keptArtifactBytes + cacheBytes
        reclaimable = removableBytes + keptArtifactBytes + orphanBytes + cacheBytes
        repoGroups = groups.filter { $0.value.total > 0 }.map { RepoGroup(name: $0.key, total: $0.value.total, count: $0.value.count, reclaim: $0.value.reclaim) }
            .sorted { $0.total > $1.total }.prefix(8).map { $0 }
    }
}

extension AgentProc {
    /// What the UI actually shows. CPU is rounded so jitter alone doesn't count as a change.
    var displayKey: String {
        "\(pid)|\(kind.rawValue)|\(state.rawValue)|\(title ?? "")|\(Int((cost ?? 0) * 100))|\(Int(cpu.rounded()))|\(rssBytes / 20_000_000)|\(cwd ?? "")"
    }
}
