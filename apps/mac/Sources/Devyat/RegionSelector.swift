import AppKit

/// Full-screen overlay to drag a capture region, like ⌘⇧5. Returns display-local
/// points with a top-left origin (ScreenCaptureKit's `sourceRect` space).
/// Return/mouse-up confirms, Esc cancels.
@MainActor
final class RegionSelector {
    private static var active: RegionSelector?
    private let window: NSWindow
    private let completion: (CGRect?) -> Void

    static func select(on screen: NSScreen, initial: CGRect?, completion: @escaping (CGRect?) -> Void) {
        active?.finish(nil)
        active = RegionSelector(screen: screen, initial: initial, completion: completion)
    }

    private init(screen: NSScreen, initial: CGRect?, completion: @escaping (CGRect?) -> Void) {
        self.completion = completion
        window = OverlayWindow(contentRect: screen.frame, styleMask: .borderless, backing: .buffered, defer: false, screen: screen)
        window.setFrame(screen.frame, display: false)
        window.level = .screenSaver
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = false
        window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        let view = RegionSelectionView(frame: NSRect(origin: .zero, size: screen.frame.size))
        view.selection = initial
        view.onFinish = { [weak self] rect in self?.finish(rect) }
        window.contentView = view
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(view)
    }

    private func finish(_ rect: CGRect?) {
        window.orderOut(nil)
        if Self.active === self { Self.active = nil }
        completion(rect)
    }
}

private final class OverlayWindow: NSWindow {
    override var canBecomeKey: Bool { true }
}

private final class RegionSelectionView: NSView {
    var selection: CGRect?
    var onFinish: ((CGRect?) -> Void)?
    private var anchor: CGPoint?

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override func resetCursorRects() { addCursorRect(bounds, cursor: .crosshair) }

    override func mouseDown(with event: NSEvent) {
        anchor = convert(event.locationInWindow, from: nil)
        selection = nil
        needsDisplay = true
    }

    override func mouseDragged(with event: NSEvent) {
        guard let anchor else { return }
        let point = convert(event.locationInWindow, from: nil)
        selection = CGRect(x: min(anchor.x, point.x), y: min(anchor.y, point.y),
                           width: abs(point.x - anchor.x), height: abs(point.y - anchor.y)).intersection(bounds)
        needsDisplay = true
    }

    override func mouseUp(with event: NSEvent) {
        anchor = nil
        if let selection, selection.width >= 16, selection.height >= 16 { onFinish?(selection.integral) }
    }

    override func keyDown(with event: NSEvent) {
        switch Int(event.keyCode) {
        case 53: onFinish?(nil)
        case 36, 76:
            if let selection, selection.width >= 16, selection.height >= 16 { onFinish?(selection.integral) }
        default: super.keyDown(with: event)
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.black.withAlphaComponent(0.35).setFill()
        bounds.fill()
        let hint = "Arrastra para elegir la región · ⏎ confirmar · ⎋ cancelar"
        let attributes: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 15, weight: .medium), .foregroundColor: NSColor.white]
        guard let selection, selection.width > 0, selection.height > 0 else {
            let size = hint.size(withAttributes: attributes)
            hint.draw(at: CGPoint(x: bounds.midX - size.width / 2, y: bounds.midY - size.height / 2), withAttributes: attributes)
            return
        }
        NSColor.clear.setFill()
        selection.fill(using: .copy)
        NSColor.white.setStroke()
        let border = NSBezierPath(rect: selection.insetBy(dx: 0.5, dy: 0.5))
        border.lineWidth = 1
        border.stroke()
        let label = "\(Int(selection.width)) × \(Int(selection.height)) pt"
        let size = label.size(withAttributes: attributes)
        let origin = CGPoint(x: selection.minX, y: selection.maxY + 6 + size.height < bounds.maxY ? selection.maxY + 6 : selection.minY - size.height - 6)
        let badge = CGRect(origin: origin, size: size).insetBy(dx: -6, dy: -3)
        NSColor.black.withAlphaComponent(0.7).setFill()
        NSBezierPath(roundedRect: badge, xRadius: 4, yRadius: 4).fill()
        label.draw(at: origin, withAttributes: attributes)
    }
}
