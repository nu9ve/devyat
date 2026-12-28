import CoreGraphics
import Foundation

/// Where Clipper's multicam will put the camera over a screen recording, so it can be seen while recording and
/// written to `scene.ndjson` as `pip_layout` lines (stalker-clipper 1.7). By default Clipper's landscape PiP: a
/// rounded rectangle on one of four corners, with an aspect and a size; the geometry is a copy of its
/// `multicam_manifest/geometry.rs` (`hd_pip_size`, `legacy_pip_origin`, `safe_area`, `clock_font_size`), so what the
/// guide shows is what the edit gets. It can also be another of Clipper's `program_edit` layouts (`split_focus`,
/// `cine_rail`, `fullscreen`…), shown as a small picture of the render. The values are Clipper's own names.
public struct CameraGuide: Equatable, Codable, Sendable {
    /// `multicam_legacy_pip_position`.
    public enum Corner: String, CaseIterable, Codable, Sendable {
        case topLeft = "top_left", topRight = "top_right", bottomLeft = "bottom_left", bottomRight = "bottom_right"
        public var isTop: Bool { self == .topLeft || self == .topRight }
        public var isLeft: Bool { self == .topLeft || self == .bottomLeft }
        public var title: String {
            switch self {
            case .topLeft: "arriba a la izquierda"
            case .topRight: "arriba a la derecha"
            case .bottomLeft: "abajo a la izquierda"
            case .bottomRight: "abajo a la derecha"
            }
        }
    }

    /// `multicam_pip_aspect` (without `source`, which depends on the camera).
    public enum Aspect: String, CaseIterable, Codable, Sendable {
        case portrait = "3:4", square = "1:1", classic = "4:3", wide = "16:9"
        var ratio: Double {
            switch self {
            case .portrait: 3.0 / 4
            case .square: 1
            case .classic: 4.0 / 3
            case .wide: 16.0 / 9
            }
        }
        /// Clipper's base heights at 1080, by size.
        var heights: [Int] {
            switch self {
            case .portrait: [400, 460, 500, 540]
            case .square: [300, 360, 420, 460]
            case .classic: [300, 360, 432, 480]
            case .wide: [270, 300, 340, 380]
            }
        }
        public var next: Aspect { Self.allCases[(Self.allCases.firstIndex(of: self)! + 1) % Self.allCases.count] }
    }

    /// `multicam_pip_size`.
    public enum Size: String, CaseIterable, Codable, Sendable {
        case s, m, l, xl
        public var next: Size { Self.allCases[(Self.allCases.firstIndex(of: self)! + 1) % Self.allCases.count] }
    }

    /// The edit's frame: the screen's own size (`output_preset: auto`, `output_layout: source`) or a preset.
    public enum Canvas: String, CaseIterable, Codable, Sendable {
        case source, hd1080p = "hd_1080p", hd43 = "hd_4_3"
        public var title: String {
            switch self {
            case .source: "Como la pantalla"
            case .hd1080p: "16:9 · 1920 × 1080"
            case .hd43: "4:3 · 1440 × 1080"
            }
        }
    }

    /// How Clipper puts screen and camera together: a `layout` of its `program_edit` (stalker-clipper 1.7). Only the
    /// ones Clipper draws on a landscape frame; `pip_reverse` is left out (the screen would be the small one).
    public enum Layout: String, CaseIterable, Codable, Sendable {
        case pip, pipCenter = "pip_center", splitFocus = "split_focus", splitEqual = "split_equal"
        case cineRail = "cine_rail", diptych, doors
        /// `fullscreen` with the screen as the primary: no camera in this stretch.
        case screen
        /// `fullscreen` with the camera as the primary.
        case camera

        /// The `layout` of Clipper's `ProgramEditSegment`.
        public var programLayout: String {
            switch self {
            case .screen, .camera: "fullscreen"
            default: rawValue
            }
        }
        public var title: String {
            switch self {
            case .pip: "Cámara en una esquina"
            case .pipCenter: "Cámara al centro"
            case .splitFocus: "Cámara a un lado (un tercio)"
            case .splitEqual: "Mitad y mitad"
            case .cineRail: "Riel de cine"
            case .diptych: "Díptico"
            case .doors: "Puertas"
            case .screen: "Sólo la pantalla"
            case .camera: "Sólo la cámara"
            }
        }
        public var shortTitle: String {
            switch self {
            case .pip: "Esquina"
            case .pipCenter: "Centro"
            case .splitFocus: "Un tercio"
            case .splitEqual: "Mitades"
            case .cineRail: "Riel"
            case .diptych: "Díptico"
            case .doors: "Puertas"
            case .screen: "Pantalla"
            case .camera: "Cámara"
            }
        }
        /// The camera goes on the left or the right: the side of `pip_position`, as Clipper reads it.
        public var hasSide: Bool { [.splitFocus, .splitEqual, .cineRail, .diptych, .doors].contains(self) }
        /// Aspect, size and corner only count for the PiP in a corner.
        public var isPiP: Bool { self == .pip }
        /// The ones Clipper only draws on a landscape frame.
        public var landscapeOnly: Bool { !(self == .pip || self == .screen || self == .camera) }
        /// The camera is shown.
        public var showsCamera: Bool { self != .screen }

