import SwiftUI

/// Docker / OrbStack usage and one-click prune, through the `docker` CLI.
enum DockerCLI {
    static var path: String? {
        ["/usr/local/bin/docker", "/opt/homebrew/bin/docker", "\(home)/.orbstack/bin/docker",
         "/Applications/Docker.app/Contents/Resources/bin/docker"].first { FileManager.default.isExecutableFile(atPath: $0) }
    }

    struct Row: Identifiable { var id: String { type }; let type: String; let total: String; let active: String; let size: String; let reclaimable: String }

    static func usage() -> (rows: [Row], error: String?) {
        guard let docker = path else { return ([], "Docker isn't installed. Install Docker Desktop or OrbStack to use this.") }
        let r = Shell.run(docker, ["system", "df", "--format", "{{json .}}"])
        guard r.status == 0 else { return ([], "Docker isn't running. Start Docker Desktop or OrbStack, then refresh.") }
        let rows = r.out.split(separator: "\n").compactMap { line -> Row? in
            guard let o = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any] else { return nil }
            return Row(type: o["Type"] as? String ?? "?", total: o["TotalCount"] as? String ?? "", active: o["Active"] as? String ?? "",
                       size: o["Size"] as? String ?? "", reclaimable: o["Reclaimable"] as? String ?? "")
        }
        return (rows, nil)
    }

    /// Docker prints sizes as text ("12.3GB (45%)"). Sum them without a library.
    static func parseBytes(_ s: String) -> Int64 {
        let t = s.split(separator: " ").first.map(String.init) ?? s
        let units: [(String, Double)] = [("TB", 1e12), ("GB", 1e9), ("MB", 1e6), ("kB", 1e3), ("KB", 1e3), ("B", 1)]
        for (u, m) in units where t.hasSuffix(u) { return Int64((Double(t.dropLast(u.count)) ?? 0) * m) }
        return 0
    }

    static func prune(_ args: [String]) -> String {
        guard let docker = path else { return "docker not found" }
        let r = Shell.run(docker, args)
        return r.out.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

extension DockerCLI {
    enum Kind: String, CaseIterable, Identifiable {
        case images = "Unused images", containers = "Stopped containers", volumes = "Unused volumes", builder = "Build cache"
        var id: String { rawValue }
        var symbol: String { switch self { case .images: "square.stack.3d.down.right"; case .containers: "shippingbox"; case .volumes: "cylinder"; case .builder: "hammer" } }
        var why: String {
            switch self {
            case .images: "No container uses these. Docker pulls them again when needed."
            case .containers: "Not running. Their writable layers are lost."
            case .volumes: "No container uses these. Databases and data stored there are deleted for good."
            case .builder: "Layers from past builds. The next build is slower once."
            }
        }
        var dangerous: Bool { self == .volumes }
    }

    struct Item: Identifiable, Hashable { let id: String; let kind: Kind; let name: String; let detail: String; let bytes: Int64 }

    private static func json(_ args: [String]) -> [[String: Any]] {
        guard let docker = path else { return [] }
        let r = Shell.run(docker, args)
        guard r.status == 0 else { return [] }
        return r.out.split(separator: "\n").compactMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any] }
    }

    /// Everything a prune of each kind would remove, with names and sizes, so you choose what goes.
    static func removable() -> [Item] {
        var out: [Item] = []
        // Containers that are not running, and which images they still hold on to.
        let all = json(["ps", "-a", "-s", "--format", "{{json .}}"])
        var usedImages = Set<String>()
        for c in all {
            let img = c["Image"] as? String ?? ""
            usedImages.insert(img)
            let status = (c["Status"] as? String ?? "")
            if !status.hasPrefix("Up") {
                let size = (c["Size"] as? String).map { parseBytes($0) } ?? 0
                out.append(Item(id: c["ID"] as? String ?? UUID().uuidString, kind: .containers, name: c["Names"] as? String ?? "container",
                                detail: "\(img) · \(status)", bytes: size))
            }
        }
        // `system df -v` knows how many containers use each image and volume.
        var df: [String: Any] = [:]
        if let docker = path {
            let r = Shell.run(docker, ["system", "df", "-v", "--format", "{{json .}}"])
            if r.status == 0, let o = (try? JSONSerialization.jsonObject(with: Data(r.out.utf8))) as? [String: Any] { df = o }
        }
        func count(_ v: Any?) -> Int { (v as? Int) ?? Int(v as? String ?? "") ?? 0 }
        for i in (df["Images"] as? [[String: Any]]) ?? [] where count(i["Containers"]) == 0 {
            let repo = i["Repository"] as? String ?? "<none>", tag = i["Tag"] as? String ?? "<none>", id = i["ID"] as? String ?? ""
            out.append(Item(id: id, kind: .images, name: repo == "<none>" ? "Untagged image \(id.replacingOccurrences(of: "sha256:", with: "").prefix(8))" : "\(repo):\(tag)",
                            detail: [i["CreatedSince"] as? String, i["UniqueSize"].flatMap { $0 as? String }.map { "\($0) not shared" }].compactMap { $0 }.joined(separator: " · "),
                            bytes: parseBytes(i["UniqueSize"] as? String ?? i["Size"] as? String ?? "")))
        }
        if let vols = df["Volumes"] as? [[String: Any]] {
            for v in vols where count(v["Links"]) == 0 {
                guard let name = v["Name"] as? String else { continue }
                out.append(Item(id: name, kind: .volumes, name: name, detail: v["Driver"] as? String ?? "local", bytes: parseBytes(v["Size"] as? String ?? "")))
            }
        } else {
            for v in json(["volume", "ls", "-f", "dangling=true", "--format", "{{json .}}"]) {
                if let name = v["Name"] as? String { out.append(Item(id: name, kind: .volumes, name: name, detail: v["Driver"] as? String ?? "local", bytes: 0)) }
            }
        }
        return out
    }

    static func remove(_ items: [Item]) -> [String] {
        guard let docker = path else { return ["docker not found"] }
        var log: [String] = []
        for i in items {
            let args: [String]
            switch i.kind {
            case .images: args = ["rmi", i.id]
            case .containers: args = ["rm", i.id]
            case .volumes: args = ["volume", "rm", i.id]
            case .builder: args = ["builder", "prune", "-af"]
            }
            let r = Shell.run(docker, args)
            log.append(r.status == 0 ? "Removed \(i.name)" : "Could not remove \(i.name): \(r.out.trimmingCharacters(in: .whitespacesAndNewlines).prefix(120))")
        }
        return log
    }
}

