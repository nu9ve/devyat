import AppKit
import Combine
import DevyatCapture
import DevyatCore
import SwiftUI

// Two overlays, each for its own moment:
// - Recording (⌘⇧9, the pad, the suite page): by default the camera guide, a dashed frame where Clipper's multicam
//   will put the camera over the screen, with the clock inside; it can be dragged to another corner and given another
//   aspect or size, and each change goes to `scene.ndjson` (`pip_layout`) for Clipper. Or just a small clock at the
//   top. Neither reaches the video: every capture of a display leaves devyat's own windows out
//   (`CaptureEngine.resolve`), a window capture only sees that window, and clicks on devyat are not logged.
// - Voice note (⌘⇧8, the pad): a glass bubble in the middle of the screen in use, with the waveform and what is
//   heard, over a blur of what is behind. What matters is what is said, not what is seen. It pops when the note ends.

/// What the recorded screen shows while recording.
enum RecordingOverlayMode: String, CaseIterable {
    case guide, clock, off
    var title: String {
        switch self {
        case .guide: "El recuadro de la cámara, con el tiempo"
        case .clock: "Sólo el tiempo, arriba"
        case .off: "Nada"
        }
    }
}

/// Whether each overlay shows, in the app's defaults (a separate domain in QA).
enum OverlayPreferences {
    static let recordingModeKey = "overlay.recording"
    static let cameraGuideKey = "overlay.cameraGuide"
    static let noteBubbleKey = "overlay.noteBubble"
    static let noteBlurKey = "overlay.noteBlur"
    static let noteLiveKey = "overlay.noteLive"

    static var recordingMode: RecordingOverlayMode {
        ThemeStore.defaults.string(forKey: recordingModeKey).flatMap(RecordingOverlayMode.init(rawValue:)) ?? .guide
    }
    static var noteBubble: Bool { flag(noteBubbleKey) }
    static var noteBlur: Bool { flag(noteBlurKey) }
    /// What is behind the note keeps moving under the blur (on), or holds still while you speak (off).
    static var noteLive: Bool { flag(noteLiveKey) }

    /// The last camera guide: the next recording starts where the last one left it.
    static var cameraGuide: CameraGuide {
        get { ThemeStore.defaults.data(forKey: cameraGuideKey).flatMap { try? JSONDecoder().decode(CameraGuide.self, from: $0) } ?? CameraGuide() }
        set { ThemeStore.defaults.set(try? JSONEncoder().encode(newValue), forKey: cameraGuideKey) }
    }

    private static func flag(_ key: String) -> Bool { ThemeStore.defaults.object(forKey: key) as? Bool ?? true }
}

/// Where the overlays go and how a level draws; pure, for the tests.
enum OverlayLayout {
    /// Top center of the visible frame (below the menu bar and the notch), a gap under it.
    static func clockOrigin(size: CGSize, visible: CGRect, gap: CGFloat = 8) -> CGPoint {
        CGPoint(x: (visible.midX - size.width / 2).rounded(), y: (visible.maxY - size.height - gap).rounded())
    }

    /// Centered, a little above the middle, where the eyes go first.
    static func bubbleOrigin(size: CGSize, screen: CGRect) -> CGPoint {
        CGPoint(x: (screen.midX - size.width / 2).rounded(), y: (screen.midY - size.height / 2 + screen.height * 0.06).rounded())
    }

    /// A voice level (dBFS) as the height of a bar, 0…1: -55 dB or less is a resting line, -12 dB fills it.
    static func bar(_ db: Float, top: Float = -12) -> CGFloat {
        let floor: Float = -55
        return CGFloat(min(1, max(0, (db - floor) / (top - floor))))
    }

    /// `m:ss`, or `h:mm:ss` from an hour on.
    static func clock(_ seconds: TimeInterval) -> String {
        let value = Int(max(0, seconds))
        return value >= 3600
            ? String(format: "%d:%02d:%02d", value / 3600, (value / 60) % 60, value % 60)
            : String(format: "%d:%02d", value / 60, value % 60)
    }

    /// The end of what was heard, so the newest words are always in view.
    static func tail(_ text: String, _ limit: Int) -> String {
        let flat = text.replacingOccurrences(of: "\n", with: " ").trimmingCharacters(in: .whitespaces)
        guard flat.count > limit else { return flat }
        let cut = flat.suffix(limit)
        let word = cut.firstIndex(of: " ").map { cut[cut.index(after: $0)...] } ?? cut
        return "…" + word
    }

    /// What ends the note, said for the control that started it.
    static func hint(trigger: String?) -> String {
        switch trigger {
        case "hotkey": "⌘⇧8 o un clic para terminar · si lo mantienes, suelta para guardar"
        case "midi", "suite": "El pad otra vez o un clic para terminar"
        default: "Un clic o ⌘⇧8 para terminar"
        }
    }
}

/// A borderless panel that never takes the keyboard nor activates devyat.
final class OverlayPanel: NSPanel {
    init(level: NSWindow.Level, clickThrough: Bool) {
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        self.level = level
        ignoresMouseEvents = clickThrough
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        isReleasedWhenClosed = false
        hidesOnDeactivate = false
        animationBehavior = .none
        isMovable = false
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

extension View {
    /// Liquid Glass on macOS 26; a thin material before.
    @ViewBuilder func overlayGlass<S: Shape>(in shape: S) -> some View {
        if #available(macOS 26, *) {
            self.glassEffect(.regular, in: shape)
        } else {
            self.background(.ultraThinMaterial, in: shape)
        }
    }
}

private extension NSScreen {
    static var withMouse: NSScreen? {
        let point = NSEvent.mouseLocation
        return screens.first { NSMouseInRect(point, $0.frame, false) } ?? main
    }
}

// MARK: - Recording overlay

@MainActor
final class RecordingClockState: ObservableObject {
    @Published var phase: RecordingState = .idle
    @Published var countdown = 0
    @Published var started: Date?
    @Published var markers = 0
    /// What went wrong last in this recording, for as long as it lasts; the triangle stays with it.
    @Published var warning: String?
    /// The warning is written out: for a while after it comes, then the triangle alone, with the words on hover.
    @Published var warningShown = false
    @Published var leaving = false
    var theme = OverlayTheme(palette: DevyatPalette(DevyatAppearanceRecord.defaults, systemDark: true))
    /// The voice while recording, beside the clock. It fills lower than in the note's big bubble: a quiet input (speech at
    /// -38 dB, which mic.wav raises when the recording stops) has to show in a few points.
    let voice = VoiceBars(count: 14, top: -26)
    /// Global rect of the panel, to fade the clock when the mouse comes near.
    var zone: CGRect = .zero

    // The camera guide.
    @Published var guide = CameraGuide()
    @Published var dragging = false
    /// Corner radius of the guide, in points.
    @Published var radius: CGFloat = 12
    /// The choices open under the guide's controls.
    @Published var picker: GuidePicker?
    /// The pixels `screen.mov` will have, for the small picture of the render.
    var screenPixels = CGSize(width: 1920, height: 1080)
    var onDrag: (_ ended: Bool) -> Void = { _ in }
    var onEdit: (_ edit: (inout CameraGuide) -> Void) -> Void = { _ in }
}

/// What the guide's controls have open: the layouts, the aspects or the sizes, each one a click away.
enum GuidePicker { case layout, aspect, size }

/// A hosting view that takes the first click of a panel that never becomes key, and never resizes it.
final class FirstClickHostingView<Content: View>: NSHostingView<Content> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

/// The overlay on the screen being recorded: the camera guide or the clock. Outside the recording.
@MainActor
final class RecordingOverlay {
    private enum Kind { case clock, guide }