        /// What Clipper can draw on a frame of this shape.
        public static func available(canvasWidth width: Int, height: Int) -> [Layout] {
            width > height ? allCases : allCases.filter { !$0.landscapeOnly }
        }
    }

    /// The render's frame, the screen and the camera in it, in pixels of the canvas; for the guide's small preview.
    public struct Composition: Equatable, Sendable {
        public var canvas: CGSize
        public var screen: CGRect?
        public var camera: CGRect?
        /// The camera is drawn over the screen (with `doors` on the left it is the one behind).
        public var cameraOnTop: Bool
    }

    public var layout: Layout
    public var corner: Corner
    public var aspect: Aspect
    public var size: Size
    public var canvas: Canvas
    /// `multicam_pip_radius`, in px at 1080.
    public var radius: Int

    /// Clipper's defaults for a new group: a PiP top right, 3:4, size m, radius 16, the screen's own frame.
    public init(layout: Layout = .pip, corner: Corner = .topRight, aspect: Aspect = .portrait, size: Size = .m,
                canvas: Canvas = .source, radius: Int = 16) {
        self.layout = layout; self.corner = corner; self.aspect = aspect; self.size = size; self.canvas = canvas; self.radius = radius
    }

    private enum CodingKeys: String, CodingKey { case layout, corner, aspect, size, canvas, radius }

