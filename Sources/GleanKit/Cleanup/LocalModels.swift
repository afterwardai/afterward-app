import CryptoKit
import SwiftUI

// Cleanup › Models: every local AI model and cache on this Mac, what each costs in disk, and what you can move or remove.

enum ModelSource: String, CaseIterable, Identifiable {
    case ollama = "Ollama", lmstudio = "LM Studio", huggingface = "Hugging Face", comfyui = "ComfyUI", whisper = "Whisper", folders = "Your folders"
    var id: String { rawValue }
    var symbol: String {
        switch self {
        case .ollama: "shippingbox"
        case .lmstudio: "cpu"
        case .huggingface: "face.smiling"
        case .comfyui: "paintpalette"
        case .whisper: "waveform"
        case .folders: "folder"
        }
    }
    var tint: Color {
        switch self {
        case .ollama: Brand.periwinkle
        case .lmstudio: Brand.pink
        case .huggingface: Brand.peach
        case .comfyui: Brand.lilac
        case .whisper: Brand.sky
        case .folders: Brand.slate
        }
    }
}

struct ModelItem: Identifiable, Hashable {
    var path: String
    var name: String
    var source: ModelSource
    var bytes: Int64
    var modified: Date?
    var ollamaTag: String? = nil          // Ollama models are removed through the CLI, never by deleting shared blobs
    var linkedTo: String? = nil           // set when the model was moved to a drive and a link left behind
    var id: String { path }
    var big: Bool { bytes >= 10_000_000_000 }
    var shownPath: String { path.replacingOccurrences(of: home, with: "~") }
    var canMove: Bool { ollamaTag == nil && linkedTo == nil }
}

@MainActor @Observable final class ModelsModel {
    var items: [ModelItem] = []
    var duplicates: Set<String> = []
    var trashed: [String: String] = [:]      // original path -> where it is in the Trash
    var loading = false
    var loaded = false
    var message: String?

    var folders: [String] {
        get { UserDefaults.standard.stringArray(forKey: "modelFolders") ?? [] }
        set { UserDefaults.standard.set(newValue, forKey: "modelFolders") }
    }

    func scanIfNeeded() async { if !loaded { await scan() } }

    func scan() async {
        loading = true
        if Demo.enabled { items = Self.demo; duplicates = Set(items.filter { $0.name.hasPrefix("sd_xl") }.map(\.id)); loaded = true; loading = false; return }
        let extra = folders
        let found = await Task.detached(priority: .utility) { Self.walk(extra: extra) }.value
        items = found
        duplicates = await Task.detached(priority: .utility) { Self.findDuplicates(found) }.value
        loaded = true; loading = false
    }

    var duplicateReclaim: Int64 {
        Dictionary(grouping: items.filter { duplicates.contains($0.id) }, by: \.bytes).values.reduce(0) { $0 + Int64($1.count - 1) * ($1.first?.bytes ?? 0) }
    }

    // MARK: Actions

    func trash(_ list: [ModelItem]) {
        var done = 0
        for m in list {
            if let tag = m.ollamaTag {
                guard let bin = Self.ollamaBinary else { message = "Ollama is not installed here, so \(tag) cannot be removed cleanly. Use ollama rm \(tag)."; continue }
                if Shell.run(bin, ["rm", tag]).status == 0 { items.removeAll { $0.id == m.id }; done += 1 } else { message = "Ollama would not remove \(tag). Quit Ollama and try again." }
                continue
            }
            var out: NSURL?
            do {
                try FileManager.default.trashItem(at: URL(fileURLWithPath: m.path), resultingItemURL: &out)
                trashed[m.path] = (out as URL?)?.path ?? ""
                done += 1
            } catch { message = "Could not move \(m.name) to the Trash: \(error.localizedDescription)" }
        }
        if done > 0 && message == nil { message = done == 1 ? "Moved \(list[0].name) to the Trash." : "Moved \(done) models to the Trash." }
    }

