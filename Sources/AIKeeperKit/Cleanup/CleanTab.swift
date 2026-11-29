import SwiftUI

/// Smart scan: one place for everything that can go, with the storage map, agent data and every workspace a tap away.
struct CleanTab: View {
    @Environment(NavState.self) private var nav
    @Environment(Store.self) private var store
    @AppStorage(Period.key) private var periodRaw = Period.week.rawValue
    @State private var stats = PeriodStats()

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Seg([("Review", CleanMode.review), ("Storage map", .storage), ("Agent data", .agentData), ("All workspaces", .allWorkspaces)], selection: Bindable(nav).cleanMode)
                Spacer()
                if nav.cleanMode == .review { PeriodPicker() }
            }.padding(.horizontal, 28).padding(.top, 8).padding(.bottom, 2)
            if nav.cleanMode == .review { metrics.padding(.horizontal, 28).padding(.top, 8) }
            switch nav.cleanMode {
            case .review: CleanupReview()
            case .storage: StorageOverview()
            case .agentData: AgentDataTab()
            case .allWorkspaces: WorkspacesTab()
            }
        }
    }

    /// What cleaning gave back over the period, and what is still waiting.
    private var metrics: some View {
        let p = Period(rawValue: periodRaw) ?? .week, st = stats
        let agentData = store.footprints.values.reduce(Int64(0), +)
        let n = max(st.series.reclaimed.count, 2)
        let when: (Int) -> String = { p.pointLabel($0, count: n) }
        let samples = MetricHistory.all()
        return StatStrip(items: [
            .init(title: "Reclaimed", value: st.reclaimedBytes.bytesString, note: "in the last \(p.label)",
                  series: st.series.reclaimed, tint: Brand.mint, label: when, format: { Int64($0).bytesString }, go: .cleanHistory),
            .init(title: "Cleanups run", value: "\(st.cleanups)", note: st.itemsRemoved > 0 ? "\(st.itemsRemoved) items removed" : "none yet", go: .cleanHistory),
            .init(title: "Biggest cleanup", value: st.biggestCleanup.bytesString, note: "\(st.lifetimeReclaimed.bytesString) reclaimed in all", go: .cleanHistory),
            .init(title: "Waiting to clear", value: store.hasData ? store.reclaimable.bytesString : "—", note: "safe and needs a look", go: .review),
            .init(title: "Agent data", value: agentData > 0 ? agentData.bytesString : "Measuring", note: "held by agents",
                  series: MetricHistory.series({ $0.disk }, since: p.start, buckets: n, samples: samples), tint: Brand.lilac, label: when, format: { Int64($0).bytesString }, go: .agentData),
            .init(title: "Free on this Mac", value: store.disk.available.bytesString, note: store.disk.total > 0 ? "\(Int(Double(store.disk.available) / Double(store.disk.total) * 100))% of the disk" : nil, go: .area(.cleanup, .overview)),
        ])
        .task(id: "\(periodRaw)|\(store.entries.count)") {
            let since = p.start
            stats = await Task.detached(priority: .userInitiated) { PeriodStats.compute(usage: [], sessions: [], traces: [:], clean: CleanLog.all(), since: since) }.value
        }
    }
}
