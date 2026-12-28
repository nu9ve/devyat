import Nu9veStage
import SwiftUI

/// The field case of the Windows Setup (apps/windows/Devyat.Setup/CaseScene.cs), with the same layers and measures: the
/// lamp and the meter follow the music, the latches shake with the beat while it installs, and at the end they spring
/// and the case opens. Here the lid really comes off: the drawing is cut at its seam, and light and sparks come out.
@MainActor
final class CaseScene {
    static let size = CGSize(width: 760, height: 770)
    /// The page, inside the case's window.
    static let page = CGRect(x: 144, y: 356, width: 474, height: 304)
    private static let box = CGRect(x: 43, y: 217, width: 673, height: 503)
    /// Where the lid meets the case, in the drawing.
    private static let seam = 298.0

    private struct Art { let handle, lid, body, closed, open, name: CGImage }
    private struct Spark { var x: Double, y: Double, vx: Double, vy: Double, age: Double, life: Double, size: Double }

    private let art: Art, printed: Bool
    private var spring = 0.0, speed = 0.0, latch = 0.0, latchSpeed = 0.0, sparks: [Spark] = [], owed = 0.0, dice = SystemRandomNumberGenerator()

    /// `printed`: the poster, in flat inks; without it, the steel case, where light adds up.
    static func painter(_ folder: URL, printed: Bool) -> StagePainter? {
        func layer(_ name: String) -> CGImage? { StageArt.layer(folder, name) }
        guard let handle = layer("asa"), let whole = layer("caja"), let closed = layer("broches"), let open = layer("abiertos"),
              let name = layer("nombre") else { return nil }
        let cut = ((seam - box.minY) / box.height * Double(whole.height)).rounded()
        guard let lid = whole.cropping(to: CGRect(x: 0, y: 0, width: Double(whole.width), height: cut)),
              let body = whole.cropping(to: CGRect(x: 0, y: cut, width: Double(whole.width), height: Double(whole.height) - cut)) else { return nil }
        let scene = CaseScene(Art(handle: handle, lid: lid, body: body, closed: closed, open: open, name: name), printed: printed)
        return { AnyView(scene.view($0)) }
    }
    private init(_ art: Art, printed: Bool) { (self.art, self.printed) = (art, printed) }

    /// How far the lid comes off, in points: it breathes with the music once open.
    private func lift(_ frame: StageFrame) -> Double { max(0, spring) * (15 + (frame.moves ? 2.5 * frame.level : 0)) }

