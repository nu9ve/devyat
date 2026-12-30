import AppKit
import SwiftUI
import ServiceManagement
import NuMacShell
import Nu9veScene
import Nu9vePeriod
import DevyatCore
import DevyatCapture

/// Peak meter on a -60…0 dBFS scale. `nil` draws an inactive track.
struct LevelMeter: View {
    var level: Float?

    var body: some View {
        GeometryReader { geometry in
            ZStack(alignment: .leading) {
                Capsule().fill(.quaternary)
                if let level {
                    Capsule().fill(color(level))
                        .frame(width: max(2, geometry.size.width * CGFloat(Self.normalized(level))))
                }
            }
        }
        .frame(height: 6)
        .animation(.linear(duration: 0.08), value: level)
        .accessibilityValue(level.map { String(format: "%.0f dBFS", 20 * log10(max(Double($0), 0.000_001))) } ?? "inactivo")
    }

    static func normalized(_ level: Float) -> Double {
        guard level > 0 else { return 0 }
        return min(1, max(0, (20 * log10(Double(level)) + 60) / 60))
    }

    private func color(_ level: Float) -> Color {
        let db = 20 * log10(Double(max(level, 0.000_001)))
        return db > -3 ? .red : (db > -12 ? .yellow : .green)
    }
}

struct LevelRow: View {
    var title: String
    var level: Float?
    var detail: String?

    var body: some View {
        HStack(spacing: 8) {
            Text(title).frame(width: 92, alignment: .leading)
            LevelMeter(level: level)
            if let detail { Text(detail).font(.caption).foregroundStyle(.secondary).frame(width: 82, alignment: .trailing) }
        }
    }
}

struct SpaceLabel: View {
    @ObservedObject var model: AppModel

    var body: some View {
        if let space = model.space {
            let minutes = space.room.map { " · \($0)" } ?? ""
            Label("\(AppModel.display(model.library.outputDirectory)) · \(AppModel.bytes(space.availableBytes)) libres\(minutes)",
                  systemImage: space.isLow ? "exclamationmark.triangle.fill" : "internaldrive")
                .font(.caption).foregroundStyle(space.isLow ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary)).lineLimit(1).truncationMode(.middle)
        }
    }
}

/// The global row of Settings (macos-app-v1 §1): who it is on the left, the state and the primary action on
/// the right. It yields by steps (`SettingsBarLayout`): the section name first, then the state; the action stays.
struct SettingsBar: View {
    @ObservedObject var model: AppModel
    let section: String
    @Environment(\.devyatPalette) private var palette

    var body: some View {
        GeometryReader { geometry in
            let layout = SettingsBarLayout(width: geometry.size.width)
            HStack(spacing: 8) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 18, height: 18).accessibilityHidden(true)
                Text("devyat").fontWeight(.semibold)
                if layout.showsSection, !section.isEmpty {
                    Text("· \(section)").foregroundStyle(palette.muted).lineLimit(1)
                }
                Spacer(minLength: 8)
                if layout.showsState {
                    Text(model.isBusy ? "\(model.state.rawValue) · \(model.clockText)" : model.state.rawValue).monospacedDigit().foregroundStyle(palette.muted).lineLimit(1)
                }
                Button(model.state == .recording ? "Detener y guardar" : "Grabar", action: model.toggleRecording)
                    .buttonStyle(DevyatButtonStyle(prominent: true))
                    .controlSize(.small)
                    .keyboardShortcut(.defaultAction)
                    .disabled(model.state == .preparing || model.state == .stopping || !model.persistenceAvailable)
                    .fixedSize()
            }
            .frame(maxHeight: .infinity)
            // Empty space drags the window and a double click follows the system (§1).
            .background(TitleBarDragArea())
        }
    }
}

/// What the Settings bar keeps as it narrows (macos-app-v1 §1): a pure rule, so it can be tested.
struct SettingsBarLayout: Equatable {
    var showsSection: Bool
    var showsState: Bool

