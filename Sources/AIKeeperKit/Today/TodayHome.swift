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
            periodSection
            AdaptiveRow(spacing: 16, minChild: 420) {
                NeedsCard(items: items).frame(maxWidth: .infinity)
                TimelineCard().frame(width: 440)
            }
            AdaptiveRow(spacing: 16, minChild: 270) {
                RunningTile()
                SpendTile()
                ReclaimTile()
            }
        }
    }

    /// What happened over the chosen period: tokens, spend, sessions, time, space given back, and what agents hold on this Mac.
    private var periodSection: some View {
        let p = Period(rawValue: periodRaw) ?? .week
        let st = stats
        let disk = store.footprints.values.reduce(Int64(0), +)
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
            StatStrip(items: [
                .init(title: "Tokens used", value: MetricFmt.tokens(st.tokens), note: st.cacheRead > 0 ? "\(Int(Double(st.cacheRead) / Double(max(st.tokens, 1)) * 100))% from cache" : "all agents",
                      series: st.series.tokens, tint: Brand.periwinkle, label: when, format: { "\(MetricFmt.tokens(Int($0))) tokens" }, go: .area(.insights, .context)),
                .init(title: "Spend", value: MetricFmt.money(st.cost), note: st.sessions > 0 ? "\(MetricFmt.money(st.avgCost)) a session" : "estimated",
                      series: st.series.cost, tint: Brand.peach, label: when, format: { MetricFmt.money($0) }, go: .area(.insights, .cost)),
                .init(title: "Time working", value: MetricFmt.duration(st.activeSeconds), note: "\(st.toolCalls) tool calls",
                      series: st.series.active, tint: Brand.sky, label: when, format: { MetricFmt.duration($0) }, go: .area(.insights, .speed)),
                .init(title: "Space reclaimed", value: st.reclaimedBytes.bytesString, note: st.cleanups > 0 ? "\(st.cleanups) cleanup\(st.cleanups == 1 ? "" : "s"), \(st.lifetimeReclaimed.bytesString) in all" : "\(st.lifetimeReclaimed.bytesString) in all",
                      series: st.series.reclaimed, tint: Brand.mint, label: when, format: { Int64($0).bytesString }, go: .cleanHistory),
                .init(title: "Agent data on disk", value: disk > 0 ? disk.bytesString : "Measuring", note: "sessions, caches, logs",
                      series: MetricHistory.series({ $0.disk }, since: p.start, buckets: n, samples: samples), tint: Brand.lilac, label: when, format: { Int64($0).bytesString }, go: .agentData),
                .init(title: "Memory in use", value: ram.bytesString, note: "\(store.agents.count) running now",
                      series: MetricHistory.series({ $0.ram }, since: p.start, buckets: n, samples: samples), tint: Brand.pink, label: when, format: { Int64($0).bytesString }, go: .area(.sessions, .live)),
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

// MARK: The three tiles

/// A week of bars with the weekday under each, today in full colour.
private struct WeekBars: View {
    let values: [Double]
    var tint: Color
    var body: some View {
        let peak = max(values.max() ?? 0, 0.01)
        let days = (0..<values.count).map { Calendar.current.date(byAdding: .day, value: $0 - (values.count - 1), to: Date()) ?? Date() }
        HStack(alignment: .bottom, spacing: 6) {
            ForEach(values.indices, id: \.self) { i in
                VStack(spacing: 4) {
                    JellyFill(shape: RoundedRectangle(cornerRadius: 4, style: .continuous), tint: tint)
                        .frame(height: max(4, 30 * values[i] / peak)).opacity(i == values.count - 1 ? 1 : 0.55)
                    Text(days[i].formatted(.dateTime.weekday(.narrow))).font(.system(size: 9, weight: .medium)).foregroundStyle(.tertiary)
                }.frame(maxWidth: .infinity)
            }
        }
        .frame(height: 46, alignment: .bottom)
        .accessibilityHidden(true)
    }
}

private struct ReclaimTile: View {
    @Environment(Store.self) private var store
    var body: some View {
        let st = store.stats
        let parts: [(Int64, Color, String)] = [(st.rebuildBytes, Brand.mint, "Rebuildable"), (st.remoteBytes, Brand.lilac, "On a remote"), (st.onlyHereBytes, Brand.peach, "Only here")]
        let total = max(parts.reduce(Int64(0)) { $0 + $1.0 }, 1)
        TintCard(title: "Safe to reclaim", symbol: "trash", tint: Brand.mint, value: store.hasData ? st.safeBytes.bytesString : "—",
                 note: st.onlyHereBytes > 0 ? "\(st.onlyHereBytes.bytesString) more needs a look" : "Nothing else needs a look") {
            VStack(alignment: .leading, spacing: 7) {
                GeometryReader { g in
                    HStack(spacing: 3) {
                        ForEach(parts.indices, id: \.self) { i in
                            if parts[i].0 > 0 { JellyFill(shape: Capsule(), tint: parts[i].1).frame(width: max(8, (g.size.width - 6) * CGFloat(parts[i].0) / CGFloat(total))) }
                        }
                    }
                }.frame(height: 12)
                HStack(spacing: 12) {
                    ForEach(parts.indices, id: \.self) { i in
                        if parts[i].0 > 0 { HStack(spacing: 4) { Circle().fill(parts[i].1).frame(width: 6, height: 6); Text(parts[i].2).font(.system(size: 10.5)).foregroundStyle(.secondary).lineLimit(1) } }
                    }
                }
            }
        }
    }
}

private struct SpendTile: View {
    @Environment(Store.self) private var store
    @State private var week: [Double] = []
    var body: some View {
        let today = week.last ?? 0, yesterday = week.count >= 2 ? week[week.count - 2] : 0
        let total = "$" + Int(week.reduce(0, +).rounded()).formatted()
        let delta = yesterday > 0 ? Int(((today - yesterday) / yesterday * 100).rounded()) : nil
        TintCard(title: "Spent today", symbol: "dollarsign.circle", tint: Brand.peach, value: String(format: "$%.2f", store.spentToday), note: "\(total) in 7 days",
                 chip: delta.map { ((($0 >= 0) ? "+" : "−") + "\(abs($0))% vs yesterday", $0 > 25 ? Brand.reclaimText : Color.secondary) }) {
            WeekBars(values: week.isEmpty ? Array(repeating: 0, count: 7) : week, tint: Brand.peach)
        }
        .task(id: store.usage.count) {
            let rows = store.usage
            week = await Task.detached(priority: .utility) { Self.compute(rows) }.value
        }
    }

    private nonisolated static func compute(_ rows: [UsageRow]) -> [Double] {
        let cal = Calendar.current, start = cal.startOfDay(for: Date())
        let days = (0..<7).compactMap { cal.date(byAdding: .day, value: $0 - 6, to: start) }
        var out = [Double](repeating: 0, count: 7)
        let index = Dictionary(uniqueKeysWithValues: days.enumerated().map { ($1, $0) })
        for r in rows { if let i = index[cal.startOfDay(for: r.day)] { out[i] += r.cost } }
        return out
    }
}

private struct RunningTile: View {
    @Environment(Store.self) private var store
    var body: some View {
        let live = store.agents.filter { $0.kind != .mcp }
        let working = live.filter { $0.state == .working }.count, waiting = live.filter { $0.state == .needsInput }.count
        TintCard(title: "Agents", symbol: "cpu", tint: Brand.indigo,
                 value: live.isEmpty ? "None running" : working > 0 ? "\(working) working" : "\(live.count) idle",
                 note: waiting > 0 ? "\(waiting) waiting on you" : live.isEmpty ? "Start an agent and it shows up here" : "Nothing waiting",
                 chip: waiting > 0 ? ("Needs you", Brand.reclaimText) : nil) {
            // One bead per agent, coloured by what it is doing.
            HStack(spacing: 4) {
                ForEach(live.prefix(10)) { a in
                    let c = a.state == .needsInput ? Brand.peach : a.state == .working ? Brand.indigo : Brand.slate
                    JellyFill(shape: Capsule(), tint: c).frame(height: 12)
                }
                if live.isEmpty { Capsule().fill(Color.primary.opacity(0.07)).frame(height: 12) }
            }
            .frame(height: 12)
        }
    }
}

// MARK: Needs you and Worth changing

private struct NeedsCard: View {
    @Environment(Store.self) private var store
    @Environment(NavState.self) private var nav
    let items: [AttentionItem]

    private func symbol(_ id: String) -> String {
        if id.hasPrefix("agent") { return "waveform.path.ecg" }
        switch id { case "ws": return "trash"; case "skills": return "exclamationmark.shield"; case "budget": return "dollarsign.circle"; case "loops": return "arrow.triangle.2.circlepath"; default: return "circle" }
    }
    private func glyphTint(_ it: AttentionItem) -> Color {
        if it.id.hasPrefix("agent") { return Brand.indigo }
        switch it.id { case "ws": return Brand.mint; case "skills", "loops": return Brand.peach; case "budget": return Brand.peach; default: return Brand.slate }
    }

    var body: some View {
        let tips = store.advice.tips
        Card(padding: 0) {
            VStack(alignment: .leading, spacing: 0) {
                HStack { Text("Needs you").font(.bHeadline); Spacer(); if !items.isEmpty { Tag(text: "\(items.count) thing\(items.count == 1 ? "" : "s")", tone: .amber) } }.padding(.horizontal, 20).padding(.top, 16).padding(.bottom, 8)
                if items.isEmpty { Text("Nothing needs you right now.").font(.bCaption).foregroundStyle(.secondary).padding(.horizontal, 20).padding(.bottom, 14) }
                ForEach(Array(items.prefix(4).enumerated()), id: \.element.id) { i, it in
                    HStack(spacing: 14) {
                        GlyphTile(symbol: symbol(it.id), tint: glyphTint(it), size: 34)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(it.title).font(.bBody.weight(.semibold)).lineLimit(1).help(it.title)
                            Text(it.subtitle).font(.bCaption).foregroundStyle(.secondary).lineLimit(1).help(it.subtitle)
                        }
                        Spacer(minLength: 8)
                        if i == 0 { Button(it.action) { it.go(nav, store) }.buttonStyle(.brandProminent).controlSize(.small).fixedSize() } else { Button(it.action) { it.go(nav, store) }.controlSize(.small).fixedSize() }
                    }
                    .padding(.horizontal, 20).padding(.vertical, 11).overlay(alignment: .top) { Divider() }
                }
                if let tip = tips.first {
                    HStack { Text("Worth changing").font(.bHeadline); Spacer(); Tag(text: "\(tips.count) suggestion\(tips.count == 1 ? "" : "s")", tone: .violet) }
                        .padding(.horizontal, 20).padding(.top, 14).padding(.bottom, 8).overlay(alignment: .top) { Divider() }
                    HStack(spacing: 14) {
                        GlyphTile(symbol: "lightbulb", tint: Brand.lilac, size: 34)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(tip.title).font(.bBody.weight(.semibold)).lineLimit(1).help(tip.title + "\n" + tip.body)
                            Text(tip.caption.isEmpty ? tip.body : "\(tip.value) \(tip.caption)").font(.bCaption).foregroundStyle(.secondary).lineLimit(1)
                        }
                        Spacer(minLength: 8)
                        Button("See all") { nav.open(.insights, .advisor) }.controlSize(.small).fixedSize()
                    }.padding(.horizontal, 20).padding(.bottom, 12)
                }
                Spacer(minLength: 0)
            }.padding(.bottom, 6)
        }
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
