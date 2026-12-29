import AppKit
import CoreMedia
import CoreImage
import Metal
import MetalKit
import Nu9veTheme
import ScreenCaptureKit

// The sweep: a wave of colour leaves a point and crosses the screen, bending what it passes, and the screen is
// another behind it (blurred and dimmed when a voice note starts, sharp again when it ends). After the Sweep and
// the Toast of Liquid Glass UI (liquidglass.onemorethink.dev, MIT, Bilal Gürsen), from glimm (Noman Ijaz): its
// palette, the lean towards the point, the run of the crest as 1 − (1 − k)^2.4 and its fade as (1 − k)^1.2, and
// the spring the pane rises on (from 80 %, up to 1.094 and back). There the page is a picture in WebGL; here it is
// a picture of the screen (ScreenCaptureKit) drawn by Core Image, outside every recording like any devyat window.

/// What of a voice note goes into the video while the screen is recorded. On screen it always shows whole.
struct NoteInVideo: Equatable {
    /// The bubble: what is heard and the voice's level.
    var bubble = false
    /// The wave that comes in and goes out, and the blur between them.
    var sweep = false
}

extension OverlayPreferences {
    static let noteBubbleInVideoKey = "overlay.noteBubbleInVideo"
    static let noteSweepInVideoKey = "overlay.noteSweepInVideo"
    /// Before 0.5.2 one switch was both: what was chosen there stays until each is changed.
    static let noteInVideoKey = "overlay.noteInVideo"

    static var noteInVideo: NoteInVideo { noteInVideo(in: ThemeStore.defaults) }

    static func noteInVideo(in defaults: UserDefaults) -> NoteInVideo {
        let before = defaults.object(forKey: noteInVideoKey) as? Bool ?? true
        return NoteInVideo(bubble: defaults.object(forKey: noteBubbleInVideoKey) as? Bool ?? before,
                           sweep: defaults.object(forKey: noteSweepInVideoKey) as? Bool ?? before)
    }
}

/// The curves of the motion; pure, for the tests.
enum GlassMotion {
    /// The spring a glass pane rises on: from 0 to 1, past it by about 9 % at a quarter of a second, settled by 0.6 s.
    static func spring(_ t: TimeInterval, response: Double = 0.38, damping: Double = 0.6) -> Double {
        guard t > 0 else { return 0 }
        let omega = 2 * Double.pi / response
        let decay = damping * omega
        let damped = omega * (1 - damping * damping).squareRoot()
        return 1 - exp(-decay * t) * (cos(damped * t) + decay / damped * sin(damped * t))
    }

    /// How far in the screen leans towards the point, 0…1, as `ease(p) × p`.
    static func lean(_ p: Double) -> Double {
        let p = min(1, max(0, p))
        let ease = p * p * (3 - 2 * p)
        return ease * p
    }

    /// Where the crest is along its run, 0…1: fast out of the point, slow at the edges.
    static func crest(_ k: Double) -> Double { 1 - pow(1 - min(1, max(0, k)), 2.4) }

    /// How strong the wave still is.
    static func fade(_ k: Double) -> Double { pow(1 - min(1, max(0, k)), 1.2) }

    /// The distance from a point to the farthest corner of a rect: how far the crest has to go to leave it.
    static func reach(from point: CGPoint, in rect: CGRect) -> CGFloat {
        [CGPoint(x: rect.minX, y: rect.minY), CGPoint(x: rect.maxX, y: rect.minY),
         CGPoint(x: rect.minX, y: rect.maxY), CGPoint(x: rect.maxX, y: rect.maxY)]
            .map { hypot($0.x - point.x, $0.y - point.y) }.max() ?? 0
    }
}

/// A picture of one screen, without the cursor, and without devyat's own windows (its overlays).
enum ScreenSnapshot {
    @MainActor
    static func capture(_ screen: NSScreen, excluding windowNumbers: [Int] = []) async -> CGImage? {
        guard let id = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID else { return nil }
        let width = Int(screen.frame.width * screen.backingScaleFactor)
        let height = Int(screen.frame.height * screen.backingScaleFactor)
        let numbers = Set(windowNumbers.map(CGWindowID.init))
        return await shot(display: id, width: width, height: height, excluding: numbers)
    }

