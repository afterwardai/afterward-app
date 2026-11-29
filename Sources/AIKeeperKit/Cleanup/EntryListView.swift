import SwiftUI

struct EntryListView: View {
    @Environment(Store.self) private var store
    let filter: WorkspaceFilter
    @State private var selection = Set<Entry.ID>()
    @State private var search = ""
    @State private var order = [KeyPathComparator(\WSRow.sizeValue, order: .reverse)]
    @State private var stacked = true                  // worktrees of one repo sit under one stack row
    @State private var usage: [String: TaskUsage] = [:]
    @State private var showInspector = true   // the detail panel is part of the page, as designed; the toolbar button still hides it
    @State private var showStale = false

    private var rows: [Entry] {
        var list = store.entries
        switch filter {
        case .all: list = list.filter { $0.kind == .workspace || $0.kind == .repo }
        case .deprecated: list = list.filter { $0.kind == .workspace && $0.verdict != .active }
        case .tool(let s): list = list.filter { ($0.kind == .workspace || $0.kind == .repo) && $0.sources.contains(s) }
        case .leftovers: list = list.filter { $0.kind != .workspace }
        }
        if !showStale { list = list.filter { $0.verdict != .dangling } }
        if !search.isEmpty {
            list = list.filter {
                $0.name.localizedCaseInsensitiveContains(search) || $0.repoName.localizedCaseInsensitiveContains(search)
                    || ($0.branch ?? "").localizedCaseInsensitiveContains(search)
            }
        }
        return list
    }


    /// One line in the table: a worktree or other entry, or a stack of worktrees that belong to one repo.
    fileprivate struct WSRow: Identifiable {
        let id: String
        var entry: Entry?
        var repo = ""
        var children: [WSRow]?
        var name: String { entry?.name ?? repo }
        var sizeValue: Int64 { entry?.sizeValue ?? (children ?? []).reduce(0) { $0 + max($1.sizeValue, 0) } }
        var activityValue: Date { entry?.activityValue ?? (children ?? []).map(\.activityValue).max() ?? .distantPast }
    }

    /// What the agents spent on the work in one folder: tokens, cost and how many sessions.
    struct TaskUsage { var tokens = 0, cost = 0.0, sessions = 0 }

    private func tree(_ rows: [Entry]) -> [WSRow] {
        let leaves = rows.map { WSRow(id: $0.id, entry: $0) }
        guard stacked else { return leaves.sorted(using: order) }
        var out: [WSRow] = []
        for (repo, group) in Dictionary(grouping: leaves.filter { $0.entry?.kind == .workspace }, by: { $0.entry?.repoName ?? "" }) {
            if group.count > 1 { out.append(WSRow(id: "stack:" + repo, repo: repo, children: group.sorted(using: order))) } else { out += group }
        }
        out += leaves.filter { $0.entry?.kind != .workspace }
        return out.sorted(using: order)
    }

    private func taskUsage(_ r: WSRow) -> TaskUsage? {
        if let e = r.entry { return usage[e.id] }
        let parts = (r.children ?? []).compactMap { taskUsage($0) }
        return parts.isEmpty ? nil : parts.reduce(into: TaskUsage()) { $0.tokens += $1.tokens; $0.cost += $1.cost; $0.sessions += $1.sessions }
    }

    private func computeUsage() {
        var out: [String: TaskUsage] = [:]
        for e in store.entries where e.kind == .workspace {
            let hits = store.sessions.filter { $0.cwd == e.path || $0.cwd.hasPrefix(e.path + "/") }
            if !hits.isEmpty { out[e.id] = TaskUsage(tokens: hits.reduce(0) { $0 + $1.tokens }, cost: hits.reduce(0) { $0 + $1.cost }, sessions: hits.count) }
        }
        usage = out
    }

    private func tok(_ n: Int) -> String { n >= 1_000_000 ? String(format: "%.1fM", Double(n) / 1e6) : n >= 1000 ? "\(n / 1000)K" : "\(n)" }

