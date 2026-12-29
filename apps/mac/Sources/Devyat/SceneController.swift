import AppKit
import Combine
import MetalKit
import NuMacShell
import Nu9veScene
import DevyatCore
import SwiftUI

/// The live scene (E1a, design §5.1): its state, the window that shows it and the sources behind it.
/// Nothing runs while the window is closed: sources, compositor and display link start with it and
/// stop with it. The recording path is never touched; the window is shared as a window in Zoom,
/// Meet or OBS. Scene actions are logged in `scene.ndjson` while recording, through `onEvent`.
@MainActor
final class SceneController: ObservableObject {
    @Published private(set) var document: SceneDocument
    @Published private(set) var state: SceneState
    @Published private(set) var windowOpen = false
    @Published private(set) var problems: [String] = []
    /// The scenes file could not be read: the defaults run and the file is left as it is.
    @Published private(set) var fileProblem: String?
    /// A camera is on: the menu bar says so (controls §8).
    @Published private(set) var cameraOn = false
    /// Settings shows the live scene (Configuración → Cámara): the same sources as the window.
    @Published private(set) var previewing = false
    /// The camera of layers without `uniqueID`; nil is the system's.
    @Published private(set) var defaultCamera: String?
    private static let defaultCameraKey = "scene.defaultCamera"

    /// A camera is on anywhere in devyat: the menu bar dot (controls §8).
    var anyCameraOn: Bool { cameraOn }

    /// Sources run while something shows the scene.
    private var showing: Bool { windowOpen || previewing }

    let store: SceneStore
    /// A change that happened, for the session's scene log.
    var onEvent: ((SceneState.Event) -> Void)?
    var onChange: (() -> Void)?

    private let sources = SceneSources()
    private var window: SceneWindowController?
    private var transition: (from: String, started: CFTimeInterval, seconds: Double)?
    private static let stateKey = "scene.state"

    init(store: SceneStore = SceneStore()) {
        self.store = store
        let loaded = store.load()
        document = loaded.document
        if case .unusable(_, let why) = loaded { fileProblem = "scenes.json no se pudo leer (\(why)); se usan las escenas de fábrica." }
        let saved = (ThemeStore.defaults.data(forKey: Self.stateKey)).flatMap { try? JSONDecoder().decode(SceneState.self, from: $0) }
        state = (saved ?? SceneState(scene: loaded.document.scenes[0].id)).resolved(in: loaded.document)
        defaultCamera = ThemeStore.defaults.string(forKey: Self.defaultCameraKey)
        sources.setDefaultCamera(defaultCamera)
    }

    // MARK: Camera

    func setDefaultCamera(_ uniqueID: String?) {
        guard uniqueID != defaultCamera else { return }
        defaultCamera = uniqueID
        ThemeStore.defaults.set(uniqueID, forKey: Self.defaultCameraKey)
        sources.setDefaultCamera(uniqueID)
        if showing { Task { await runSources() } }
    }

    func startPreview() {
        guard !previewing else { return }
        previewing = true
        Task { await runSources() }
        onChange?()
    }

    func stopPreview() {
        guard previewing else { return }
        previewing = false
        Task { await runSources() }
        onChange?()
    }

    // MARK: Editing

    /// A file that could not be read is never written over (design §5.1).
    var canEdit: Bool { fileProblem == nil }

    /// Changes every layer `matching` in every scene and writes `scenes.json`.
    func editLayers(where matching: (SceneLayer) -> Bool, _ change: (inout SceneLayer) -> Void) {
        guard canEdit else { return }
        var edited = document
        for s in edited.scenes.indices {
            for l in edited.scenes[s].layers.indices where matching(edited.scenes[s].layers[l]) { change(&edited.scenes[s].layers[l]) }
        }
        guard edited != document else { return }
        do { try edited.validate() } catch { editProblem = "\(error)"; return }
        // Live on screen now; written once the sliders rest.
        document = edited
        window?.sceneChanged()
        saves.changed()
        onChange?()
    }

    /// `scenes.json`, once the page rests.
    private lazy var saves = SettledSave(after: .milliseconds(400)) { [weak self] in self?.writeDocument() }

    /// A slider of the PiP is moving: it shows live and is saved once, when it ends.
    func adjusting(_ now: Bool) { saves.editing(now) }

    /// devyat quits: what was waiting is written now.
    func flushEdits() { saves.flush() }

    private func writeDocument() {
        do {
            try store.save(document)
            editProblem = nil
        } catch {
            editProblem = "No se pudo guardar scenes.json: \(error.localizedDescription)"
        }
    }