    private nonisolated static func shot(display id: CGDirectDisplayID, width: Int, height: Int, excluding: Set<CGWindowID>) async -> CGImage? {
        guard let filter = await DevyatOutFilter.make(display: id, excluding: excluding) else { return nil }
        let config = SCStreamConfiguration()
        config.width = width
        config.height = height
        config.showsCursor = false
        return try? await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
    }
}

/// A display without devyat in it: what the wave draws over must never be the wave itself.
///
/// devyat is left out as an application, not window by window from the list of windows on screen: a window
/// ordered front a moment ago may not be on that list yet, and then the live backdrop records the backdrop, blurs
/// and dims it again, and draws it over itself, thirty times a second (a black screen with the wave traced on it).
enum DevyatOutFilter {
    nonisolated static func make(display id: CGDirectDisplayID, excluding numbers: Set<CGWindowID>) async -> SCContentFilter? {
        // Every window, not only those on screen: a menu bar app with nothing on screen yet is still listed.
        guard let content = try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false),
              let display = content.displays.first(where: { $0.displayID == id }) else { return nil }
        let pid = ProcessInfo.processInfo.processIdentifier
        if let own = content.applications.first(where: { $0.processID == pid }) {
            return SCContentFilter(display: display, excludingApplications: [own], exceptingWindows: [])
        }
        // Not listed as an application: its windows one by one, and none at all rather than some of them.
        let windows = content.windows.filter { numbers.contains($0.windowID) || $0.owningApplication?.processID == pid }
        guard Set(windows.map(\.windowID)).isSuperset(of: numbers) else { return nil }
        return SCContentFilter(display: display, excludingWindows: windows)
    }
}

/// A screen drawn over itself, with the sweep running across it. A click on it is `onClick`.
@MainActor
final class SweepView: MTKView {
    enum Direction { case reveal, restore }

    var onClick: () -> Void = {}
    private let queue: MTLCommandQueue
    private let context: CIContext
    private let space: CGColorSpace
    private var sharp: CIImage
    private var soft: CIImage
    /// What is drawn when no wave runs: the screen softened, or sharp.
    private var resting = Direction.restore
    private var run: (direction: Direction, center: CGPoint, start: CFTimeInterval, done: () -> Void)?
    private let style: SweepStyle
    private let scale: CGFloat

    // Times, in seconds.
    nonisolated static let leanTime = 0.24
    nonisolated static let crestDelay = 0.16

    init?(screen: NSScreen, snapshot: CGImage, style: SweepStyle) {
        guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue(), let kernel = Self.kernel else { return nil }
        _ = kernel
        self.queue = queue
        space = snapshot.colorSpace ?? CGColorSpace(name: CGColorSpace.sRGB)!
        context = CIContext(mtlDevice: device, options: [.workingColorSpace: space, .outputColorSpace: space, .cacheIntermediates: true])
        self.style = style
        scale = screen.backingScaleFactor
        sharp = CIImage(cgImage: snapshot)
        soft = Self.softened(sharp, style: style, scale: screen.backingScaleFactor, context: context)
        super.init(frame: CGRect(origin: .zero, size: screen.frame.size), device: device)
        framebufferOnly = false
        colorPixelFormat = .bgra8Unorm
        (layer as? CAMetalLayer)?.colorspace = space
        layer?.isOpaque = true
        autoResizeDrawable = true
        enableSetNeedsDisplay = true
        isPaused = true
        preferredFramesPerSecond = 120
    }

    required init(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) { onClick() }