    private let model: AppModel
    private let state = RecordingClockState()
    private var panel: OverlayPanel?
    private var kind: Kind?
    private var watch: AnyCancellable?
    private var hideTask: Task<Void, Never>?
    /// The recorded area in global AppKit points, and the size in pixels `screen.mov` will have.
    private var area: CGRect = .zero
    private var pixels: CGSize = .zero
    /// The visible part of the recorded area (below the menu bar, beside the Dock): where the card goes.
    private var visible: CGRect = .zero
    private var dragStart: (mouse: CGPoint, origin: CGPoint)?
    private var settling: Timer?
    /// One `pip_layout` line per gesture, once the guide holds still.
    private var settler = CameraGuideSettler()
    private var flushTask: Task<Void, Never>?
    private var warningTask: Task<Void, Never>?
    /// Reads the voice's level while there is something to draw it on.
    private var voiceTimer: Timer?
    private static let clockSize = CGSize(width: 260, height: 56)
    /// Room under the clock for the words of a warning.
    private static let warningHeight: CGFloat = 84
    /// The card of the layouts that are not a PiP: the clock, a small picture of the render and the controls.
    private static let cardWidth: CGFloat = 300

    init(model: AppModel) {
        self.model = model
        state.onDrag = { [weak self] ended in self?.drag(ended: ended) }
        state.onEdit = { [weak self] edit in self?.change(edit) }
        watch = model.objectWillChange.sink { [weak self] _ in DispatchQueue.main.async { self?.refresh() } }
        refresh()
    }

    func refresh() {
        let phase = model.state
        let mode = OverlayPreferences.recordingMode
        let wanted = phase != .idle && mode != .off
        let began = phase == .recording && state.phase != .recording
        if began { state.started = Date() }
        if phase != .recording, phase != .stopping, state.started != nil { state.started = nil }
        // The model changes several times a second; what did not change here must not draw the overlay again.
        if state.phase != phase { state.phase = phase }
        if state.countdown != model.countdownRemaining { state.countdown = model.countdownRemaining }
        if state.markers != model.markerCount { state.markers = model.markerCount }
        if state.warning != model.liveIssues.last { warn(model.liveIssues.last) }
        if wanted { present(mode) } else { dismiss() }
        if began { SweepWarmth.prepare() }
        listen(wanted && phase == .recording)
        // The guide as it is when the recording starts is the session's first `pip_layout`, once it holds still.
        if began, kind == .guide {
            settler.begin(state.guide, at: CACurrentMediaTime())
            scheduleFlush()
        }
        if phase != .recording, settler.active {
            settler.end()
            flushTask?.cancel(); flushTask = nil
        }
    }

    private func warn(_ message: String?) {
        state.warning = message
        state.warningShown = message != nil
        warningTask?.cancel(); warningTask = nil
        guard message != nil else { return }
        warningTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(12))
            guard !Task.isCancelled else { return }
            self?.state.warningShown = false
        }
    }

    /// Same pace as the waveform of a voice note.
    private func listen(_ on: Bool) {
        guard on != (voiceTimer != nil) else { return }
        guard on else {
            voiceTimer?.invalidate(); voiceTimer = nil
            state.voice.take(nil)
            return
        }
        let timer = Timer(timeInterval: 1.0 / 24, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.state.voice.take(self.model.voiceLevel)
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        voiceTimer = timer
    }

    // MARK: Showing

    /// Over the blurred screen of a note while there is one: the time and the voice of the recording stay in sight.
    /// Under the note's bubble, and under menus the rest of the time.
    func stayAbove(_ covered: Bool) {
        level = covered ? Self.aboveBackdrop : .statusBar
        panel?.level = level
    }

    /// The backdrop is at the level of menus and the bubble two above it.
    static let aboveBackdrop = NSWindow.Level(rawValue: NSWindow.Level.popUpMenu.rawValue + 1)
    private var level = NSWindow.Level.statusBar

    private func present(_ mode: RecordingOverlayMode) {
        hideTask?.cancel(); hideTask = nil
        if state.leaving { state.leaving = false }
        guard panel == nil else { return }
        state.theme = .current()
        if mode == .guide, model.preset.captureMode != .window, let area = recordedArea() {
            self.area = area.points
            pixels = area.pixels
            visible = area.visible
            state.screenPixels = pixels
            state.picker = nil
            state.guide = OverlayPreferences.cameraGuide
            let panel = OverlayPanel(level: level, clickThrough: false)
            panel.setFrame(guideFrame(), display: false)
            state.radius = radius()
            let host = FirstClickHostingView(rootView: CameraGuideView(state: state))
            host.sizingOptions = []
            panel.contentView = host
            panel.orderFrontRegardless()
            self.panel = panel
            kind = .guide
            return
        }
        guard let screen = recordedScreen() else { return }
        let panel = OverlayPanel(level: level, clickThrough: true)
        let frame = CGRect(origin: OverlayLayout.clockOrigin(size: Self.clockSize, visible: screen.visibleFrame), size: Self.clockSize)
        panel.setFrame(CGRect(x: frame.minX, y: frame.minY - Self.warningHeight, width: frame.width,
                              height: frame.height + Self.warningHeight), display: false)
        state.zone = frame.insetBy(dx: 40, dy: -24)
        panel.contentView = Self.host(RecordingClockView(state: state))
        panel.orderFrontRegardless()
        self.panel = panel
        kind = .clock
    }

    private func dismiss() {
        guard panel != nil, hideTask == nil else { return }
        state.leaving = true
        hideTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(320))
            guard let self, !Task.isCancelled else { return }
            self.panel?.orderOut(nil)
            self.panel = nil
            self.kind = nil
            self.hideTask = nil
        }
    }

    // MARK: The camera guide

    /// The guide in global points: Clipper's rect over the recorded area, cut to it; for another layout, the card
    /// in the corner of `pip_position` (its side is the camera's).
    private func guideFrame() -> CGRect {
        guard state.guide.layout.isPiP else { return cardFrame() }
        let r = state.guide.rect(screen: pixels)
        let frame = CGRect(x: area.minX + r.minX * area.width, y: area.maxY - r.maxY * area.height,
                           width: r.width * area.width, height: r.height * area.height)
        let cut = frame.intersection(area)
        return (cut.isNull || cut.width < 40 || cut.height < 40) ? frame : cut.integral
    }

    private func cardFrame() -> CGRect {
        let canvas = state.guide.canvasSize(screen: pixels)
        let inner = Self.cardWidth - 20
        let picture = min(180, max(150, inner * CGFloat(canvas.height) / CGFloat(max(1, canvas.width))))
        let size = CGSize(width: Self.cardWidth, height: (picture + 108).rounded())
        let room = visible.isEmpty ? area : visible
        let inset: CGFloat = 16
        let corner = state.guide.corner
        let x = corner.isLeft ? room.minX + inset : room.maxX - size.width - inset
        let y = corner.isTop ? room.maxY - size.height - inset : room.minY + inset
        return CGRect(origin: CGPoint(x: x, y: y), size: size).integral
    }

    private func radius() -> CGFloat {
        CGFloat(state.guide.radiusFraction(screen: pixels)) * area.height
    }

    private func drag(ended: Bool) {
        guard let panel else { return }
        let mouse = NSEvent.mouseLocation
        if !ended {
            if dragStart == nil {
                settling?.invalidate(); settling = nil
                dragStart = (mouse, panel.frame.origin); state.dragging = true
                state.picker = nil
            }
            guard let start = dragStart else { return }
            panel.setFrameOrigin(CGPoint(x: start.origin.x + mouse.x - start.mouse.x, y: start.origin.y + mouse.y - start.mouse.y))
            return
        }
        dragStart = nil
        state.dragging = false
        guard area.width > 0, area.height > 0 else { return }
        let center = CGPoint(x: (panel.frame.midX - area.minX) / area.width, y: (area.maxY - panel.frame.midY) / area.height)
        change { $0.corner = CameraGuide.corner(nearest: center) }
    }

    /// A change from the guide's controls: kept for the next recording, drawn, and logged while recording. Only
    /// where it lands counts: the drag itself is never logged, a drop on the same corner logs nothing, and changes
    /// closer than 300 ms are one line, the last, with the time it landed (`CameraGuideSettler`).
    private func change(_ edit: (inout CameraGuide) -> Void) {
        var guide = state.guide
        edit(&guide)
        let changed = guide != state.guide
        state.guide = guide
        OverlayPreferences.cameraGuide = guide
        state.radius = radius()
        settle(to: guideFrame())
        if changed {
            settler.propose(guide, at: CACurrentMediaTime())
            scheduleFlush()
        }
    }

    /// Writes the pending line once the guide has held still, with the session's `t` of when it landed.
    private func scheduleFlush() {
        flushTask?.cancel(); flushTask = nil
        guard let due = settler.due else { return }
        let wait = max(0, due - CACurrentMediaTime())
        flushTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(wait))
            guard !Task.isCancelled else { return }
            self?.flush()
        }
    }

    private func flush() {
        let now = CACurrentMediaTime()
        guard let line = settler.settle(now: now) else { return scheduleFlush() }
        // The host clock of `CACurrentMediaTime` is the one the session's `t` is counted on.
        let ago = Int64(((now - line.at) * 1_000_000).rounded()), pixels = pixels
        model.logScene { line.guide.event(t: $0 - ago, screen: pixels, source: line.source) }
    }

    /// The panel goes to its place on the glass spring: past it a little, and back.
    private func settle(to target: CGRect) {
        settling?.invalidate(); settling = nil
        guard let panel else { return }
        let from = panel.frame
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, from != target else {
            panel.setFrame(target, display: true)
            return
        }
        let start = CACurrentMediaTime()
        let timer = Timer(timeInterval: 1.0 / 120, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                let t = CACurrentMediaTime() - start
                let p = CGFloat(GlassMotion.spring(t, response: 0.42, damping: 0.62))
                func mix(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + (b - a) * p }
                let frame = CGRect(x: mix(from.minX, target.minX), y: mix(from.minY, target.minY),
                                   width: mix(from.width, target.width), height: mix(from.height, target.height))
                panel.setFrame(t >= 0.75 ? target : frame, display: true)
                if t >= 0.75 { self?.settling?.invalidate(); self?.settling = nil }
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        settling = timer
    }

    /// The display or region the preset records, in global points, and the pixels of its `screen.mov`.
    private func recordedArea() -> (points: CGRect, pixels: CGSize, visible: CGRect)? {
        let preset = model.preset
        guard let screen = CaptureEngine.targetScreen(for: preset) else { return nil }
        var points = screen.frame
        if preset.captureMode == .region {
            let region = preset.region
            guard region.width > 0, region.height > 0 else { return nil }
            points = CGRect(x: screen.frame.minX + region.x, y: screen.frame.maxY - region.y - region.height,
                            width: region.width, height: region.height)
        }
        // The engine never enlarges, and caps the longer side at the preset's maximum.
        var pixels = CGSize(width: points.width * screen.backingScaleFactor, height: points.height * screen.backingScaleFactor)
        let longest = max(pixels.width, pixels.height), cap = CGFloat(preset.maximumDimension)
        if cap > 0, longest > cap { pixels = CGSize(width: pixels.width * cap / longest, height: pixels.height * cap / longest) }
        let visible = screen.visibleFrame.intersection(points)
        return (points, pixels, visible.isNull ? points : visible)
    }

    /// A hosting view that never resizes its panel.
    static func host<V: View>(_ view: V) -> NSView {
        let hosting = NSHostingView(rootView: view)
        hosting.sizingOptions = []
        return hosting
    }

    /// The screen the preset records: its display (or the region's), or the window's screen.
    private func recordedScreen() -> NSScreen? {
        let preset = model.preset
        if preset.captureMode == .window {
            return Self.screen(ofWindow: preset.windowApplicationBundleID, title: preset.windowTitle) ?? .withMouse
        }
        return CaptureEngine.targetScreen(for: preset) ?? .withMouse
    }

    private static func screen(ofWindow bundleID: String?, title: String?) -> NSScreen? {
        guard let bundleID else { return nil }
        let pids = Set(NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).map(\.processIdentifier))
        guard !pids.isEmpty, let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] else { return nil }
        let window = list.first { entry in
            guard let pid = entry[kCGWindowOwnerPID as String] as? pid_t, pids.contains(pid) else { return false }
            return title == nil || (entry[kCGWindowName as String] as? String) == title
        }
        guard let bounds = window?[kCGWindowBounds as String] as? [String: CGFloat],
              let x = bounds["X"], let y = bounds["Y"], let width = bounds["Width"], let height = bounds["Height"] else { return nil }
        // CoreGraphics counts from the top of the main screen; AppKit from its bottom.
        let mainHeight = NSScreen.screens.first?.frame.height ?? 0
        let center = CGPoint(x: x + width / 2, y: mainHeight - (y + height / 2))
        return NSScreen.screens.first { NSMouseInRect(center, $0.frame, false) }
    }
}

