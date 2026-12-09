import Foundation
import SwiftUI
import Testing
@testable import AfterwardKit

/// The Traces activity chart is stacked one column per agent, in `AgentTool.allCases` order
/// (see `SessionHistoryModel.compute`). It names and colours each column from its own tables,
/// so those tables must cover every agent the model can emit, and drawing must not trap.
@MainActor @Suite struct ActivityChartColumnsTests {
    /// The chart the history model builds: 60 days, one column per agent, with a session for `agent`.
    private func chartWithSession(for agent: AgentTool) -> [[Double]] {
        let columns = AgentTool.allCases.count
        var chart = [[Double]](repeating: Array(repeating: 0, count: columns), count: 60)
        let col = AgentTool.allCases.firstIndex(of: agent)!
        chart[59][col] = 1      // the newest day
        return chart
    }

    /// Renders the chart and reports whether it produced an image (a trap would abort the run).
    private func renders(_ chart: [[Double]]) -> Bool {
        let renderer = ImageRenderer(content: ActivityChart(data: chart, selectedDay: .constant(nil))
            .frame(width: 600, height: 120))
        renderer.scale = 1
        return renderer.nsImage != nil
    }

    /// Regression: with four or more agents the chart indexed a three-entry table and trapped,
    /// so opening Traces crashed the app as soon as a day held a newer agent's session.
    @Test func drawsADayForEveryAgentWithoutTrapping() {
        #expect(AgentTool.allCases.count > 3, "newer agents beyond Claude, Codex and Pi make the old 3-entry tables too short")
        for agent in AgentTool.allCases {
            #expect(renders(chartWithSession(for: agent)), "drawing a day with a \(agent.rawValue) session trapped")
        }
    }

    /// A chart built by an older or newer model may carry more columns than there are agents;
    /// drawing it must still not trap.
    @Test func toleratesMoreColumnsThanAgents() {
        let columns = AgentTool.allCases.count + 2
        var chart = [[Double]](repeating: Array(repeating: 0, count: columns), count: 60)
        chart[59] = Array(repeating: 1, count: columns)
        #expect(renders(chart))
    }
}