    private var staleCount: Int { store.stats.staleCount }
    private var selected: [Entry] { store.entries.filter { selection.contains($0.id) } }

    var body: some View {
        let rows = self.rows
        VStack(spacing: 0) {
            controls
            if rows.isEmpty {
                ContentUnavailableView {
                    VStack(spacing: 10) {
                        if store.isScanning { RobotSpinner().scaleEffect(2) .frame(height: 44) } else { SleepingRobot() }
                        Text(store.isScanning ? "Scanning…" : "Nothing here").font(.bTitle2.weight(.semibold))
                    }
                } description: {
                    Text(store.isScanning ? "Results appear as they are measured." : "Nothing matches. Clear the search or change the view options.")
                }
            } else {
                // The table sits in a card, like every other list in the app.
                table(rows)
                    .background(Brand.card)
                    .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Brand.edge))
                    .shadow(color: Brand.liftNear, radius: 1.5, y: 1.5)
                    .padding(.horizontal, 28).padding(.top, 4).padding(.bottom, 10)
            }
            actionBar(rows)
        }
        .inspector(isPresented: $showInspector) {
            Group {
                if selected.count == 1, let e = selected.first {
                    DetailView(entry: e)
                } else {
                    VStack(spacing: 6) {
                        Text(selected.isEmpty ? "No selection" : "\(selected.count) selected").font(.bHeadline)
                        Text(selected.isEmpty ? "Select a row to see its details." : "Removing them frees up to \(store.total(selected).bytesString).")
                            .font(.bCallout).foregroundStyle(.secondary).multilineTextAlignment(.center)
                    }.padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .background(Brand.card)
            .inspectorColumnWidth(min: 280, ideal: 330, max: 440)
        }
        .task(id: store.sessions.count + store.entries.count) { computeUsage() }
        .onChange(of: selection) { _, new in if new.count == 1 { showInspector = true } }
        .task(id: rows.first?.id) { if selection.isEmpty, let first = rows.first { selection = [first.id] } }   // something is always open in the panel
        .onChange(of: store.requestedSelection) { _, id in
            if let id { selection = [id]; showInspector = true; store.requestedSelection = nil }
        }
    }

    /// View options and the panel toggle, in the page (the window has no toolbar strip to put them in).
    private var controls: some View {
        HStack(spacing: 8) {
            HStack(spacing: 8) { Image(systemName: "magnifyingglass").foregroundStyle(.secondary); TextField("Search name, repo or branch", text: $search).textFieldStyle(.plain) }
                .padding(.horizontal, 10).frame(height: 28).frame(width: 240)
                .background(Brand.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Brand.border))
            Spacer()
            Menu {
                    Stepper("Idle after \(store.staleDays) days", value: Bindable(store).staleDays, in: 3...180)
                    Toggle("Stack worktrees by repo", isOn: $stacked)
                    Toggle("Show \(staleCount) stale records", isOn: $showStale)
                    Divider()
                    Button(store.prRefreshing ? "Refreshing pull requests…" : "Refresh pull requests") { Task { await store.fetchPRs() } }
                        .disabled(store.prRefreshing || PRService.gh == nil)
                } label: { Label("View options", systemImage: "line.3.horizontal.decrease.circle") }.menuStyle(.button).buttonStyle(.brandOutline).menuIndicator(.hidden).fixedSize()
            Button { showInspector.toggle() } label: { Image(systemName: "sidebar.right") }.buttonStyle(.brandOutline).help("Show or hide details").accessibilityLabel("Details panel")
        }
        .padding(.horizontal, 28)
        .padding(.top, filter == .leftovers ? 10 : 0).padding(.bottom, 8)
    }

    // MARK: Table

    private func table(_ rows: [Entry]) -> some View {
        return Table(tree(rows), children: \.children, selection: $selection, sortOrder: $order) {
            TableColumn("Name", value: \.name) { r in
                if let e = r.entry {
                    HStack(spacing: 10) {
                        rowIcon(e)
                        VStack(alignment: .leading, spacing: 1) {
                            HStack(spacing: 8) {
                                Text(e.name).fontWeight(.medium).lineLimit(1).truncationMode(.middle)
                                if !store.runningAgents(in: e).isEmpty { Pill(text: "Agent running", color: Brand.accent) }
                            }
                            Text(subtitle(e)).font(.bCaption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                        }
                    }
                } else {
                    HStack(spacing: 10) {
                        Image(systemName: "square.stack.3d.up").foregroundStyle(Brand.primaryText).frame(width: 20)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(r.repo).fontWeight(.semibold).lineLimit(1)
                            Text("\(r.children?.count ?? 0) worktrees in one stack").font(.bCaption).foregroundStyle(.secondary)
                        }
                    }
                }
            }.width(min: 220, ideal: 320)
            TableColumn("Pull request") { r in
                if let pr = r.entry?.pr, let url = URL(string: pr.url) {
                    Link(destination: url) {
                        HStack(spacing: 4) {
                            Image(systemName: pr.state == "MERGED" ? "arrow.triangle.merge" : "arrow.triangle.pull").font(.system(size: 10))
                            Text("#\(pr.number) \(pr.title)").lineLimit(1).truncationMode(.tail)
                        }.font(.bCaption).foregroundStyle(pr.state == "MERGED" ? Brand.merged : pr.state == "CLOSED" ? Brand.mutedForeground : Brand.primaryText)
                    }.help(pr.title)
                } else if r.entry?.kind == .workspace { Text("None").font(.bCaption).foregroundStyle(.tertiary) }
            }.width(min: 130, ideal: 200)
            TableColumn("Agent usage") { r in
                if let u = taskUsage(r) {
                    VStack(alignment: .leading, spacing: 1) {
                        Text("\(MetricFmt.tokens(u.tokens)) tokens").monospacedDigit().lineLimit(1).minimumScaleFactor(0.85)
                        Text("\(MetricFmt.money(u.cost)) · \(u.sessions) \(u.sessions == 1 ? "session" : "sessions")").font(.bCaption).foregroundStyle(.secondary).monospacedDigit().lineLimit(1).minimumScaleFactor(0.8)
                    }.help("What agents spent working in this folder")
                } else if r.entry?.kind == .workspace { Text("No sessions").font(.bCaption).foregroundStyle(.tertiary) }
            }.width(min: 118, ideal: 140)
            TableColumn("Git") { r in
                if let g = r.entry?.gitSummary { Pill(text: g.text, color: g.color, truncates: true) }
            }.width(min: 110, ideal: 140)
            TableColumn("Size", value: \.sizeValue) { r in
                if let e = r.entry {
                    if e.measured {
                        VStack(alignment: .leading, spacing: 1) {
                            Text((e.size ?? 0) == 0 ? "—" : (e.size ?? 0).bytesString).monospacedDigit()
                            if e.artifactBytes > 0 {
                                Label(e.artifactBytes.bytesString, systemImage: "shippingbox")
                                    .font(.bCaption).foregroundStyle(Brand.reclaimText).monospacedDigit().lineLimit(1)
                                    .help("\(e.artifactBytes.bytesString) of rebuildable build folders")
                            }
                        }
                    } else { ProgressView().controlSize(.mini) }
                } else { Text(r.sizeValue.bytesString).monospacedDigit().fontWeight(.medium) }
            }.width(min: 84, ideal: 100)
            TableColumn("Last active", value: \.activityValue) { r in
                if r.activityValue > .distantPast { Text(r.activityValue.formatted(.relative(presentation: .numeric, unitsStyle: .abbreviated))).foregroundStyle(.secondary) }
            }.width(min: 70, ideal: 90)
            TableColumn("Status") { r in
                if let e = r.entry { let (t, c) = e.statusPill; Pill(text: t, color: c, truncates: true) }
            }.width(min: 100, ideal: 115)
        }
        .scrollContentBackground(.hidden)   // the table sits on the design system's background
        .alternatingRowBackgrounds(.disabled)   // hairline rows on a card, not zebra stripes
        .contextMenu(forSelectionType: Entry.ID.self) { ids in
            let list = store.entries.filter { ids.contains($0.id) }
            if let first = list.first, list.count == 1 {
                Button("Reveal in Finder") { store.reveal(first) }
                if first.kind == .workspace { Button("Open in Terminal") { store.openTerminal(first) } }
                Divider()
            }
            if list.contains(where: { !$0.artifacts.isEmpty }) {
                Button("Clean build artifacts…") { store.propose(.purgeArtifacts, for: list) }
            }
            if list.contains(where: { $0.kind != .repo }) {
                Button("Remove…", role: .destructive) { store.propose(.removeWorkspaces, for: list) }
            }
        }
    }

    private func sourceName(_ e: Entry) -> String {
        for s in [Source.conductor, .claude, .codex, .superset, .pi, .zcode] where e.sources.contains(s) { return s.rawValue }
        return e.sources.first?.rawValue ?? "Git"
    }

    private func subtitle(_ e: Entry) -> String {
        switch e.kind {
        case .workspace: [sourceName(e), e.repoName, e.branch].compactMap { $0 }.joined(separator: " · ")
        default: e.note
        }
    }

    @ViewBuilder private func rowIcon(_ e: Entry) -> some View {
        if e.kind == .workspace {
            let src: Source = e.sources.contains(.conductor) ? .conductor : e.sources.contains(.claude) ? .claude : .git
            ToolIcon(id: src.logoID, fallback: icon(e), size: 17).foregroundStyle(.secondary).frame(width: 20)
        } else {
            Image(systemName: icon(e)).foregroundStyle(.secondary).frame(width: 20)
        }
    }

    private func icon(_ e: Entry) -> String {
        switch e.kind {
        case .sessionData: "bubble.left.and.text.bubble.right"
        case .cache: "internaldrive"
        case .repo: "externaldrive.connected.to.line.below"
        case .workspace: e.sources.contains(.conductor) ? Source.conductor.symbol :
            e.sources.contains(.claude) ? Source.claude.symbol : Source.git.symbol
        }
    }

    // MARK: Action bar

    private func actionBar(_ rows: [Entry]) -> some View {
        let sel = selected
        let safe = rows.filter { $0.verdict == .deprecated && $0.safety != .danger && ($0.size ?? 0) > 0 }
        let artifactBytes = sel.reduce(Int64(0)) { $0 + $1.artifactBytes }
        let removable = sel.filter { $0.kind != .repo }

        // Wide: everything. Narrow: drop the summary text, then shorten the labels. Buttons never truncate.
        return ViewThatFits(in: .horizontal) {
            barLayout(sel: sel, safe: safe, removable: removable, artifactBytes: artifactBytes, compact: false)
            barLayout(sel: sel, safe: safe, removable: removable, artifactBytes: artifactBytes, compact: true)
        }
        .padding(.horizontal, 16).padding(.vertical, 10)
        .background(.bar)
        .overlay(alignment: .top) { Divider() }
    }

    private func barLayout(sel: [Entry], safe: [Entry], removable: [Entry], artifactBytes: Int64, compact: Bool) -> some View {
        HStack(spacing: 10) {
            Button { selection = Set(safe.map(\.id)) } label: {
                Label(compact ? "Safe (\(safe.count))" : "Select all safe (\(safe.count))", systemImage: "checkmark.circle")
            }.disabled(safe.isEmpty).fixedSize()
            if !selection.isEmpty { Button("Clear") { selection = [] }.buttonStyle(.link).fixedSize() }
            Spacer(minLength: 8)
            if sel.isEmpty {
                if !compact { Text("Select items to clean up").foregroundStyle(.secondary).lineLimit(1) }
            } else {
                if !compact {
                    Text("\(sel.count) selected · \(store.total(sel).bytesString)").foregroundStyle(.secondary).monospacedDigit().lineLimit(1)
                }
                if artifactBytes > 0 {
                    Button(compact ? "Clean · \(artifactBytes.bytesString)" : "Clean build folders · \(artifactBytes.bytesString)") {
                        store.propose(.purgeArtifacts, for: sel)
                    }.fixedSize()
                }
                if !removable.isEmpty {
                    Button(role: .destructive) { store.propose(.removeWorkspaces, for: sel) } label: {
                        Text("Remove · \(store.total(removable).bytesString)")
                    }.buttonStyle(.brandProminent).tint(.red).fixedSize()
                }
            }
        }
    }
}