/// What the recording is doing, for the clock and the guide.
private struct RecordingStatusLabel: View {
    @ObservedObject var state: RecordingClockState
    let now: Date
    let beat: Bool

    /// A small camera frame has less room: a shorter waveform, or only the clock.
    var body: some View {
        ViewThatFits(in: .horizontal) {
            pill(bars: state.voice.count)
            pill(bars: 6)
            pill(bars: 0)
        }
    }

    private func pill(bars: Int) -> some View {
        HStack(spacing: 8) {
            switch state.phase {
            case .countdown:
                Image(systemName: "record.circle").foregroundStyle(state.theme.live)
                Text("Empieza en \(state.countdown)").monospacedDigit()
            case .preparing:
                Image(systemName: "record.circle").foregroundStyle(.red.opacity(0.6))
                Text("Preparando…")
            case .stopping:
                Image(systemName: "hourglass")
                Text("Guardando…")
            case .recording, .idle:
                Circle().fill(state.theme.live).frame(width: 10, height: 10).opacity(beat ? 1 : 0.35)
                Text(OverlayLayout.clock(state.started.map { now.timeIntervalSince($0) } ?? 0)).monospacedDigit()
                if bars > 0, state.phase == .recording { RecordingVoiceMeter(voice: state.voice, theme: state.theme, count: bars) }
                if state.markers > 0 {
                    Label("\(state.markers)", systemImage: "diamond.fill").labelStyle(.titleAndIcon)
                        .font(state.theme.body(12, weight: .semibold)).foregroundStyle(state.theme.muted)
                }
                if let warning = state.warning {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.yellow)
                        .help(warning).accessibilityLabel(warning)
                }
            }
        }
        .font(state.theme.body(15, weight: .semibold))
        .foregroundStyle(state.theme.glass ? Color.primary : state.theme.ink)
        .padding(.horizontal, 14).padding(.vertical, 7)
        .overlaySurface(state.theme, in: state.theme.capsule)
        .contentTransition(.numericText())
    }
}

/// The words of the triangle, under the clock.
private struct RecordingWarning: View {
    @ObservedObject var state: RecordingClockState

    var body: some View {
        if state.warningShown, let warning = state.warning, state.phase == .recording {
            Text(warning)
                .font(state.theme.body(12, weight: .medium))
                .foregroundStyle(state.theme.glass ? Color.primary : state.theme.ink)
                .lineLimit(4).fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 10).padding(.vertical, 7)
                .overlaySurface(state.theme, in: RoundedRectangle(cornerRadius: state.theme.glass ? 12 : CGFloat(state.theme.skin.panelRadius), style: .continuous))
                .transition(.opacity)
        }
    }
}