    func restore(_ m: ModelItem) {
        guard let t = trashed[m.path], !t.isEmpty else { return }
        do { try FileManager.default.moveItem(atPath: t, toPath: m.path); trashed[m.path] = nil; message = "Put \(m.name) back." }
        catch { message = "Could not put \(m.name) back: \(error.localizedDescription)" }
    }

    /// Copies the model to the chosen drive, removes the original and leaves a link so every tool still finds it.
    func move(_ m: ModelItem, to drive: URL) async {
        guard m.canMove else { return }
        let src = m.path
        let dest = drive.appendingPathComponent((src as NSString).lastPathComponent).path
        message = "Moving \(m.name) to \(drive.lastPathComponent)…"
        let err: String? = await Task.detached(priority: .utility) {
            let fm = FileManager.default
            do {
                if fm.fileExists(atPath: dest) { return "\(drive.lastPathComponent) already has a file with that name." }
                try fm.copyItem(atPath: src, toPath: dest)
                try fm.removeItem(atPath: src)
                try fm.createSymbolicLink(atPath: src, withDestinationPath: dest)
                return nil
            } catch { return error.localizedDescription }
        }.value
        if let err { message = "Could not move \(m.name): \(err)" }
        else {
            if let i = items.firstIndex(where: { $0.id == m.id }) { items[i].linkedTo = dest }
            message = "Moved \(m.name) to \(drive.lastPathComponent). A link stays in the old place."
        }
    }

    func exportMarkdown() -> String {
        var s = "# Local AI models\n\n\(items.count) items · \(items.reduce(0) { $0 + $1.bytes }.bytesString)\n\n| Name | Source | Size | Modified | Path | Notes |\n|---|---|---|---|---|---|\n"
        for m in items.sorted(by: { $0.bytes > $1.bytes }) {
            var notes: [String] = []
            if duplicates.contains(m.id) { notes.append("duplicate") }
            if m.big { notes.append("10 GB+") }
            if m.linkedTo != nil { notes.append("on drive") }
            s += "| \(m.name) | \(m.source.rawValue) | \(m.bytes.bytesString) | \(m.modified?.formatted(date: .abbreviated, time: .omitted) ?? "") | \(m.shownPath) | \(notes.joined(separator: ", ")) |\n"
        }
        return s
    }

    // MARK: Scanning

    nonisolated static var ollamaBinary: String? {
        ["/opt/homebrew/bin/ollama", "/usr/local/bin/ollama", "/Applications/Ollama.app/Contents/Resources/ollama"].first { FileManager.default.isExecutableFile(atPath: $0) }
    }

    nonisolated private static let weightExts: Set<String> = ["gguf", "safetensors", "ckpt", "pt", "pth", "bin", "mlx"]

    nonisolated static func walk(extra: [String]) -> [ModelItem] {
        let env = ProcessInfo.processInfo.environment
        var out: [ModelItem] = []
        out += ollama(root: env["OLLAMA_MODELS"] ?? home + "/.ollama/models")
        for r in [home + "/.lmstudio/models", home + "/.cache/lm-studio/models"] { out += files(root: r, source: .lmstudio) }
        let hub = env["HF_HUB_CACHE"] ?? (env["HF_HOME"].map { $0 + "/hub" } ?? home + "/.cache/huggingface/hub")
        out += huggingFace(hub: hub)
        for r in [home + "/ComfyUI/models", home + "/Documents/ComfyUI/models", home + "/Applications/ComfyUI/models"] { out += files(root: r, source: .comfyui) }
        out += files(root: home + "/.cache/whisper", source: .whisper)
        for r in extra { out += files(root: r, source: .folders) }
        var seen = Set<String>()
        return out.filter { seen.insert($0.id).inserted }.sorted { $0.bytes > $1.bytes }
    }