    /// The screen behind a note in this style, worked out once: blurred and darkened, or tinted to phosphor with
    /// scanlines, or under the 50 % gray pattern of the period dialogs.
    private nonisolated static func softened(_ image: CIImage, style: SweepStyle, scale: CGFloat, context: CIContext, keep: Bool = true) -> CIImage {
        let extent = image.extent
        var result = image
        if style.gray || style.oneBit {
            result = result.applyingFilter("CIColorControls", parameters: [kCIInputSaturationKey: 0, kCIInputContrastKey: style.oneBit ? 1.6 : 0.85])
        }
        if let phosphor = style.phosphor {
            result = result.applyingFilter("CIColorMonochrome", parameters: [
                kCIInputColorKey: CIColor(red: phosphor.red, green: phosphor.green, blue: phosphor.blue), kCIInputIntensityKey: 1,
            ])
        }
        if style.blur > 0 {
            // Blurred at half size: the same look for a quarter of the work, which a live screen needs.
            let half = CGAffineTransform(scaleX: 0.5, y: 0.5)
            result = result.clampedToExtent().transformed(by: half)
                .applyingGaussianBlur(sigma: Double(style.blur * scale) / 2)
                .transformed(by: half.inverted()).cropped(to: extent)
        }
        if style.pixelate > 0 {
            result = result.clampedToExtent().applyingFilter("CIPixellate", parameters: [
                kCIInputScaleKey: style.pixelate * scale, kCIInputCenterKey: CIVector(x: 0, y: 0),
            ]).cropped(to: extent)
        }
        if style.oneBit {
            // Toward the two tones of a 1-bit screen without losing a dark one to black: lifted, then hard.
            result = result.applyingFilter("CIColorControls", parameters: [kCIInputBrightnessKey: 0.12, kCIInputContrastKey: 1.3])
        }
        if style.dim > 0 {
            result = CIImage(color: CIColor(red: 0, green: 0, blue: 0, alpha: style.dim)).composited(over: result)
        }
        if style.phosphor != nil {
            let lines = CIFilter(name: "CIStripesGenerator", parameters: [
                "inputColor0": CIColor(red: 0, green: 0, blue: 0, alpha: 0.55), "inputColor1": CIColor.clear,
                kCIInputWidthKey: 2 * scale, kCIInputSharpnessKey: 1,
            ])?.outputImage?.transformed(by: CGAffineTransform(rotationAngle: .pi / 2))
            if let lines { result = lines.composited(over: result) }
        }
        if style.dither {
            let gray = CIFilter(name: "CICheckerboardGenerator", parameters: [
                // White dots on 1 bit (the gray desktop of a Macintosh), black on 9x (the gray of shutting down).
                "inputColor0": style.oneBit ? CIColor(red: 1, green: 1, blue: 1, alpha: 0.4) : CIColor.black,
                "inputColor1": CIColor.clear, kCIInputWidthKey: max(1, scale), kCIInputSharpnessKey: 1,
            ])?.outputImage
            if let gray { result = gray.composited(over: result) }
        }
        result = result.cropped(to: extent)
        guard keep, let picture = context.createCGImage(result, from: extent) else { return result }
        return CIImage(cgImage: picture)
    }

    /// A new frame of the live screen: what is behind keeps moving, softened in the same style.
    func show(live frame: CIImage) {
        let extent = sharp.extent
        var frame = frame
        if frame.extent.size != extent.size {
            frame = frame.transformed(by: CGAffineTransform(scaleX: extent.width / max(1, frame.extent.width),
                                                            y: extent.height / max(1, frame.extent.height)))
        }
        sharp = frame
        soft = Self.softened(frame, style: style, scale: scale, context: context, keep: false)
        if isPaused { needsDisplay = true }
    }

