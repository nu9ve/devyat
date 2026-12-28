import AppKit
import Nu9veTheme
import SwiftUI

// The overlays wear the theme of Apariencia (nu9ve-theme-v1): its colours, its type, its shapes and, for each
// skin, a way in and out of its era. Cristal is Liquid Glass with the sweep in the accent's colours; Terminal is a
// phosphor scan from the top over a green screen; Macintosh opens with zoom rects over a 1-bit gray pattern;
// Windows 9x wipes in with its title-bar gradient over the gray of «Apagar el equipo»; Gótico is a slow crimson
// tide over a darkened, blurred screen. Read once each time an overlay opens.

/// How the wave crosses the screen in one skin; pure, for the tests.
struct SweepStyle: Equatable {
    enum Shape: Equatable {
        /// A ring out of the point (the bubble).
        case ring
        /// A straight band in from one side, crossing the screen in the direction given (unit vector, y up).
        case band(dx: Double, dy: Double)
    }

    var shape = Shape.ring
    /// The front, the crest and the wake, sRGB 0…1.
    var front = ThemeColor(0.6, 0.9, 1)
    var core = ThemeColor(0.1, 0.6, 1)
    var wake = ThemeColor(0.35, 0.25, 0.95)
    /// How strong the wake and the pale line at the front are.
    var wakeStrength = 0.45
    var line = 0.55
    /// How far the screen is pushed along the crest (a lens), 0 for a flat era.
    var bend = 0.5
    /// Hard edges and flat colour, for the 1-bit and 9x eras.
    var hard = false
    /// The screen behind: blur (points), darkening, the 50 % gray pattern, and a phosphor tint with scanlines.
    var blur: CGFloat = 11
    var dim = 0.2
    var dither = false
    var phosphor: ThemeColor?
    /// How long the crest takes to cross (s).
    var run = 0.95
    /// How far the screen leans in before (0: not at all).
    var lean = 0.28
    /// How far the front strays from a circle or a line (a crystal), its light around it, and the colours it splits.
    var wobble = 0.0
    var bloom = 0.0
    var prism = 0.0
    /// The screen behind made into an era's picture: big pixels (points), gray, and the hard grays of 1 bit.
    var pixelate: CGFloat = 0
    var gray = false
    var oneBit = false
}

/// How the bubble comes in and goes, in each era.
enum OverlayEntrance {
    /// Cristal: rises from 80 % on the glass spring; its words blur away and it bursts.
    case spring
    /// Macintosh: outlines zoom out of the point, then the window is there.
    case zoomRects
    /// Terminal: a line that opens into the screen, and closes into a line.
    case crt
    /// Windows 9x: there at once, gone at once.
    case instant
    /// Gótico: looms from a little larger, slowly, and fades.
    case loom
}

struct OverlayTheme {
    let palette: StalkerPalette
    var skin: ThemeSkin { palette.skin }

    /// The theme chosen in Apariencia, as the overlays wear it now.
    @MainActor static func current() -> OverlayTheme {
        let dark = NSApp?.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        return OverlayTheme(palette: StalkerPalette(ThemeStore.record, systemDark: dark))
    }

    var entrance: OverlayEntrance {
        switch skin {
        case .glass: .spring
        case .classicMac: .zoomRects
        case .terminal: .crt
        case .win9x: .instant
        case .gothic: .loom
        }
    }

    var sweep: SweepStyle { Self.sweep(skin: skin, roles: palette.roles) }

    static func sweep(skin: ThemeSkin, roles: ThemeRoles) -> SweepStyle {
        let accent = roles.accent
        var style = SweepStyle()
        switch skin {
        case .glass:
            // The accent at the crest, paler at the front, its neighbour hue deeper in the wake.
            let (hue, saturation, value) = accent.hsv
            style.front = accent.mixed(with: .white, amount: 0.55)
            style.core = accent
            style.wake = ThemeColor.hsv((hue + 0.08).truncatingRemainder(dividingBy: 1), min(1, saturation * 1.1), value * 0.7)
            style.dim = roles.dark ? 0.2 : 0.1
            style.line = 0.35
            style.wobble = 0.09
            style.bloom = 0.55
            style.prism = 0.35
        case .terminal:
            let phosphor = roles.accentText
            style.shape = .band(dx: 0, dy: -1)
            style.front = phosphor.mixed(with: .white, amount: 0.6)
            style.core = phosphor
            style.wake = phosphor.mixed(with: .black, amount: 0.65)
            style.wakeStrength = 0.6
            style.line = 0.9
            style.bend = 0.15
            style.blur = 5
            style.dim = 0.5
            style.pixelate = 6
            style.phosphor = phosphor
            style.run = 0.7
            style.lean = 0
            style.bloom = 0.5
        case .classicMac:
            style.front = .white
            style.core = .black
            style.wake = .black
            style.wakeStrength = 0
            style.line = 1
            style.bend = 0
            style.hard = true
            style.blur = 6
            style.dim = 0
            style.pixelate = 3
            style.oneBit = true
            style.dither = true
            style.run = 0.6
            style.lean = 0
        case .win9x:
            style.shape = .band(dx: 1, dy: 0)
            style.front = accent.mixed(with: .white, amount: 0.45)
            style.core = accent
            style.wake = accent.mixed(with: .black, amount: 0.2)
            style.wakeStrength = 0.7
            style.line = 0
            style.bend = 0
            style.hard = true
            style.blur = 7
            style.dim = 0.2
            style.gray = true
            style.dither = true
            style.run = 0.7
            style.lean = 0
        case .gothic:
            style.front = accent.mixed(with: .white, amount: 0.35)
            style.core = accent
            style.wake = accent.mixed(with: .black, amount: 0.7)
            style.wakeStrength = 0.7
            style.line = 0.3
            style.bend = 0.7
            style.blur = 14
            style.dim = 0.45
            style.run = 1.25
            style.lean = 0.35
            style.wobble = 0.05
            style.bloom = 0.35
        }
        return style
    }

