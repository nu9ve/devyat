import AppKit
import SwiftUI
import ServiceManagement
import NuMacShell
import Nu9veScene
import Nu9vePeriod
import StalkerCore
import StalkerCapture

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

/// Optional project of the next session. Empty project: the session works as before.
struct ProjectFields: View {
    @ObservedObject var model: AppModel

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                TextField("Proyecto (opcional)", text: $model.projectName)
                TextField("País", text: $model.projectCountry).frame(width: 52)
            }
            HStack(spacing: 8) {
                if let preview = model.projectPreview {
                    Text(preview).font(.caption.monospaced()).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                } else {
                    Text(model.state == .recording ? "Se aplica al detener; puedes escribirlo ahora o después." : "Opcional; también al grabar o después.")
                        .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 0)
                if !model.projectSuggestions.isEmpty {
                    Menu("Sugerencias") {
                        ForEach(model.projectSuggestions, id: \.self) { name in Button(name) { model.useSuggestion(name) } }
                    }.menuStyle(.borderlessButton).fixedSize().font(.caption)
                }
            }
            if model.canRetitle, model.state == .idle, let finished = model.lastFinished {
                Button(finished.manifest.project == nil ? "Poner proyecto a la última sesión…" : "Cambiar proyecto de la última sesión…") {
                    model.nameLastSession()
                }.buttonStyle(.link).font(.caption)
            }
        }
        .onAppear { model.loadProjectSuggestions() }
    }
}

struct SpaceLabel: View {
    @ObservedObject var model: AppModel

    var body: some View {
        if let space = model.space {
            let minutes = space.estimatedMinutes.map { " · ≈ \($0) min" } ?? ""
            Label("\(AppModel.display(model.library.outputDirectory)) · \(AppModel.bytes(space.availableBytes)) libres\(minutes)",
                  systemImage: space.isLow ? "exclamationmark.triangle.fill" : "internaldrive")
                .font(.caption).foregroundStyle(space.isLow ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary)).lineLimit(1).truncationMode(.middle)
        }
    }
}