/// That the microphone hears you: the waveform of the voice notes, small. A flat line is silence.
private struct RecordingVoiceMeter: View {
    @ObservedObject var voice: VoiceBars
    let theme: OverlayTheme
    let count: Int

    var body: some View {
        if voice.listening {
            Waveform(voice: voice, count: count, color: theme.live)
                .frame(width: CGFloat(count) * 4, height: 18)
                .accessibilityElement()
                .accessibilityLabel("Nivel del micrófono")
                .accessibilityValue(voice.heard ? "Se oye" : "En silencio")
        }
    }
}

private struct RecordingClockView: View {
    @ObservedObject var state: RecordingClockState
    @State private var shown = false
    private let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion

    var body: some View {
        VStack(spacing: 6) {
            clock
            RecordingWarning(state: state)
        }
        .animation(.easeInOut(duration: 0.25), value: state.warningShown)
        .scaleEffect(reduceMotion ? 1 : (shown && !state.leaving ? 1 : 0.6), anchor: .top)
        .opacity(shown && !state.leaving ? 1 : 0)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .padding(.top, 4)
        .onAppear { withAnimation(.spring(response: 0.42, dampingFraction: 0.68)) { shown = true } }
        .animation(.easeIn(duration: 0.25), value: state.leaving)
    }

    private var clock: some View {
        TimelineView(.periodic(from: .now, by: 0.5)) { context in
            let tick = Int(context.date.timeIntervalSinceReferenceDate * 2)
            RecordingStatusLabel(state: state, now: context.date, beat: tick % 2 == 0)
                .opacity(NSMouseInRect(NSEvent.mouseLocation, state.zone, false) ? 0.18 : 1)
                .animation(.easeInOut(duration: 0.45), value: tick)
        }
    }
}

/// The dashed frame where the camera goes in Clipper, the clock inside, and its controls. For a layout that is not a
/// PiP, a card in the corner with a small picture of the render instead: those leave the screen whole (or shrink
/// it), so a frame over it would only get in the way.
private struct CameraGuideView: View {
    @ObservedObject var state: RecordingClockState
    @State private var shown = false
    private let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion

    var body: some View {
        Group {
            if state.guide.layout.isPiP { frame } else { card }
        }
        .gesture(DragGesture(minimumDistance: 3, coordinateSpace: .global)
            .onChanged { _ in state.onDrag(false) }
            .onEnded { _ in state.onDrag(true) })
        // In from 92 % on the glass spring; it swells a little in the hand; out, it sinks a little and goes.
        .scaleEffect(reduceMotion ? 1 : (state.leaving ? 0.97 : (shown ? (state.dragging ? 1.03 : 1) : 0.92)))
        .opacity(shown && !state.leaving ? 1 : 0)
        .onAppear { withAnimation(.spring(response: 0.38, dampingFraction: 0.6)) { shown = true } }
        .animation(.easeOut(duration: 0.15), value: state.leaving)
        .animation(.spring(response: 0.3, dampingFraction: 0.6), value: state.dragging)
        .animation(.spring(response: 0.3, dampingFraction: 0.8), value: state.picker)
        .animation(.easeInOut(duration: 0.25), value: state.warningShown)
        .help(help)
    }

    private var help: String {
        let layout = state.guide.layout
        if layout.isPiP {
            return "Donde Clipper pondrá la cámara en multicam (\(state.guide.corner.title)). Arrástralo a otra esquina o elige una en la cuadrícula; no sale en el video."
        }
        let side = layout.hasSide ? (state.guide.cameraOnRight ? ", cámara a la derecha" : ", cámara a la izquierda") : ""
        return "Cómo quedará en Clipper: \(layout.title.lowercased())\(side). Arrastra la tarjeta o usa la cuadrícula; no sale en el video."
    }

    private var frame: some View {
        let shape = RoundedRectangle(cornerRadius: state.radius, style: .continuous)
        return ZStack {
            shape.fill(Color.black.opacity(state.dragging ? 0.28 : 0.14))
            shape.strokeBorder(Color.black.opacity(0.45), lineWidth: 3)
            if state.theme.skin == .classicMac {
                // The marching ants of a selection.
                TimelineView(.periodic(from: .now, by: 0.12)) { context in
                    shape.strokeBorder(state.theme.palette.surface, lineWidth: 1.5)
                        .overlay(shape.strokeBorder(state.theme.outline, style: StrokeStyle(lineWidth: 1.5, dash: [4, 4],
                            dashPhase: CGFloat(Int(context.date.timeIntervalSinceReferenceDate / 0.12) % 8))))
                }
            } else {
                shape.strokeBorder(state.theme.outline, style: StrokeStyle(lineWidth: 1.5, dash: state.theme.dash))
            }
            VStack(alignment: .leading, spacing: 0) {
                // The layouts need the room of the clock in a small frame.
                if state.picker != .layout { clock }
                if state.picker == nil, !state.dragging { RecordingWarning(state: state).padding(.top, 6) }
                Spacer(minLength: 6)
                if state.dragging {
                    dragHint
                    Spacer(minLength: 6)
                }
                if let picker = state.picker {
                    choices(picker).padding(.bottom, 6)
                }
                controls
            }
            .padding(10)
        }
        .contentShape(shape)
    }

