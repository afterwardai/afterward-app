import SwiftUI

// Your own judgement on a trace, kept on this Mac: a star, a good or bad verdict, tags and a note.
// The same idea as feedback and assessments in hosted tracing tools, without sending anything anywhere.

struct TraceNote: Codable, Equatable {
    var starred = false
    var verdict = 0              // 1 good, -1 bad, 0 not judged
    var tags: [String] = []
    var text = ""
    var isEmpty: Bool { !starred && verdict == 0 && tags.isEmpty && text.isEmpty }
}

@MainActor @Observable
final class TraceNotes {
    static let shared = TraceNotes()
    private(set) var notes: [String: TraceNote] = [:]
    private let file = Persist.dir.appendingPathComponent("trace-notes.json")

    private init() {
        if let d = try? Data(contentsOf: file), let n = try? JSONDecoder().decode([String: TraceNote].self, from: d) { notes = n }
    }

    func note(_ id: String) -> TraceNote { notes[id] ?? TraceNote() }
    func update(_ id: String, _ change: (inout TraceNote) -> Void) {
        var n = note(id); change(&n)
        notes[id] = n.isEmpty ? nil : n
        if let d = try? JSONEncoder().encode(notes) { try? d.write(to: file, options: .atomic) }
    }
    var allTags: [String] { Array(Set(notes.values.flatMap(\.tags))).sorted() }
}

/// Facts about the run as quiet badges, then your own star, verdict, tags and note.
struct TraceAnnotateBar: View {
    let session: SessionInfo
    let detail: TraceDetail?
    @State private var notes = TraceNotes.shared
    @State private var editing = false
    @State private var newTag = ""
    @Environment(Store.self) private var store

    private func badge(_ symbol: String, _ text: String, warn: Bool = false) -> some View {
        HStack(spacing: 5) {
            Image(systemName: symbol).font(.system(size: 10, weight: .medium))
            Text(text).lineLimit(1)
        }
        .font(.brand(11, .medium)).padding(.horizontal, 9).frame(height: 24)
        .background(warn ? Tone.red.bg : Brand.muted, in: Capsule())
        .foregroundStyle(warn ? Tone.red.fg : Color.secondary)
    }
    private func tokens(_ n: Int) -> String { n >= 1_000_000 ? String(format: "%.1fM", Double(n) / 1e6) : n >= 1000 ? "\(n / 1000)K" : "\(n)" }

    var body: some View {
        let n = notes.note(session.id)
        HStack(spacing: 8) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    badge("cpu", session.agent.rawValue.capitalized)
                    badge("folder", session.project)
                    if let d = detail {
                        if let m = d.models.max(by: { $0.cost < $1.cost }) { badge("sparkles", m.model) }
                        let i = d.models.reduce(0) { $0 + $1.input + $1.cacheRead }, o = d.models.reduce(0) { $0 + $1.output }
                        if i + o > 0 { badge("arrow.left.arrow.right", "\(tokens(i)) in → \(tokens(o)) out") }
                        if d.failed > 0 { badge("exclamationmark.triangle", "\(d.failed) failed", warn: true) }
                    }
                    if let t = store.traceBySession[session.sessionID] {
                        if !t.loops.isEmpty { badge("arrow.triangle.2.circlepath", "Looped \(t.loops.count)×", warn: true) }
                        if t.toolCalls >= 10, Double(t.toolErrors) / Double(t.toolCalls) > 0.2 { badge("exclamationmark.triangle", "Many failures", warn: true) }
                        if t.peakContext > 150_000 { badge("square.3.layers.3d", "Long context", warn: true) }
                        if t.compactions > 0 { badge("arrow.down.right.and.arrow.up.left", "Compacted \(t.compactions)×") }
                    }
                    ForEach(n.tags, id: \.self) { t in badge("tag", t) }
                }
            }
            Spacer(minLength: 4)
            HStack(spacing: 2) {
                iconButton(n.verdict == 1 ? "hand.thumbsup.fill" : "hand.thumbsup", on: n.verdict == 1, help: "Good run") { notes.update(session.id) { $0.verdict = $0.verdict == 1 ? 0 : 1 } }
                iconButton(n.verdict == -1 ? "hand.thumbsdown.fill" : "hand.thumbsdown", on: n.verdict == -1, help: "Bad run") { notes.update(session.id) { $0.verdict = $0.verdict == -1 ? 0 : -1 } }
                iconButton(n.starred ? "star.fill" : "star", on: n.starred, help: "Star to find it again") { notes.update(session.id) { $0.starred.toggle() } }
                iconButton("arrow.down.doc", on: false, help: "Save as Markdown") { if let d = detail { TraceExport.saveMarkdown(session, d) } }
                iconButton("note.text", on: !n.text.isEmpty || !n.tags.isEmpty, help: "Tags and a note") { editing.toggle() }
                    .popover(isPresented: $editing, arrowEdge: .bottom) { editor(n) }
            }
        }
        .padding(.horizontal, 28).padding(.bottom, 8).frame(height: 32)
    }

    private func iconButton(_ symbol: String, on: Bool, help: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 13)).frame(width: 28, height: 24).contentShape(Rectangle())
                .foregroundStyle(on ? Brand.primaryText : Color.secondary)
        }.buttonStyle(.plain).help(help)
    }

    private func editor(_ n: TraceNote) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Your notes on this run").font(.bHeadline)
            HStack(spacing: 6) {
                Image(systemName: "tag").foregroundStyle(.secondary)
                TextField("Add a tag and press return", text: $newTag).textFieldStyle(.plain).onSubmit {
                    let t = newTag.trimmingCharacters(in: .whitespaces)
                    if !t.isEmpty { notes.update(session.id) { if !$0.tags.contains(t) { $0.tags.append(t) } } }
                    newTag = ""
                }
            }.padding(.horizontal, 10).frame(height: 30).background(Brand.muted, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            if !n.tags.isEmpty {
                HStack(spacing: 6) {
                    ForEach(n.tags, id: \.self) { t in
                        Button { notes.update(session.id) { $0.tags.removeAll { $0 == t } } } label: { HStack(spacing: 4) { Text(t); Image(systemName: "xmark").font(.system(size: 8, weight: .bold)) } }
                            .buttonStyle(.plain).font(.brand(11, .medium)).padding(.horizontal, 9).frame(height: 24).background(Brand.primaryTint, in: Capsule()).foregroundStyle(Brand.primaryText)
                    }
                }
            }
            TextEditor(text: Binding(get: { notes.note(session.id).text }, set: { v in notes.update(session.id) { $0.text = v } }))
                .font(.bBody).scrollContentBackground(.hidden).padding(6).frame(height: 110)
                .background(Brand.muted, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            Text("Saved on this Mac only.").font(.bCaption2).foregroundStyle(.secondary)
        }.padding(16).frame(width: 320)
    }
}

