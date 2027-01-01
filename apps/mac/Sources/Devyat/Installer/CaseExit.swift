import SwiftUI

/// Stage supplies the cursor of the trimmed "open" voice. In both takes the two catches sound at 0.52
/// and 0.66 s, then the chord at 0.84 s. The remaining sound belongs to the opening, not to a timer.
struct CaseExit: View {
    let scene: AnyView
    let printed: Bool
    let seconds, duration: Double

    private var hit: Double { min(0.84, duration * 0.4) }
    private var tail: Double { min(1, max(0, (seconds - hit) / max(0.001, duration - hit))) }
    private func ease(_ value: Double) -> Double {
        let t = max(0, min(1, value))
        return t * t * (3 - 2 * t)
    }

    var body: some View {
        scene.overlay {
            Canvas { context, size in
                if printed { film(context, size, mask: false) }
                else { iris(context, size, mask: false) }
                focus(context)
            }
            .blendMode(.sourceAtop)
        }
        .compositingGroup()
        .brightness(seconds < hit ? 0 : (printed ? 0.09 : 0.22) * (1 - ease(tail / 0.095)))
        .mask {
            Canvas { context, size in
                if printed { film(context, size, mask: true) }
                else { iris(context, size, mask: true) }
            }
        }
    }

    /// A pair of focus marks catches the edges of the screen in time with the two clicks.
    private func focus(_ context: GraphicsContext) {
        let glow = ease(seconds / 0.12) * (1 - ease(tail / 0.10))
        guard glow > 0 else { return }
        for side in [-1.0, 1.0] {
            let lock = ease((seconds - (side < 0 ? 0.52 : 0.66)) / 0.12)
            let x = 381 + side * (252 - 10 * ease(seconds / 0.52) - 3 * lock)
            var marks = Path()
            for vertical in [-1.0, 1.0] {
                let y = 508 + vertical * (158 - 6 * lock)
                marks.addLines([CGPoint(x: x, y: y - vertical * 30), CGPoint(x: x, y: y), CGPoint(x: x - side * 36, y: y)])
            }
            let ink: Color = printed ? Color(rgb: 0xA81C14) : Color(rgb: 0xFF6049)
            context.stroke(marks, with: .color(ink.opacity(glow)), lineWidth: 2 + 2 * lock)
        }
    }

    /// Eight steel blades. The same rotating aperture cuts the whole window, even the handle and buttons.
    private func iris(_ context: GraphicsContext, _ size: CGSize, mask: Bool) {
        let window = CGRect(origin: .zero, size: size)
        guard tail > 0 else {
            if mask { context.fill(Path(window), with: .color(.white)) }
            return
        }
        let center = CGPoint(x: 381, y: 506), turn = 1 - pow(1 - tail, 2)
        let radius = 580 * pow(tail, 1.24), angle = -0.48 + 1.32 * turn
        func point(_ i: Int, _ r: Double, _ twist: Double = 0) -> CGPoint {
            let a = angle + Double(i) * .pi / 4 + twist
            return CGPoint(x: center.x + r * cos(a), y: center.y + r * sin(a))
        }
        if mask {
            var path = Path(window)
            path.addLines((0..<8).map { point($0, radius) })
            path.closeSubpath()
            context.fill(path, with: .color(.white), style: FillStyle(eoFill: true))
            return
        }
        let depth = 184 * ease(tail / 0.14)
        for i in 0..<8 {
            let a = point(i, radius), b = point(i + 1, radius)
            let c = point(i + 1, radius + depth, 0.42), d = point(i, radius + depth, 0.42)
            var blade = Path()
            blade.addLines([a, b, c, d])
            blade.closeSubpath()
            let steel = Gradient(colors: [Color(rgb: 0x101217), Color(rgb: 0x51565E), Color(rgb: 0x181A1D), .clear])
            context.fill(blade, with: .linearGradient(steel, startPoint: a, endPoint: d))
            var bevel = Path()
            bevel.addLines([d, a, b])
            context.stroke(bevel, with: .color(Color(rgb: 0xFFB45C).opacity(1 - tail)), lineWidth: 2)
        }
    }

    /// Five strips of perforated film, pulled up in sequence. The travel is shared with the paper mask.
    private func film(_ context: GraphicsContext, _ size: CGSize, mask: Bool) {
        let width = size.width / 5
        for i in 0..<5 {
            let x = Double(i) * width
            let travel = ease((tail - Double(i) * 0.085) / 0.66)
            let y = size.height * (1 - travel)
            guard y > 0 else { continue }
            let strip = CGRect(x: x, y: 0, width: width, height: y)
            if mask {
                context.fill(Path(strip), with: .color(.white))
                continue
            }
            let length = 195 * ease(travel * 4)
            guard length > 0 else { continue }
            var ink = context
            ink.clip(to: Path(strip))
            ink.translateBy(x: x, y: y - length)
            let paper = Color(rgb: 0xF0DFB8)
            let color = Color(rgb: [0xAF261B, 0x232019, 0x797B43][i % 3])
            ink.fill(Path(CGRect(x: 0, y: 0, width: width, height: length)), with: .color(color))
            for j in 0..<10 {
                for side in [7.0, width - 16] {
                    let hole = CGRect(x: side, y: 6 + 20 * Double(j), width: 9, height: 12)
                    ink.fill(Path(roundedRect: hole, cornerRadius: 2), with: .color(paper))
                }
            }
            let frame = CGRect(x: 23, y: 10, width: width - 46, height: 175)
            ink.stroke(Path(frame), with: .color(paper), lineWidth: 2)
            var rays = Path()
            for j in 0..<12 {
                let a = Double(j) * .pi / 6 + travel * 1.5
                func ray(_ r: Double) -> CGPoint { CGPoint(x: width / 2 + r * sin(a), y: 97 + r * cos(a)) }
                rays.addLines([ray(29), ray(44)])
            }
            ink.stroke(rays, with: .color(paper), lineWidth: 3)
            ink.fill(Path(ellipseIn: CGRect(x: width / 2 - 21, y: 76, width: 42, height: 42)), with: .color(paper))
        }
    }
}