    private var card: some View {
        let shape = RoundedRectangle(cornerRadius: state.theme.glass ? 22 : CGFloat(state.theme.skin.panelRadius), style: .continuous)
        return VStack(alignment: .leading, spacing: 8) {
            clock
            RecordingWarning(state: state)
            Group {
                if state.dragging {
                    dragHint.frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if state.picker == .layout {
                    choices(.layout)
                } else {
                    GuideRenderPicture(guide: state.guide, screen: state.screenPixels, theme: state.theme)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            controls
        }
        .padding(10)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .overlaySurface(state.theme, in: shape)
        .contentShape(shape)
    }

    private var clock: some View {
        TimelineView(.periodic(from: .now, by: 0.5)) { context in
            let tick = Int(context.date.timeIntervalSinceReferenceDate * 2)
            RecordingStatusLabel(state: state, now: context.date, beat: tick % 2 == 0)
                .animation(.easeInOut(duration: 0.45), value: tick)
        }
    }

    private var dragHint: some View {
        Text("Suelta cerca de una esquina")
            .font(state.theme.body(12, weight: .semibold))
            .padding(.horizontal, 10).padding(.vertical, 5)
            .overlaySurface(state.theme, in: state.theme.capsule)
            .frame(maxWidth: .infinity)
    }

    private var controls: some View {
        let guide = state.guide
        return HStack(spacing: 6) {
            GuideButton(theme: state.theme, selected: state.picker == .layout, help: "Layout de Clipper: \(guide.layout.title)") {
                toggle(.layout)
            } label: {
                GuideLayoutGlyph(layout: guide.layout, right: guide.cameraOnRight)
            }
            GuideCornerGrid(theme: state.theme, corner: guide.corner, sides: guide.layout.hasSide) { corner in
                state.picker = nil
                state.onEdit { $0.corner = corner }
            }
            if guide.layout.isPiP {
                Spacer(minLength: 2)
                GuideButton(theme: state.theme, title: guide.aspect.rawValue, selected: state.picker == .aspect,
                            help: "Proporción de la cámara") { toggle(.aspect) }
                GuideButton(theme: state.theme, title: guide.size.rawValue.uppercased(), selected: state.picker == .size,
                            help: "Tamaño de la cámara") { toggle(.size) }
            } else {
                Text(guide.layout.shortTitle).font(state.theme.body(12, weight: .semibold)).lineLimit(1)
                Spacer(minLength: 2)
            }
        }
        .foregroundStyle(state.theme.glass ? Color.primary : state.theme.ink)
        .padding(.leading, 4).padding(.trailing, 4).padding(.vertical, 4)
        .overlaySurface(state.theme, in: state.theme.capsule)
    }

    private func toggle(_ picker: GuidePicker) {
        state.picker = state.picker == picker ? nil : picker
    }

    /// Every choice of one control at once: one click picks it and closes them.
    @ViewBuilder private func choices(_ picker: GuidePicker) -> some View {
        let guide = state.guide
        switch picker {
        case .aspect:
            choiceRow(CameraGuide.Aspect.allCases, selected: guide.aspect, title: \.rawValue) { guide, value in guide.aspect = value }
        case .size:
            choiceRow(CameraGuide.Size.allCases, selected: guide.size, title: { $0.rawValue.uppercased() }) { guide, value in guide.size = value }
        case .layout:
            let canvas = guide.canvasSize(screen: state.screenPixels)
            let layouts = CameraGuide.Layout.available(canvasWidth: canvas.width, height: canvas.height)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 58, maximum: 96), spacing: 6)], spacing: 6) {
                ForEach(layouts, id: \.self) { layout in
                    var option = guide
                    let _ = option.layout = layout
                    Button {
                        pick { $0.layout = layout }
                    } label: {
                        VStack(spacing: 2) {
                            GuideRenderPicture(guide: option, screen: state.screenPixels, theme: state.theme, compact: true)
                                .padding(2)
                                .overlay(RoundedRectangle(cornerRadius: 5, style: .continuous)
                                    .strokeBorder(layout == guide.layout ? state.theme.outline : .clear, lineWidth: 2))
                            Text(layout.shortTitle).font(state.theme.body(10, weight: .semibold)).lineLimit(1).minimumScaleFactor(0.8)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(layout.title)
                }
            }
            .padding(6)
            .foregroundStyle(state.theme.glass ? Color.primary : state.theme.ink)
            .overlaySurface(state.theme, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        }
    }

    private func choiceRow<Value: Hashable>(_ values: [Value], selected: Value, title: @escaping (Value) -> String,
                                            set: @escaping (inout CameraGuide, Value) -> Void) -> some View {
        HStack(spacing: 4) {
            ForEach(values, id: \.self) { value in
                GuideButton(theme: state.theme, title: title(value), selected: value == selected, help: title(value)) {
                    pick { set(&$0, value) }
                }
            }
        }
        .padding(4)
        .frame(maxWidth: .infinity)
        .foregroundStyle(state.theme.glass ? Color.primary : state.theme.ink)
        .overlaySurface(state.theme, in: state.theme.capsule)
    }

    private func pick(_ edit: (inout CameraGuide) -> Void) {
        state.picker = nil
        state.onEdit(edit)
    }
}

/// A small picture of Clipper's render for a guide: the frame, the screen and the camera.
private struct GuideRenderPicture: View {
    let guide: CameraGuide
    let screen: CGSize
    let theme: OverlayTheme
    var compact = false

    var body: some View {
        let composition = guide.composition(screen: screen)
        let aspect = composition.canvas.width / max(1, composition.canvas.height)
        Canvas { context, size in
            let scale = size.width / max(1, composition.canvas.width)
            func place(_ r: CGRect) -> CGRect { CGRect(x: r.minX * scale, y: r.minY * scale, width: r.width * scale, height: r.height * scale) }
            let radius: CGFloat = compact ? 1.5 : 3
            context.fill(Path(roundedRect: CGRect(origin: .zero, size: size), cornerRadius: compact ? 3 : 6), with: .color(.black.opacity(0.55)))
            func drawScreen() {
                guard let rect = composition.screen.map(place) else { return }
                context.fill(Path(roundedRect: rect, cornerRadius: radius), with: .color(.white.opacity(0.55)))
                if !compact, rect.width > 60 {
                    // Two lines of «text», so it reads as the screen.
                    for (n, share) in [0.5, 0.32].enumerated() {
                        let line = CGRect(x: rect.minX + rect.width * 0.08, y: rect.minY + rect.height * (0.2 + 0.14 * Double(n)),
                                          width: rect.width * share, height: max(2, rect.height * 0.05))
                        context.fill(Path(roundedRect: line, cornerRadius: 1), with: .color(.black.opacity(0.25)))
                    }
                }
            }
            func drawCamera() {
                guard let rect = composition.camera.map(place) else { return }
                let shape = Path(roundedRect: rect, cornerRadius: radius)
                context.fill(shape, with: .color(theme.palette.accent.opacity(0.9)))
                context.stroke(shape, with: .color(.black.opacity(0.35)), lineWidth: 0.5)
                let side = min(rect.width, rect.height) * (compact ? 0.5 : 0.36)
                if side > 6 {
                    context.draw(Image(systemName: "person.fill"), in: CGRect(x: rect.midX - side / 2, y: rect.midY - side / 2, width: side, height: side))
                }
            }
            if composition.cameraOnTop { drawScreen(); drawCamera() } else { drawCamera(); drawScreen() }
        }
        .foregroundStyle(theme.palette.onAccent)
        .aspectRatio(aspect, contentMode: .fit)
        .accessibilityLabel(guide.layout.title)
    }
}

/// The layout as a glyph for its button: the frame, and where the camera is.
private struct GuideLayoutGlyph: View {
    let layout: CameraGuide.Layout
    let right: Bool

    var body: some View {
        Canvas { context, size in
            let frame = CGRect(origin: .zero, size: size).insetBy(dx: 0.75, dy: 0.75)
            context.stroke(Path(roundedRect: frame, cornerRadius: 2), with: .foreground, lineWidth: 1.2)
            let w = frame.width, h = frame.height, x = frame.minX, y = frame.minY
            let camera: CGRect
            switch layout {
            case .pip: camera = CGRect(x: x + w * (right ? 0.6 : 0.08), y: y + h * 0.15, width: w * 0.32, height: h * 0.4)
            case .pipCenter: camera = CGRect(x: x + w * 0.25, y: y + h * 0.25, width: w * 0.5, height: h * 0.5)
            case .splitFocus: camera = CGRect(x: x + (right ? w * 2 / 3 : 0), y: y, width: w / 3, height: h)
            case .splitEqual: camera = CGRect(x: x + (right ? w / 2 : 0), y: y, width: w / 2, height: h)
            case .cineRail: camera = CGRect(x: x + w * (right ? 0.72 : 0.06), y: y + h * 0.12, width: w * 0.22, height: h * 0.76)
            case .diptych: camera = CGRect(x: x + w * (right ? 0.58 : 0.06), y: y + h * 0.18, width: w * 0.36, height: h * 0.64)
            case .doors: camera = CGRect(x: x + w * (right ? 0.45 : 0.08), y: y + h * 0.2, width: w * 0.47, height: h * 0.6)
            case .screen: camera = .zero
            case .camera: camera = frame
            }
            if layout == .screen {
                context.stroke(Path(CGRect(x: x + w * 0.2, y: y + h * 0.3, width: w * 0.6, height: h * 0.4)), with: .foreground, lineWidth: 1)
            } else {
                context.fill(Path(roundedRect: camera, cornerRadius: 1.5), with: .foreground)
            }
        }
        .frame(width: 20, height: 13)
    }
}

/// Four corners in two rows: one click sends the camera there. With a side layout, the column is the side.
private struct GuideCornerGrid: View {
    let theme: OverlayTheme
    let corner: CameraGuide.Corner
    let sides: Bool
    let pick: (CameraGuide.Corner) -> Void

    var body: some View {
        Grid(horizontalSpacing: 2, verticalSpacing: 2) {
            GridRow { cell(.topLeft); cell(.topRight) }
            GridRow { cell(.bottomLeft); cell(.bottomRight) }
        }
        .padding(3)
        .background(theme.glass ? Color.white.opacity(0.12) : theme.palette.accentSoft.opacity(0.6),
                    in: RoundedRectangle(cornerRadius: 5, style: .continuous))
    }

    private func cell(_ value: CameraGuide.Corner) -> some View {
        let on = sides ? value.isLeft == corner.isLeft : value == corner
        return Button { pick(value) } label: {
            RoundedRectangle(cornerRadius: 2, style: .continuous)
                .fill(on ? AnyShapeStyle(.foreground) : AnyShapeStyle(.foreground.opacity(0.22)))
                .frame(width: 9, height: 7)
                .padding(1)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(sides ? (value.isLeft ? "Cámara a la izquierda" : "Cámara a la derecha") : value.title.prefix(1).uppercased() + value.title.dropFirst())
    }
}

private struct GuideButton<Label: View>: View {
    let theme: OverlayTheme
    var selected = false
    let help: String
    let action: () -> Void
    @ViewBuilder let label: () -> Label

    var body: some View {
        Button(action: action) {
            label()
                .padding(.horizontal, 8).padding(.vertical, 3)
                .background(selected ? AnyShapeStyle(theme.glass ? Color.white.opacity(0.42) : theme.palette.accent.opacity(0.45))
                                     : AnyShapeStyle(theme.glass ? Color.white.opacity(0.16) : theme.palette.accentSoft), in: theme.capsule)
                .contentShape(theme.capsule)
        }
        .buttonStyle(.plain)
        .help(help)
    }
}

extension GuideButton where Label == GuideButtonTitle {
    init(theme: OverlayTheme, title: String, selected: Bool = false, help: String, action: @escaping () -> Void) {
        self.init(theme: theme, selected: selected, help: help, action: action) { GuideButtonTitle(theme: theme, title: title) }
    }
}

private struct GuideButtonTitle: View {
    let theme: OverlayTheme
    let title: String
    var body: some View { Text(title).font(theme.body(12, weight: .bold)).monospacedDigit() }
}

// MARK: - Voice note bubble

@MainActor
final class NoteBubbleState: ObservableObject {
    enum Stage: Equatable { case listening, saving, done(String) }

    @Published var stage: Stage = .listening
    @Published var live = ""
    /// The waveform draws itself: nothing here changes with each sample, or the whole bubble would be laid out again.
    let voice = VoiceBars(count: 36, top: -12)
    /// Whole seconds, as the clock shows them.
    @Published private(set) var elapsed: TimeInterval = 0
    @Published var leaving = false
    /// The bubble is shown: at once, or as the wave leaves it.
    @Published var arrived = false
    var theme = OverlayTheme(palette: DevyatPalette(DevyatAppearanceRecord.defaults, systemDark: true))
    var title = "Nota de voz"
    var hint = ""
    var transcribes = true
    /// What is wrong with the microphone, said under the waveform with a way to fix it.
    @Published var problem: NoteMicProblem?
    /// The input the note records with, in the footer so a wrong one is seen at once.
    @Published var input: String?
    /// The note was not kept (nothing in it, no signal): no ✓.
    @Published var unsaved = false
    /// Why, for the footer of the last word.
    var unsavedReason = ""
    var canChooseInput = true
    var inputs: () -> [AudioDeviceChoice] = { [] }
    var onTap: () -> Void = {}
    var onChooseInput: (String) -> Void = { _ in }
    var onOpenSettings: () -> Void = {}

    func take(_ level: Float, elapsed: TimeInterval) {
        voice.take(level)
        let second = elapsed.rounded(.down)
        if second != self.elapsed { self.elapsed = second }
    }
}

/// The bubble of a voice note, and the screen behind it. A click anywhere on them ends the note.
///
/// In: a picture of the screen covers it, leans in towards the bubble, and a wave of colour leaves the bubble and
/// crosses the screen, which is blurred and dimmed behind it (`SweepView`); the bubble rises out of the wave on the
/// glass spring. Out: what the bubble says blurs away as its glass grows and fades, a ring leaves it, and the wave
/// crosses the screen again from a new picture of it, leaving it sharp. It is the same while the screen is recorded: the
/// bubble and the wave go into the video or stay out of it, each with its own switch (`NoteInVideo`).
@MainActor
final class NoteBubble {
    private let notes: NotesModel
    private let recording: () -> Bool
    /// Lets these windows of devyat into the screen being recorded ([] none again); wired to the capture engine.
    var showInVideo: @MainActor ([Int]) async -> Void = { _ in }
    /// The blurred screen covers everything below menus, or no longer does: what must stay in sight goes above it.
    var coversScreen: @MainActor (Bool) -> Void = { _ in }
    /// What of this note goes into the video being recorded; its windows leave it when it ends.
    private var inVideo = NoteInVideo()
    private var state = NoteBubbleState()
    private var panel: OverlayPanel?
    private var backdrop: OverlayPanel?
    private var sweep: SweepView?
    private var live: LiveScreen?
    private var watch: AnyCancellable?
    private var meter: Timer?
    private var started = Date()
    private var closing: Task<Void, Never>?
    private var opening: Task<Void, Never>?
    private static let size = CGSize(width: 560, height: 360)

    init(notes: NotesModel, recording: @escaping () -> Bool) {
        self.notes = notes
        self.recording = recording
        SweepWarmth.prepare()
        watch = notes.objectWillChange.sink { [weak self] _ in DispatchQueue.main.async { self?.refresh() } }
    }

    func refresh() {
        switch notes.phase {
        case .capturing:
            if panel == nil || closing != nil { present() }
            state.live = notes.live
            state.title = Self.title(inSession: notes.inSession)
            if state.stage != .listening { state.stage = .listening }
            mirrorMicrophone()
        case .saving:
            guard panel != nil else { return }
            if state.stage == .listening { state.stage = .saving }
        case .idle:
            guard panel != nil, closing == nil else { return }
            state.live = notes.live.isEmpty ? state.live : notes.live
            mirrorMicrophone()
            state.unsaved = notes.discarded != nil
            state.unsavedReason = notes.discarded?.status ?? ""
            state.stage = .done(notes.flash ?? "Nota guardada")
            // A microphone to fix stays in sight, with its buttons, until a click or a while; «nothing to save»
            // a moment longer than a saved note.
            let wait = state.problem?.blocks == true ? 7_000 : (state.unsaved ? 1_600 : 850)
            close(after: .milliseconds(wait))
        }
    }

    private static func title(inSession: Bool) -> String { inSession ? "Nota en la grabación" : "Nota de voz" }

    private func mirrorMicrophone() {
        if state.problem != notes.micProblem { state.problem = notes.micProblem }
        if state.input != notes.inputName { state.input = notes.inputName }
        state.canChooseInput = notes.canChooseInput
    }

    /// Where the bubble is on its screen, −1 the left edge and 1 the right, for the sound's place (§2).
    static func placement(_ frame: CGRect, on screen: NSScreen) -> Double {
        let width = max(screen.frame.width, 1)
        return min(1, max(-1, ((frame.midX - screen.frame.minX) / width) * 2 - 1))
    }

    private func present() {
        closing?.cancel(); closing = nil
        opening?.cancel(); opening = nil
        tearDown()
        guard OverlayPreferences.noteBubble, let screen = NSScreen.withMouse else { return }
        let state = NoteBubbleState()
        state.title = Self.title(inSession: notes.inSession)
        state.hint = OverlayLayout.hint(trigger: notes.currentTrigger)
        state.transcribes = NotesModel.transcriptionAvailable
        state.onTap = { [weak self] in
            guard let self else { return }
            // Its last word on screen (a microphone to fix): a click puts it away.
            if self.notes.isCapturing { self.notes.stop() } else { self.closeNow() }
        }
        state.inputs = { [weak self] in self?.notes.otherInputs() ?? [] }
        state.onChooseInput = { [weak self] id in self?.notes.useInput(id) }
        state.onOpenSettings = { [weak self] in
            self?.notes.openSettings()
            self?.closeNow()
        }
        state.theme = .current()
        self.state = state
        started = Date()

        let frame = CGRect(origin: OverlayLayout.bubbleOrigin(size: Self.size, screen: screen.frame), size: Self.size)
        let panel = OverlayPanel(level: NSWindow.Level(rawValue: NSWindow.Level.popUpMenu.rawValue + 2), clickThrough: false)
        panel.setFrame(frame, display: false)
        panel.contentView = RecordingOverlay.host(NoteBubbleView(state: state))
        panel.orderFrontRegardless()
        self.panel = panel
        // nu9ve-sound-v1: the bubble comes in, as long as its entrance (decision of 2026-12-15).
        DevyatSounds.shared.play(.noteOpens(durationMs: 400), placement: Self.placement(frame, on: screen))

        let meter = Timer(timeInterval: 1.0 / 24, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.sample() }
        }
        RunLoop.main.add(meter, forMode: .common)
        self.meter = meter

        inVideo = recording() ? OverlayPreferences.noteInVideo : NoteInVideo()
        reveal(bubble: panel)
        guard OverlayPreferences.noteBlur else { state.arrived = true; return }
        let center = CGPoint(x: frame.midX - screen.frame.minX, y: frame.midY - screen.frame.minY)
        opening = Task { [weak self] in
            let picture = await ScreenSnapshot.capture(screen)
            guard let self, !Task.isCancelled, self.panel === panel else { return }
            self.opening = nil
            let backdrop = OverlayPanel(level: .popUpMenu, clickThrough: false)
            backdrop.setFrame(screen.frame, display: false)
            self.coversScreen(true)
            let style = state.theme.sweep
            if let picture, let sweep = SweepView(screen: screen, snapshot: picture, style: style) {
                sweep.onClick = { [weak self] in self?.notes.stop() }
                backdrop.contentView = sweep
                backdrop.orderFrontRegardless()
                panel.orderFrontRegardless()
                self.reveal(bubble: panel, sweep: backdrop)
                sweep.play(.reveal, from: center)
                self.sweep = sweep
                self.backdrop = backdrop
                if OverlayPreferences.noteLive {
                    let live = LiveScreen { [weak sweep] frame in sweep?.show(live: frame) }
                    self.live = live
                    Task { await live.start(screen, excluding: [backdrop.windowNumber, panel.windowNumber]) }
                }
                try? await Task.sleep(for: .milliseconds(style.lean > 0 ? Int((SweepView.crestDelay + 0.08) * 1000) : 100))
                state.arrived = true
            } else {
                // No picture of the screen (no permission): the system's blur, faded in.
                backdrop.contentView = BackdropView(onClick: { [weak self] in self?.notes.stop() })
                backdrop.alphaValue = 0
                backdrop.orderFrontRegardless()
                panel.orderFrontRegardless()
                self.reveal(bubble: panel, sweep: backdrop)
                NSAnimationContext.runAnimationGroup({ context in
                    context.duration = 0.35
                    context.timingFunction = CAMediaTimingFunction(name: .easeOut)
                    backdrop.animator().alphaValue = 1
                }, completionHandler: nil)
                self.backdrop = backdrop
                state.arrived = true
            }
        }
    }

    private func sample() {
        guard state.stage == .listening else {
            // Saving: the waveform settles into a line.
            state.voice.settle()
            return
        }
        // From the note's own start: a note begun again with another input counts from zero.
        state.take(notes.level, elapsed: Date().timeIntervalSince(notes.started ?? started))
    }

    private func close(after delay: Duration) {
        opening?.cancel(); opening = nil
        closing = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard let self, !Task.isCancelled else { return }
            self.state.leaving = true
            // It bursts: the ring leaves it in 0.45 s.
            if let panel = self.panel, let screen = panel.screen {
                DevyatSounds.shared.play(.notePops(durationMs: 450), placement: Self.placement(panel.frame, on: screen))
            }
            if let sweep = self.sweep, let backdrop = self.backdrop, let screen = backdrop.screen {
                // The screen as it is now, under devyat's own windows, for the wave to leave behind it: the live
                // stream already has it; a held screen takes a new picture.
                var picture: CGImage?
                if self.live == nil {
                    let numbers = [backdrop.windowNumber, self.panel?.windowNumber].compactMap { $0 }
                    picture = await ScreenSnapshot.capture(screen, excluding: numbers)
                }
                guard !Task.isCancelled else { return }
                let frame = self.panel?.frame ?? backdrop.frame
                let center = CGPoint(x: frame.midX - backdrop.frame.minX, y: frame.midY - backdrop.frame.minY)
                await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
                    sweep.play(.restore, from: center, picture: picture) { done.resume() }
                }
                guard !Task.isCancelled else { return }
                await Self.fade(backdrop, duration: 0.14)
            } else {
                if let backdrop = self.backdrop { await Self.fade(backdrop, duration: 0.3) }
                try? await Task.sleep(for: .milliseconds(380))
            }
            guard !Task.isCancelled else { return }
            self.tearDown()
            self.closing = nil
            self.notes.dismissProblem()
        }
    }

