import SwiftUI

// Today: one page. A sentence says what matters, three charts back it up, and what needs you sits next to what happened today.

struct TodayHome: View {
    @Environment(Store.self) private var store
    @Environment(NavState.self) private var nav
    @Environment(Basket.self) private var basket
    @AppStorage(Period.key) private var periodRaw = Period.week.rawValue
    @State private var stats = PeriodStats()

    var body: some View {
        let items = TodayData.attention(store)
        Page {
            headline(items)
            TriageCard(items: items)
            periodSection
            AdaptiveRow(spacing: 16, minChild: 380) {
                TimelineCard().frame(maxWidth: .infinity)
                ScheduledCard().frame(maxWidth: .infinity)
            }
        }
    }

    /// What happened over the chosen period: tokens, spend, sessions, time, space given back, and what agents hold on this Mac.
    private var periodSection: some View {
        let p = Period(rawValue: periodRaw) ?? .week
        let st = stats
        let ram = store.agents.reduce(Int64(0)) { $0 + $1.rssBytes }
        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Last \(p.label)").font(.brand(13, .semibold))
                Text("\(st.sessions) sessions, \(MetricFmt.tokens(st.input + st.cacheRead + st.cacheWrite)) tokens in, \(MetricFmt.tokens(st.output)) out").font(.bCaption).foregroundStyle(.secondary)
                Spacer()
                PeriodPicker()
            }
            let n = max(st.series.tokens.count, 2)
            let when: (Int) -> String = { p.pointLabel($0, count: n) }
            let samples = MetricHistory.all()
            let ink = Color.primary.opacity(0.55)   // sparklines are neutral ink; colour is kept for status
            StatStrip(items: [
                .init(title: "Tokens used", value: MetricFmt.tokens(st.tokens), note: st.cacheRead > 0 ? "\(Int(Double(st.cacheRead) / Double(max(st.tokens, 1)) * 100))% from cache" : "all agents",
                      series: st.series.tokens, tint: ink, label: when, format: { "\(MetricFmt.tokens(Int($0))) tokens" }, go: .area(.insights, .context)),
                .init(title: "Spend", value: MetricFmt.money(st.cost), note: st.sessions > 0 ? "\(MetricFmt.money(st.avgCost)) a session" : "estimated",
                      series: st.series.cost, tint: ink, label: when, format: { MetricFmt.money($0) }, go: .area(.insights, .cost)),
                .init(title: "Time working", value: MetricFmt.duration(st.activeSeconds), note: "\(st.toolCalls) tool calls",
                      series: st.series.active, tint: ink, label: when, format: { MetricFmt.duration($0) }, go: .area(.insights, .speed)),
                .init(title: "Memory in use", value: ram.bytesString, note: "\(store.agents.count) running now",
                      series: MetricHistory.series({ $0.ram }, since: p.start, buckets: n, samples: samples), tint: ink, label: when, format: { Int64($0).bytesString }, go: .area(.sessions, .live)),
            ])
        }
        .task {
            // Disk and memory have no history in the logs, so the app keeps its own readings, one every ten minutes while it runs.
            while !Task.isCancelled {
                MetricHistory.record(disk: store.footprints.values.reduce(Int64(0), +), ram: store.agents.reduce(Int64(0)) { $0 + $1.rssBytes })
                try? await Task.sleep(for: .seconds(60))
            }
        }
        .task(id: "\(periodRaw)|\(store.usage.count)|\(store.sessions.count)|\(store.traceBySession.count)") {
            let usage = store.usage, sessions = store.sessions, traces = store.traceBySession, since = p.start
            stats = await Task.detached(priority: .userInitiated) { PeriodStats.compute(usage: usage, sessions: sessions, traces: traces, clean: CleanLog.all(), since: since) }.value
        }
    }

    // MARK: Headline

    private func headline(_ items: [AttentionItem]) -> some View {
        let n = items.count
        let words = ["Nothing", "One thing", "Two things", "Three things", "Four things", "Five things"]
        let lead = n == 0 ? "All clear" : (n < words.count ? words[n] : "\(n) things") + (n == 1 ? " needs you" : " need you")
        return Text(lead).font(.system(size: 30, weight: .semibold)).tracking(-0.5).padding(.bottom, 2)
    }
}

// MARK: Needs you and Worth changing

private struct TriageCard: View {
    @Environment(Store.self) private var store
    @Environment(NavState.self) private var nav
    let items: [AttentionItem]
    @State private var picked = 0
    @FocusState private var focused: Bool

