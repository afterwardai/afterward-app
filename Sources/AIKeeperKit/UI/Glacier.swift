import SwiftUI

// Glacier: the app's design language. Icy white (and a deep slate at night), jelly colours, one lantern.
// Surfaces are flat with a hairline; only what floats gets a shadow; motion explains a cause and respects Reduce Motion.

// MARK: Colours

extension Brand {
    static let mint = Color.dynamic(light: 0x2FD8B0, dark: 0x3EE6BE)
    static let lilac = Color.dynamic(light: 0xB39DFF, dark: 0xC3B1FF)
    static let peach = Color.dynamic(light: 0xFF9F84, dark: 0xFFAE97)
    static let periwinkle = Color.dynamic(light: 0x6C7BFF, dark: 0x8491FF)
    static let indigo = Color.dynamic(light: 0x5865F2, dark: 0x7480FF)
    static let sky = Color.dynamic(light: 0x5CC8FF, dark: 0x72D2FF)
    static let pink = Color.dynamic(light: 0xFF8FCF, dark: 0xFFA3D8)
    static let slate = Color.dynamic(light: 0xAAB0C4, dark: 0x8A91A8)
}

// MARK: Elevation. Flat by default; sm, md and lg are the only shadows in the app.

enum Elevation {
    case flat, raised, floating
}

private struct ElevationStyle<S: InsettableShape>: ViewModifier {
    let shape: S
    let level: Elevation
    func body(content: Content) -> some View {
        switch level {
        case .flat:
            content.overlay(shape.strokeBorder(Brand.edge, lineWidth: 1))
        case .raised:   // Beautiful sm: 0 2 3 -1 at 10%, 0 1 0 at 2%, and a ring at 8%
            content.overlay(shape.strokeBorder(Brand.edge, lineWidth: 1))
                .shadow(color: .black.opacity(0.10), radius: 1.5, y: 1.5).shadow(color: .black.opacity(0.02), radius: 0, y: 1)
        case .floating: // Beautiful md: six stacked layers at 6%, each twice the last
            content.overlay(shape.strokeBorder(Brand.edge, lineWidth: 1))
                .shadow(color: .black.opacity(0.06), radius: 0.5, y: 1).shadow(color: .black.opacity(0.06), radius: 1.5, y: 3)
                .shadow(color: .black.opacity(0.06), radius: 3, y: 6).shadow(color: .black.opacity(0.06), radius: 6, y: 12)
                .shadow(color: .black.opacity(0.06), radius: 12, y: 24)
        }
    }
}

extension View {
    /// A surface at one of three levels. Use `.flat` for cards and rows, `.raised` for the selected item, `.floating` for popovers and sheets.
    func surface(_ fill: Color = Brand.card, radius: CGFloat = 20, _ level: Elevation = .flat) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        return background(shape.fill(fill)).modifier(ElevationStyle(shape: shape, level: level))
    }
}

// MARK: Jelly: a glossy fill that reads as a soft object

struct JellyFill<S: InsettableShape>: View {
    let shape: S
    var tint: Color
    var body: some View {
        shape.fill(LinearGradient(colors: [tint.opacity(0.78), tint], startPoint: .top, endPoint: .bottom))
            .overlay(shape.fill(LinearGradient(colors: [.white.opacity(0.42), .white.opacity(0)], startPoint: .top, endPoint: .center)))
            .overlay(shape.strokeBorder(LinearGradient(colors: [.white.opacity(0.55), .white.opacity(0.05)], startPoint: .top, endPoint: .bottom), lineWidth: 1))
    }
}

/// An icon that says what the thing is: a glossy rounded square with a white SF Symbol.
struct GlyphTile: View {
    let symbol: String
    var tint: Color = Brand.periwinkle
    var size: CGFloat = 32
    var body: some View {
        JellyFill(shape: RoundedRectangle(cornerRadius: size * 0.3, style: .continuous), tint: tint)
            .frame(width: size, height: size)
            .overlay(Image(systemName: symbol).font(.system(size: size * 0.46, weight: .semibold)).foregroundStyle(.white))
            .accessibilityHidden(true)
    }
}

/// A bar for a share of something: a glossy capsule on a quiet track. Grows in once.
struct JellyBar: View {
    var fraction: Double
    var tint: Color = Brand.periwinkle
    var height: CGFloat = 8
    @State private var shown = false
    @Environment(\.accessibilityReduceMotion) private var reduce
    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(Color.primary.opacity(0.07))
                JellyFill(shape: Capsule(), tint: tint).frame(width: max(height, g.size.width * min(max(fraction, 0), 1)) * (shown ? 1 : 0.001), alignment: .leading)
            }
        }
        .frame(height: height)
        .onAppear { if reduce { shown = true } else { withAnimation(Motion.out(0.8).delay(0.25)) { shown = true } } }
    }
}

// MARK: Motion