    /// The last word of a note that is waiting to go (a microphone to fix), put away at once.
    private func closeNow() {
        guard closing != nil, !state.leaving, !notes.isCapturing else { return }
        closing?.cancel()
        close(after: .zero)
    }

    private static func fade(_ window: NSWindow, duration: TimeInterval) async {
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            NSAnimationContext.runAnimationGroup({ context in
                context.duration = duration
                window.animator().alphaValue = 0
            }, completionHandler: { done.resume() })
        }
    }

    /// The note's windows into the video being recorded, those it should have.
    private func reveal(bubble: NSWindow, sweep: NSWindow? = nil) {
        let numbers = [inVideo.sweep ? sweep : nil, inVideo.bubble ? bubble : nil].compactMap { $0?.windowNumber }
        guard !numbers.isEmpty else { return }
        let show = showInVideo
        Task { await show(numbers) }
    }

    private func tearDown() {
        if inVideo != NoteInVideo() {
            inVideo = NoteInVideo()
            let show = showInVideo
            Task { await show([]) }
        }
        meter?.invalidate(); meter = nil
        panel?.orderOut(nil); panel = nil
        if backdrop != nil { coversScreen(false) }
        backdrop?.orderOut(nil); backdrop = nil
        live?.stop(); live = nil
        sweep = nil
    }
}

