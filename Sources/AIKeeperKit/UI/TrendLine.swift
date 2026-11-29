import SwiftUI

/// A small smooth line with a soft fill. Hover to read any point. Draws a dotted baseline until there is something to show.
struct TrendLine: View {
    var values: [Double]
    var tint: Color = Brand.accent
    var label: ((Int) -> String)? = nil          // "Tue 24 Nov" or "14:00"
    var format: ((Double) -> String)? = nil
    @State private var hover: Int?

    var body: some View {
        GeometryReader { g in
            let n = values.count, hi = max(values.max() ?? 0, 0.000001)
            if n < 2 || hi <= 0.000001 {
                Path { p in p.move(to: CGPoint(x: 0, y: g.size.height - 3)); p.addLine(to: CGPoint(x: g.size.width, y: g.size.height - 3)) }
                    .stroke(Brand.border, style: StrokeStyle(lineWidth: 1.5, dash: [2, 3]))
            } else {
                let pts = values.enumerated().map { i, v in CGPoint(x: g.size.width * CGFloat(i) / CGFloat(n - 1), y: 3 + (g.size.height - 8) * (1 - CGFloat(v / hi))) }
                let line = Self.smooth(pts)
                ZStack {
                    TrendLine.area(pts, height: g.size.height).fill(LinearGradient(colors: [tint.opacity(0.22), tint.opacity(0)], startPoint: .top, endPoint: .bottom))
                    line.stroke(tint, style: StrokeStyle(lineWidth: 1.6, lineCap: .round, lineJoin: .round))
                    let i = hover ?? n - 1
                    Circle().fill(tint).frame(width: 6, height: 6).overlay(Circle().strokeBorder(Brand.card, lineWidth: 1.5)).position(pts[i])
                    if let h = hover {
                        let text = [label?(h), format?(values[h])].compactMap { $0 }.joined(separator: "  ")
                        Text(text).font(.brand(11, .medium)).monospacedDigit().padding(.horizontal, 7).frame(height: 20).fixedSize()
                            .background(Brand.popover, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                            .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(Brand.border))
                            .shadow(color: .black.opacity(0.10), radius: 4, y: 2)
                            .position(x: min(max(pts[h].x, 60), g.size.width - 60), y: -4)
                    }
                }
                .contentShape(Rectangle())
                .onContinuousHover { phase in
                    switch phase {
                    case .active(let loc): hover = min(max(Int((loc.x / max(g.size.width, 1) * CGFloat(n - 1)).rounded()), 0), n - 1)
                    case .ended: hover = nil
                    }
                }
            }
        }
        .frame(height: 36).accessibilityHidden(true)
    }

    /// A line through the points that bends instead of kinking (Catmull-Rom turned into Béziers).
    static func smooth(_ p: [CGPoint]) -> Path {
        var path = Path(); guard let f = p.first else { return path }
        path.move(to: f)
        for i in 0..<(p.count - 1) {
            let p0 = i > 0 ? p[i - 1] : p[i], p1 = p[i], p2 = p[i + 1], p3 = i + 2 < p.count ? p[i + 2] : p[i + 1]
            let c1 = CGPoint(x: p1.x + (p2.x - p0.x) / 6, y: p1.y + (p2.y - p0.y) / 6), c2 = CGPoint(x: p2.x - (p3.x - p1.x) / 6, y: p2.y - (p3.y - p1.y) / 6)
            path.addCurve(to: p2, control1: c1, control2: c2)
        }
        return path
    }
    static func area(_ p: [CGPoint], height: CGFloat) -> Path {
        var path = smooth(p); guard let l = p.last, let f = p.first else { return path }
        path.addLine(to: CGPoint(x: l.x, y: height)); path.addLine(to: CGPoint(x: f.x, y: height)); path.closeSubpath(); return path
    }
}

/// Readings of things that have no history in the logs (agent data on disk, memory in use), sampled while the app runs.
enum MetricHistory {
    struct Sample: Codable { var t: Date; var disk: Int64; var ram: Int64 }
    private static let file = "metric-history.json"
    static func all() -> [Sample] { Persist.load([Sample].self, file) ?? [] }
    static func record(disk: Int64, ram: Int64) {
        guard !Demo.enabled, disk > 0 || ram > 0 else { return }
        var l = all()
        if let last = l.last, Date().timeIntervalSince(last.t) < 600 { return }
        l.append(Sample(t: Date(), disk: disk, ram: ram))
        Persist.save(Array(l.suffix(4000)), file)
    }
    /// The samples in `buckets` equal slices since `since`, each the average of what fell in it, gaps filled with the previous value.
    static func series(_ pick: (Sample) -> Int64, since: Date, buckets: Int, samples: [Sample] = all()) -> [Double] {
        let size = Date().timeIntervalSince(since) / Double(max(buckets, 1))
        var sums = [Double](repeating: 0, count: buckets), counts = [Int](repeating: 0, count: buckets)
        for s in samples where s.t >= since { let i = min(Int(s.t.timeIntervalSince(since) / size), buckets - 1); sums[i] += Double(pick(s)); counts[i] += 1 }
        var out: [Double] = [], prev: Double?
        for i in 0..<buckets { if counts[i] > 0 { prev = sums[i] / Double(counts[i]) }; out.append(prev ?? 0) }
        return out
    }
}