    private func view(_ frame: StageFrame) -> some View {
        advance(frame)
        let up = lift(frame), shade = printed ? 0.4 : 0.62, edge = Self.seam - Self.box.minY
        // What only moves goes in views, which the window server moves; the canvas has what is drawn again.
        return ZStack(alignment: .topLeading) {
            picture(art.handle, CGRect(x: 220, y: 20, width: 319.5, height: 226)).offset(y: -up)
            picture(art.body, CGRect(x: Self.box.minX, y: Self.seam, width: Self.box.width, height: Self.box.height - edge))
                .shadow(color: .black.opacity(shade), radius: 9, y: 7)
            picture(art.lid, CGRect(x: Self.box.minX, y: Self.box.minY, width: Self.box.width, height: edge)).offset(y: -up)
            Canvas { context, _ in self.light(context, frame, up) }
            picture(art.name, CGRect(x: 152, y: 119, width: 457.5, height: 126.5)).shadow(color: .black.opacity(0.55), radius: 4, x: 2, y: 5).offset(y: -up)
            Canvas { context, _ in
                if !self.printed { self.glint(context, frame.time, up) }
                self.latches(context, frame)
                self.lamp(context, frame)
                self.meter(context, frame)
                self.draw(context, self.sparks)
                if frame.flash > 0.01 {
                    var veil = context
                    veil.blendMode = .plusLighter
                    veil.fill(Path(CGRect(x: 56, y: Self.seam - 40, width: 648, height: 80)),
                              with: .radialGradient(Gradient(colors: [Color(rgb: 0xFFF0D8, frame.flash * 0.9), .clear]), center: CGPoint(x: 380, y: Self.seam), startRadius: 0, endRadius: 330))
                }
            }
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
    }

    private func picture(_ image: CGImage, _ place: CGRect) -> some View {
        Image(decorative: image, scale: 1).resizable().interpolation(.high).frame(width: place.width, height: place.height)
            .offset(x: place.minX, y: place.minY)
    }

    // MARK: - What moves

    private func advance(_ frame: StageFrame) {
        let done = frame.step == .done
        guard frame.moves else {
            (spring, speed, latch, latchSpeed) = (done ? 1 : 0, 0, done ? 1 : 0, 0)
            sparks = []
            return
        }
        // Two springs: the latches jump at once, past their place and back; the lid follows, heavier.
        var left = frame.delta
        while left > 0 {
            let step = min(left, 0.004)
            latchSpeed += (((done ? 1 : 0) - latch) * 900 - latchSpeed * 26) * step
            latch += latchSpeed * step
            speed += (((done && frame.stepTime > 0.12 ? 1 : 0) - spring) * 120 - speed * 11) * step
            spring += speed * step
            left -= step
        }
        fly(frame)
    }

    /// Sparks from the gap: a burst when it opens and then a few with the beat.
    private func fly(_ frame: StageFrame) {
        for i in sparks.indices {
            sparks[i].age += frame.delta
            sparks[i].vy += 60 * frame.delta
            sparks[i].vx *= exp(-frame.delta * 0.9)
            sparks[i].x += sparks[i].vx * frame.delta
            sparks[i].y += sparks[i].vy * frame.delta
        }
        sparks.removeAll { $0.age >= $0.life }
        guard frame.step == .done, spring > 0.3 else { owed = 0; return }
        owed += frame.delta * (frame.stepTime < 0.7 ? 110 : 5 + 16 * frame.beat)
        while owed >= 1 {
            owed -= 1
            guard sparks.count < 120 else { continue }
            let x = Double.random(in: 70...690, using: &dice)
            sparks.append(Spark(x: x, y: Self.seam - 6, vx: (x - 380) * 0.16 + Double.random(in: -26...26, using: &dice), vy: Double.random(in: -120 ... -30, using: &dice),
                                age: 0, life: Double.random(in: 0.8...2.2, using: &dice), size: Double.random(in: 1.2...3, using: &dice)))
        }
    }

    // MARK: - What is drawn again

    /// The light of the inside: a line at the seam that wakes as it installs, and the open gap, whose rays wash the lid
    /// and the front.
    private func light(_ context: GraphicsContext, _ frame: StageFrame, _ up: Double) {
        let warm: UInt32 = printed ? 0xF4E3A8 : 0xFFB45C, hot: UInt32 = printed ? 0xFFF8E0 : 0xFFF2D6
        let left = 50.0, right = 709.0, seam = Self.seam, middle = seam - up / 2
        let waking = frame.step == .installing ? 0.15 + 0.75 * frame.progress * (0.6 + 0.4 * frame.beat) : 0
        let open = min(1, max(0, spring)), bright = max(waking, open * (0.75 + 0.25 * frame.beat))
        guard bright > 0.01 else { return }
        if up > 0.3 {
            context.fill(Path(CGRect(x: left, y: seam - up - 1, width: right - left, height: up + 3)), with: .linearGradient(
                Gradient(colors: [Color(rgb: warm, 1), Color(rgb: hot, 1), Color(rgb: hot, 1), Color(rgb: warm, 1)]),
                startPoint: CGPoint(x: 0, y: seam - up - 1), endPoint: CGPoint(x: 0, y: seam + 2)))
        }
        var glow = context
        // Light adds up on steel; on paper it is one more ink.
        if !printed { glow.blendMode = .plusLighter }
        if open > 0.01 {
            // Only over the case: past its sides there is no smoke to show a ray.
            var over = glow
            over.clip(to: Path(roundedRect: CGRect(x: Self.box.minX + 1, y: Self.box.minY + 1 - up, width: Self.box.width - 2, height: 240 + up), cornerRadius: 20))
            for i in 0..<18 {
                let q = (Double(i) + 0.5) / 18, x = left + (right - left) * q
                let band = frame.moves ? frame.bands[Int(abs(q * 2 - 1) * 12)] : 0.45
                let sway = frame.moves ? 8 * sin(frame.time * 0.7 + Double(i) * 1.9) : 0
                for way in [-1.0, 1.0] {
                    let from = way < 0 ? seam - up : seam, long = (way < 0 ? 62 : 48) + (way < 0 ? 60 : 90) * band
                    let spread = (q * 2 - 1) * long * 0.9 + sway, wide = 12 + 14 * band, end = from + way * long * open
                    var ray = Path()
                    ray.addLines([CGPoint(x: x - 9, y: from), CGPoint(x: x + 9, y: from), CGPoint(x: x + spread + wide, y: end), CGPoint(x: x + spread - wide, y: end)])
                    ray.closeSubpath()
                    over.fill(ray, with: .linearGradient(Gradient(colors: [Color(rgb: warm, (printed ? 0.75 : 0.5) * open * (0.45 + 0.55 * band)), Color(rgb: warm, 0)]),
                                                         startPoint: CGPoint(x: 0, y: from), endPoint: CGPoint(x: 0, y: end)))
                }
            }
        }
        // The halo, brighter in the middle, and the line itself while the case is closed.
        let far = up / 2 + 10 + 26 * bright
        glow.drawLayer { layer in
            layer.fill(Path(CGRect(x: left - 8, y: middle - far, width: right - left + 16, height: far * 2)), with: .linearGradient(
                Gradient(stops: [.init(color: Color(rgb: warm, 0), location: 0), .init(color: Color(rgb: warm, 0.62 * bright), location: 0.5), .init(color: Color(rgb: warm, 0), location: 1)]),
                startPoint: CGPoint(x: 0, y: middle - far), endPoint: CGPoint(x: 0, y: middle + far)))
            layer.blendMode = .destinationIn
            layer.fill(Path(CGRect(x: left - 8, y: middle - far, width: right - left + 16, height: far * 2)), with: .linearGradient(
                Gradient(stops: [.init(color: .black.opacity(0), location: 0), .init(color: .black, location: 0.12), .init(color: .black, location: 0.88), .init(color: .black.opacity(0), location: 1)]),
                startPoint: CGPoint(x: left - 8, y: 0), endPoint: CGPoint(x: right + 8, y: 0)))
        }
        if open < 0.05 {
            let thick = 1.5 + 2 * bright
            glow.fill(Path(CGRect(x: left, y: seam + 1 - thick / 2, width: right - left, height: thick)), with: .color(Color(rgb: hot, bright)))
        }
    }

    /// A reflection that crosses the name every now and then, only over what is painted.
    private func glint(_ context: GraphicsContext, _ time: Double, _ up: Double) {
        let x = (time * 120).truncatingRemainder(dividingBy: 2600) - 300
        guard time > 0, x < 700 else { return }
        let place = CGRect(x: 152, y: 119 - up, width: 457.5, height: 126.5)
        context.drawLayer { layer in
            layer.clipToLayer { $0.draw(Image(decorative: self.art.name, scale: 1), in: place) }
            layer.blendMode = .plusLighter
            layer.fill(Path(place), with: .linearGradient(Gradient(colors: [Color(rgb: 0xFFFFFF, 0), Color(rgb: 0xFFF6E0, 0.34), Color(rgb: 0xFFFFFF, 0)]),
                                                          startPoint: CGPoint(x: x, y: place.minY), endPoint: CGPoint(x: x + 90, y: place.minY + 40)))
        }
    }

    /// Both layers have the two latches: each half moves on its own.
    private func latches(_ context: GraphicsContext, _ frame: StageFrame) {
        let opened = latch > 0.5
        let place = opened ? CGRect(x: 182, y: 236, width: 395, height: 104) : CGRect(x: 182, y: 259, width: 395, height: 81)
        for i in 0..<2 {
            let shake = frame.step == .installing ? frame.beat * 1.8 * (i == 0 ? 1 : -1) * (0.3 + frame.progress) : 0
            var half = context
            half.translateBy(x: 0, y: shake + (opened ? -9 * (latch - 1) : 0))
            half.clip(to: Path(CGRect(x: place.minX + Double(i) * place.width / 2, y: place.minY - 2, width: place.width / 2, height: place.height + 4)))
            half.draw(Image(decorative: opened ? art.open : art.closed, scale: 1), in: place)
        }
    }

    /// At rest it breathes; installing it beats with the music; at the end it stays on.
    private func lamp(_ context: GraphicsContext, _ frame: StageFrame) {
        let light = switch frame.step {
        case .done: 0.95
        case .installing: 0.3 + 0.65 * frame.beat
        case .welcome: 0.28 + 0.22 * sin(frame.time * 1.3) + 0.15 * frame.beat
        }
        var lamp = context
        if !printed { lamp.blendMode = .plusLighter }
        lamp.opacity = min(1, max(0, light))
        let center = CGPoint(x: 680, y: 372)
        lamp.fill(Path(ellipseIn: CGRect(x: center.x - 42, y: center.y - 42, width: 84, height: 84)), with: .radialGradient(
            Gradient(stops: [.init(color: Color(rgb: 0xFFE9E0, 0.95), location: 0), .init(color: Color(rgb: 0xFF3A2A, 0.75), location: 0.24), .init(color: Color(rgb: 0xFF1A10, 0), location: 1)]),
            center: center, startRadius: 0, endRadius: 42))
    }

    /// The level of the music while it waits, what is installed after that.
    private func meter(_ context: GraphicsContext, _ frame: StageFrame) {
        let count = 14, level = frame.step == .welcome ? frame.level * 13 : frame.progress * Double(count)
        for i in 0..<count {
            let on = Double(i) < level, color: UInt32 = i > 11 ? 0xFF4A3A : i > 8 ? 0xF0B43C : 0x9ED05A
            let cell = CGRect(x: 672.5, y: 617.5 - Double(i) * 9.3, width: 15, height: 6.5)
            if on, !printed { context.fill(Path(roundedRect: cell.insetBy(dx: -3, dy: -3), cornerRadius: 4), with: .color(Color(rgb: color, 0.18))) }
            context.fill(Path(roundedRect: cell, cornerRadius: 1), with: .color(Color(rgb: color, on ? 1 : 0.12)))
        }
    }

    private func draw(_ context: GraphicsContext, _ sparks: [Spark]) {
        var context = context
        if !printed { context.blendMode = .plusLighter }
        for spark in sparks {
            let rest = 1 - spark.age / spark.life, dot = CGRect(x: spark.x - spark.size / 2, y: spark.y - spark.size / 2, width: spark.size, height: spark.size)
            if !printed { context.fill(Path(ellipseIn: dot.insetBy(dx: -spark.size, dy: -spark.size)), with: .color(Color(rgb: 0xFF9A3C, 0.28 * rest))) }
            context.fill(Path(ellipseIn: dot), with: .color(Color(rgb: printed ? 0xC8102E : 0xFFE2B0, rest)))
        }
    }
}

private extension Color {
    init(rgb: UInt32, _ opacity: Double) {
        self.init(.sRGB, red: Double(rgb >> 16 & 0xFF) / 255, green: Double(rgb >> 8 & 0xFF) / 255, blue: Double(rgb & 0xFF) / 255, opacity: opacity)
    }
}