struct DockerView: View {
    @State private var rows: [DockerCLI.Row] = []
    @State private var items: [DockerCLI.Item] = []
    @State private var picked: Set<String> = []
    @State private var open: Set<DockerCLI.Kind> = [.images, .volumes]
    @State private var error: String?
    @State private var loading = false
    @State private var log: [String] = []
    @State private var running = false
    @State private var confirm = false

    private func chosen(_ k: DockerCLI.Kind? = nil) -> [DockerCLI.Item] { items.filter { picked.contains($0.id) && (k == nil || $0.kind == k) } }
    private func bytes(_ l: [DockerCLI.Item]) -> String { l.reduce(Int64(0)) { $0 + $1.bytes }.bytesString }

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let error {
                        ContentUnavailableView("Docker unavailable", systemImage: "shippingbox", description: Text(error)).padding(.top, 30)
                    } else {
                        summary
                        ForEach(DockerCLI.Kind.allCases) { k in section(k) }
                        if !log.isEmpty {
                            VStack(alignment: .leading, spacing: 3) { ForEach(log.indices, id: \.self) { Text(log[$0]).font(.code(11)) } }
                                .textSelection(.enabled).padding(12).frame(maxWidth: .infinity, alignment: .leading).background(Brand.muted, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        }
                        Text("OrbStack returns freed space to macOS automatically. Docker Desktop may keep it until you restart it.").font(.bCaption).foregroundStyle(.tertiary)
                    }
                }.padding(.horizontal, 24).padding(.vertical, 16).frame(maxWidth: 1100, alignment: .leading).frame(maxWidth: .infinity, alignment: .leading)
            }
            if error == nil { bar }
        }
        .task { await refresh() }
        .confirmationDialog("Remove \(chosen().count) item\(chosen().count == 1 ? "" : "s")?", isPresented: $confirm, titleVisibility: .visible) {
            Button("Remove \(bytes(chosen()))", role: chosen(.volumes).isEmpty ? nil : .destructive) { run() }
        } message: {
            Text(chosen(.volumes).isEmpty ? "Images and build cache come back when needed." : "This includes \(chosen(.volumes).count) volume\(chosen(.volumes).count == 1 ? "" : "s"): \(chosen(.volumes).prefix(3).map(\.name).joined(separator: ", ")). Data stored in a volume is deleted for good.")
        }
    }

    private var summary: some View {
        VStack(spacing: 0) {
            ForEach(rows) { r in
                HStack {
                    Text(r.type).fontWeight(.medium).frame(width: 130, alignment: .leading)
                    Text("\(r.total) total, \(r.active) active").foregroundStyle(.secondary)
                    Spacer()
                    Text(r.size).monospacedDigit()
                    Text("Reclaimable \(r.reclaimable)").foregroundStyle(Brand.primaryText).monospacedDigit().frame(width: 190, alignment: .trailing)
                }.padding(.horizontal, 16).padding(.vertical, 10).overlay(alignment: .top) { if r.id != rows.first?.id { Divider() } }
            }
        }.panel()
    }

    private func section(_ k: DockerCLI.Kind) -> some View {
        let list = items.filter { $0.kind == k }
        let isOpen = open.contains(k)
        let all = !list.isEmpty && list.allSatisfy { picked.contains($0.id) }
        return VStack(spacing: 0) {
            HStack(spacing: 10) {
                Button { if isOpen { open.remove(k) } else { open.insert(k) } } label: {
                    HStack(spacing: 10) {
                        Image(systemName: "chevron.right").font(.system(size: 10, weight: .semibold)).rotationEffect(.degrees(isOpen ? 90 : 0)).foregroundStyle(.secondary).frame(width: 12)
                        Image(systemName: k.symbol).foregroundStyle(k.dangerous ? Brand.reclaimText : Brand.mutedForeground).frame(width: 18)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(k.rawValue).font(.brand(13, .semibold))
                            Text(k.why).font(.bCaption).foregroundStyle(k.dangerous ? Brand.reclaimText : .secondary).lineLimit(1)
                        }
                        Spacer(minLength: 8)
                        Text(k == .builder ? "All cache" : "\(list.count) · \(bytes(list))").font(.bCaption).foregroundStyle(.secondary).monospacedDigit()
                    }.contentShape(Rectangle())
                }.buttonStyle(.plain)
                if !list.isEmpty && k != .builder {
                    Button(all ? "Clear" : "Select all") { if all { list.forEach { picked.remove($0.id) } } else { list.forEach { picked.insert($0.id) } } }
                        .buttonStyle(.plain).font(.bCaption.weight(.medium)).foregroundStyle(Brand.primaryText)
                }
            }.padding(.horizontal, 16).frame(minHeight: 52)
            if isOpen {
                if list.isEmpty {
                    Text(loading ? "Looking…" : "Nothing to remove.").font(.bCaption).foregroundStyle(.secondary).padding(.horizontal, 16).padding(.vertical, 12).frame(maxWidth: .infinity, alignment: .leading).overlay(alignment: .top) { Divider() }
                } else {
                    ForEach(list.sorted { $0.bytes > $1.bytes }) { row($0) }
                }
            }
        }.panel()
    }

    private func row(_ i: DockerCLI.Item) -> some View {
        let on = picked.contains(i.id)
        return Button { if on { picked.remove(i.id) } else { picked.insert(i.id) } } label: {
            HStack(spacing: 12) {
                Check(on: on) { if on { picked.remove(i.id) } else { picked.insert(i.id) } }
                VStack(alignment: .leading, spacing: 1) {
                    Text(i.name).font(.bBody.weight(.medium)).lineLimit(1).truncationMode(.middle)
                    Text(i.detail).font(.bCaption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                }
                Spacer(minLength: 8)
                Text(i.bytes > 0 ? i.bytes.bytesString : "").font(.bBody).monospacedDigit()
            }.padding(.horizontal, 16).padding(.vertical, 8).background(on ? Brand.primaryTint : .clear).contentShape(Rectangle())
        }.buttonStyle(.plain).overlay(alignment: .top) { Divider() }
    }

    private var bar: some View {
        let sel = chosen()
        return HStack(spacing: 10) {
            Button { Task { await refresh() } } label: { Label("Refresh", systemImage: "arrow.clockwise") }.disabled(running || loading)
            Spacer()
            Text(sel.isEmpty ? "Choose what to remove" : "\(sel.count) selected · \(bytes(sel))").font(.bCaption).foregroundStyle(.secondary).monospacedDigit()
            if running { ProgressView().controlSize(.small) }
            Button("Remove \(sel.isEmpty ? "" : bytes(sel))") { confirm = true }.buttonStyle(.brandProminent).disabled(sel.isEmpty || running)
        }.padding(.horizontal, 24).padding(.vertical, 10).background(.bar).overlay(alignment: .top) { Divider() }
    }

    private func refresh() async {
        loading = true
        let r = await Task.detached { (DockerCLI.usage(), DockerCLI.removable()) }.value
        rows = r.0.rows; error = r.0.error; loading = false
        var found = r.1
        let cache = DockerCLI.parseBytes(r.0.rows.first { $0.type == "Build Cache" }?.reclaimable ?? "")
        if cache > 0 { found.append(DockerCLI.Item(id: "builder", kind: .builder, name: "Build cache", detail: "Everything Docker saved from past builds", bytes: cache)) }
        items = found
        picked = picked.intersection(Set(items.map(\.id)))
        if picked.isEmpty { picked = Set(items.filter { !$0.kind.dangerous }.map(\.id)) }   // volumes are never ticked for you
    }

    private func run() {
        let sel = chosen(); running = true
        Task {
            let out = await Task.detached { DockerCLI.remove(sel) }.value
            log = out; running = false; picked = []
            await refresh()
        }
    }
}