/// The blur over the screen while a note is taken; a click on it ends the note.
private final class BackdropView: NSView {
    private let onClick: () -> Void

    init(onClick: @escaping () -> Void) {
        self.onClick = onClick
        super.init(frame: .zero)
        let blur = NSVisualEffectView()
        blur.material = .fullScreenUI
        blur.blendingMode = .behindWindow
        blur.state = .active
        blur.autoresizingMask = [.width, .height]
        let dim = NSView()
        dim.wantsLayer = true
        dim.layer?.backgroundColor = NSColor.black.withAlphaComponent(0.14).cgColor
        dim.autoresizingMask = [.width, .height]
        for view in [blur, dim] { view.frame = bounds; addSubview(view) }
    }

    required init?(coder: NSCoder) { nil }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) { onClick() }
}

private struct NoteBubbleView: View {
    @ObservedObject var state: NoteBubbleState
    @State private var ringScale: CGFloat = 1
    @State private var ringOpacity: Double = 0
    @State private var zoom: CGFloat = 0
    private let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion

    private var theme: OverlayTheme { state.theme }
    private var entrance: OverlayEntrance { reduceMotion ? .instant : theme.entrance }
    private var shape: RoundedRectangle { RoundedRectangle(cornerRadius: theme.bubbleRadius, style: .continuous) }