// MARK: - Inspector

struct DetailView: View {
    @Environment(Store.self) private var store
    let entry: Entry

    var body: some View {
        let e = entry
        let (pillText, pillColor) = e.statusPill
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                header(e, pillText, pillColor)
                if let n = e.neededness { needCard(n) }
                if let g = e.git, e.kind == .workspace { gitSection(e, g) }
                if !e.reasons.isEmpty { whySection(e) }
                storage(e)
                if e.kind == .workspace { agentActivity(e) }
                details(e)
                actions(e)
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .scrollBounceBehavior(.basedOnSize)
    }

    // MARK: Header

    private func header(_ e: Entry, _ text: String, _ color: Color) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(e.name).font(.bTitle3.bold()).textSelection(.enabled).lineLimit(2).truncationMode(.middle)
            HStack(spacing: 10) {
                Pill(text: text, color: color)
                ForEach(Source.allCases.filter(e.sources.contains), id: \.self) { s in
                    Label { Text(s.rawValue) } icon: { ToolIcon(id: s.logoID, fallback: s.symbol, size: 13) }
                        .font(.bCaption).foregroundStyle(.secondary).labelStyle(.titleAndIcon)
                }
            }
            if !store.runningAgents(in: e).isEmpty { Pill(text: "An agent is running here", color: Brand.accent) }
        }
    }

    // MARK: Still needed?

    private func needCard(_ n: Neededness) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: n.symbol).font(.bTitle3).foregroundStyle(n.color).frame(width: 24)
            VStack(alignment: .leading, spacing: 3) {
                Text(n.headline).fontWeight(.semibold).fixedSize(horizontal: false, vertical: true)
                Text(n.detail).font(.bCallout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
        }
        .padding(14)
        .background(n.color.opacity(0.10), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(n.color.opacity(0.35), lineWidth: 0.5))
    }

    // MARK: Git

    private func gitSection(_ e: Entry, _ g: GitInfo) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Git").font(.bHeadline)
                Spacer()
                if store.prRefreshing { ProgressView().controlSize(.mini) }
                else if PRService.gh != nil { Button { Task { await store.fetchPRs() } } label: { Image(systemName: "arrow.clockwise") }.buttonStyle(.borderless).help("Refresh pull requests") }
            }
            VStack(spacing: 0) {
                fact("Working tree", g.dirtyCount == 0 ? "Clean" : "\(g.dirtyCount) uncommitted", g.dirtyCount == 0 ? Brand.accent : Brand.reclaim)
                Divider()
                fact("Pushed", g.unpushed == 0 ? "All on a remote" : "\(g.unpushed) only here", g.unpushed == 0 ? Brand.accent : Brand.reclaim)
                Divider()
                fact("Versus \(g.defaultBranch)", versus(g, pr: e.pr), (g.merged || (e.pr?.state == "MERGED" && g.unpushedAfterMerge == 0)) ? Brand.accent : .secondary)
                if let s = g.lastSubject, !s.isEmpty {
                    Divider()
                    VStack(alignment: .leading, spacing: 3) {
                        Text("Last commit" + (g.lastCommit.map { " · \($0.formatted(.relative(presentation: .named)))" } ?? ""))
                            .font(.bCaption).foregroundStyle(.secondary)
                        Text(s).font(.bCallout).lineLimit(2).truncationMode(.tail).fixedSize(horizontal: false, vertical: true)
                    }.frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 12).padding(.vertical, 8)
                }
            }.panel(10)

            if let pr = e.pr {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 8) {
                        Pill(text: pr.state == "OPEN" ? (pr.isDraft == true ? "Draft" : "Open") : pr.state.capitalized,
                             color: pr.state == "OPEN" ? .gray : pr.state == "MERGED" ? Brand.merged : .gray)
                        Text("#\(pr.number)").fontWeight(.medium)
                        Spacer(minLength: 4)
                        Button { if let u = URL(string: pr.url), u.scheme == "https" { NSWorkspace.shared.open(u) } } label: { Label("GitHub", systemImage: "arrow.up.right.square") }
                            .controlSize(.small).fixedSize().help("Open pull request on GitHub")
                    }
                    Text(pr.title).font(.bCallout).frame(maxWidth: .infinity, alignment: .leading).fixedSize(horizontal: false, vertical: true)
                    if !pr.detailLine.isEmpty { Text(pr.detailLine).font(.bCaption).foregroundStyle(.secondary) }
                }.padding(12).panel(10)
            } else {
                Text(PRService.gh == nil ? "Install the GitHub CLI (gh) to see pull request status." : "No pull request found for this branch.")
                    .font(.bCaption).foregroundStyle(.secondary)
            }
        }
    }

    private func versus(_ g: GitInfo, pr: PRInfo?) -> String {
        if g.merged { return "Merged" }
        // After a squash merge git still counts the branch's own commits as "ahead"; the PR is the real answer.
        if let pr, pr.state == "MERGED", g.unpushedAfterMerge == 0 { return "Landed via #\(pr.number)" }
        switch (g.aheadOfBase, g.behindBase) {
        case (0, 0): return "Same as \(g.defaultBranch)"
        case (let a, 0): return "\(a) ahead"
        case (0, let b): return "\(b) behind"
        case (let a, let b): return "\(a) ahead, \(b) behind"
        }
    }

    private func fact(_ k: String, _ v: String, _ dot: Color) -> some View {
        HStack(spacing: 8) {
            Text(k).font(.bCallout).foregroundStyle(.secondary).lineLimit(1).frame(width: 92, alignment: .leading)
            Circle().fill(dot).frame(width: 6, height: 6)
            Text(v).font(.bCallout).lineLimit(1).truncationMode(.tail).frame(maxWidth: .infinity, alignment: .leading)
        }.padding(.horizontal, 12).padding(.vertical, 8)
    }

    // MARK: Why

    private func whySection(_ e: Entry) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Why it's flagged").font(.bHeadline)
            ForEach(e.reasons, id: \.self) { r in
                Label(r, systemImage: "circle.fill").labelStyle(BulletStyle()).font(.bCallout)
            }
        }
    }

    // MARK: Agent activity

    /// What agents did in this folder: sessions, tokens, spend, time, and how many steps failed.
    @ViewBuilder private func agentActivity(_ e: Entry) -> some View {
        let hits = store.sessions.filter { $0.cwd == e.path || $0.cwd.hasPrefix(e.path + "/") }
        if !hits.isEmpty {
            let traces = hits.compactMap { store.traceBySession[$0.sessionID] }
            let calls = traces.reduce(0) { $0 + $1.toolCalls }, errs = traces.reduce(0) { $0 + $1.toolErrors }
            let secs = traces.reduce(0.0) { $0 + $1.activeSeconds }
            VStack(alignment: .leading, spacing: 8) {
                Text("Agent activity").font(.bHeadline)
                LazyVGrid(columns: [GridItem(.flexible(), spacing: 8), GridItem(.flexible(), spacing: 8)], spacing: 8) {
                    ForEach([("Sessions", "\(hits.count)"), ("Tokens", MetricFmt.tokens(hits.reduce(0) { $0 + $1.tokens })),
                             ("Spend", MetricFmt.money(hits.reduce(0) { $0 + $1.cost })), ("Time working", MetricFmt.duration(secs)),
                             ("Tool calls", "\(calls)"), ("Failed steps", calls > 0 ? "\(Int((Double(errs) / Double(calls) * 100).rounded()))%" : "—")], id: \.0) { t in
                        VStack(alignment: .leading, spacing: 2) { Text(t.0).font(.bCaption).foregroundStyle(.secondary); Text(t.1).font(.brand(15, .semibold)).monospacedDigit() }
                            .padding(10).frame(maxWidth: .infinity, alignment: .leading).background(Brand.muted, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    }
                }
            }
        }
    }

    // MARK: Storage

    private func storage(_ e: Entry) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text("Storage").font(.bHeadline)
                Spacer()
                Text((e.size ?? 0) == 0 ? "Not measured" : (e.size ?? 0).bytesString).font(.system(size: 20, weight: .semibold)).monospacedDigit()
            }
            if e.artifactBytes > 0, let size = e.size, size > 0 {
                GeometryReader { geo in
                    HStack(spacing: 2) {
                        Rectangle().fill(.secondary.opacity(0.5))
                            .frame(width: geo.size.width * Double(max(0, size - e.artifactBytes)) / Double(size))
                        Rectangle().fill(Brand.reclaim)
                    }.clipShape(Rectangle())
                }.frame(height: 6)
                ForEach(e.artifacts.prefix(6)) { a in
                    HStack(spacing: 8) {
                        Image(systemName: "shippingbox").foregroundStyle(Brand.reclaimText).frame(width: 16)
                        Text(a.path.replacingOccurrences(of: e.path + "/", with: ""))
                            .lineLimit(1).truncationMode(.head)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        Text(a.bytes.bytesString).monospacedDigit().foregroundStyle(.secondary).fixedSize()
                    }.font(.bCallout)
                }
                if e.artifacts.count > 6 { Text("and \(e.artifacts.count - 6) more").font(.bCaption).foregroundStyle(.tertiary) }
            }
        }
    }

    // MARK: Details

    private func details(_ e: Entry) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Details").font(.bHeadline)
            kv("Repository", e.repoName)
            if let b = e.branch { kv("Branch", b) }
            if let d = e.lastActivity { kv("Last activity", d.formatted(date: .abbreviated, time: .shortened)) }
            if e.sources.contains(.conductor), let s = e.conductorState { kv("Conductor", s) }
            kv("Path", e.path)
        }
    }

    private func kv(_ k: String, _ v: String) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(k).font(.bCaption).foregroundStyle(.secondary)
            Text(v).font(.bCallout).textSelection(.enabled).lineLimit(3).truncationMode(.middle)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    // MARK: Actions

    private func actions(_ e: Entry) -> some View {
        VStack(spacing: 8) {
            HStack {
                Button("Reveal in Finder") { store.reveal(e) }
                if e.kind == .workspace { Button("Terminal") { store.openTerminal(e) } }
                Spacer(minLength: 0)
            }
            if !e.artifacts.isEmpty {
                Button { store.propose(.purgeArtifacts, for: [e]) } label: {
                    Label("Clean build folders · \(e.artifactBytes.bytesString)", systemImage: "wind").frame(maxWidth: .infinity)
                }.controlSize(.large)
            }
            if e.kind != .repo {
                Button(role: .destructive) { store.propose(.removeWorkspaces, for: [e]) } label: {
                    Label(e.exists ? "Remove · \((e.size ?? 0).bytesString)" : "Clean up record", systemImage: "trash").frame(maxWidth: .infinity)
                }.controlSize(.large).buttonStyle(.brandProminent).tint(.red)
            }
        }
    }
}

struct BulletStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            configuration.icon.font(.system(size: 5)).foregroundStyle(.secondary)
            configuration.title
        }
    }
}