    nonisolated private static func ollama(root: String) -> [ModelItem] {
        let base = root + "/manifests"
        guard let en = FileManager.default.enumerator(atPath: base) else { return [] }
        var out: [ModelItem] = []
        for case let rel as String in en {
            let full = base + "/" + rel
            var isDir: ObjCBool = false
            guard FileManager.default.fileExists(atPath: full, isDirectory: &isDir), !isDir.boolValue else { continue }
            let parts = rel.split(separator: "/").map(String.init)      // registry / namespace / name / tag
            guard parts.count >= 4, let data = FileManager.default.contents(atPath: full),
                  let j = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else { continue }
            var size: Int64 = ((j["config"] as? [String: Any])?["size"] as? NSNumber)?.int64Value ?? 0
            for l in (j["layers"] as? [[String: Any]]) ?? [] { size += (l["size"] as? NSNumber)?.int64Value ?? 0 }
            let tag = parts[parts.count - 1], name = parts[parts.count - 2], ns = parts[parts.count - 3]
            let label = (ns == "library" ? name : ns + "/" + name) + ":" + tag
            let mod = (try? FileManager.default.attributesOfItem(atPath: full))?[.modificationDate] as? Date
            out.append(ModelItem(path: full, name: label, source: .ollama, bytes: size, modified: mod, ollamaTag: label))
        }
        return out
    }

    nonisolated private static func huggingFace(hub: String) -> [ModelItem] {
        guard let names = try? FileManager.default.contentsOfDirectory(atPath: hub) else { return [] }
        return names.filter { $0.hasPrefix("models--") }.map { dir in
            let p = hub + "/" + dir
            let label = String(dir.dropFirst("models--".count)).replacingOccurrences(of: "--", with: "/")
            let mod = (try? FileManager.default.attributesOfItem(atPath: p))?[.modificationDate] as? Date
            return ModelItem(path: p, name: label, source: .huggingface, bytes: Shell.du(p + "/blobs") * 1024, modified: mod)
        }
    }

    nonisolated private static func files(root: String, source: ModelSource) -> [ModelItem] {
        let keys: [URLResourceKey] = [.isRegularFileKey, .isSymbolicLinkKey, .fileAllocatedSizeKey, .contentModificationDateKey]
        guard let en = FileManager.default.enumerator(at: URL(fileURLWithPath: root), includingPropertiesForKeys: keys, options: [.skipsHiddenFiles]) else { return [] }
        var out: [ModelItem] = []
        for case let u as URL in en {
            guard weightExts.contains(u.pathExtension.lowercased()), let v = try? u.resourceValues(forKeys: Set(keys)) else { continue }
            if v.isSymbolicLink == true {
                let dest = (try? FileManager.default.destinationOfSymbolicLink(atPath: u.path)) ?? ""
                let size = ((try? FileManager.default.attributesOfItem(atPath: dest))?[.size] as? NSNumber)?.int64Value ?? 0
                out.append(ModelItem(path: u.path, name: u.lastPathComponent, source: source, bytes: size, modified: v.contentModificationDate, linkedTo: dest))
            } else if v.isRegularFile == true, let n = v.fileAllocatedSize, n >= 20_000_000 {
                out.append(ModelItem(path: u.path, name: u.lastPathComponent, source: source, bytes: Int64(n), modified: v.contentModificationDate))
            }
        }
        return out
    }

    /// Same size and the same first and last megabyte: treated as the same file, whatever it is called.
    nonisolated static func findDuplicates(_ list: [ModelItem]) -> Set<String> {
        let files = list.filter { $0.ollamaTag == nil && $0.linkedTo == nil && $0.bytes >= 50_000_000 && $0.source != .huggingface }
        var dup = Set<String>()
        for (_, group) in Dictionary(grouping: files, by: \.bytes) where group.count > 1 {
            var byPrint: [String: [ModelItem]] = [:]
            for m in group { if let f = fingerprint(m.path) { byPrint[f, default: []].append(m) } }
            for (_, same) in byPrint where same.count > 1 { same.forEach { dup.insert($0.id) } }
        }
        return dup
    }