// MARK: Export: keep what worked

enum TraceExport {
    /// One line per run you marked good: what you asked and how it ended, ready to reuse as examples or a small evaluation set.
    @MainActor static func saveGoodRuns(_ sessions: [SessionInfo], summaries: [String: TraceSummary]) async {
        let good = sessions.filter { TraceNotes.shared.note($0.id).verdict == 1 }
        guard !good.isEmpty else { notice("No runs are marked good yet. Press the thumbs-up on a trace first."); return }
        let panel = NSSavePanel(); panel.nameFieldStringValue = "good-runs.jsonl"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        let notes = good.map { ($0, TraceNotes.shared.note($0.id), summaries[$0.sessionID]) }
        let text = await Task.detached(priority: .userInitiated) { () -> String in
            notes.map { s, n, sum in
                let d = TraceDetailLoader.load(s, summary: sum)
                let obj: [String: Any] = ["session": s.sessionID, "agent": s.agent.rawValue, "project": s.project, "title": s.title,
                    "turns": d.turns.map { ["prompt": $0.prompt, "reply": $0.reply, "tools": $0.spans.map(\.name), "failed_steps": $0.spans.filter(\.failed).count] as [String: Any] },
                    "cost_usd": d.cost, "tags": n.tags, "note": n.text]
                return (try? JSONSerialization.data(withJSONObject: obj, options: [.withoutEscapingSlashes])).flatMap { String(data: $0, encoding: .utf8) } ?? ""
            }.joined(separator: "\n") + "\n"
        }.value
        try? text.write(to: url, atomically: true, encoding: .utf8)
        notice("Saved \(good.count) good run\(good.count == 1 ? "" : "s").")
    }

    /// One trace as a readable Markdown file.
    @MainActor static func saveMarkdown(_ s: SessionInfo, _ d: TraceDetail) {
        let panel = NSSavePanel(); panel.nameFieldStringValue = "trace-\(s.sessionID.prefix(8)).md"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        var md = "# \(s.title.isEmpty ? s.project : s.title)\n\n\(s.agent.rawValue) · \(s.project) · $\(String(format: "%.2f", d.cost)) · \(d.toolCalls) tool calls, \(d.failed) failed\n\n"
        let n = TraceNotes.shared.note(s.id)
        if !n.text.isEmpty || !n.tags.isEmpty { md += "> \(n.tags.map { "#" + $0 }.joined(separator: " ")) \(n.text)\n\n" }
        for (i, t) in d.turns.enumerated() {
            md += "## Turn \(i + 1)\n\n**You:** \(t.prompt)\n\n"
            for sp in t.spans { md += "- \(sp.failed ? "FAILED " : "")`\(sp.name)` \(sp.title) (\(Int(sp.ms)) ms)\n" }
            md += "\n**Agent:** \(t.reply)\n\n"
        }
        try? md.write(to: url, atomically: true, encoding: .utf8)
    }

    @MainActor private static func notice(_ t: String) {
        let a = NSAlert(); a.messageText = t; a.addButton(withTitle: "OK"); a.runModal()
    }
}
