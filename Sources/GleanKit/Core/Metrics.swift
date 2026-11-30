import SwiftUI

// One place that turns the usage rows, session list, trace summaries and cleanup log into the numbers a page shows for a chosen period.

enum Period: Int, CaseIterable, Identifiable, Hashable {
    case day = 1, week = 7, month = 30, quarter = 90
    var id: Int { rawValue }
    var label: String { switch self { case .day: "24 hours"; case .week: "7 days"; case .month: "30 days"; case .quarter: "90 days" } }
    var short: String { switch self { case .day: "24 h"; case .week: "7 d"; case .month: "30 d"; case .quarter: "90 d" } }
    var start: Date { Date().addingTimeInterval(-Double(rawValue) * 86_400) }
    static let key = "metricsPeriod"
}

/// A segmented period picker that remembers the choice, 7 days by default.
struct PeriodPicker: View {
    @AppStorage(Period.key) private var raw = Period.week.rawValue
    var body: some View {
        Seg(Period.allCases.map { ($0.label, $0) }, selection: Binding(get: { Period(rawValue: raw) ?? .week }, set: { raw = $0.rawValue }))
    }
}
extension Period { static var stored: Period { Period(rawValue: UserDefaults.standard.integer(forKey: key)) ?? .week } }

struct PeriodStats {
    var tokens = 0, input = 0, output = 0, cacheRead = 0, cacheWrite = 0
    var cost = 0.0
    var sessions = 0
    var activeSeconds = 0.0
    var toolCalls = 0, toolErrors = 0, edits = 0, loops = 0
    var reclaimedBytes: Int64 = 0, cleanups = 0, itemsRemoved = 0
    var lifetimeReclaimed: Int64 = 0, biggestCleanup: Int64 = 0
    var series = Series()
    /// One value per slice of the period: an hour for 24 hours, a day otherwise.
    struct Series { var tokens: [Double] = [], cost: [Double] = [], sessions: [Double] = [], active: [Double] = [], toolCalls: [Double] = [], errors: [Double] = [], reclaimed: [Double] = [] }
    var failRate: Double { toolCalls > 0 ? Double(toolErrors) / Double(toolCalls) : 0 }
    var avgCost: Double { sessions > 0 ? cost / Double(sessions) : 0 }

    /// Everything in one pass, away from the main thread.
    nonisolated static func compute(usage: [UsageRow], sessions: [SessionInfo], traces: [String: TraceSummary], clean: [CleanRecord], since: Date, agent: AgentTool? = nil) -> PeriodStats {
        var s = PeriodStats()
        let span = Date().timeIntervalSince(since), hourly = span <= 90_000
        let n = hourly ? 24 : max(Int((span / 86_400).rounded()), 2), size = span / Double(n)
        func slot(_ d: Date) -> Int { min(max(Int(d.timeIntervalSince(since) / size), 0), n - 1) }
        var tok = [Double](repeating: 0, count: n), cst = tok, ses = tok, act = tok, calls = tok, errs = tok, rec = tok
        for r in usage where r.day >= since && (agent == nil || r.agent == agent) {
            s.tokens += r.tokens; s.input += r.input; s.output += r.output; s.cacheRead += r.cacheRead; s.cacheWrite += r.cacheWrite; s.cost += r.cost
            let i = slot(r.day); tok[i] += Double(r.tokens); cst[i] += r.cost
        }
        for x in sessions where x.last >= since && (agent == nil || x.agent == agent) {
            s.sessions += 1
            let i = slot(x.last); ses[i] += 1
            if let t = traces[x.sessionID] { s.activeSeconds += t.activeSeconds; s.toolCalls += t.toolCalls; s.toolErrors += t.toolErrors; s.edits += t.edits; s.loops += t.loops.count
                act[i] += t.activeSeconds; calls[i] += Double(t.toolCalls); errs[i] += Double(t.toolErrors) }
        }
        if agent == nil {
            for c in clean { s.lifetimeReclaimed += c.bytes; s.biggestCleanup = max(s.biggestCleanup, c.bytes)
                if c.date >= since { s.reclaimedBytes += c.bytes; s.cleanups += 1; s.itemsRemoved += c.items; rec[slot(c.date)] += Double(c.bytes) } }
        }
        s.series = Series(tokens: tok, cost: cst, sessions: ses, active: act, toolCalls: calls, errors: errs, reclaimed: rec)
        return s
    }
}

extension Period {
    /// The label for a point on a line: an hour of the day, or a date.
    func pointLabel(_ i: Int, count: Int) -> String {
        if self == .day { return Calendar.current.date(byAdding: .hour, value: i - count + 1, to: Date()).map { $0.formatted(.dateTime.hour()) } ?? "" }
        return Calendar.current.date(byAdding: .day, value: i - count + 1, to: Date()).map { $0.formatted(.dateTime.weekday(.abbreviated).month().day()) } ?? ""
    }
}

enum MetricFmt {
    static func tokens(_ n: Int) -> String { n >= 1_000_000_000 ? String(format: "%.1fB", Double(n) / 1e9) : n >= 1_000_000 ? String(format: "%.1fM", Double(n) / 1e6) : n >= 1000 ? "\(n / 1000)K" : "\(n)" }
    static func duration(_ s: Double) -> String { s >= 3600 ? String(format: "%.1f h", s / 3600) : s >= 60 ? String(format: "%.0f min", s / 60) : String(format: "%.0f s", s) }
    static func money(_ v: Double) -> String { v >= 1000 ? String(format: "$%.1fK", v / 1000) : String(format: "$%.2f", v) }
}