    init(showsSection: Bool, showsState: Bool) { self.showsSection = showsSection; self.showsState = showsState }

    init(width: CGFloat) {
        showsSection = width >= 460
        showsState = width >= 360
    }
}

/// Settings › Escena (E1a): the scenes of `scenes.json`, the window and what is missing.
struct SceneSettings: View {
    @ObservedObject var model: AppModel
    @ObservedObject var scene: SceneController
    @Environment(\.devyatPalette) private var palette

    var body: some View {
        Form {
            Section {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Ventana de escena")
                        Text("Compártela como ventana en Zoom, Meet u OBS. Con la ventana cerrada no corre nada.")
                            .font(.caption).foregroundStyle(palette.muted)
                    }
                    Spacer()
                    Button(scene.windowOpen ? "Cerrar" : "Abrir") { model.perform(DevyatAction.sceneWindow.id, source: .panel) }
                        .buttonStyle(DevyatButtonStyle(prominent: !scene.windowOpen))
                }
                if scene.cameraOn {
                    Label("Cámara encendida", systemImage: "video.fill").font(.caption).foregroundStyle(palette.muted)
                }
                ForEach(scene.problems, id: \.self) { problem in
                    Text(problem).font(.caption).foregroundStyle(palette.danger)
                }
            }
            Section("Escenas") {
                ForEach(scene.document.scenes) { preset in
                    Button { model.perform(DevyatAction.selectScene.id, argument: preset.id, source: .panel) } label: {
                        HStack {
                            Image(systemName: preset.id == scene.state.scene ? "largecircle.fill.circle" : "circle")
                                .foregroundStyle(preset.id == scene.state.scene ? palette.accentText : palette.muted)
                            Text(preset.name)
                            Spacer()
                            Text(Self.summary(preset)).font(.caption).foregroundStyle(palette.muted)
                        }.contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
                if scene.scene.hasPiP {
                    HStack {
                        Toggle("Mostrar PiP", isOn: Binding(get: { scene.state.pipVisible },
                                                            set: { _ in model.perform(DevyatAction.togglePiP.id, source: .panel) }))
                        Spacer()
                        Button("Esquina siguiente") { model.perform(DevyatAction.nextPiPCorner.id, source: .panel) }
                    }
                }
            }
            Section("Archivo") {
                if let problem = scene.fileProblem {
                    Text(problem).font(.caption).foregroundStyle(palette.danger)
                }
                HStack {
                    Text("scenes.json").font(.callout.monospaced())
                    Spacer()
                    Button("Mostrar en Finder") { scene.revealFile() }
                    Button("Volver a leer") { scene.reload() }
                }
                Text("Capas con fuente (pantalla, cámara por uniqueID o fondo), rectángulo de 0 a 1, `fit`, `role: pip`, radio y espejo. Con `lights: {look, transition}` la escena pone ese look de la suite al elegirla. Mientras grabas, cada cambio de escena y de luces va a scene.ndjson.")
                    .font(.caption).foregroundStyle(palette.muted)
                let cameras = SceneSources.cameras()
                if !cameras.isEmpty {
                    Text("Cámaras: " + cameras.map { "\($0.name) (\($0.id))" }.joined(separator: " · "))
                        .font(.caption).foregroundStyle(palette.muted).textSelection(.enabled)
                }
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
    }

    static func summary(_ preset: ScenePreset) -> String {
        let kinds = preset.layers.map { layer -> String in
            let name: String = switch layer.source {
            case .screen: "pantalla"
            case .camera: "cámara"
            case .background: "fondo"
            }
            return layer.role == .pip ? name + " (PiP)" : name
        }
        return kinds.joined(separator: " + ") + (preset.transition.kind == .fade ? " · fundido" : "")
            + (preset.lights.map { " · luces: \($0.look)" } ?? "")
    }
}
