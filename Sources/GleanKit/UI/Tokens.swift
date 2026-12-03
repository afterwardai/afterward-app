import SwiftUI

// Colors and small markers shared by every page: the agent palette, status tones, tags and dots.

enum AgentColor {
    static let claude = Color.dynamic(light: 0x5B6CFF, dark: 0x8491FF)
    static let codex = Color.dynamic(light: 0x1FBE98, dark: 0x3EE6BE)
    static let conductor = Color.dynamic(light: 0x9B7CF5, dark: 0xC3B1FF)
    static let superset = Color.dynamic(light: 0xFF6FBF, dark: 0xFFA3D8)
    static let pi = Color.dynamic(light: 0x9AA1B5, dark: 0x9AA1B5)
    static let opencode = Color.dynamic(light: 0xFF4D8F, dark: 0xFF84B4)
    static let goose = Color.dynamic(light: 0x9C6A3C, dark: 0xD6A477)
    static let cursor = Color.dynamic(light: 0x18B4C7, dark: 0x4DD5E8)
    static let grok = Color.dynamic(light: 0x111111, dark: 0xEDEDED)         // xAI black
    static let gemini = Color.dynamic(light: 0x4285F4, dark: 0x74A4FF)       // Google blue
    static let aider = Color.dynamic(light: 0x7F5BFF, dark: 0xA996FF)        // purple
    static let copilot = Color.dynamic(light: 0x8957E5, dark: 0xB392F0)      // GitHub purple
    static let deepseek = Color.dynamic(light: 0x4D6BFE, dark: 0x8AA3FF)     // DeepSeek blue
    static let cline = Color.dynamic(light: 0xE8622E, dark: 0xFF9366)        // warm orange
    static let omp = Color.dynamic(light: 0x2E7D6B, dark: 0x5CC2AC)          // teal green
    static let factory = Color.dynamic(light: 0xC2571E, dark: 0xEE8B54)      // factory orange
    static let crush = Color.dynamic(light: 0xEF5A8B, dark: 0xFF8FB0)        // Charm pink
    static let good = Color.dynamic(light: 0x0E8F72, dark: 0x3EE6BE)
    static func of(_ name: String) -> Color {
        switch name.lowercased() {
        case "claude", "claude code": claude
        case "codex": codex
        case "conductor": conductor
        case "superset": superset
        case "opencode": opencode
        case "goose": goose
        case "cursor", "cursor agent": cursor
        case "grok": grok
        case "gemini", "gemini cli": gemini
        case "aider": aider
        case "copilot", "copilot cli": copilot
        case "deepseek", "deepseek harness": deepseek
        case "cline": cline
        case "omp", "oh my pi": omp
        case "factory", "factory droid": factory
        case "crush": crush
        default: pi
        }
    }
}

enum Tone { case blue, amber, red, violet, gray, green
    /// The glossy colour an icon tile takes for this tone.
    var jelly: Color {
        switch self {
        case .blue: Brand.periwinkle
        case .amber: Brand.peach
        case .red: Brand.pink
        case .violet: Brand.lilac
        case .gray: Brand.slate
        case .green: Brand.mint
        }
    }
    var fg: Color {
        switch self {
        case .blue: Brand.primaryText
        case .amber: Brand.reclaimText
        case .red: Brand.destructive
        case .violet: Brand.merged
        case .gray: Brand.mutedForeground
        case .green: AgentColor.good
        }
    }
    var bg: Color {
        switch self {
        case .blue: Brand.primaryTint
        case .amber: Brand.reclaimTint
        case .red: Brand.destructiveTint
        case .violet: Brand.merged.opacity(0.12)
        case .gray: Brand.muted
        case .green: AgentColor.good.opacity(0.14)
        }
    }
}

struct Tag: View {
    let text: String
    var tone: Tone = .gray
    var body: some View {
        Text(text).font(.brand(11, .medium)).lineLimit(1)
            .padding(.horizontal, 7).frame(height: 20)
            .background(tone.bg, in: RoundedRectangle(cornerRadius: 6, style: .continuous)).foregroundStyle(tone.fg)
    }
}

struct Dot: View {
    let tone: Tone
    var body: some View { Circle().fill(tone == .gray ? Brand.mutedForeground.opacity(0.4) : tone.fg).frame(width: 7, height: 7) }
}
