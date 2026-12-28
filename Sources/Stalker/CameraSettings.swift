@preconcurrency import AVFoundation
import AppKit
import Nu9veScene
import Nu9vePeriod
import StalkerCore
import SwiftUI

/// Configuración → Cámara: the live scene as it comes out (screen, camera and PiP with its mask), which
/// camera, and how the PiP looks. The preview runs the same sources as the scene window, only while this
/// page is on screen; edits go to `scenes.json`. Nothing here records.
struct CameraSettings: View {
    @ObservedObject var model: AppModel
    @ObservedObject var scene: SceneController
    @Environment(\.stalkerPalette) private var palette
    @State private var cameras: [(id: String, name: String)] = []

    /// How the PiP is outlined, as the page offers it.
    enum Shape: String, CaseIterable { case rect, rounded, circle }

    var body: some View {
        TwoColumnPage(sideWidth: 300) {
            preview
            if let problem = scene.fileProblem ?? scene.editProblem {
                Section { Nu9veBanner(.danger, message: problem) }
            }
        } side: {
            cameraSection
            pipSection
            effects
            use
        }
        .onAppear {
            cameras = SceneSources.cameras()
            scene.startPreview()
        }
        .onDisappear { scene.stopPreview() }
        // Settings hidden and shown again without leaving the page: the preview follows the window.
        .onChange(of: model.settingsVisible) { _, visible in visible ? scene.startPreview() : scene.stopPreview() }
    }

    // MARK: Preview