struct RecorderMenu: View {
    @ObservedObject var model: AppModel
    var openSettings: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label(model.state.rawValue, systemImage: model.state == .recording ? "record.circle.fill" : "record.circle")
                    .foregroundStyle(model.state == .recording ? Color.red : Color.primary)
                Spacer()
                Text(model.state == .countdown ? "\(model.countdownRemaining)" : model.clockText).monospacedDigit()
            }.font(.headline)
            Picker("Preset", selection: Binding(get: { model.library.selectedPresetID }, set: { model.selectPreset($0) })) {
                ForEach(model.library.presets) { Text($0.name).tag($0.id) }
            }.disabled(model.isBusy)
            Text(sourceSummary).font(.callout).foregroundStyle(.secondary).lineLimit(2)
            ProjectFields(model: model).disabled(model.state == .preparing || model.state == .stopping)
            VStack(alignment: .leading, spacing: 6) {
                Toggle("Audio de la computadora", isOn: field(\.systemAudioEnabled))
                if model.preset.systemAudioEnabled {
                    Text(systemAudioSummary).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                }
                Toggle("Micrófono · \(model.preset.microphonePurpose == .syncReference ? "referencia de sync" : "voz")", isOn: field(\.microphoneEnabled))
                if model.preset.microphoneEnabled {
                    Picker("Dispositivo", selection: Binding(get: { model.preset.microphoneDeviceID ?? "" }, set: { model.preset.microphoneDeviceID = $0.isEmpty ? nil : $0 })) {
                        Text("Predeterminado del sistema").tag("")
                        if let selected = model.preset.microphoneDeviceID, !model.microphones.contains(where: { $0.id == selected }) {
                            Text("Entrada guardada · no disponible").tag(selected)
                        }
                        ForEach(model.microphones) { Text($0.name).tag($0.id) }
                    }
                    Text(voiceSummary).font(.caption).foregroundStyle(.secondary)
                }
                Label(inputSummary, systemImage: "keyboard").font(.caption).foregroundStyle(.secondary)
            }.disabled(model.isBusy)
            if model.state == .recording {
                VStack(spacing: 6) {
                    if model.preset.microphoneEnabled {
                        LevelRow(title: "Voz", level: model.microphoneLevel, detail: model.microphoneReceived ? "mic.wav" : "esperando…")
                    }
                    if model.preset.systemAudioEnabled {
                        LevelRow(title: "Computadora", level: model.systemLevel, detail: model.systemAudioReceived ? "screen.mov" : "silencio")
                    }
                }
            }
            ForEach(model.liveIssues, id: \.self) { issue in Nu9veBanner(.warning, message: issue) }
            if let message = model.errorMessage {
                Nu9veBanner(.danger, message: message, onClose: { model.errorMessage = nil })
            }
            if let notice = model.notice { Nu9veBanner(.info, message: notice, onClose: { model.notice = nil }) }
            if !model.persistenceAvailable {
                Button("Restablecer presets conservando copia") { model.restorePresets() }
            }
            Button(action: model.toggleRecording) {
                Label(primaryTitle, systemImage: model.state == .recording ? "stop.fill" : "record.circle")
                    .frame(maxWidth: .infinity)
            }.buttonStyle(.borderedProminent).controlSize(.large)
                .tint(model.state == .recording ? .red : .accentColor)
                .disabled(model.state == .preparing || model.state == .stopping || !model.persistenceAvailable)
            Text("⌘⇧9 inicia/detiene · grabando, un clic en el ícono detiene").font(.caption).foregroundStyle(.secondary)
            SpaceLabel(model: model)
            Divider()
            NotesSection(notes: model.notes)
            Divider()
            HStack {
                Button("Configuración…", action: openSettings)
                Spacer()
                Button("Mostrar sesión") { model.revealSession() }.disabled(model.lastSession == nil)
            }
            if !model.unfinishedSessions.isEmpty {
                Button("Revisar \(model.unfinishedSessions.count) sesiones incompletas…") { model.revealRecovery() }
            }
            Button("Salir de Stalker") { NSApp.terminate(nil) }.foregroundStyle(.secondary)
        }.padding(16).frame(width: 340)
            .onAppear { model.refreshSpace() }
    }

    private var primaryTitle: String {
        switch model.state {
        case .recording: "Detener y guardar"
        case .countdown: "Cancelar (\(model.countdownRemaining))"
        case .idle: model.preset.countdownSeconds > 0 ? "Grabar en \(model.preset.countdownSeconds) s" : "Iniciar grabación"
        default: model.state.rawValue
        }
    }

    private var sourceSummary: String {
        let preset = model.preset
        let extra = preset.activeAdditionalDisplays.isEmpty ? "" : " + \(preset.activeAdditionalDisplays.count) pantalla(s)"
        switch preset.captureMode {
        case .display: return (preset.displayUUID == nil ? "Pantalla principal" : "Pantalla guardada") + extra
        case .window: return preset.windowTitle ?? "Selecciona una ventana en Configuración"
        case .region: return "Región \(Int(preset.region.width)) × \(Int(preset.region.height)) pt"
        }
    }

    private var systemAudioSummary: String {
        let preset = model.preset
        let names = preset.systemAudioBundleIDs.map { id in model.runningApps.first { $0.bundleID == id }?.name ?? id }
        switch preset.systemAudioScope {
        case .all: return "Todo lo que suena → screen.mov"
        case .onlyApps: return "Sólo: \(names.isEmpty ? "elige apps en Configuración" : names.joined(separator: ", "))"
        case .excludeApps: return names.isEmpty ? "Todo lo que suena → screen.mov" : "Todo excepto: \(names.joined(separator: ", "))"
        }
    }

    private var voiceSummary: String {
        let voice = model.preset.voice
        let input = voice.channel.map { "Entrada \($0 + 1) mono" } ?? "Todas las entradas"
        let level: String = switch voice.level {
        case .off: "nivel original"
        case .manual: String(format: "ganancia %+.1f dB", voice.gainDB)
        case .auto: String(format: "auto a %.0f dB", voice.targetDB)
        }
        return "\(input) · \(level)\(voice.limiter && voice.isActive ? " · limitador" : "") → mic.wav"
    }

    private var inputSummary: String {
        let input = model.preset.input
        guard input.isEnabled else { return "Teclado, mouse y portapapeles: no se registran" }
        var parts: [String] = []
        if input.keyboard != .off { parts.append(input.keyboard == .all ? "teclas y texto" : "atajos") }
        let mouse = [(input.clicks, "clics"), (input.scroll, "scroll"), (input.cursor, "cursor")].filter(\.0).map(\.1)
        if !mouse.isEmpty { parts.append(mouse.joined(separator: "/")) }
        if input.clipboard != .off { parts.append(input.clipboard == .preview ? "portapapeles + texto" : "portapapeles") }
        return parts.joined(separator: " · ") + " → events.ndjson"
    }

    private func field<T>(_ path: WritableKeyPath<RecordingPreset, T>) -> Binding<T> {
        Binding(get: { model.preset[keyPath: path] }, set: { model.preset[keyPath: path] = $0 })
    }
}

/// The global row of Settings (macos-app-v1 §1): who it is on the left, the state and the primary action on
/// the right. It yields by steps (`SettingsBarLayout`): the section name first, then the state; the action stays.
struct SettingsBar: View {
    @ObservedObject var model: AppModel
    let section: String
    @Environment(\.stalkerPalette) private var palette

    var body: some View {
        GeometryReader { geometry in
            let layout = SettingsBarLayout(width: geometry.size.width)
            HStack(spacing: 8) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 18, height: 18).accessibilityHidden(true)
                Text("Stalker").fontWeight(.semibold)
                if layout.showsSection, !section.isEmpty {
                    Text("· \(section)").foregroundStyle(palette.muted).lineLimit(1)
                }
                Spacer(minLength: 8)
                if layout.showsState {
                    Text("\(model.state.rawValue) · \(model.clockText)").monospacedDigit().foregroundStyle(palette.muted).lineLimit(1)
                }
                Button(model.state == .recording ? "Detener y guardar" : "Iniciar grabación", action: model.toggleRecording)
                    .buttonStyle(StalkerButtonStyle(prominent: true))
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
    @Environment(\.stalkerPalette) private var palette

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
                    Button(scene.windowOpen ? "Cerrar" : "Abrir") { model.perform(StalkerAction.sceneWindow.id, source: .panel) }
                        .buttonStyle(StalkerButtonStyle(prominent: !scene.windowOpen))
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
                    Button { model.perform(StalkerAction.selectScene.id, argument: preset.id, source: .panel) } label: {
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
                                                            set: { _ in model.perform(StalkerAction.togglePiP.id, source: .panel) }))
                        Spacer()
                        Button("Esquina siguiente") { model.perform(StalkerAction.nextPiPCorner.id, source: .panel) }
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

