import SwiftUI

/// Sessions per day for the last 60 days, stacked by agent. Hover a day to read it, click it to show only that day's sessions.
struct ActivityChart: View {
    /// `data[day][agent]`, oldest day first, one column per `AgentTool.allCases` in that order.
    let data: [[Double]]
    @Binding var selectedDay: Int?
    @State private var hover: Int?
    @Environment(\.accessibilityReduceMotion) private var reduce

    /// The same order the history model stacks its columns in, so a column index names the right agent.
    private static let names = AgentTool.allCases.map(\.rawValue)
    private static let colors = AgentTool.allCases.map { AgentColor.of($0.rawValue) }
    private static let height: CGFloat = 64

    /// The colour and name for a stacked column, tolerant of a model that sends more columns than agents.
    private static func color(_ i: Int) -> Color { i < colors.count ? colors[i] : AgentColor.pi }
    private static func name(_ i: Int) -> String { i < names.count ? names[i] : "" }

    private func date(_ i: Int) -> Date { Calendar.current.date(byAdding: .day, value: i - (data.count - 1), to: Calendar.current.startOfDay(for: Date())) ?? Date() }

    var body: some View {
        let n = max(data.count, 1)
        let totals = data.map { $0.reduce(0, +) }
        let peak = max(totals.max() ?? 1, 1)
        VStack(spacing: 6) {
            GeometryReader { g in
                let slot = g.size.width / CGFloat(n)
                ZStack(alignment: .bottomLeading) {
                    // The baseline and the busiest day's line, so the bars have a scale.
                    VStack(spacing: 0) {
                        Rectangle().fill(Brand.border).frame(height: 1)
                        Spacer(minLength: 0)
                        Rectangle().fill(Brand.border).frame(height: 1)
                    }.overlay(alignment: .topTrailing) { Text("\(Int(peak))").font(.system(size: 9)).foregroundStyle(.tertiary).offset(y: -11) }
                    HStack(alignment: .bottom, spacing: 0) {
                        ForEach(0..<n, id: \.self) { i in bar(i, total: totals[i], peak: peak, slot: slot) }
                    }
                    if let h = hover, h < data.count { tooltip(h, slot: slot, width: g.size.width) }
                }
                .contentShape(Rectangle())
                .onContinuousHover { phase in
                    switch phase {
                    case .active(let p): hover = min(max(Int(p.x / slot), 0), n - 1)
                    case .ended: hover = nil
                    }
                }
                .onTapGesture { if let h = hover { withAnimation(Motion.spring) { selectedDay = selectedDay == h ? nil : h } } }
            }
            .frame(height: Self.height + 14)
            HStack {
                Text(date(0).formatted(.dateTime.month(.abbreviated).day())).font(.system(size: 10)).foregroundStyle(.tertiary)
                Spacer()
                Text(date(data.count / 2).formatted(.dateTime.month(.abbreviated).day())).font(.system(size: 10)).foregroundStyle(.tertiary)
                Spacer()
                Text("Today").font(.system(size: 10)).foregroundStyle(.tertiary)
            }
        }
        .accessibilityElement(children: .ignore).accessibilityLabel("Sessions per day for the last 60 days")
    }

    @ViewBuilder private func bar(_ i: Int, total: Double, peak: Double, slot: CGFloat) -> some View {
        let focus = hover ?? selectedDay
        let dim = focus != nil && focus != i
        VStack(spacing: 1) {
            Spacer(minLength: 0)
            if total == 0 {
                Capsule().fill(Color.primary.opacity(0.12)).frame(width: max(slot * 0.5, 2), height: 3)
            } else {
                ForEach((0..<data[i].count).reversed(), id: \.self) { s in
                    if data[i][s] > 0 {
                        JellyFill(shape: RoundedRectangle(cornerRadius: 3, style: .continuous), tint: Self.color(s))
                            .frame(width: max(slot * 0.62, 2), height: max(4, Self.height * CGFloat(data[i][s] / peak)))
                    }
                }
            }
        }
        .frame(width: slot, height: Self.height, alignment: .bottom)
        .opacity(dim ? 0.35 : 1)
        .background { if selectedDay == i { RoundedRectangle(cornerRadius: 5, style: .continuous).fill(Brand.primaryTint).frame(height: Self.height + 12) } }
        .animation(reduce ? nil : .easeOut(duration: 0.12), value: dim)
    }

    private func tooltip(_ i: Int, slot: CGFloat, width: CGFloat) -> some View {
        let w: CGFloat = 150
        let x = min(max(slot * (CGFloat(i) + 0.5) - w / 2, 0), width - w)
        let total = Int(data[i].reduce(0, +))
        return VStack(alignment: .leading, spacing: 5) {
            Text(date(i).formatted(.dateTime.weekday(.abbreviated).month().day())).font(.bCaption.weight(.semibold))
            ForEach(0..<data[i].count, id: \.self) { s in
                HStack(spacing: 6) { Circle().fill(Self.color(s)).frame(width: 7, height: 7); Text(Self.name(s)).foregroundStyle(.secondary); Spacer(minLength: 4); Text("\(Int(data[i][s]))").monospacedDigit() }
            }
            Text(total == 0 ? "No sessions" : selectedDay == i ? "Click to show all days" : "Click to show only this day").font(.system(size: 10)).foregroundStyle(.tertiary)
        }
        .font(.bCaption).padding(10).frame(width: w)
        .surface(Brand.popover, radius: 12, .floating)
        .offset(x: x, y: -(Self.height + 10))
        .allowsHitTesting(false)
    }
}