    private var preview: some View {
        Section {
            ZStack {
                Color.black
                ScenePreviewView(scene: scene)
                if !scene.problems.isEmpty {
                    VStack(spacing: 8) {
                        Image(systemName: "video.slash").font(.title2)
                        ForEach(scene.problems, id: \.self) { Text($0).multilineTextAlignment(.center) }
                        if scene.problems.contains(where: { $0.hasPrefix("Sin permiso de cámara") }) {
                            Button("Abrir Ajustes de Privacidad…") {
                                NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera")!)
                            }
                        }
                    }
                    .font(.callout).foregroundStyle(.white).padding(12)
                    .background(.black.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))
                }
            }
            .aspectRatio(CGFloat(scene.scene.width) / CGFloat(scene.scene.height), contentMode: .fit)
            .clipShape(RoundedRectangle(cornerRadius: 8))
            Picker("Escena", selection: Binding(get: { scene.state.scene },
                                                set: { model.perform(StalkerAction.selectScene.id, argument: $0, source: .panel) })) {
                ForEach(scene.document.scenes) { Text($0.name).tag($0.id) }
            }
            .pickerStyle(.segmented).labelsHidden()
        } header: {
            SectionHeader("Así sale", info: "La escena en vivo, igual que en la ventana de escena: pantalla, cámara y PiP con su forma. Sólo corre mientras ves esta página o la ventana; mientras hay cámara encendida la barra de menús muestra un punto. Las ventanas de Stalker no salen en la pantalla de la escena.")
        }
    }

    // MARK: Camera

    private var cameraSection: some View {
        Section {
            Picker("Cámara", selection: Binding(get: { scene.defaultCamera ?? "" }, set: { scene.setDefaultCamera($0.isEmpty ? nil : $0) })) {
                Text("La del sistema").tag("")
                if let chosen = scene.defaultCamera, !cameras.contains(where: { $0.id == chosen }) {
                    Text("Elegida · no conectada").tag(chosen)
                }
                ForEach(cameras, id: \.id) { Text($0.name).tag($0.id) }
            }
            .labelsHidden()
            Toggle("Espejo", isOn: Binding(get: { cameraLayer?.mirror ?? false },
                                           set: { on in scene.editLayers(where: { $0.source.isCamera }) { $0.mirror = on } }))
                .disabled(!scene.canEdit || cameraLayer == nil)
        } header: {
            SectionHeader("Cámara", info: "La que usan las escenas cuando scenes.json no fija una (por uniqueID). Una cámara nueva aparece al actualizar. «Espejo» voltea la cámara en todas las escenas.") {
                IconButton("Actualizar cámaras", systemImage: "arrow.clockwise") { cameras = SceneSources.cameras() }
            }
        }
    }

    // MARK: PiP

    /// The PiP as the page shows it: the current scene's, or the first scene that has one.
    private var pipLayer: SceneLayer? {
        scene.scene.layers.first { $0.role == .pip }
            ?? scene.document.scenes.lazy.compactMap { $0.layers.first { $0.role == .pip } }.first
    }

    private var cameraLayer: SceneLayer? {
        scene.document.scenes.lazy.compactMap { $0.layers.first { $0.source.isCamera } }.first
    }

    @ViewBuilder private var pipSection: some View {
        if let pip = pipLayer {
            Section {
                Toggle("Mostrar", isOn: Binding(get: { scene.state.pipVisible },
                                                set: { _ in model.perform(StalkerAction.togglePiP.id, source: .panel) }))
                    .disabled(!scene.scene.hasPiP)
                Picker("Forma", selection: Binding(get: { Self.shape(of: pip) }, set: { shape in editPiP { Self.apply(shape, to: &$0) } })) {
                    Image(systemName: "rectangle").help("Rectángulo").tag(Shape.rect)
                    Image(systemName: "app").help("Esquinas redondeadas").tag(Shape.rounded)
                    Image(systemName: "circle").help("Círculo").tag(Shape.circle)
                }
                .pickerStyle(.segmented)
                slider("Tamaño", value: pip.rect.width, in: 0.12...0.5) { width in editPiP { Self.resize(&$0, width: width, aspect: aspect) } }
                if Self.shape(of: pip) == .rounded {
                    slider("Esquinas", value: pip.radius, in: 0.02...0.5) { value in editPiP { $0.radius = value } }
                }
                slider("Borde suave", value: pip.feather, in: SceneLayer.featherRange) { value in editPiP { $0.feather = value } }
                slider("Sombra", value: pip.shadow, in: SceneLayer.shadowRange) { value in editPiP { $0.shadow = value } }
                LabeledContent("Esquina") {
                    IconButton("Pasar el PiP a la esquina siguiente", systemImage: "arrow.clockwise.square") {
                        model.perform(StalkerAction.nextPiPCorner.id, source: .panel)
                    }
                    .disabled(!scene.scene.hasPiP)
                }
            } header: {
                SectionHeader("PiP", info: "La cámara pequeña sobre la pantalla. Forma, tamaño, borde suave y sombra se guardan en scenes.json para todas las escenas con PiP; mostrarlo y la esquina también van al controlador (Double y Duplicate en el Launchpad).")
            }
            .disabled(!scene.canEdit)
        }
    }

    private var aspect: Double { Double(scene.scene.width) / Double(scene.scene.height) }

    private func editPiP(_ change: (inout SceneLayer) -> Void) {
        scene.editLayers(where: { $0.role == .pip }, change)
    }

    private func slider(_ title: String, value: Double, in range: ClosedRange<Double>, set: @escaping (Double) -> Void) -> some View {
        LabeledContent(title) {
            Slider(value: Binding(get: { value }, set: set), in: range).frame(maxWidth: 150)
        }
    }

    static func shape(of layer: SceneLayer) -> Shape {
        layer.mask == .circle ? .circle : (layer.radius > 0 ? .rounded : .rect)
    }

    static func apply(_ shape: Shape, to layer: inout SceneLayer) {
        switch shape {
        case .rect: layer.mask = .rect; layer.radius = 0
        case .rounded: layer.mask = .rect; if layer.radius == 0 { layer.radius = 0.12 }
        case .circle: layer.mask = .circle
        }
    }

    /// A new width (fraction of the scene's), keeping the layer's proportion and its corner.
    static func resize(_ layer: inout SceneLayer, width: Double, aspect: Double) {
        let ratio = layer.rect.height / max(layer.rect.width, 0.0001)
        let corner = SceneLayout.corner(of: layer.rect)
        let height = min(1, width * ratio)
        layer.rect = SceneLayout.move(SceneRect(0, 0, min(1, width), height), to: corner, aspect: aspect)
    }

    // MARK: Effects and use

    private var effects: some View {
        Section {
            Button("Efectos de video…") { AVCaptureDevice.showSystemUserInterface(.videoEffects) }
            TimelineView(.periodic(from: .now, by: 2)) { _ in
                Text(effectsSummary).font(.caption).foregroundStyle(palette.muted)
            }
        } header: {
            SectionHeader("Efectos de macOS", info: "Encuadre centrado, Retrato, Luz de estudio y fondos se aplican a la cámara en todas las apps, también en la escena. Se eligen en el menú del sistema mientras la cámara está encendida.")
        }
    }

    private var use: some View {
        Section {
            Button(scene.windowOpen ? "Cerrar ventana de escena" : "Abrir ventana de escena") {
                model.perform(StalkerAction.sceneWindow.id, source: .panel)
            }
        } header: {
            SectionHeader("Usarla", info: "Para una videollamada o un streaming, comparte la ventana de escena como ventana en Zoom, Meet, el navegador u OBS. Una cámara virtual que esas apps vean como cámara necesita una extensión firmada con Developer ID: llega con la pasada de release. Grabarla en la sesión (camera.mov) llega con stalker-clipper 1.6 y estará apagado por omisión.")
        }
    }

    private var effectsSummary: String {
        let device = scene.defaultCamera.flatMap(AVCaptureDevice.init(uniqueID:)) ?? AVCaptureDevice.default(for: .video)
        var on: [String] = []
        if AVCaptureDevice.isCenterStageEnabled { on.append("encuadre centrado") }
        if device?.isPortraitEffectActive == true { on.append("retrato") }
        if device?.isStudioLightActive == true { on.append("luz de estudio") }
        return on.isEmpty ? "Ningún efecto activo." : "Activos: " + on.joined(separator: ", ") + "."
    }
}
