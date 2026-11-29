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
                    ForEach(n.tags, id: \.self) { t in badge("tag", t) }
                }
            }
            Spacer(minLength: 4)
            HStack(spacing: 2) {
                iconButton(n.verdict == 1 ? "hand.thumbsup.fill" : "hand.thumbsup", on: n.verdict == 1, help: "Good run") { notes.update(session.id) { $0.verdict = $0.verdict == 1 ? 0 : 1 } }
                iconButton(n.verdict == -1 ? "hand.thumbsdown.fill" : "hand.thumbsdown", on: n.verdict == -1, help: "Bad run") { notes.update(session.id) { $0.verdict = $0.verdict == -1 ? 0 : -1 } }
                iconButton(n.starred ? "star.fill" : "star", on: n.starred, help: "Star to find it again") { notes.update(session.id) { $0.starred.toggle() } }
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
