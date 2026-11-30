import SwiftUI

// Insights: a short list of things worth changing, each with the evidence behind it, and a list to look deeper.

/// Findings the user dismissed. A finding comes back when its wording changes, because the numbers in it did.
enum InsightDismissals {
    private static let file = "insights-dismissed.json"
    static func all() -> [String: String] { Persist.load([String: String].self, file) ?? [:] }
    static func dismiss(_ t: Tip) { var d = all(); d[t.id] = t.body; Persist.save(d, file) }
    static func isDismissed(_ t: Tip, in d: [String: String]) -> Bool { d[t.id] == t.body }
}

struct InsightsHome: View {
    @Environment(Store.self) private var store
    @Environment(NavState.self) private var nav
    @State private var dismissed = InsightDismissals.all()

    private static let maxFindings = 4

    var body: some View {
        let tips = Array(store.advice.tips.filter { !InsightDismissals.isDismissed($0, in: dismissed) }.prefix(Self.maxFindings))
        Page {
            VStack(spacing: 0) {
                HStack(spacing: 8) {
                    Text("Worth changing").font(.brand(13, .semibold))
                    Text(tips.isEmpty ? "" : "\(tips.count) from your last 30 days").font(.bCaption).foregroundStyle(.secondary)
                    Spacer()
                }.padding(.horizontal, 16).frame(height: 44)
                if tips.isEmpty { empty } else { ForEach(tips) { FindingCard(tip: $0) { InsightDismissals.dismiss($0); dismissed = InsightDismissals.all() } } }
            }.panel()
            AdaptiveRow(spacing: 16, minChild: 230) { ForEach(summaries, id: \.0) { summary($0) } }
            HStack(spacing: 16) {
                Button("Which agent for which task") { nav.tab[.insights] = .advisor }
                Button("What agents cost this Mac") { nav.tab[.insights] = .machine }
                Spacer()
            }.buttonStyle(.plain).font(.bCaption.weight(.medium)).foregroundStyle(Brand.primaryText)
        }
    }

    private var summaries: [(String, String, String, String, Tab)] {
        let agg = store.advice.agg
        let turn = TraceAgg.median(agg.turnSeconds)
        return [
            ("Cost", String(format: "$%.0f", store.spentWeek), "this week, by model and agent", "dollarsign.circle", .cost),
            ("Speed", turn > 0 ? (turn >= 90 ? String(format: "%.1f min", turn / 60) : String(format: "%.0f s", turn)) : "—", "median turn", "bolt", .speed),
            ("Reliability", agg.toolCalls > 0 ? "\(Int((agg.failRate * 100).rounded()))%" : "—", "of steps failed", "exclamationmark.triangle", .reliability),
            ("Context", agg.bigContext > 0 ? "\(agg.bigContext)" : "—", "long sessions", "square.3.layers.3d", .context),
        ]
    }

    private func summary(_ x: (String, String, String, String, Tab)) -> some View {
        Button { nav.tab[.insights] = x.4 } label: {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    Image(systemName: x.3).font(.system(size: 13, weight: .medium)).foregroundStyle(Brand.mutedForeground)
                    Text(x.0).font(.brand(13, .semibold)); Spacer()
                    Image(systemName: "chevron.right").font(.system(size: 10, weight: .semibold)).foregroundStyle(.tertiary)
                }
                Text(x.1).font(.system(size: 28, weight: .semibold)).tracking(-0.5).monospacedDigit().padding(.top, 6)
                Text(x.2).font(.bCaption).foregroundStyle(.secondary)
            }.padding(16).frame(maxWidth: .infinity, alignment: .leading).panel().contentShape(Rectangle())
        }.buttonStyle(.plain)
    }

    private var empty: some View {
        Card(padding: 28) {
            VStack(spacing: 10) {
                SleepingRobot()
                Text(store.traces.isEmpty ? "Reading your sessions…" : "Nothing to change right now").font(.bHeadline)
                Text("We look at your last 30 days again as your sessions change.").font(.bCaption).foregroundStyle(.secondary)
            }.frame(maxWidth: .infinity)
        }
    }

}

private struct FindingCard: View {
    let tip: Tip
    let dismiss: (Tip) -> Void
    @Environment(NavState.self) private var nav

    private var tone: Tone { switch tip.group { case .agent: .violet; case .harness: .amber; case .habit: .blue } }
    /// The icon says what the finding is about: a server nobody calls, a command that fails, a long context, a cache that expired.
    private var symbol: String {
        let t = tip.title.lowercased()
        if t.contains("never called") { return "powerplug" }
        if t.contains("fail") || t.contains("hook") { return "terminal" }
        if t.contains("pause") { return "hourglass" }
        switch tip.group { case .agent: return "arrow.left.arrow.right"; case .harness: return "powerplug"; case .habit: return "square.3.layers.3d" }
    }

    var body: some View {
        HStack(alignment: .center, spacing: 14) {
            Image(systemName: symbol).font(.system(size: 15, weight: .medium)).foregroundStyle(Brand.primaryText).frame(width: 24)
            VStack(alignment: .leading, spacing: 2) {
                Text(tip.title).font(.brand(13, .medium)).fixedSize(horizontal: false, vertical: true)
                Text(tip.body).font(.bCaption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }.frame(maxWidth: .infinity, alignment: .leading).help(tip.why)
            if !tip.value.isEmpty { Text(tip.value).font(.brand(13, .medium)).monospacedDigit().lineLimit(1).fixedSize() }
            Button(tip.action) { nav.open(tip.area, tip.tab) }.buttonStyle(.brandOutline).controlSize(.small).fixedSize()
            Button { dismiss(tip) } label: { Image(systemName: "xmark").font(.system(size: 10, weight: .semibold)) }.buttonStyle(.plain).foregroundStyle(.tertiary).help("Dismiss").accessibilityLabel("Dismiss")
        }
        .padding(.horizontal, 16).padding(.vertical, 12).overlay(alignment: .top) { Divider() }
    }
}