    /// Runs the wave from `center` (points, in the view): `reveal` softens the screen behind it, `restore` leaves
    /// it sharp, from a new picture of it when one is given.
    func play(_ direction: Direction, from center: CGPoint, picture: CGImage? = nil, done: @escaping () -> Void = {}) {
        if let picture { sharp = CIImage(cgImage: picture) }
        run = (direction, CGPoint(x: center.x * scale, y: center.y * scale), CACurrentMediaTime(), done)
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            finish()
            return
        }
        enableSetNeedsDisplay = false
        isPaused = false
    }

    private func finish() {
        guard let run else { return }
        self.run = nil
        resting = run.direction
        isPaused = true
        enableSetNeedsDisplay = true
        needsDisplay = true
        run.done()
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let drawable = currentDrawable, let buffer = queue.makeCommandBuffer() else { return }
        let image = frameImage(now: CACurrentMediaTime())
        let target = CGRect(origin: .zero, size: drawableSize)
        let fitted = image.transformed(by: CGAffineTransform(scaleX: target.width / max(1, image.extent.width),
                                                              y: target.height / max(1, image.extent.height)))
        let destination = CIRenderDestination(width: Int(target.width), height: Int(target.height), pixelFormat: colorPixelFormat,
                                              commandBuffer: buffer) { drawable.texture }
        destination.colorSpace = space
        _ = try? context.startTask(toRender: fitted, to: destination)
        buffer.present(drawable)
        buffer.commit()
    }

    private func frameImage(now: CFTimeInterval) -> CIImage {
        guard let run else { return resting == .reveal ? soft : sharp }
        if let wave = Self.wave(run.direction, from: run.center, at: now - run.start, sharp: sharp, soft: soft, style: style, scale: scale) {
            return wave
        }
        DispatchQueue.main.async { [weak self] in self?.finish() }
        return run.direction == .reveal ? soft : sharp
    }

    /// The first wave of the app compiles its filters, half a second of a stopped screen: done here ahead of it, over
    /// a small picture nobody sees, with the filters of `style`. Off the main actor.
    nonisolated static func warmUp(_ style: SweepStyle, scale: CGFloat) {
        guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue(),
              let space = CGColorSpace(name: CGColorSpace.sRGB) else { return }
        let context = CIContext(mtlDevice: device, options: [.workingColorSpace: space, .outputColorSpace: space, .cacheIntermediates: true])
        let size = CGRect(x: 0, y: 0, width: 640, height: 400), center = CGPoint(x: 320, y: 200)
        let blank = CIImage(color: CIColor(red: 0.4, green: 0.5, blue: 0.6)).cropped(to: size)
        // A picture like the one of the screen, not a colour: the filters are compiled for what they read.
        guard let picture = context.createCGImage(blank, from: size) else { return }
        let sharp = CIImage(cgImage: picture)
        let soft = softened(sharp, style: style, scale: scale, context: context)
        let live = softened(sharp, style: style, scale: scale, context: context, keep: false)
        let layout = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: 640, height: 400, mipmapped: false)
        layout.usage = [.renderTarget, .shaderRead, .shaderWrite]
        guard let texture = device.makeTexture(descriptor: layout) else { return }
        let middle = style.run * 0.4
        let frames = [soft, live].flatMap { soft in
            [wave(.reveal, from: center, at: leanTime / 2, sharp: sharp, soft: soft, style: style, scale: scale),
             wave(.reveal, from: center, at: middle + leanTime * 2, sharp: sharp, soft: soft, style: style, scale: scale),
             wave(.restore, from: center, at: middle, sharp: sharp, soft: soft, style: style, scale: scale), soft]
        }
        for frame in frames.compactMap({ $0 }) {
            guard let buffer = queue.makeCommandBuffer() else { return }
            let destination = CIRenderDestination(width: 640, height: 400, pixelFormat: .bgra8Unorm, commandBuffer: buffer) { texture }
            destination.colorSpace = space
            _ = try? context.startTask(toRender: frame, to: destination)
            buffer.commit()
        }
    }

    /// The wave `t` seconds after it left `center` (pixels), or nil once it has passed.
    private nonisolated static func wave(_ way: Direction, from center: CGPoint, at t: Double, sharp: CIImage, soft: CIImage,
                                         style: SweepStyle, scale: CGFloat) -> CIImage? {
        let extent = sharp.extent
        let delay = way == .reveal && style.lean > 0 ? crestDelay : 0
        let length = way == .reveal ? style.run : style.run * 0.85
        guard let kernel, t < delay + length else { return nil }
        let k = max(0, (t - delay) / length)

        // A ring leaves the point; a band comes in from the side it travels away from.
        var origin = center
        var direction = CGVector(dx: 0, dy: 0)
        var reach = GlassMotion.reach(from: center, in: extent)
        if case .band(let dx, let dy) = style.shape {
            direction = CGVector(dx: dx, dy: dy)
            origin = CGPoint(x: dx > 0 ? extent.minX : dx < 0 ? extent.maxX : extent.midX,
                             y: dy > 0 ? extent.minY : dy < 0 ? extent.maxY : extent.midY)
            reach = abs(dx) * extent.width + abs(dy) * extent.height
        }
        let radius = GlassMotion.crest(k) * (reach + 260 * scale)
        let width = (34 + 0.09 * radius / scale) * scale
        let strength = 0.15 + 0.85 * GlassMotion.fade(k)

        var outer = way == .reveal ? sharp : soft
        let inner = way == .reveal ? soft : sharp
        if way == .reveal, style.lean > 0 {
            // The screen leans in towards the point, and is let go as the crest leaves it.
            let lean = t < leanTime ? GlassMotion.lean(t / leanTime) : pow(max(0, 1 - (t - leanTime) / 0.3), 2)
            if lean > 0.001 {
                outer = outer.clampedToExtent().applyingFilter("CIBumpDistortion", parameters: [
                    kCIInputCenterKey: CIVector(cgPoint: center),
                    kCIInputRadiusKey: min(extent.width, extent.height) * 0.7,
                    kCIInputScaleKey: -style.lean * lean,
                ]).cropped(to: extent)
            }
            if t < delay { return outer }
        }
        func rgb(_ color: ThemeColor) -> CIVector { CIVector(x: color.red, y: color.green, z: color.blue) }
        let arguments: [Any] = [
            inner.clampedToExtent(), outer.clampedToExtent(), CIVector(cgPoint: origin), CIVector(x: direction.dx, y: direction.dy),
            radius, width, strength, rgb(style.front), rgb(style.core), rgb(style.wake),
            style.wakeStrength, style.line, style.bend, style.hard ? 1.0 : 0.0,
            style.wobble, t, style.bloom, style.prism,
        ]
        let margin = width * 1.2
        return kernel.apply(extent: extent, roiCallback: { _, rect in rect.insetBy(dx: -margin, dy: -margin) }, arguments: arguments) ?? outer
    }

    /// The wave: behind the crest `inner`, ahead of it `outer`. Near the crest the screen is pushed along the way it
    /// travels (a lens); a pale line runs at the front, the crest's colour just behind it, and a wake that deepens
    /// and thins towards where it came from. `dir` (0, 0) makes it a ring around `origin`; any other, a band that
    /// left the side at `origin`. `hard` draws it flat, with crisp edges, for the 1-bit and 9x eras.
    private nonisolated static let kernel: CIKernel? = CIKernel(source: """
    kernel vec4 sweep(sampler inner, sampler outer, vec2 origin, vec2 dir, float r, float w, float strength,
                      vec3 front, vec3 crest, vec3 wakeColor, float wakeK, float lineK, float bendK, float hard,
                      float wobble, float time, float bloom, float prism)
    {
        vec2 p = destCoord();
        vec2 v = p - origin;
        float ring = dot(dir, dir) < 0.5 ? 1.0 : 0.0;
        float len = length(v);
        float d = ring > 0.5 ? len : dot(v, dir);
        vec2 n = ring > 0.5 ? (len > 0.001 ? v / len : vec2(0.0)) : dir;
        // A crystal, not a circle: the front swells and gives along the way round, and the shape drifts as it grows.
        float a = ring > 0.5 ? atan(v.y, v.x) : dot(v, vec2(-dir.y, dir.x)) / (w * 6.0);
        float lobes = sin(3.0 * a + time * 1.7) * 0.5 + sin(5.0 * a - time * 2.3 + 1.3) * 0.3 + sin(8.0 * a + time * 3.1 + 2.1) * 0.2;
        float x = (d - r * (1.0 + wobble * lobes) - wobble * w * 1.5 * lobes) / w;
        float bend = strength * bendK * w * exp(-x * x * 1.2) * sign(x + 0.0001);
        // Refraction splits the colours at the crest, as a prism does.
        vec2 qr = p - n * bend * (1.0 + prism);
        vec2 qg = p - n * bend;
        vec2 qb = p - n * bend * (1.0 - prism);
        vec3 a3 = vec3(sample(inner, samplerTransform(inner, qr)).r, sample(inner, samplerTransform(inner, qg)).g, sample(inner, samplerTransform(inner, qb)).b);
        vec3 b3 = vec3(sample(outer, samplerTransform(outer, qr)).r, sample(outer, samplerTransform(outer, qg)).g, sample(outer, samplerTransform(outer, qb)).b);
        float edge = mix(0.6, 0.01, hard);
        float behind = smoothstep(edge, -edge, x);
        vec3 page = mix(b3, a3, behind);
        float core = hard > 0.5 ? step(-0.9, x) * step(x, 0.0) : exp(-pow((x + 0.5) / 0.55, 2.0));
        float line = hard > 0.5 ? step(0.0, x) * step(x, 0.12) : exp(-pow((x - 0.05) / 0.12, 2.0));
        float wake = x < 0.0 ? exp(x / 1.3) * (1.0 - core) : 0.0;
        float haze = x > 0.0 && hard < 0.5 ? exp(-x / 0.8) * 0.12 : 0.0;
        float t = clamp(-x * 0.5, 0.0, 1.0);
        vec3 tone = mix(front, crest, smoothstep(0.0, 0.25, t));
        tone = mix(tone, wakeColor, smoothstep(0.25, 1.0, t));
        float s = hard > 0.5 ? 1.0 : strength;
        float alpha = clamp(core * mix(0.7, 1.0, hard) + wake * wakeK, 0.0, 1.0) * s;
        vec3 rgb = page * (1.0 - haze * strength);
        rgb = mix(rgb, tone, alpha * mix(0.7, 1.0, hard));
        rgb = mix(rgb, front, clamp(line * lineK * s, 0.0, 1.0));
        // Bloom: light spills from the crest both ways, added as light is, never covering the screen.
        float glow = exp(-pow((x + 0.3) / 1.6, 2.0)) * bloom * s;
        rgb = rgb + (crest * 0.6 + front * 0.4) * glow * (1.0 - rgb * 0.6);
        return vec4(clamp(rgb, 0.0, 1.0), 1.0);
    }
    """)
}