    @Published private(set) var editProblem: String?

    var scene: ScenePreset { document.scene(state.scene) ?? document.scenes[0] }

    /// Re-reads `scenes.json` (after the person edits it).
    func reload() {
        let loaded = store.load()
        document = loaded.document
        if case .unusable(_, let why) = loaded { fileProblem = "scenes.json no se pudo leer (\(why)); se usan las escenas de fábrica." } else { fileProblem = nil }
        state = state.resolved(in: document)
        window?.sceneChanged()
        if showing { Task { await runSources() } }
        onChange?()
    }

    /// Opens `scenes.json` in Finder, writing the defaults first if there is none.
    func revealFile() {
        try? store.writeDefaultsIfMissing()
        NSWorkspace.shared.activateFileViewerSelecting([store.url])
    }

    // MARK: Actions

    func apply(_ change: SceneState.Change) {
        let previous = state.scene
        guard let event = state.apply(change, in: document) else { return }
        if case .scene(_, let transition) = event, transition.seconds > 0, windowOpen {
            self.transition = (previous, CACurrentMediaTime(), transition.seconds)
        }
        save()
        window?.sceneChanged()
        if showing { Task { await runSources() } }
        onEvent?(event)
        onChange?()
    }

    func toggleWindow() { windowOpen ? closeWindow() : openWindow() }

    func openWindow() {
        if window == nil {
            window = SceneWindowController(controller: self)
        }
        window?.show()
        windowOpen = true
        Task { await runSources() }
        onChange?()
    }

    func closeWindow() { window?.close() }

    /// Called by the window when it closes, however it closes.
    fileprivate func windowDidClose() {
        windowOpen = false
        if previewing {
            Task { await runSources() }
        } else {
            transition = nil
            sources.stop()
            cameraOn = false
            problems = []
        }
        onChange?()
    }

    private var sourcesRun: Task<Void, Never>?

    /// One run at a time: two overlapping runs would both open the same camera.
    private func runSources() async {
        let previous = sourcesRun
        let run = Task { await previous?.value; await self.runSourcesNow() }
        sourcesRun = run
        await run.value
    }

    private func runSourcesNow() async {
        // During a fade both scenes' sources are needed; the next run drops the old ones.
        var wanted = scene.sources
        if let transition, let from = document.scene(transition.from) { wanted.formUnion(from.sources) }
        let found = await sources.run(showing ? wanted : [])
        problems = found.values.map(\.description).sorted()
        cameraOn = sources.hasCamera
    }

    private func save() {
        if let data = try? JSONEncoder().encode(state) { ThemeStore.defaults.set(data, forKey: Self.stateKey) }
    }

    // MARK: Drawing

    /// The passes to draw now: the scene alone, or the outgoing and incoming of a fade.
    func passes(now: CFTimeInterval, sizes: [SceneSourceRef: CGSize]) -> [SceneCompositor.Pass] {
        let current = SceneLayout(scene: scene, state: state, sourceSizes: sizes)
        guard let transition, let from = document.scene(transition.from) else { return [.init(layout: current)] }
        let progress = (now - transition.started) / transition.seconds
        if progress >= 1 {
            self.transition = nil
            Task { await runSources() }
            return [.init(layout: current)]
        }
        var outgoing = state
        outgoing.scene = from.id
        return [.init(layout: SceneLayout(scene: from, state: outgoing, sourceSizes: sizes)),
                .init(layout: current, weight: Float(max(0, progress)))]
    }

    var latestPictures: [SceneSourceRef: CVPixelBuffer] { sources.latest() }

    /// Backgrounds by id; a camera or screen without a picture yet is drawn dark gray.
    static func color(for source: SceneSourceRef) -> SIMD4<Float> {
        switch source {
        case .background(let id):
            if id == "black" { return SIMD4(0, 0, 0, 1) }
            if id == "white" { return SIMD4(1, 1, 1, 1) }
            if id.hasPrefix("#"), id.count == 7, let value = UInt32(id.dropFirst(), radix: 16) {
                return SIMD4(Float((value >> 16) & 0xff) / 255, Float((value >> 8) & 0xff) / 255, Float(value & 0xff) / 255, 1)
            }
            return SIMD4(0, 0, 0, 1)
        case .screen, .camera:
            return SIMD4(0.12, 0.12, 0.12, 1)
        }
    }
}

/// Draws the live scene into an MTKView at 30 fps: the scene window and the preview in Settings share it.
@MainActor
final class SceneRenderer: NSObject, MTKViewDelegate {
    private weak var controller: SceneController?
    let compositor: SceneCompositor?

