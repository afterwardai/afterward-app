import SwiftUI
import AppKit

/// The real logos of the tools Afterward works with. One-colour marks are tinted to match the surrounding text (light, dark and
/// the selected sidebar row); full colour app icons are shown as they are. Anything without a logo falls back to an SF Symbol.
enum ToolLogo {
    /// A decoded mark: the image, and whether the app may tint it (a one-colour mark) rather than show it as drawn.
    typealias Entry = (image: NSImage, template: Bool)
    /// Every decoded logo, by id. Guarded by `lock`: `image(_:)` is called from SwiftUI view bodies, which can run on
    /// more than one thread, and two unsynchronised writes to a Swift Dictionary corrupt its storage — that does not
    /// fail gracefully, it raises `unrecognized selector sent to instance` from inside `Dictionary.setValue` and takes
    /// the process down. A lock (not `@MainActor`) keeps the call site usable from wherever a view happens to render.
    private static let lock = NSLock()
    private nonisolated(unsafe) static var cache: [String: Entry] = [:]

    static func image(_ id: String) -> Entry? {
        lock.lock()
        if let hit = cache[id] { lock.unlock(); return hit }
        lock.unlock()
        // Decode outside the lock: base64 + image decoding is the expensive part and must not serialise other readers.
        guard let entry = ToolLogoData.all[id], let data = Data(base64Encoded: entry.png), let img = NSImage(data: data) else { return nil }
        img.isTemplate = entry.template
        let value: Entry = (img, entry.template)
        lock.lock()
        // Re-check: a concurrent caller may have decoded the same id while this one was outside the lock. The stored
        // image wins so every caller shares one instance (isTemplate is per-instance state the UI relies on).
        if let existing = cache[id] { lock.unlock(); return existing }
        cache[id] = value
        lock.unlock()
        return value
    }
}

extension Source {
    /// The id of this tool's logo, if it has one.
    var logoID: String? {
        switch self {
        case .claude: "claude"
        case .conductor: "conductor"
        case .git: "git"
        case .codex: "codex"
        case .superset: "superset"
        case .pi: "pi"
        case .zcode: "zcode"
        case .dev: nil
        }
    }
}

extension AgentKind {
    /// The logo id for this kind: the mark we would like to show, and `nil` when no mark is bundled.
    ///
    /// Several of these tools have no freely licensed logo (Charm's Crush, Factory Droid, Oh My Pi, Roo, Kilo, Continue
    /// and OpenClaw are not in Simple Icons and their own icons are proprietary), so the row falls back to `symbol`
    /// instead. Resolving against `ToolLogoData` here rather than at the call site keeps one rule in one place: a kind
    /// either has a real mark or it does not, and the UI never asks for a logo that cannot be drawn.
    var logoID: String? {
        guard let wanted = wantedLogoID, ToolLogoData.all[wanted] != nil else { return nil }
        return wanted
    }

    /// The id this kind's mark would have if one were bundled. Not for display: use `logoID`.
    private var wantedLogoID: String? {
        switch self {
        case .claude: "claude"
        case .codex: "codex"
        case .gemini: "gemini"
        case .aider: "aider"
        case .cursor: "cursor"
        case .opencode: "opencode"
        case .pi: "pi"
        case .zcode: "zcode"
        case .goose: "goose"
        case .copilot: "copilot"
        case .deepseek: "deepseek"
        case .cline: "cline"
        case .omp: "omp"
        case .factory: "factory"
        case .crush: "crush"
        case .openhands: "openhands"
        case .zed: "zed"
        case .qwen: "qwen"
        case .kimi: "kimi"
        case .openclaw: "openclaw"
        case .roo: "roo"
        case .kilo: "kilo"
        case .continueAgent: "continue"
        case .mcp: nil
        }
    }
}

struct ToolIcon: View {
    let id: String?
    var fallback = "square.dashed"
    var size: CGFloat = 16

    var body: some View {
        Group {
            if let id, let logo = ToolLogo.image(id) {
                if logo.template {
                    Image(nsImage: logo.image).renderingMode(.template).resizable().scaledToFit().padding(size * 0.06)
                } else {
                    Image(nsImage: logo.image).resizable().scaledToFit().clipShape(RoundedRectangle(cornerRadius: size * 0.22, style: .continuous))
                }
            } else {
                Image(systemName: fallback).resizable().scaledToFit().padding(size * 0.1)
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// The lab behind a model, read from its name, so a model table can show the maker's mark.
enum ModelLogo {
    static func id(for model: String) -> String? {
        let m = model.lowercased()
        let table: [(String, String)] = [("claude", "claude"), ("opus", "claude"), ("sonnet", "claude"), ("haiku", "claude"), ("gpt", "openai"), ("codex", "openai"), ("o1", "openai"), ("o3", "openai"), ("o4", "openai"),
                                         ("gemini", "gemini"), ("gemma", "gemini"), ("llama", "meta"), ("mistral", "mistral"), ("codestral", "mistral"), ("deepseek", "deepseek"), ("qwen", "qwen"),
                                         ("grok", "grok"), ("kimi", "kimi"), ("moonshot", "kimi"), ("glm", "zhipu"), ("minimax", "minimax"), ("ollama", "ollama")]
        return table.first { m.contains($0.0) }?.1
    }
}