/// The filters of a note's wave, compiled before the first note: when the app opens, and when a recording starts with
/// another theme since then.
@MainActor
enum SweepWarmth {
    private static var ready: SweepStyle?

    static func prepare() {
        guard OverlayPreferences.noteBubble, OverlayPreferences.noteBlur else { return }
        let style = OverlayTheme.current().sweep, scale = NSScreen.main?.backingScaleFactor ?? 2
        guard style != ready else { return }
        ready = style
        Task.detached(priority: .utility) { SweepView.warmUp(style, scale: scale) }
    }
}

/// The screen behind, live: a stream of it (without devyat's windows) for the note's backdrop, a few times a
/// second, so what is behind keeps moving under the blur. Stopped when the note ends.
final class LiveScreen: NSObject, SCStreamOutput, @unchecked Sendable {
    private var stream: SCStream?
    private var stopped = false
    private let queue = DispatchQueue(label: "app.nu9ve.devyat.live-screen", qos: .userInteractive)
    private let onFrame: @MainActor (CIImage) -> Void

    init(onFrame: @escaping @MainActor (CIImage) -> Void) { self.onFrame = onFrame }

    @MainActor
    func start(_ screen: NSScreen, excluding windowNumbers: [Int]) async {
        guard let id = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID,
              let filter = await DevyatOutFilter.make(display: id, excluding: Set(windowNumbers.map(CGWindowID.init))) else { return }
        let config = SCStreamConfiguration()
        config.width = Int(screen.frame.width * screen.backingScaleFactor)
        config.height = Int(screen.frame.height * screen.backingScaleFactor)
        config.minimumFrameInterval = CMTime(value: 1, timescale: 30)
        config.showsCursor = false
        config.queueDepth = 3
        let stream = SCStream(filter: filter, configuration: config, delegate: nil)
        do {
            try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
            try await stream.startCapture()
            // Stopped while it was starting (a short note): not left running behind it.
            if stopped { try? await stream.stopCapture() } else { self.stream = stream }
        } catch {}
    }

    @MainActor
    func stop() {
        stopped = true
        let stream = self.stream
        self.stream = nil
        Task { try? await stream?.stopCapture() }
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        // Only whole new pictures: an idle, blank or suspended frame would put black (or nothing) behind the note.
        guard type == .screen, Self.complete(sampleBuffer), let buffer = sampleBuffer.imageBuffer else { return }
        let frame = UncheckedFrame(image: CIImage(cvPixelBuffer: buffer))
        let deliver = onFrame
        DispatchQueue.main.async { MainActor.assumeIsolated { deliver(frame.image) } }
    }
}

extension LiveScreen {
    static func complete(_ sampleBuffer: CMSampleBuffer) -> Bool {
        guard let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let raw = attachments.first?[.status] as? Int, let status = SCFrameStatus(rawValue: raw) else { return false }
        return status == .complete
    }
}

private struct UncheckedFrame: @unchecked Sendable { let image: CIImage }