    // MARK: Look

    var glass: Bool { skin == .glass }
    var ink: Color { palette.ink }
    var muted: Color { palette.muted }
    /// The waveform and the live mark: red glass in Cristal, the theme's accent elsewhere.
    var signal: Color { glass ? .red : palette.accentText }
    var live: Color { glass ? .red : palette.danger }
    /// The camera guide's outline.
    var outline: Color {
        switch skin {
        case .glass: .white.opacity(0.95)
        case .classicMac, .win9x: palette.ink
        case .terminal, .gothic: palette.accentText
        }
    }
    var dash: [CGFloat] {
        switch skin {
        case .glass, .gothic: [8, 6]
        case .classicMac: [4, 4]
        case .win9x: [1, 1]
        case .terminal: [2, 4]
        }
    }

    /// The bubble's corners; the era's own elsewhere.
    var bubbleRadius: CGFloat { glass ? 32 : CGFloat(skin.panelRadius) }
    var capsule: AnyShape { glass ? AnyShape(Capsule()) : AnyShape(RoundedRectangle(cornerRadius: CGFloat(skin.controlRadius), style: .continuous)) }

    func title(_ size: CGFloat) -> Font { glass ? .system(size: size, weight: .semibold, design: .rounded) : palette.display(size) }
    func body(_ size: CGFloat, weight: Font.Weight = .regular) -> Font {
        switch skin {
        case .glass: .system(size: size, weight: weight, design: .rounded)
        case .terminal: .system(size: size - 1, weight: weight, design: .monospaced)
        case .classicMac: .custom("Geneva", size: size - 1)
        case .win9x: .custom("Tahoma", size: size - 1)
        case .gothic: .system(size: size, weight: weight, design: .serif)
        }
    }
}

extension View {
    /// The surface an overlay wears: Liquid Glass in Cristal, the era's panel in the others.
    @ViewBuilder func overlaySurface<S: Shape>(_ theme: OverlayTheme, in shape: S) -> some View {
        let palette = theme.palette
        switch theme.skin {
        case .glass:
            self.overlayGlass(in: shape)
        case .terminal:
            self.background(palette.canvas.opacity(0.94), in: shape)
                .overlay(shape.stroke(palette.accentText, lineWidth: 1))
        case .classicMac:
            self.background(palette.surface, in: shape)
                .overlay(shape.stroke(palette.ink, lineWidth: 1))
                .background(shape.fill(palette.ink).offset(x: 2, y: 2))
        case .win9x:
            self.background(palette.surface, in: shape)
                .overlay(shape.stroke(Color.black.opacity(0.55), lineWidth: 1).offset(x: 0.5, y: 0.5))
                .overlay(shape.stroke(Color.white.opacity(0.9), lineWidth: 1).offset(x: -0.5, y: -0.5))
        case .gothic:
            self.background(palette.canvas.opacity(0.95), in: shape)
                .overlay(shape.stroke(palette.accentText, lineWidth: 1.5))
                .overlay(shape.stroke(palette.accentText.opacity(0.55), lineWidth: 1).padding(4))
        }
    }
}

/// Macintosh's zoom rects: four outlines growing out of the middle (or shrinking into it), one after another.
struct ZoomRects: Shape {
    var progress: CGFloat
    var animatableData: CGFloat {
        get { progress }
        set { progress = newValue }
    }

    func path(in rect: CGRect) -> Path {
        var path = Path()
        for step in 0..<4 {
            let p = min(1, max(0, progress * 1.6 - CGFloat(step) * 0.2))
            guard p > 0, p < 1 else { continue }
            path.addRect(CGRect(x: rect.midX - rect.width * p / 2, y: rect.midY - rect.height * p / 2,
                                width: rect.width * p, height: rect.height * p))
        }
        return path
    }
}