    private func symbol(_ id: String) -> String {
        if id.hasPrefix("agent") { return "waveform.path.ecg" }
        switch id { case "ws": return "trash"; case "skills": return "exclamationmark.shield"; case "budget": return "dollarsign.circle"; case "loops": return "arrow.triangle.2.circlepath"; default: return "circle" }
    }
    /// One plain sentence on why the item matters, so the pane says more than the row did.
    private func why(_ id: String) -> String {
        if id.hasPrefix("agent") { return "The agent is paused until you approve what it asked for. Nothing else it does counts until then." }
        switch id {
        case "ws": return "These workspaces are merged or idle. Their work is on a remote, so removing them gives the space back without losing anything."
        case "skills": return "These skills run scripts that read files or reach the network. Look at what they do before an agent uses them."
        case "budget": return "Spend is close to the daily limit you set. Raise it, or let the agents finish what they are on."
        case "loops": return "An agent repeated the same step several times. That usually means it is stuck, and it is spending tokens while it is."
        default: return ""
        }
    }

    var body: some View {
        let tips = store.advice.tips
        let sel = items.isEmpty ? 0 : min(picked, items.count - 1)
        Card(padding: 0) {
          VStack(spacing: 0) {
            if items.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Nothing needs you right now").font(.bHeadline)
                    Text("Agents are running without waiting on you, and no workspace is ready to remove.").font(.bCaption).foregroundStyle(.secondary)
                }.padding(20)
            } else {
                HStack(alignment: .top, spacing: 0) {
                    VStack(alignment: .leading, spacing: 0) {
                        HStack { Text("Needs you").font(.bHeadline); Spacer(); Text("1–\(min(items.count, 9)) · J K").font(.bCaption2).foregroundStyle(.tertiary) }
                            .padding(.horizontal, 16).padding(.top, 14).padding(.bottom, 8)
                        ForEach(Array(items.prefix(9).enumerated()), id: \.element.id) { i, it in
                            Button { picked = i } label: {
                                HStack(spacing: 10) {
                                    Text("\(i + 1)").font(.brand(11, .medium)).monospacedDigit().foregroundStyle(i == sel ? Brand.primaryText : Color.secondary)
                                        .frame(width: 20, height: 20).background(i == sel ? Brand.primaryTint : Brand.muted, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(it.title).font(.bBody.weight(.medium)).lineLimit(1)
                                        Text(it.subtitle).font(.bCaption).foregroundStyle(.secondary).lineLimit(1)
                                    }
                                    Spacer(minLength: 0)
                                }
                                .padding(.horizontal, 16).padding(.vertical, 9).contentShape(Rectangle())
                                .background(i == sel ? Brand.primaryTint.opacity(0.6) : Color.clear)
                            }.buttonStyle(.plain)
                        }
                        Spacer(minLength: 0)
                    }.frame(width: 340)
                    Divider()
                    let it = items[sel]
                    VStack(alignment: .leading, spacing: 10) {
                        HStack(spacing: 10) {
                            GlyphTile(symbol: symbol(it.id), tint: it.tone.jelly, size: 34)
                            Tag(text: it.tone == .red ? "Over budget" : it.tone == .amber ? "Needs a look" : "Ready", tone: it.tone == .blue ? .green : it.tone)
                        }
                        Text(it.title).font(.system(size: 17, weight: .semibold)).fixedSize(horizontal: false, vertical: true)
                        Text(it.subtitle).font(.bBody).foregroundStyle(.secondary)
                        Text(why(it.id)).font(.bBody).foregroundStyle(.primary).fixedSize(horizontal: false, vertical: true).padding(.top, 2)
                        Spacer(minLength: 8)
                        HStack { Button(it.action) { it.go(nav, store) }.buttonStyle(.brandProminent).controlSize(.regular) }
                    }.padding(20).frame(maxWidth: .infinity, alignment: .topLeading)
                }
                .frame(minHeight: 210)
            }
            if let tip = tips.first {
                Divider()
                HStack(spacing: 12) {
                    GlyphTile(symbol: "lightbulb", tint: Brand.lilac, size: 28)
                    Text("Worth changing").font(.bCaption).foregroundStyle(.secondary)
                    Text(tip.title).font(.bBody.weight(.medium)).lineLimit(1)
                    Spacer(minLength: 8)
                    Button("See \(tips.count) suggestion\(tips.count == 1 ? "" : "s")") { nav.open(.insights, .advisor) }.controlSize(.small).fixedSize()
                }.padding(.horizontal, 16).padding(.vertical, 10)
            }
          }
        }
        .focusable().focused($focused).focusEffectDisabled()
        .onKeyPress(characters: CharacterSet(charactersIn: "123456789jk")) { press in
            guard !items.isEmpty, let c = press.characters.first else { return .ignored }
            if let n = c.wholeNumberValue, n >= 1, n <= min(items.count, 9) { picked = n - 1 }
            else if c == "j" { picked = min(picked + 1, items.count - 1) }
            else if c == "k" { picked = max(picked - 1, 0) }
            return .handled
        }
        .onAppear { focused = true }
    }
}

// MARK: Scheduled soon

/// The automations that will run on their own, soonest first. Off rules are listed last so they can be turned on.
private struct ScheduledCard: View {
    @Environment(Store.self) private var store
    @Environment(NavState.self) private var nav

