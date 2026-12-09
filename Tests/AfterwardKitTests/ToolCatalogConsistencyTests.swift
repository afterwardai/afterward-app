import Foundation
import Testing
@testable import AfterwardKit

/// The catalog, the enums and the adapter registry have to agree, because each one is edited separately when a tool is
/// added: a `ToolSpec` in `ToolCatalog`, a case in `AgentTool` (spend) and-or `AgentKind` (running processes), and an
/// `AgentAdapter` for anything that reads a transcript. Miss one and the tool is silently invisible — it never shows in
/// onboarding, its sessions never load, or its rows are dropped from the charts — while everything still compiles.
@Suite("Catalog and adapters stay consistent", .serialized)
struct ToolCatalogConsistencyTests {
    @Test func everyToolIDIsUnique() {
        let ids = ToolCatalog.all.map(\.id)
        let duplicates = ids.filter { candidate in ids.filter { $0 == candidate }.count > 1 }
        #expect(ids.count == Set(ids).count, "duplicate tool id: \(duplicates)")
    }

    @Test func everyToolHasANameAndABlurb() {
        for spec in ToolCatalog.all {
            #expect(!spec.name.isEmpty, "\(spec.id) has no name")
            #expect(!spec.blurb.isEmpty, "\(spec.id) has no blurb")
            #expect(!spec.symbol.isEmpty, "\(spec.id) has no fallback symbol")
        }
    }

    @Test func displayNamesAreUnique() {
        let names = ToolCatalog.all.map(\.name)
        #expect(names.count == Set(names).count, "two tools share a display name, which reads as a bug in Settings")
    }

    /// Every agent the chart can stack a column for must be a tool the user can turn on.
    @Test func everyAgentToolIsInTheCatalog() {
        for tool in AgentTool.allCases {
            #expect(ToolCatalog.spec(tool.toolID) != nil, "AgentTool.\(tool) has toolID '\(tool.toolID)' with no ToolCatalog entry")
        }
    }

    /// `AgentTool.toolID` is hand-written per case so the display name can differ from the id. If a case is added and the
    /// switch is not extended the compiler catches it; what it cannot catch is a typo that does not match the catalog.
    @Test func agentToolIDsAreDistinct() {
        let ids = AgentTool.allCases.map(\.toolID)
        #expect(ids.count == Set(ids).count, "two AgentTool cases share a toolID: \(ids)")
    }

    /// Every kind of process we can recognise must map back to a tool, or its rows are filtered out of the Agents page.
    @Test func everyAgentKindIsInTheCatalog() {
        for kind in AgentKind.allCases {
            guard let id = kind.toolID else { continue }   // only MCP servers have no tool
            #expect(ToolCatalog.spec(id) != nil, "AgentKind.\(kind) has toolID '\(id)' with no ToolCatalog entry")
        }
    }

    /// A tool that reads transcripts must be in the catalog, otherwise it is never offered to the user and the Sessions
    /// page looks broken for it. The `usage` flag is deliberately NOT asserted here: an adapter only promises sessions,
    /// and some agents write no tokens to disk (Cline, Oh My Pi, Crush), so `usage: false` with a working adapter is a
    /// truthful combination.
    @Test func everyAdapterIsInTheCatalog() {
        for adapter in AgentAdapters.all {
            #expect(ToolCatalog.spec(adapter.id) != nil,
                    "adapter '\(adapter.id)' has no ToolCatalog entry, so the user can never enable it")
        }
    }

    /// Adapter ids double as `ToolSettings` keys. Two adapters with one id would silently overwrite each other's cache.
    @Test func adapterIDsAreUnique() {
        // An explicit closure rather than a key path: `\.id` over `[any AgentAdapter.Type]` crashes swift-frontend
        // 6.3.1 in silgen for this test file (ASTLoweringRequest → SILGenFunction::emitRValueAsSingleValue).
        let ids: [String] = AgentAdapters.all.map { adapter in adapter.id }
        #expect(ids.count == Set(ids).count, "duplicate adapter id: \(ids)")
    }

    /// Agents that report spend come either from a built-in parser in `UsageParser.load()` or from an adapter. If a tool
    /// is marked `usage: true` and has neither, the Spend page will always be empty for it.
    @Test func everySpendToolHasAParser() {
        // Claude, Codex and Pi are parsed inline by `UsageParser.load()` rather than through an adapter.
        let builtIn: Set<String> = ["claude", "codex", "pi"]
        // A loop rather than `map(\.id)`: the key path over `[any AgentAdapter.Type]` crashes swift-frontend 6.3.1 in
        // silgen for this file (see `adapterIDsAreUnique`). Building the set explicitly is the cheap workaround.
        var adapters = Set<String>()
        for adapter in AgentAdapters.all { adapters.insert(adapter.id) }
        for spec in ToolCatalog.all where spec.usage {
            #expect(builtIn.contains(spec.id) || adapters.contains(spec.id),
                    "'\(spec.id)' is marked usage: true but nothing parses it (no adapter, not a built-in)")
        }
    }

    /// Every adapter that reads its store must be a real directory or file we can actually reach. A typo in a path is
    /// invisible at runtime — the adapter just returns nothing forever.
    @Test func everyAdapterPathLooksAbsolute() {
        for adapter in AgentAdapters.all {
            guard let path = adapter.signaturePath else { continue }
            #expect(path.hasPrefix("/"), "adapter '\(adapter.id)' signaturePath is not absolute: \(path)")
        }
    }

    /// Tools are added in app updates, so a user who already onboarded must still see the new ones switched on. That is
    /// what `ToolSettings.enabled` promises: absent from the stored list, but never shown to the user, means on.
    @Test func aToolAddedAfterOnboardingDefaultsToOn() {
        let defaults = UserDefaults.standard
        let enabledKey = ToolSettings.enabledKey, seenKey = ToolSettings.seenKey
        let savedEnabled = defaults.stringArray(forKey: enabledKey), savedSeen = defaults.stringArray(forKey: seenKey)
        defer {
            defaults.set(savedEnabled, forKey: enabledKey)
            defaults.set(savedSeen, forKey: seenKey)
        }
        // A user from a previous version: they confirmed a list with Claude in it, and nothing else has ever been shown.
        defaults.set(["claude"], forKey: enabledKey)
        defaults.set(["claude"], forKey: seenKey)
        let newcomer = ToolCatalog.all.map(\.id).first { $0 != "claude" }!
        #expect(ToolSettings.enabled(newcomer), "a tool added after onboarding must default to on")
        #expect(ToolSettings.enabled("claude"))
    }

    /// The reverse promise: a tool the user was shown and switched off stays off.
    @Test func aToolTheUserSwitchedOffStaysOff() {
        let defaults = UserDefaults.standard
        let enabledKey = ToolSettings.enabledKey, seenKey = ToolSettings.seenKey
        let savedEnabled = defaults.stringArray(forKey: enabledKey), savedSeen = defaults.stringArray(forKey: seenKey)
        defer {
            defaults.set(savedEnabled, forKey: enabledKey)
            defaults.set(savedSeen, forKey: seenKey)
        }
        defaults.set(["claude"], forKey: enabledKey)
        defaults.set(["claude", "codex"], forKey: seenKey)
        #expect(!ToolSettings.enabled("codex"), "a tool the user was offered and left unticked must stay off")
    }
}