    init(controller: SceneController) {
        self.controller = controller
        compositor = SceneCompositor()
        super.init()
    }

    func makeView(frame: NSRect) -> MTKView {
        let view = MTKView(frame: frame, device: compositor?.device)
        view.colorPixelFormat = compositor?.pixelFormat ?? .bgra8Unorm
        view.framebufferOnly = true
        view.preferredFramesPerSecond = 30
        view.enableSetNeedsDisplay = false
        view.isPaused = true
        view.delegate = self
        return view
    }

    nonisolated func mtkView(_ view: MTKView, drawableSizeWillChange size: CGSize) {}

    nonisolated func draw(in view: MTKView) {
        MainActor.assumeIsolated { render(view) }
    }

    private func render(_ view: MTKView) {
        guard let controller, let compositor, let drawable = view.currentDrawable, let buffer = compositor.makeCommandBuffer() else { return }
        let pictures = controller.latestPictures
        var sizes: [SceneSourceRef: CGSize] = [:]
        for (source, picture) in pictures {
            sizes[source] = CGSize(width: CVPixelBufferGetWidth(picture), height: CVPixelBufferGetHeight(picture))
        }
        let passes = controller.passes(now: CACurrentMediaTime(), sizes: sizes)
        var colors: [SceneSourceRef: SIMD4<Float>] = [:]
        for pass in passes { for placement in pass.layout.placements { colors[placement.source] = SceneController.color(for: placement.source) } }
        compositor.encode(passes, into: drawable.texture, commandBuffer: buffer, pictures: pictures, colors: colors)
        buffer.present(drawable)
        buffer.commit()
    }
}

/// The live scene inside Settings, drawn only while Settings asks for it (`SceneController.previewing`).
struct ScenePreviewView: NSViewRepresentable {
    @ObservedObject var scene: SceneController

    func makeCoordinator() -> SceneRenderer { SceneRenderer(controller: scene) }

    func makeNSView(context: Context) -> MTKView {
        context.coordinator.makeView(frame: NSRect(x: 0, y: 0, width: 480, height: 270))
    }

    func updateNSView(_ view: MTKView, context: Context) {
        view.isPaused = context.coordinator.compositor == nil || !scene.previewing
    }

    static func dismantleNSView(_ view: MTKView, coordinator: SceneRenderer) {
        view.isPaused = true
    }
}

/// The scene window: a `ShellWindow` at the scene's aspect, its whole content the picture, so it can be
/// shared as a window. The MTKView draws at 30 fps only while the window is on screen.
@MainActor
private final class SceneWindowController: NSObject, NSWindowDelegate {
    static let title = "Escena · devyat"
    private unowned let controller: SceneController
    private let window: ShellWindow
    private let view: MTKView
    private let renderer: SceneRenderer

    init(controller: SceneController) {
        self.controller = controller
        renderer = SceneRenderer(controller: controller)
        let scene = controller.scene
        let size = NSSize(width: 960, height: 960 * Double(scene.height) / Double(scene.width))
        window = ShellWindow(contentRect: NSRect(origin: .zero, size: size),
                             styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                             backing: .buffered, defer: false)
        view = renderer.makeView(frame: NSRect(origin: .zero, size: size))
        super.init()
        window.title = Self.title
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.isRestorable = false
        window.tabbingMode = .disallowed
        window.backgroundColor = .black
        window.delegate = self
        window.setFrameAutosaveName(DevyatPaths.current.qaRoot == nil ? "DevyatScene" : "DevyatScene.qa")
        view.autoresizingMask = [.width, .height]
        window.contentView = view
        sceneChanged()
    }

    func show() {
        NSApp.activate()
        if !window.isVisible { window.center() }
        window.makeKeyAndOrderFront(nil)
        view.isPaused = renderer.compositor == nil
    }

    func close() { window.performClose(nil) }

    /// Keeps the window at the scene's proportion (design §5.1: fixed size to the scene's aspect).
    func sceneChanged() {
        let scene = controller.scene
        window.contentAspectRatio = NSSize(width: scene.width, height: scene.height)
    }

    func windowWillClose(_ notification: Notification) {
        view.isPaused = true
        renderer.compositor?.flush()
        controller.windowDidClose()
    }

    // Occluded or minimized: no drawing (nada corre en reposo).
    func windowDidChangeOcclusionState(_ notification: Notification) {
        view.isPaused = renderer.compositor == nil || !window.occlusionState.contains(.visible)
    }
}