    nonisolated private static func fingerprint(_ path: String) -> String? {
        guard let h = FileHandle(forReadingAtPath: path) else { return nil }
        defer { try? h.close() }
        var hasher = SHA256()
        guard let head = try? h.read(upToCount: 1_048_576) else { return nil }
        hasher.update(data: head)
        if let end = try? h.seekToEnd(), end > 2_097_152 {
            try? h.seek(toOffset: end - 1_048_576)
            if let tail = try? h.read(upToCount: 1_048_576) { hasher.update(data: tail) }
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    static var demo: [ModelItem] {
        let d = { (n: Int) in Date().addingTimeInterval(-Double(n) * 86_400) }
        let h = home
        return [
            ModelItem(path: h + "/.ollama/models/manifests/registry.ollama.ai/library/llama3.3/70b", name: "llama3.3:70b", source: .ollama, bytes: 42_520_000_000, modified: d(4), ollamaTag: "llama3.3:70b"),
            ModelItem(path: h + "/.cache/huggingface/hub/models--black-forest-labs--FLUX.1-dev", name: "black-forest-labs/FLUX.1-dev", source: .huggingface, bytes: 23_800_000_000, modified: d(60)),
            ModelItem(path: h + "/.ollama/models/manifests/registry.ollama.ai/library/qwen2.5-coder/32b", name: "qwen2.5-coder:32b", source: .ollama, bytes: 19_850_000_000, modified: d(75), ollamaTag: "qwen2.5-coder:32b"),
            ModelItem(path: h + "/.lmstudio/models/lmstudio-community/Mistral-Small-3.1-24B-Instruct-Q4_K_M.gguf", name: "Mistral-Small-3.1-24B-Instruct-Q4_K_M.gguf", source: .lmstudio, bytes: 14_330_000_000, modified: d(170)),
            ModelItem(path: h + "/.lmstudio/models/bartowski/phi-4-Q5_K_M.gguf", name: "phi-4-Q5_K_M.gguf", source: .lmstudio, bytes: 10_600_000_000, modified: d(140)),
            ModelItem(path: h + "/.ollama/models/manifests/registry.ollama.ai/library/deepseek-r1/14b", name: "deepseek-r1:14b", source: .ollama, bytes: 8_990_000_000, modified: d(160)),
            ModelItem(path: h + "/ComfyUI/models/checkpoints/sd_xl_base_1.0.safetensors", name: "sd_xl_base_1.0.safetensors", source: .comfyui, bytes: 6_940_000_000, modified: d(100)),
            ModelItem(path: h + "/ComfyUI/models/unet/sd_xl_base_1.0.safetensors", name: "sd_xl_base_1.0.safetensors", source: .comfyui, bytes: 6_940_000_000, modified: d(230), linkedTo: nil),
            ModelItem(path: h + "/.cache/whisper/large-v3.pt", name: "large-v3.pt", source: .whisper, bytes: 3_090_000_000, modified: d(120)),
            ModelItem(path: h + "/Archive/models/gemma3-12b.gguf", name: "gemma3-12b.gguf", source: .folders, bytes: 8_150_000_000, modified: d(200), linkedTo: "/Volumes/Archive SSD/gemma3-12b.gguf"),
        ]
    }
}

private enum ModelView: Hashable { case all, duplicates, source(ModelSource) }

struct ModelsTab: View {
    @Environment(Store.self) private var store
    @Environment(\.areaChrome) private var chrome
    @State private var view: ModelView = .all
    @State private var query = ""
    @State private var selected: String?
    @State private var checked: Set<String> = []
    @State private var confirm: [ModelItem]?

    private var model: ModelsModel { store.models }
    private var live: [ModelItem] { model.items.filter { model.trashed[$0.path] == nil } }
    private var rows: [ModelItem] {
        let base = model.items.filter { m in
            switch view {
            case .all: true
            case .duplicates: model.duplicates.contains(m.id)
            case .source(let s): m.source == s
            }
        }
        return base.filter { query.isEmpty || $0.name.localizedCaseInsensitiveContains(query) || $0.path.localizedCaseInsensitiveContains(query) }
            .sorted { $0.bytes > $1.bytes }
    }

    var body: some View {
        let rows = self.rows
        let pick = model.items.first { $0.id == selected } ?? rows.first
        GeometryReader { g in
            HStack(spacing: 0) {
                VStack(spacing: 0) {
                    chrome
                    HStack(spacing: 0) {
                        rail
                        Divider()
                        VStack(spacing: 12) {
                            summary
                            toolbar
                            table(rows, pick: pick)
                            bottomBar(rows)
                        }.padding(.horizontal, 20).padding(.vertical, 10)
                    }
                }.frame(maxWidth: .infinity, maxHeight: .infinity)
                if let pick, g.size.width >= 980 { Divider(); inspector(pick).frame(width: 340) }
            }
        }
        .task { await model.scanIfNeeded() }
        .confirmationDialog("Move to the Trash?", isPresented: Binding(get: { confirm != nil }, set: { if !$0 { confirm = nil } }), presenting: confirm) { list in
            Button("Move \(list.reduce(0) { $0 + $1.bytes }.bytesString) to Trash", role: .destructive) { model.trash(list); checked.subtract(list.map(\.id)) }
        } message: { list in
            Text(list.contains { $0.ollamaTag != nil } ? "Ollama models are removed with ollama rm and cannot be put back from the Trash. Everything else can be restored from here." : "You can put \(list.count == 1 ? "it" : "them") back from this page.")
        }
    }

    // MARK: Sources

    /// Every place models come from, with what each one takes. Pick one to see only its models.
    private var rail: some View {
        let live = self.live
        let total = live.reduce(0) { $0 + $1.bytes }
        func row(_ v: ModelView, _ symbol: String, _ tint: Color, _ title: String, _ value: String) -> some View {
            let on = view == v
            return Button { view = v } label: {
                HStack(spacing: 10) {
                    Image(systemName: symbol).font(.system(size: 13, weight: .medium)).foregroundStyle(on ? Brand.primaryText : tint).frame(width: 20)
                    Text(title).font(.brand(13, .medium)).foregroundStyle(on ? Brand.primaryText : Color.primary).lineLimit(1)
                    Spacer(minLength: 4)
                    Text(value).font(.bCaption).foregroundStyle(.secondary).monospacedDigit().lineLimit(1)
                }
                .padding(.horizontal, 10).frame(height: 32)
                .background(on ? Brand.primaryTint : .clear, in: RoundedRectangle(cornerRadius: 8, style: .continuous)).contentShape(Rectangle())
            }.buttonStyle(.plain)
        }
        return ScrollView {
            VStack(alignment: .leading, spacing: 2) {
                row(.all, "square.stack.3d.up", Brand.mutedForeground, "All models", total.bytesString)
                row(.duplicates, "doc.on.doc", Brand.reclaimText, "Duplicates", model.duplicateReclaim.bytesString)
                Text("Sources").font(.bCaption.weight(.medium)).foregroundStyle(.secondary).padding(.horizontal, 10).padding(.top, 14).padding(.bottom, 4)
                ForEach(ModelSource.allCases.filter { $0 != .folders }) { s in
                    let mine = live.filter { $0.source == s }
                    row(.source(s), s.symbol, s.tint, s.rawValue, mine.isEmpty ? "None" : mine.reduce(0) { $0 + $1.bytes }.bytesString)
                }
                Text("Folders").font(.bCaption.weight(.medium)).foregroundStyle(.secondary).padding(.horizontal, 10).padding(.top, 14).padding(.bottom, 4)
                let mine = live.filter { $0.source == .folders }
                if !mine.isEmpty { row(.source(.folders), "folder", Brand.slate, "Your folders", mine.reduce(0) { $0 + $1.bytes }.bytesString) }
                ForEach(model.folders, id: \.self) { f in
                    Text((f as NSString).lastPathComponent).font(.bCaption).foregroundStyle(.secondary).padding(.horizontal, 10).frame(height: 24).lineLimit(1).help(f)
                }
                Button { addFolder() } label: { Label("Add folder…", systemImage: "plus").font(.bCaption).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 10).frame(height: 30) }
                    .buttonStyle(.plain).foregroundStyle(Brand.primaryText)
            }.padding(12)
        }.frame(width: 210)
    }

    /// Tokens and cost that agent sessions logged against this model name, so a local model shows what it was used for.
    private func tokenUse(_ m: ModelItem) -> (tokens: Int, cost: Double, days: Int)? {
        let stem = m.name.lowercased().replacingOccurrences(of: ".gguf", with: "").replacingOccurrences(of: ".safetensors", with: "")
        let key = stem.split(separator: "/").last.map(String.init) ?? stem
        guard key.count >= 3 else { return nil }
        let hits = store.usage.filter { let n = $0.model.lowercased(); return n.contains(key) || key.contains(n) && n.count >= 4 }
        guard !hits.isEmpty else { return nil }
        return (hits.reduce(0) { $0 + $1.input + $1.output }, hits.reduce(0) { $0 + $1.cost }, Set(hits.map(\.day)).count)
    }

    // MARK: Pieces

    private var summary: some View {
        let live = self.live
        let total = live.reduce(0) { $0 + $1.bytes }
        let by = Dictionary(grouping: live, by: \.source).mapValues { $0.reduce(0) { $0 + $1.bytes } }
        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(total.bytesString).font(.system(size: 28, weight: .semibold)).monospacedDigit()
                Text("used by AI models and caches").font(.bBody).foregroundStyle(.secondary)
                Spacer()
                if model.duplicateReclaim > 0 { Tag(text: "\(model.duplicateReclaim.bytesString) in duplicates", tone: .amber) }
            }
            GeometryReader { g in
                HStack(spacing: 2) {
                    ForEach(ModelSource.allCases.filter { (by[$0] ?? 0) > 0 }) { s in
                        Capsule().fill(s.tint).frame(width: max(6, g.size.width * CGFloat(by[s] ?? 0) / CGFloat(max(total, 1))))
                    }
                    Spacer(minLength: 0)
                }
            }.frame(height: 8)
        }
        .padding(16).background(Brand.card, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Brand.edge))
    }

    private var toolbar: some View {
        HStack(spacing: 8) {
            HStack(spacing: 6) { Image(systemName: "magnifyingglass").foregroundStyle(.secondary); TextField("Search names and paths", text: $query).textFieldStyle(.plain).frame(maxWidth: .infinity) }
                .padding(.horizontal, 10).frame(height: 28).background(Brand.muted, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            Spacer(minLength: 0)
            Button { export() } label: { Image(systemName: "square.and.arrow.up") }.help("Export the list as Markdown")
            Button { Task { await model.scan() } } label: { Image(systemName: "arrow.clockwise") }.help("Scan again").disabled(model.loading)
        }
    }

    private func table(_ rows: [ModelItem], pick: ModelItem?) -> some View {
        VStack(spacing: 0) {
            if model.loading && model.items.isEmpty {
                HStack(spacing: 8) { ProgressView().controlSize(.small); Text("Looking for models…").foregroundStyle(.secondary) }.padding(24).frame(maxHeight: .infinity, alignment: .top)
            } else if rows.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    Text(model.items.isEmpty ? "No local models found." : "Nothing matches.").font(.bBody.weight(.semibold))
                    Text(model.items.isEmpty ? "Ollama, LM Studio, Hugging Face, ComfyUI and Whisper are checked. Add a folder if yours live somewhere else." : "Try another source or clear the search.").font(.bCaption).foregroundStyle(.secondary)
                }.padding(24).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            } else {
                ScrollView { LazyVStack(spacing: 0) { ForEach(rows) { m in row(m, on: m.id == pick?.id) } } }
            }
        }.frame(maxHeight: .infinity)
        .background(Brand.card).clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Brand.edge))
    }

    private func status(_ m: ModelItem) -> (String, Tone) {
        if model.trashed[m.path] != nil { return ("In Trash", .gray) }
        if m.linkedTo != nil { return ("On drive", .blue) }
        return ("Active", .green)
    }

    private func row(_ m: ModelItem, on: Bool) -> some View {
        let trashed = model.trashed[m.path] != nil
        let st = status(m)
        return Button { selected = m.id } label: {
            HStack(spacing: 12) {
                Check(on: checked.contains(m.id)) { if checked.contains(m.id) { checked.remove(m.id) } else { checked.insert(m.id) } }
                GlyphTile(symbol: m.source.symbol, tint: m.source.tint, size: 30)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(m.name).font(.bBody.weight(.medium)).lineLimit(1).truncationMode(.middle).layoutPriority(1)
                        if m.big { Tag(text: "10 GB+", tone: .red).fixedSize() }
                        if model.duplicates.contains(m.id) { Tag(text: "Duplicate", tone: .amber).fixedSize() }
                    }
                    Text(m.shownPath).font(.bCaption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                }.frame(maxWidth: .infinity, alignment: .leading).help(m.path)
                Text(m.bytes.bytesString).font(.bBody).monospacedDigit().frame(width: 74, alignment: .trailing)
                Text(m.modified?.formatted(.relative(presentation: .named, unitsStyle: .abbreviated)) ?? "unknown").font(.bCaption2).foregroundStyle(.secondary).frame(width: 70, alignment: .trailing)
                Tag(text: st.0, tone: st.1).frame(width: 70, alignment: .trailing)
            }
            .opacity(trashed ? 0.55 : 1)
            .padding(.horizontal, 16).padding(.vertical, 8).background(on ? Brand.primaryTint : Color.clear).contentShape(Rectangle())
        }.buttonStyle(.plain).overlay(alignment: .top) { Divider() }
    }

    private func bottomBar(_ rows: [ModelItem]) -> some View {
        let picked = model.items.filter { checked.contains($0.id) && model.trashed[$0.path] == nil }
        return HStack(spacing: 10) {
            if let msg = model.message {
                Text(msg).font(.bCaption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.tail)
                Button("Dismiss") { model.message = nil }.buttonStyle(.plain).font(.bCaption).foregroundStyle(Brand.primaryText)
            } else {
                Text(picked.isEmpty ? "\(rows.count) items · \(rows.reduce(0) { $0 + $1.bytes }.bytesString)" : "\(picked.count) selected · \(picked.reduce(0) { $0 + $1.bytes }.bytesString)").font(.bCaption).foregroundStyle(.secondary)
            }
            Spacer()
            Button("Move to drive…") { chooseDrive(picked) }.disabled(picked.filter(\.canMove).isEmpty)
            Button("Move \(picked.count) to Trash") { confirm = picked }.buttonStyle(.brandProminent).disabled(picked.isEmpty)
        }.frame(height: 36)
    }

    private func inspector(_ m: ModelItem) -> some View {
        let st = status(m)
        return VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 12) {
                GlyphTile(symbol: m.source.symbol, tint: m.source.tint, size: 44)
                VStack(alignment: .leading, spacing: 2) { Text(m.name).font(.bHeadline).lineLimit(2); Text("\(m.source.rawValue) · \(m.bytes.bytesString)").font(.bCaption).foregroundStyle(.secondary) }
            }
            HStack(spacing: 6) {
                Tag(text: st.0, tone: st.1)
                if m.big { Tag(text: "10 GB+", tone: .red) }
                if model.duplicates.contains(m.id) { Tag(text: "Duplicate", tone: .amber) }
            }
            VStack(spacing: 0) {
                kv("Where", m.shownPath)
                kv("Last changed", m.modified?.formatted(date: .abbreviated, time: .omitted) ?? "unknown")
                if let l = m.linkedTo { kv("Stored on", l) }
            }
            if let u = tokenUse(m) {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Used by your agents").font(.bCaption.weight(.medium)).foregroundStyle(.secondary)
                    HStack(spacing: 14) {
                        VStack(alignment: .leading) { Text(u.tokens >= 1_000_000 ? String(format: "%.1fM", Double(u.tokens) / 1e6) : "\(u.tokens / 1000)K").font(.brand(17, .semibold)).monospacedDigit(); Text("tokens").font(.bCaption).foregroundStyle(.secondary) }
                        VStack(alignment: .leading) { Text("\(u.days)").font(.brand(17, .semibold)).monospacedDigit(); Text("days of use").font(.bCaption).foregroundStyle(.secondary) }
                    }
                }.padding(12).frame(maxWidth: .infinity, alignment: .leading).background(Brand.muted, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            } else if m.source == .ollama || m.source == .lmstudio {
                Text("No agent session has used this model, so it is a good one to remove.").font(.bCaption).foregroundStyle(.secondary)
            }
            Note(text: note(m))
            Spacer(minLength: 0)
            if model.trashed[m.path] != nil {
                Button { model.restore(m) } label: { Text("Put back").frame(maxWidth: .infinity) }.buttonStyle(.brandProminent).controlSize(.large)
            } else {
                Button { confirm = [m] } label: { Text("Move to Trash · \(m.bytes.bytesString)").frame(maxWidth: .infinity) }.buttonStyle(.brandProminent).controlSize(.large)
                if m.canMove { Button { chooseDrive([m]) } label: { Text("Move to drive…").frame(maxWidth: .infinity) }.controlSize(.large) }
            }
            Button { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: m.path)]) } label: { Text("Reveal in Finder").frame(maxWidth: .infinity) }.controlSize(.large)
        }.padding(20).frame(maxHeight: .infinity, alignment: .top).background(Brand.card)
    }

    private func note(_ m: ModelItem) -> String {
        if m.ollamaTag != nil { return "Removed with ollama rm, which keeps layers other models still share. You can pull it again later." }
        if m.linkedTo != nil { return "This model lives on another drive. A link keeps every tool finding it here. Connect the drive before you use it." }
        if model.duplicates.contains(m.id) { return "Another file has the same size and content. Keep one and remove the other to get \(m.bytes.bytesString) back." }
        if m.source == .huggingface { return "Downloaded from Hugging Face. It downloads again the next time something asks for it." }
        return "Check before you remove it. If you trained or fine-tuned this model, nothing else has a copy."
    }

    private func kv(_ k: String, _ v: String) -> some View {
        HStack(alignment: .top) { Text(k).foregroundStyle(.secondary); Spacer(); Text(v).multilineTextAlignment(.trailing).lineLimit(3).truncationMode(.middle) }.font(.bCaption).padding(.vertical, 7).overlay(alignment: .top) { Divider() }
    }

    // MARK: Panels

    private func chooseDrive(_ list: [ModelItem]) {
        let movable = list.filter(\.canMove)
        guard !movable.isEmpty else { return }
        let p = NSOpenPanel()
        p.canChooseDirectories = true; p.canChooseFiles = false; p.canCreateDirectories = true
        p.directoryURL = URL(fileURLWithPath: "/Volumes")
        p.prompt = "Move here"; p.message = "Pick the drive or folder to keep these models on. A link stays behind."
        guard p.runModal() == .OK, let url = p.url else { return }
        Task { for m in movable { await model.move(m, to: url) } }
    }

    private func addFolder() {
        let p = NSOpenPanel()
        p.canChooseDirectories = true; p.canChooseFiles = false
        p.message = "Pick a folder that holds model files"
        guard p.runModal() == .OK, let url = p.url else { return }
        if !model.folders.contains(url.path) { model.folders.append(url.path) }
        Task { await model.scan() }
    }

    private func export() {
        let p = NSSavePanel()
        p.nameFieldStringValue = "ai-models.md"
        guard p.runModal() == .OK, let url = p.url else { return }
        try? model.exportMarkdown().write(to: url, atomically: true, encoding: .utf8)
    }
}