/// Logos are embedded as base64 so the app ships nothing alongside the binary. A malformed entry is invisible until the
/// tool happens to be detected, which makes it easy to ship — so every bundled mark is decoded once here.
@Suite("Bundled tool logos decode")
struct ToolLogoDataTests {
    @Test func everyBundledLogoIsAPNGThatDecodes() {
        #expect(!ToolLogoData.all.isEmpty)
        for (id, entry) in ToolLogoData.all {
            guard let data = Data(base64Encoded: entry.png) else {
                Issue.record("logo '\(id)' is not valid base64")
                continue
            }
            // PNG magic: the app decodes with NSImage, which would accept other formats, but the generator only ever
            // writes PNG and a wrong format here means the asset pipeline is broken.
            #expect(data.starts(with: [0x89, 0x50, 0x4E, 0x47]), "logo '\(id)' is not a PNG")
            #expect(!entry.template || entry.png.count > 0)
        }
    }

    /// Every tool that claims a logo id must resolve to one, or the UI quietly falls back to a generic symbol and the
    /// row looks unfinished.
    @Test func everyToolLogoIDResolves() {
        for spec in ToolCatalog.all {
            guard ToolLogoData.all[spec.id] != nil else { continue }
            #expect(ToolLogo.image(spec.id) != nil, "logo '\(spec.id)' is embedded but does not decode into an image")
        }
    }

    /// The agent rows ask for a logo through `AgentKind.logoID`; a non-nil id with no bundled mark would render as a
    /// blank tile. Either the mark exists, or logoID must be nil so the SF Symbol fallback draws.
    @Test func agentKindLogoIDsPointAtBundledMarks() {
        for kind in AgentKind.allCases {
            guard let id = kind.logoID else { continue }
            #expect(ToolLogoData.all[id] != nil, "AgentKind.\(kind) asks for logo '\(id)' but no such mark is bundled")
            #expect(ToolLogo.image(id) != nil, "AgentKind.\(kind) resolves logo '\(id)' but it does not decode")
        }
    }

    /// A kind either has a real mark or it does not. The test above proves the positive case; this one proves that a
    /// kind with no bundled mark reports nil rather than a name that silently fails to draw.
    @Test func aKindWithoutABundledMarkFallsBackToItsSymbol() {
        // Every kind must either resolve a bundled mark or be one of the documented fallbacks. If a new agent is added
        // with no logo, it belongs in this set — that is the point of the assertion.
        let knownFallbacks: Set<AgentKind> = [.mcp, .omp, .factory, .crush, .openhands, .openclaw, .roo, .kilo, .continueAgent]
        for kind in AgentKind.allCases where kind.logoID == nil {
            #expect(knownFallbacks.contains(kind),
                    "AgentKind.\(kind) has no bundled logo and is not a documented fallback; bundle a mark or add it here")
        }
        for kind in knownFallbacks where kind != .mcp {
            #expect(kind.logoID == nil, "AgentKind.\(kind) is listed as having no mark but resolves '\(kind.logoID ?? "")'")
        }
    }
}