    /// A guide kept before 1.7 has no layout: it is a PiP. An unknown value falls back to Clipper's default.
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let base = CameraGuide()
        layout = (try? c.decodeIfPresent(Layout.self, forKey: .layout)) ?? base.layout
        corner = (try? c.decodeIfPresent(Corner.self, forKey: .corner)) ?? base.corner
        aspect = (try? c.decodeIfPresent(Aspect.self, forKey: .aspect)) ?? base.aspect
        size = (try? c.decodeIfPresent(Size.self, forKey: .size)) ?? base.size
        canvas = (try? c.decodeIfPresent(Canvas.self, forKey: .canvas)) ?? base.canvas
        radius = (try? c.decodeIfPresent(Int.self, forKey: .radius)) ?? base.radius
    }

    /// The camera's side, for the layouts that put it on the left or the right.
    public var cameraOnRight: Bool { !corner.isLeft }

    // MARK: - Clipper's geometry

    /// `geometry::even`: truncated to an even number, at least 2.
    static func even(_ value: Double) -> Int { max(2, (Int(value.rounded(.towardZero)) / 2) * 2) }

    /// The edit's frame in pixels for a screen recorded at `screen` pixels.
    public func canvasSize(screen: CGSize) -> (width: Int, height: Int) {
        switch canvas {
        case .source: (Self.even(Double(screen.width)), Self.even(Double(screen.height)))
        case .hd1080p: (1920, 1080)
        case .hd43: (1440, 1080)
        }
    }

    /// The camera in pixels of the canvas: `hd_pip_size` and `legacy_pip_origin` (not a preview).
    public func pipRect(canvasWidth width: Int, height: Int) -> CGRect {
        let base = Double(aspect.heights[Size.allCases.firstIndex(of: size)!]) * Double(height) / 1080
        let pipWidth = Self.even(base * aspect.ratio), pipHeight = Self.even(base)
        // safe_area: 4 % of each side (landscape and source), at least 14 px.
        let safeX = max(14, Int((Double(width) * 0.04).rounded())), safeY = max(14, Int((Double(height) * 0.04).rounded()))
        // clock_font_size: 14, plus 12 in hd_1080p; padding at least 16 px.
        let clock = canvas == .hd1080p ? 26 : 14
        let cushion = safeY + clock + max(16, Int((Double(height) * 0.03).rounded()))
        let x = corner.isLeft ? safeX : width - pipWidth - safeX
        let y = corner.isTop ? cushion : height - pipHeight - cushion
        return CGRect(x: min(max(0, x), max(0, width - pipWidth)), y: min(max(0, y), max(0, height - pipHeight)),
                      width: pipWidth, height: pipHeight)
    }

    /// The screen inside the canvas: contained and centered (`fit_pad`).
    public static func screenRect(screen: CGSize, canvasWidth width: Int, height: Int) -> CGRect {
        guard screen.width > 0, screen.height > 0 else { return .zero }
        let scale = min(Double(width) / screen.width, Double(height) / screen.height)
        let size = CGSize(width: screen.width * scale, height: screen.height * scale)
        return CGRect(x: (Double(width) - size.width) / 2, y: (Double(height) - size.height) / 2, width: size.width, height: size.height)
    }

    /// Clipper's `contain`: the size scaled to fit the slot, centered in it.
    static func contain(_ size: CGSize, in slot: CGRect) -> CGRect {
        guard size.width > 0, size.height > 0 else { return slot }
        let scale = min(slot.width / size.width, slot.height / size.height)
        let w = size.width * scale, h = size.height * scale
        return CGRect(x: slot.minX + (slot.width - w) / 2, y: slot.minY + (slot.height - h) / 2, width: w, height: h)
    }

    /// Screen and camera in the render, after `cinematic_layouts.poses`, `split_focus_pose` and the legacy PiP of
    /// Clipper. Approximate where Clipper reads the camera itself: its shape (16:9 here), the face it follows in
    /// `split_focus`, and the turn of `doors`, which is drawn flat.
    public func composition(screen: CGSize, cameraAspect: Double = 16.0 / 9) -> Composition {
        let (width, height) = canvasSize(screen: screen)
        let w = Double(width), h = Double(height)
        let full = CGRect(x: 0, y: 0, width: w, height: h)
        let right = cameraOnRight
        func mirrored(_ r: CGRect) -> CGRect { right ? CGRect(x: w - r.maxX, y: r.minY, width: r.width, height: r.height) : r }
        var result = Composition(canvas: CGSize(width: w, height: h), screen: Self.contain(screen, in: full), camera: nil, cameraOnTop: true)
        switch layout {
        case .pip:
            result.camera = pipRect(canvasWidth: width, height: height)
        case .pipCenter:
            var cw = min(w * 0.94, (w * h * 0.5 * 16 / 9).squareRoot()), ch = cw * 9 / 16
            if ch > h * 0.94 { ch = h * 0.94; cw = ch * 16 / 9 }
            result.camera = CGRect(x: (w - cw) / 2, y: (h - ch) / 2, width: cw, height: ch)
        case .splitFocus, .splitEqual:
            let ratio = layout == .splitEqual ? 0.5 : 1.0 / 3
            let cameraWidth = (w * ratio / 2).rounded() * 2, panel = w - cameraWidth
            let inset = max(0, (32 * h / 1080).rounded())
            let slot = CGRect(x: right ? 0 : cameraWidth, y: 0, width: panel, height: h).insetBy(dx: inset, dy: inset)
            result.screen = Self.contain(screen, in: slot)
            result.camera = CGRect(x: right ? panel : 0, y: 0, width: cameraWidth, height: h)
        case .cineRail:
            result.camera = mirrored(CGRect(x: w * 0.035, y: h * 0.065, width: w * 0.21, height: h * 0.87))
            result.screen = mirrored(Self.contain(screen, in: CGRect(x: w * 0.275, y: h * 0.07, width: w * 0.69, height: h * 0.86)))
        case .diptych:
            result.camera = mirrored(CGRect(x: w * 0.035, y: h * 0.115, width: w * 0.35, height: h * 0.77))
            result.screen = mirrored(Self.contain(screen, in: CGRect(x: w * 0.42, y: h * 0.07, width: w * 0.545, height: h * 0.86)))
        case .doors:
            // The first card on the left, the second on the right and over it.
            let first = CGRect(x: w * 0.01, y: h * 0.06, width: w * 0.84, height: h * 0.88)
            let second = CGRect(x: w * 0.15, y: h * 0.06, width: w * 0.84, height: h * 0.88)
            result.screen = Self.contain(screen, in: right ? first : second)
            result.camera = Self.contain(CGSize(width: cameraAspect, height: 1), in: right ? second : first)
            result.cameraOnTop = right
        case .screen:
            break
        case .camera:
            result.screen = nil
            result.camera = full
        }
        return result
    }

    /// The camera over the recorded screen, in 0…1 of the screen with the origin top-left; nil when the stretch
    /// shows only one of them. It may pass the screen's edges (over the bands, or beside a smaller screen).
    public func cameraOverScreen(screen: CGSize) -> CGRect? {
        let composition = composition(screen: screen)
        guard let area = composition.screen, let camera = composition.camera, area.width > 0, area.height > 0 else { return nil }
        return CGRect(x: (camera.minX - area.minX) / area.width, y: (camera.minY - area.minY) / area.height,
                      width: camera.width / area.width, height: camera.height / area.height)
    }

    /// The PiP over the recorded screen, in 0…1 of the screen with the origin top-left: the guide's frame. With a
    /// canvas of another shape, it may pass the screen's edges (it sits over the bands).
    public func rect(screen: CGSize) -> CGRect {
        var pip = self
        pip.layout = .pip
        return pip.cameraOverScreen(screen: screen) ?? .zero
    }

    /// The corner radius as a fraction of the screen's height (`pip_radius` scaled by the canvas).
    public func radiusFraction(screen: CGSize) -> Double {
        let (width, height) = canvasSize(screen: screen)
        let area = Self.screenRect(screen: screen, canvasWidth: width, height: height)
        guard area.height > 0 else { return 0 }
        return Double(radius) * Double(min(width, height)) / 1080 / area.height
    }

    /// The corner nearest to a point in 0…1 of the screen (origin top-left): where a dragged guide lands.
    public static func corner(nearest point: CGPoint) -> Corner {
        switch (point.y < 0.5, point.x < 0.5) {
        case (true, true): .topLeft
        case (true, false): .topRight
        case (false, true): .bottomLeft
        case (false, false): .bottomRight
        }
    }

    /// A `pip_layout` line of `scene.ndjson`, for the recorded screen (stalker-clipper 1.7).
    public func event(t: Int64, screen: CGSize, source: SceneEventLog.Event.Source) -> SceneEventLog.Event {
        var fields: [String: SceneEventLog.Value] = [
            "track": "screen", "layout": .string(layout.programLayout), "pip_position": .string(corner.rawValue),
            "pip_aspect": .string(aspect.rawValue), "pip_size": .string(size.rawValue), "pip_radius": .int(Int64(radius)),
            "canvas": .string(canvas.rawValue), "visible": .bool(layout.showsCamera),
        ]
        if layout == .screen || layout == .camera { fields["primary"] = .string(layout == .camera ? "camera" : "screen") }
        if let rect = cameraOverScreen(screen: screen) {
            fields["rect"] = .numbers([rect.minX, rect.minY, rect.width, rect.height].map { (Double($0) * 10_000).rounded() / 10_000 })
        }
        return SceneEventLog.Event(t: max(0, t), type: "pip_layout", source: source, fields: fields)
    }
}

