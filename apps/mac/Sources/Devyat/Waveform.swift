import AppKit
import SwiftUI

/// The last levels of a voice, as the heights of a waveform's bars. The bars are not published: they change 24 times a
/// second, and each `WaveformView` moves only its own layers.
@MainActor
final class VoiceBars: ObservableObject {
    /// How often the overlays take a level.
    static let pace: TimeInterval = 1.0 / 24
    let count: Int
    /// The level that fills a bar, in dBFS.
    let top: Float
    private(set) var bars: [CGFloat]
    /// There is a microphone to draw.
    @Published private(set) var listening = false
    /// It hears something, for VoiceOver.
    @Published private(set) var heard = false
    private let views = NSHashTable<WaveformView>.weakObjects()

    init(count: Int, top: Float) {
        (self.count, self.top) = (count, top)
        bars = [CGFloat](repeating: 0, count: count)
    }

    /// The next level, or nil without a microphone.
    func take(_ level: Float?) {
        if listening != (level != nil) { listening = level != nil }
        guard let level else { return clear() }
        show(Array(bars.dropFirst()) + [OverlayLayout.bar(level, top: top)])
    }

    /// The waveform sinks into a line.
    func settle() {
        if bars.contains(where: { $0 > 0.001 }) { show(bars.map { $0 * 0.7 }) }
    }

    func add(_ view: WaveformView) { views.add(view) }

    private func clear() {
        if bars.contains(where: { $0 > 0 }) { show([CGFloat](repeating: 0, count: count)) }
    }

    private func show(_ next: [CGFloat]) {
        bars = next
        let heard = (bars.max() ?? 0) > 0.1
        if self.heard != heard { self.heard = heard }
        for view in views.allObjects { view.move(to: bars) }
    }
}

/// The waveform of the overlays. Core Animation moves the bars between levels, outside the app: a busy main thread, with
/// the screen being recorded, delays the next level a little instead of freezing the drawing.
struct Waveform: NSViewRepresentable {
    let voice: VoiceBars
    /// How many bars, the newest ones.
    let count: Int
    var color: Color = .red
    /// Older bars are fainter.
    var fades = true

    func makeNSView(context: Context) -> WaveformView {
        let view = WaveformView(count: count)
        voice.add(view)
        view.move(to: voice.bars)
        return view
    }

    func updateNSView(_ view: WaveformView, context: Context) {
        view.paint(color.resolve(in: context.environment).cgColor, fades: fades)
    }
}

final class WaveformView: NSView {
    private let lines: [CALayer]
    private var heights: [CGFloat]
    private var paint: (color: CGColor, fades: Bool)?

    init(count: Int) {
        lines = (0..<count).map { _ in CALayer() }
        heights = [CGFloat](repeating: 0, count: count)
        super.init(frame: .zero)
        wantsLayer = true
        for line in lines { layer?.addSublayer(line) }
    }

    required init?(coder: NSCoder) { nil }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func paint(_ color: CGColor, fades: Bool) {
        if let paint, paint.color == color, paint.fades == fades { return }
        paint = (color, fades)
        still {
            for (index, line) in lines.enumerated() {
                line.backgroundColor = color
                line.opacity = fades ? Float(0.55 + 0.45 * Double(index) / Double(max(1, lines.count))) : 1
            }
        }
    }

    /// The newest of `bars`, reached by the time the next ones come.
    func move(to bars: [CGFloat]) {
        heights = Array(bars.suffix(lines.count))
        CATransaction.begin()
        CATransaction.setDisableActions(false)
        CATransaction.setAnimationDuration(VoiceBars.pace)
        CATransaction.setAnimationTimingFunction(CAMediaTimingFunction(name: .linear))
        for (line, height) in zip(lines, heights) { line.bounds.size.height = drawn(height) }
        CATransaction.commit()
    }

    override func layout() {
        super.layout()
        let step = bounds.width / CGFloat(max(1, lines.count)), width = max(2, step * 0.55)
        still {
            for (index, line) in lines.enumerated() {
                line.position = CGPoint(x: step * (CGFloat(index) + 0.5), y: bounds.midY)
                line.bounds = CGRect(x: 0, y: 0, width: width, height: drawn(heights[index]))
                line.cornerRadius = width / 2
            }
        }
    }

    private func drawn(_ height: CGFloat) -> CGFloat { max(3, height * bounds.height) }

    private func still(_ change: () -> Void) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        change()
        CATransaction.commit()
    }
}