enum Motion {
    /// Things arriving: cubic-bezier(.22, 1, .36, 1).
    static func out(_ d: Double = 0.5) -> Animation { .timingCurve(0.22, 1, 0.36, 1, duration: d) }
    /// Small things that confirm: ticks, toggles, a pressed lantern.
    static let spring = Animation.spring(response: 0.32, dampingFraction: 0.62)
}

/// The one orchestrated moment when a screen opens: rise 14pt and fade in, staggered by 70ms.
private struct Reveal: ViewModifier {
    let index: Int
    @State private var shown = false
    @Environment(\.accessibilityReduceMotion) private var reduce
    func body(content: Content) -> some View {
        content
            .opacity(shown || reduce ? 1 : 0)
            .offset(y: shown || reduce ? 0 : 14)
            .scaleEffect(shown || reduce ? 1 : 0.985)
            .onAppear { guard !shown else { return }; withAnimation(Motion.out(0.6).delay(0.08 + 0.07 * Double(index))) { shown = true } }
    }
}
extension View { func reveal(_ index: Int = 0) -> some View { modifier(Reveal(index: index)) } }

/// A dot that pulses while something is live. Only live things loop.
struct LiveDot: View {
    var color: Color
    var live = true
    @State private var ping = false
    @Environment(\.accessibilityReduceMotion) private var reduce
    var body: some View {
        ZStack {
            if live && !reduce { Circle().fill(color.opacity(0.45)).frame(width: 8, height: 8).scaleEffect(ping ? 2.3 : 1).opacity(ping ? 0 : 1) }
            Circle().fill(color).frame(width: 8, height: 8)
        }
        .frame(width: 16, height: 16)
        .onAppear { if live && !reduce { withAnimation(.easeOut(duration: 1.9).repeatForever(autoreverses: false)) { ping = true } } }
    }
}

// MARK: The lantern

/// The one primary action on a screen. A glowing orb that breathes while there is something safe to do.
struct LanternButton: View {
    var title: String
    var size: CGFloat = 52
    var glowing = true
    var action: () -> Void
    @State private var breathe = false
    @Environment(\.accessibilityReduceMotion) private var reduce
    @Environment(\.isEnabled) private var enabled
    var body: some View {
        Button(action: action) {
            ZStack {
                Circle().fill(RadialGradient(colors: [Color(red: 0.86, green: 0.88, blue: 1), Brand.periwinkle, Color(red: 0.23, green: 0.27, blue: 0.88)],
                                             center: UnitPoint(x: 0.36, y: 0.28), startRadius: 0, endRadius: size * 0.75))
                Circle().fill(LinearGradient(colors: [.white.opacity(0.55), .clear], startPoint: .top, endPoint: .center)).padding(size * 0.07).blur(radius: 1)
                Circle().strokeBorder(.white.opacity(0.35), lineWidth: 1)
                if size >= 80 { Text(title).font(.system(size: size * 0.15, weight: .semibold)).foregroundStyle(.white) }
            }
            .frame(width: size, height: size)
            .shadow(color: Brand.periwinkle.opacity(glowing && enabled ? (breathe ? 0.75 : 0.5) : 0.2), radius: breathe ? size * 0.22 : size * 0.15, y: size * 0.1)
            .grayscale(enabled ? 0 : 1)
        }
        .buttonStyle(LanternStyle())
        .onAppear { if glowing && !reduce { withAnimation(.easeInOut(duration: 1.7).repeatForever(autoreverses: true)) { breathe = true } } }
        .accessibilityLabel(title)
    }
}

private struct LanternStyle: ButtonStyle {
    @State private var hover = false
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? 0.94 : hover ? 1.05 : 1)
            .animation(Motion.spring, value: configuration.isPressed)
            .animation(Motion.spring, value: hover)
            .onHover { hover = $0 }
    }
}

// MARK: A tinted card

/// A summary card: icon and name on one line, one big number, one line of context, and a small picture of the data along the bottom.
/// Flat white with a hairline. The colour lives in the glossy icon and the data, never in a wash behind them.
struct TintCard<Footer: View>: View {
    var title: String
    var symbol: String
    var tint: Color
    var value: String
    var note: String
    var chip: (text: String, color: Color)? = nil
    var height: CGFloat = 196
    @ViewBuilder var footer: Footer
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                GlyphTile(symbol: symbol, tint: tint, size: 30)
                Text(title).font(.brand(14, .semibold))
                Spacer(minLength: 6)
                if let chip {
                    Text(chip.text).font(.brand(11.5, .semibold)).foregroundStyle(chip.color)
                        .padding(.horizontal, 9).padding(.vertical, 4).background(chip.color.opacity(0.14), in: Capsule())
                }
            }
            Spacer(minLength: 8)
            Text(value).font(.system(size: 34, weight: .medium)).tracking(-0.8).monospacedDigit().contentTransition(.numericText()).lineLimit(1).minimumScaleFactor(0.7)
            Text(note).font(.bCallout).foregroundStyle(.secondary).lineLimit(1).padding(.top, 1)
            footer.frame(height: 46, alignment: .bottom).padding(.top, 10)
        }
        .padding(18).frame(height: height)
        .surface(Brand.card, radius: 24)
    }
}
