import SwiftUI

// Colors and small markers shared by every page: the agent palette, status tones, tags and dots.

enum AgentColor {
    static let claude = Color.dynamic(light: 0x5B6CFF, dark: 0x8491FF)
    static let codex = Color.dynamic(light: 0x1FBE98, dark: 0x3EE6BE)
    static let conductor = Color.dynamic(light: 0x9B7CF5, dark: 0xC3B1FF)
    static let superset = Color.dynamic(light: 0xFF6FBF, dark: 0xFFA3D8)
    static let pi = Color.dynamic(light: 0x9AA1B5, dark: 0x9AA1B5)
    static let good = Color.dynamic(light: 0x0E8F72, dark: 0x3EE6BE)
    static func of(_ name: String) -> Color {
        switch name.lowercased() {
        case "claude", "claude code": claude
        case "codex": codex
        case "conductor": conductor
        case "superset": superset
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