    private func name(_ k: CleanRule.Kind) -> String {
        switch k { case .buildFolders: "Clear old build folders"; case .mergedWorkspaces: "Clean merged workspaces"; case .dockerCache: "Prune Docker build cache"; case .transcripts: "Archive old transcripts" }
    }
    private func next(_ r: CleanRule) -> Date { (r.lastRun ?? Date()).addingTimeInterval(r.interval) }

    var body: some View {
        let on = store.rules.rules.filter(\.enabled).sorted { next($0) < next($1) }
        let off = store.rules.rules.filter { !$0.enabled }
        Card(padding: 0) {
            VStack(alignment: .leading, spacing: 0) {
                CardTitle(title: "Scheduled soon", note: on.isEmpty ? nil : "\(on.count) on").padding(.horizontal, 20).padding(.top, 16).padding(.bottom, 6)
                if on.isEmpty { Text("Nothing is scheduled. Turn a rule on and it runs by itself.").font(.bCaption).foregroundStyle(.secondary).padding(.horizontal, 20).padding(.bottom, 8) }
                ForEach(on) { r in row(r, when: next(r).formatted(.relative(presentation: .named)), isOn: true) }
                ForEach(off) { r in row(r, when: "Off", isOn: false) }
                Spacer(minLength: 0)
                Button("Open automations") { nav.open(.cleanup, .automate) }.buttonStyle(.link).padding(.horizontal, 20).padding(.vertical, 12)
            }
        }
    }

    private func row(_ r: CleanRule, when: String, isOn: Bool) -> some View {
        HStack(spacing: 12) {
            Image(systemName: r.symbol).font(.system(size: 13)).foregroundStyle(isOn ? Color.primary : Color.secondary)
                .frame(width: 30, height: 30).background(Brand.muted, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            VStack(alignment: .leading, spacing: 1) {
                Text(name(r.kind)).font(.bBody.weight(.medium)).lineLimit(1)
                Text(r.detail).font(.bCaption2).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 6)
            Text(when).font(.bCaption).monospacedDigit().foregroundStyle(isOn ? Color.primary : Color.secondary)
        }
        .padding(.horizontal, 20).padding(.vertical, 8).opacity(isOn ? 1 : 0.7)
    }
}

// MARK: Today so far

private struct TimelineCard: View {
    @Environment(Store.self) private var store
    @Environment(NavState.self) private var nav
    @State private var today: [SessionInfo] = []

    var body: some View {
        let shown = today.newest(6)
        let top = max(shown.map(\.cost).max() ?? 0, 0.01)
        let live = Set(store.agents.compactMap(\.cwd))
        Card(padding: 0) {
            VStack(alignment: .leading, spacing: 0) {
                CardTitle(title: "Today so far", note: today.isEmpty ? nil : "\(today.count) session\(today.count == 1 ? "" : "s") · \(String(format: "$%.2f", store.spentToday))")
                    .padding(.horizontal, 20).padding(.top, 16).padding(.bottom, 6)
                if shown.isEmpty { Text("No sessions yet today.").font(.bCaption).foregroundStyle(.secondary).padding(.horizontal, 20).padding(.vertical, 8) }
                ForEach(shown) { s in
                    let color = AgentColor.of(s.agent.rawValue)
                    let isLive = live.contains(s.cwd)
                    HStack(spacing: 12) {
                        Circle().fill(color).frame(width: 9, height: 9).overlay { if isLive { Circle().strokeBorder(color.opacity(0.35), lineWidth: 3).frame(width: 15, height: 15) } }.frame(width: 15)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(s.title.isEmpty ? s.project : s.title).font(.bBody.weight(.semibold)).lineLimit(1).help(s.title.isEmpty ? s.project : s.title)
                            Text((isLive ? "Working" : s.last.formatted(date: .omitted, time: .shortened)) + " · \(s.project)").font(.bCaption2).foregroundStyle(.secondary).lineLimit(1)
                        }
                        Spacer(minLength: 6)
                        VStack(alignment: .trailing, spacing: 4) {
                            Text(String(format: "$%.2f", s.cost)).font(.bCaption).monospacedDigit()
                            GeometryReader { g in
                                ZStack(alignment: .leading) { Capsule().fill(Brand.muted); Capsule().fill(color).frame(width: max(3, g.size.width * s.cost / top)) }
                            }.frame(width: 58, height: 4)
                        }
                    }
                    .padding(.horizontal, 20).padding(.vertical, 8)
                }
                Spacer(minLength: 0)
                Button("Open all sessions") { nav.open(.sessions, .history) }.buttonStyle(.link).padding(.horizontal, 20).padding(.vertical, 12)
            }
        }
        // Sessions can number in the tens of thousands: filter them off the main thread, and only when they change.
        .task(id: store.sessions.count) {
            let all = store.sessions, start = Calendar.current.startOfDay(for: Date())
            today = await Task.detached(priority: .utility) { all.filter { $0.last >= start } }.value
        }
    }
}