/// One `pip_layout` line per gesture (stalker-clipper 1.7): a change is written once the guide has held still for
/// `delay`, with the time it landed, so no stretch is shorter than that. The first line, the state at the start,
/// waits the same: a change in its first moments replaces it and keeps its time.
public struct CameraGuideSettler: Sendable {
    public struct Line: Equatable, Sendable {
        public var guide: CameraGuide
        /// When it landed, in seconds of the host clock.
        public var at: TimeInterval
        public var source: SceneEventLog.Event.Source
    }

    public static let delay: TimeInterval = 0.3
    public private(set) var logged: CameraGuide?
    public private(set) var pending: Line?
    public private(set) var active = false
    /// The last time the guide moved: the line waits until it has held still for `delay`.
    public private(set) var moved: TimeInterval = 0

    public init() {}

    /// The recording starts with this guide.
    public mutating func begin(_ guide: CameraGuide, at time: TimeInterval) {
        active = true; logged = nil; moved = time
        pending = Line(guide: guide, at: time, source: .recording)
    }

    /// The recording is over: what has not settled is dropped.
    public mutating func end() { active = false; logged = nil; pending = nil }

    /// The guide lands somewhere at `time`. Nothing is written yet.
    public mutating func propose(_ guide: CameraGuide, at time: TimeInterval) {
        guard active else { return }
        moved = time
        if var first = pending, first.source == .recording {
            first.guide = guide
            pending = first
        } else {
            pending = guide == logged ? nil : Line(guide: guide, at: time, source: .overlay)
        }
    }

    /// When the pending line is due, in seconds of the host clock.
    public var due: TimeInterval? { pending == nil ? nil : moved + Self.delay }

    /// The line to write at `now`, if the guide has held still for the delay.
    public mutating func settle(now: TimeInterval) -> Line? {
        guard let line = pending, now - moved >= Self.delay - 0.000_1 else { return nil }
        pending = nil
        guard line.guide != logged else { return nil }
        logged = line.guide
        return line
    }
}