    var body: some View {
        ZStack {
            // The pop of the glass: a thin ring that leaves the bubble as it bursts.
            shape.stroke(.white.opacity(0.85), lineWidth: 2)
                .frame(width: 460, height: 250)
                .scaleEffect(ringScale).opacity(ringOpacity)
            // Macintosh's zoom rects, out of the middle and back into it.
            ZoomRects(progress: zoom).stroke(theme.ink, lineWidth: 1)
                .frame(width: 460, height: 250)
            card
                .scaleEffect(x: scaleX, y: scaleY)
                .opacity(visible ? 1 : 0)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .animation(arriving, value: state.arrived)
        .animation(going, value: state.leaving)
        .onChange(of: state.arrived) { _, arrived in
            guard arrived, entrance == .zoomRects else { return }
            zoom = 0
            withAnimation(.linear(duration: 0.22)) { zoom = 1 }
        }
        .onChange(of: state.leaving) { _, leaving in
            guard leaving else { return }
            switch entrance {
            case .spring:
                ringScale = 1; ringOpacity = 0.75
                withAnimation(.easeOut(duration: 0.45)) { ringScale = 1.4; ringOpacity = 0 }
            case .zoomRects:
                zoom = 1
                withAnimation(.linear(duration: 0.22)) { zoom = 0 }
            default: break
            }
        }
    }

    private var visible: Bool { state.arrived && !state.leaving }

    /// How each era brings the bubble in: the glass spring, after the zoom rects, a CRT line opening, at once, or looming.
    private var arriving: Animation? {
        switch entrance {
        case .spring: .spring(response: 0.38, dampingFraction: 0.6)
        case .zoomRects: .linear(duration: 0.01).delay(0.2)
        case .crt: .easeOut(duration: 0.18)
        case .instant: nil
        case .loom: .easeOut(duration: 0.55)
        }
    }

    private var going: Animation? {
        switch entrance {
        case .spring: .easeOut(duration: 0.16)
        case .zoomRects, .instant: nil
        case .crt: .easeIn(duration: 0.14)
        case .loom: .easeIn(duration: 0.4)
        }
    }

    private var scaleX: CGFloat {
        switch entrance {
        case .spring: state.leaving ? 1.05 : (state.arrived ? 1 : 0.8)
        case .crt: state.leaving ? 0.3 : 1
        case .loom: state.arrived ? 1 : 1.08
        case .zoomRects, .instant: 1
        }
    }

    private var scaleY: CGFloat {
        switch entrance {
        case .crt: visible ? 1 : 0.02
        default: scaleX
        }
    }

    private var contentBlur: CGFloat {
        guard state.leaving else { return 0 }
        switch entrance {
        case .spring: return 10
        case .loom: return 6
        default: return 0
        }
    }

    private var card: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 10) {
                icon
                Text(title).font(theme.title(17)).lineLimit(1).layoutPriority(1)
                Spacer(minLength: 8)
                // The input it records with, so a wrong one is seen at once.
                if let input = state.input, state.stage == .listening {
                    Label(input, systemImage: "mic")
                        .font(theme.body(12, weight: .medium)).foregroundStyle(secondary)
                        .lineLimit(1).truncationMode(.middle)
                        .help("La nota graba con esta entrada")
                }
                Text(OverlayLayout.clock(state.elapsed)).monospacedDigit()
                    .font(theme.body(17, weight: .medium)).foregroundStyle(secondary)
            }
            Waveform(voice: state.voice, count: state.voice.count, color: state.stage == .listening ? theme.signal : secondary,
                     fades: state.stage == .listening)
                .frame(height: 44)
            Text(transcript)
                .font(theme.body(19))
                .foregroundStyle(state.live.isEmpty ? secondary : primary)
                .lineLimit(state.problem == nil ? 3 : 2)
                .frame(maxWidth: .infinity, minHeight: transcriptHeight, maxHeight: transcriptHeight, alignment: .topLeading)
                .animation(.easeOut(duration: 0.15), value: state.live)
            if let problem = state.problem {
                problemRow(problem)
            } else {
                Text(footer).font(theme.body(12, weight: .medium)).foregroundStyle(secondary).lineLimit(1)
            }
        }
        .foregroundStyle(primary)
        // What the bubble says blurs away first, so the glass is clear as it goes.
        .blur(radius: contentBlur)
        .padding(.horizontal, 24).padding(.vertical, 20)
        .frame(width: 460, height: 250)
        .overlaySurface(theme, in: shape)
        .contentShape(shape)
        .onTapGesture { state.onTap() }
    }

    private var primary: Color { theme.glass ? .primary : theme.ink }
    private var secondary: Color { theme.glass ? .secondary : theme.muted }

    /// The transcript gives room to a microphone to fix.
    private var transcriptHeight: CGFloat { state.problem == nil ? 76 : 50 }

    /// What is wrong with the microphone and, there, how to fix it: another input (not in a session) or Settings › Audio.
    private func problemRow(_ problem: NoteMicProblem) -> some View {
        HStack(alignment: .center, spacing: 10) {
            Image(systemName: problem.blocks ? "mic.slash.fill" : "exclamationmark.triangle.fill")
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(problem.blocks ? theme.live : .orange)
            Text(problem.message)
                .font(theme.body(12, weight: .medium)).foregroundStyle(primary)
                .lineLimit(2).fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            if state.canChooseInput, problem.kind != .noDevice {
                Menu {
                    let inputs = state.inputs()
                    if inputs.isEmpty { Text("No hay otras entradas") }
                    ForEach(inputs) { input in
                        Button(input.name) { state.onChooseInput(input.id) }
                    }
                } label: {
                    Text(isDone ? "Grabar con otra" : "Otra entrada")
                }
                .menuStyle(.borderlessButton).fixedSize()
                .font(theme.body(12, weight: .semibold))
            }
            Button("Configuración") { state.onOpenSettings() }
                .buttonStyle(.borderless).font(theme.body(12, weight: .semibold))
        }
        .frame(minHeight: 34)
    }

    private var isDone: Bool { if case .done = state.stage { true } else { false } }

    @ViewBuilder private var icon: some View {
        switch state.stage {
        case .listening:
            Image(systemName: "mic.fill").font(.system(size: 15, weight: .bold))
                .foregroundStyle(.white).frame(width: 30, height: 30).background(theme.live, in: Circle())
                .symbolEffect(.pulse, options: .repeating)
        case .saving:
            ProgressView().controlSize(.small).frame(width: 30, height: 30)
        case .done where state.unsaved:
            Image(systemName: state.problem?.blocks == true ? "mic.slash.circle.fill" : "minus.circle.fill")
                .font(.system(size: 26)).foregroundStyle(state.problem?.blocks == true ? theme.live : secondary)
                .frame(width: 30, height: 30).transition(.scale.combined(with: .opacity))
        case .done:
            Image(systemName: "checkmark.circle.fill").font(.system(size: 26)).foregroundStyle(.green)
                .frame(width: 30, height: 30).transition(.scale.combined(with: .opacity))
        }
    }

    private var title: String {
        switch state.stage {
        case .listening: state.title
        case .saving: "Guardando…"
        case .done(let text): text
        }
    }

    private var transcript: String {
        if !state.live.isEmpty { return "«\(OverlayLayout.tail(state.live, 150))»" }
        return state.transcribes ? "Escuchando…" : "Grabando la nota. La transcripción en vivo necesita macOS 26."
    }

    private var footer: String {
        switch state.stage {
        case .listening: state.hint
        case .done where state.unsaved: state.unsavedReason
        case .saving: "Escribiendo el audio de la nota"
        case .done: state.transcribes ? "La transcripción final llega en unos segundos" : "Guardada en Notes/ de la biblioteca"
        }
    }
}
