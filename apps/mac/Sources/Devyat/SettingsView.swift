import AppKit
import SwiftUI
import Nu9veAgentOffer
import NuMacShell
import Nu9veSoundUI
import Nu9vePeriod
import DevyatCore
import DevyatCapture

/// One page of Settings, in the sidebar under its group.
struct SettingsPage: Equatable {
    let key: String
    let title: String
    let icon: String
    let group: String

    static let all: [SettingsPage] = [
        SettingsPage(key: "recording", title: "Grabación", icon: "record.circle", group: "Grabar"),
        SettingsPage(key: "audio", title: "Audio", icon: "waveform", group: "Grabar"),
        SettingsPage(key: "input", title: "Teclado y mouse", icon: "keyboard", group: "Grabar"),
        SettingsPage(key: "video", title: "Video", icon: "film", group: "Grabar"),
        SettingsPage(key: "notes", title: "Notas de voz", icon: "mic.badge.plus", group: "Grabar"),
        SettingsPage(key: "camera", title: "Cámara", icon: "video", group: "En vivo"),
        SettingsPage(key: "scene", title: "Escena", icon: "rectangle.inset.bottomright.filled", group: "En vivo"),
        SettingsPage(key: "lights", title: "Luces", icon: "lightbulb", group: "En vivo"),
        SettingsPage(key: "controls", title: "Controles", icon: "pianokeys", group: "En vivo"),
        SettingsPage(key: "samples", title: "Samples", icon: "music.note.list", group: "En vivo"),
        SettingsPage(key: "storage", title: "Almacenamiento", icon: "internaldrive", group: "Sistema"),
        SettingsPage(key: "startup", title: "Inicio", icon: "power", group: "Sistema"),
        SettingsPage(key: "appearance", title: "Apariencia", icon: "paintpalette", group: "Sistema"),
        SettingsPage(key: "account", title: "Cuenta", icon: "person.crop.circle", group: "Sistema"),
    ]

    /// The saved section, with the keys of earlier builds: Biblioteca and nüün are now Almacenamiento.
    static func resolve(_ key: String) -> String {
        switch key {
        case "library", "nuun": "storage"
        default: all.contains { $0.key == key } ? key : "recording"
        }
    }

    /// `devyat://controls`, or any page by its key: the suite page opens devyat on that page of Settings
    /// (nu9ve-surface-v1 §12.2, `suite.app.open` with `url`). nil for anything else.
    static func page(for url: URL) -> String? {
        guard ["devyat", "stalker"].contains(url.scheme?.lowercased()), let host = url.host?.lowercased(),
              all.contains(where: { $0.key == host }) else { return nil }
        return host
    }
}

struct SettingsView: View {
    @ObservedObject var model: AppModel
    @Environment(\.devyatPalette) private var palette
    /// macos-app-v1 §7: Settings opens where it was left.
    @AppStorage("settingsSection", store: ThemeStore.defaults) private var storedSection = "recording"
    @AppStorage(OverlayPreferences.recordingModeKey, store: ThemeStore.defaults) private var recordingOverlay = RecordingOverlayMode.guide.rawValue
    @AppStorage(OverlayPreferences.cameraGuideKey, store: ThemeStore.defaults) private var cameraGuideData = Data()

    @StateObject private var shell = WindowShellState()

    /// Cristal keeps the system bar; the other skins draw their own caption (`SkinnedWindow`).
    private var usesSystemBar: Bool { PeriodEra(palette.skin) == nil && !palette.skin.usesSquareWindow }

    private var section: String { SettingsPage.resolve(storedSection) }

    var body: some View {
        VStack(spacing: 0) {
            // macos-app-v1 §1: in Cristal the global row sits beside the window buttons (one row). The skins
            // with their own caption keep it as the row under it: Settings has no navigation of its own.
            if !usesSystemBar {
                SettingsBar(model: model, section: sectionTitle).padding(.horizontal, 12).frame(height: 34)
                Divider()
            }
            SoundNoticeLine(sounds: DevyatSounds.shared)
            HStack(spacing: 0) {
                sidebar
                Divider()
                page.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            if let message = model.errorMessage {
                Nu9veBanner(.danger, message: message, actions: model.remedies, onClose: { model.errorMessage = nil })
                    .padding(.horizontal, 12).padding(.vertical, 8)
            }
        }
        .frame(minWidth: 760, minHeight: 520)
        .devyatAgentOffer(model.agentOffer, when: model.mayOfferAgent, headingFont: palette.display(17))
        .onChange(of: model.agentOffer?.phase) { _, phase in
            if phase == .activated { Task { await model.agentActivated() } }
        }
        .background {
            if usesSystemBar {
                // The bar's hosting view does not inherit the environment: palette and model go in explicitly.
                WindowChromeBridge(title: SettingsWindowController.title, background: palette.canvas,
                                   isDark: ThemeStore.record.followsSystem ? nil : palette.dark, shell: shell,
                                   minimumBarWidth: 320) {
                    SettingsBar(model: model, section: sectionTitle)
                        .environment(\.devyatPalette, palette)
                        .buttonStyle(DevyatButtonStyle())
                        .foregroundStyle(palette.ink)
                }
            }
        }
    }

    /// Lights only while the agent serves them (nu9ve-lights-v1 §8).
    private var pages: [SettingsPage] {
        SettingsPage.all.filter { page in
            switch page.key {
            case "lights": model.lights.available
            // Only with an agent that serves the account (cloud_v1).
            case "account": model.account.isAvailable
            default: true
            }
        }
    }

    private var sectionTitle: String { SettingsPage.all.first { $0.key == section }?.title ?? "" }

    private var sidebar: some View {
        let groups = pages.reduce(into: [String]()) { if !$0.contains($1.group) { $0.append($1.group) } }
        return VStack(alignment: .leading, spacing: 2) {
            ForEach(groups, id: \.self) { group in
                Text(group.uppercased()).font(.caption2.weight(.semibold)).foregroundStyle(palette.muted)
                    .padding(.horizontal, 10).padding(.top, group == groups.first ? 2 : 12).padding(.bottom, 2)
                    .accessibilityAddTraits(.isHeader)
                ForEach(pages.filter { $0.group == group }, id: \.key) { entry in
                    Button { choose(entry.key) } label: {
                        Label(entry.title, systemImage: entry.icon).frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 10).padding(.vertical, 5)
                            .background(section == entry.key ? palette.accentSoft : .clear, in: palette.control)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(section == entry.key ? .isSelected : [])
                }
            }
            Spacer()
        }
        .frame(width: 176).padding(10)
    }

    /// Another page: `tab`, towards where it goes in the sidebar (nu9ve-sound-v1 §2).
    private func choose(_ key: String) {
        guard key != section else { return }
        let keys = pages.map(\.key)
        if let from = keys.firstIndex(of: section), let to = keys.firstIndex(of: key) {
            DevyatSounds.shared.play(.settingsPage(direction: to > from ? 1 : -1))
        }
        storedSection = key
    }

    @ViewBuilder private var page: some View {
        switch section {
        case "appearance":
            ScrollView { AppearanceSettings().frame(maxWidth: .infinity, alignment: .leading).padding(20) }
        case "controls":
            // Visible while recording, so the lights can be checked; learning is disabled then.
            ControllerSettings(model: model, controller: model.controller)
        case "scene":
            // Live while recording: scenes are played during a call or a stream.
            SceneSettings(model: model, scene: model.scene)
        case "camera":
            CameraSettings(model: model, scene: model.scene)
        case "account" where model.account.isAvailable:
            AccountSettings(store: model.account)
        case "lights" where model.lights.available:
            LightsSettings(model: model, lights: model.lights)
        case "samples":
            SamplesSettings(samples: model.samples)
        case "notes":
            // Live while recording: notes are taken during a session.
            NotesSettings(notes: model.notes)
        case "recording":
            TwoColumnPage(sideWidth: 320) { presets; screen; whileRecording; cameraGuide; canvases } side: { previewSection }
                .disabled(model.isBusy)
        case "audio":
            TwoColumnPage { computerAudio; microphone } side: { monitor }
                .onAppear { model.audioPage(visible: true) }
                .onDisappear { model.audioPage(visible: false) }
                .disabled(model.isBusy)
        default:
            Form {
                switch section {
                case "input": input
                case "video": video
                case "startup": startup
                default: library; archive
                }
            }
            .formStyle(.grouped)
            // The canvas shows through; rows keep the skin's surface.
            .scrollContentBackground(.hidden)
            .disabled(model.isBusy)
        }
    }

    // MARK: - Grabación

    private var presets: some View {
        Section {
            Picker("Preset", selection: Binding(get: { model.library.selectedPresetID }, set: { model.selectPreset($0) })) {
                ForEach(model.library.presets) { Text($0.name).tag($0.id) }
            }
            TextField("Nombre", text: field(\.name))
        } header: {
            SectionHeader("Preset", info: "Un preset guarda qué se graba y cómo: pantalla, audio, teclado y video. El menú de la barra y el controlador eligen entre ellos.") {
                IconButton("Duplicar preset", systemImage: "plus.square.on.square") { model.duplicatePreset() }
                IconButton("Eliminar preset", systemImage: "trash", role: .destructive) { model.removePreset() }
                    .disabled(model.library.presets.count <= 1)
            }
        }
    }

    private var screen: some View {
        Section {
            Picker("Capturar", selection: field(\.captureMode)) {
                Text("Pantalla").tag(CaptureMode.display)
                Text("Ventana").tag(CaptureMode.window)
                Text("Región").tag(CaptureMode.region)
            }
            .pickerStyle(.segmented)
            .onChange(of: model.preset.captureMode) { _, _ in Task { await model.refreshSources() } }
            if !model.screenPermission {
                Nu9veBanner(.info, message: "Falta el permiso de grabación de pantalla.", action: Nu9veInlineAction("Permitir…") { model.requestPermission() })
            }
            Picker(model.preset.captureMode == .window ? "Ventana" : "Pantalla", selection: Binding(get: { model.selectedSourceID }, set: { model.chooseSource($0) })) {
                Text(model.preset.captureMode == .window ? "Seleccionar ventana…" : "Pantalla principal").tag("__default")
                if model.selectedSourceID == "__saved" { Text(model.savedSourceLabel).tag("__saved") }
                ForEach(model.sources) { Text($0.label).tag($0.id) }
            }
            if model.preset.captureMode == .region {
                LabeledContent("Región") {
                    HStack(spacing: 6) {
                        TextField("X", value: regionField(\.x), format: .number).frame(width: 52)
                        TextField("Y", value: regionField(\.y), format: .number).frame(width: 52)
                        TextField("Ancho", value: regionField(\.width), format: .number).frame(width: 60)
                        TextField("Alto", value: regionField(\.height), format: .number).frame(width: 60)
                        IconButton("Seleccionar región en pantalla", systemImage: "viewfinder") { model.pickRegion() }
                    }
                    .labelsHidden()
                }
            }
            if model.preset.captureMode == .display {
                let others = model.displays.filter { $0.displayUUID != nil && $0.displayUUID != model.preset.displayUUID && !($0.label.hasSuffix("principal") && model.preset.displayUUID == nil) }
                ForEach(others) { display in
                    Toggle("Grabar también \(display.label)", isOn: Binding(
                        get: { model.preset.additionalDisplayUUIDs.contains(display.displayUUID ?? "") },
                        set: { model.toggleAdditionalDisplay(display.displayUUID ?? "", enabled: $0) }))
                }
            }
        } header: {
            SectionHeader("Qué se graba", info: "La región va en puntos desde la esquina superior izquierda de la pantalla elegida. Cada pantalla adicional es otro archivo (screen-2.mov…) con el mismo reloj y cuesta otro encode por hardware. Una ventana o pantalla nueva aparece al actualizar.") {
                IconButton(model.refreshing ? "Cargando…" : "Actualizar pantallas, ventanas, apps y micrófonos", systemImage: "arrow.clockwise") {
                    Task { await model.refreshSources() }
                }.disabled(model.refreshing)
            }
        }
    }

    private var whileRecording: some View {
        Section("Al grabar") {
            Picker("Cuenta regresiva", selection: field(\.countdownSeconds)) {
                ForEach(RecordingPreset.countdownChoices, id: \.self) { Text($0 == 0 ? "Sin cuenta" : "\($0) s").tag($0) }
            }
            Toggle("Mostrar cursor", isOn: field(\.showsCursor))
            Toggle(isOn: field(\.showsMouseClicks)) {
                HStack(spacing: 6) {
                    Text("Marcar clics dentro del video")
                    if model.preset.showsMouseClicks {
                        Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(palette.warning)
                            .help("Más costoso (captura BGRA) y deja de ser un original limpio. Mejor: registrar clics en Teclado y mouse y animarlos en Clipper.")
                    }
                }
            }
            WhileRecordingSoundPicker()
            Picker(selection: $recordingOverlay) {
                ForEach(RecordingOverlayMode.allCases, id: \.rawValue) { Text($0.title).tag($0.rawValue) }
            } label: {
                HStack(spacing: 6) {
                    Text("Se ve al grabar")
                    Nu9veInfoButton(verbatim: "Nada de esto sale en el video: devyat deja fuera sus propias ventanas al grabar, y los clics sobre ellas no van a events.ndjson. El recuadro es donde Clipper pondrá la cámara en multicam, con sus mismas medidas: arrástralo o mándalo a una esquina con la cuadrícula, y elige su proporción y tamaño de un clic mientras grabas. Con otro layout (la cámara a un lado, al centro, sólo pantalla…) se ve una tarjeta con el dibujo de cómo quedará. Cada cambio, ya asentado, queda en scene.ndjson (pip_layout) para que Clipper empiece así, y la próxima grabación empieza igual. Con «Ventana» sólo se muestra el tiempo.")
                }
            }
        }
    }

    /// Where Clipper will put the camera: only with the guide on screen.
    @ViewBuilder private var cameraGuide: some View {
        if recordingOverlay == RecordingOverlayMode.guide.rawValue {
            Section {
                Picker("Cuadro de la edición", selection: guideField(\.canvas)) {
                    ForEach(CameraGuide.Canvas.allCases, id: \.self) { Text($0.title).tag($0) }
                }
                Picker("Layout", selection: guideField(\.layout)) {
                    ForEach(CameraGuide.Layout.allCases, id: \.self) { Text($0.title).tag($0) }
                }
                let layout = guideField(\.layout).wrappedValue
                if layout.isPiP {
                    Picker("Cámara", selection: guideField(\.corner)) {
                        ForEach(CameraGuide.Corner.allCases, id: \.self) { Text($0.title.prefix(1).uppercased() + $0.title.dropFirst()).tag($0) }
                    }
                    Picker("Proporción", selection: guideField(\.aspect)) {
                        ForEach(CameraGuide.Aspect.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                    }
                    Picker("Tamaño", selection: guideField(\.size)) {
                        ForEach(CameraGuide.Size.allCases, id: \.self) { Text($0.rawValue.uppercased()).tag($0) }
                    }
                } else if layout.hasSide {
                    Picker("Lado de la cámara", selection: guideField(\.corner)) {
                        Text("Izquierda").tag(guideField(\.corner).wrappedValue.isLeft ? guideField(\.corner).wrappedValue : .topLeft)
                        Text("Derecha").tag(guideField(\.corner).wrappedValue.isLeft ? .topRight : guideField(\.corner).wrappedValue)
                    }
                }
            } header: {
                SectionHeader("Recuadro de la cámara", info: "devyat no graba la cámara: el recuadro marca dónde la pondrá Clipper, para no tapar nada con lo que muestras.")
            }
        }
    }

    private var previewSection: some View {
        Section {
            if let preview = model.preview {
                Image(decorative: preview.image, scale: 1)
                    .resizable().aspectRatio(contentMode: .fit)
                    .overlay {
                        GeometryReader { geometry in
                            if let rect = preview.highlight {
                                Rectangle().stroke(Color.accentColor, lineWidth: 2)
                                    .background(Color.accentColor.opacity(0.12))
                                    .frame(width: rect.width * geometry.size.width, height: rect.height * geometry.size.height)
                                    .offset(x: rect.minX * geometry.size.width, y: rect.minY * geometry.size.height)
                            }
                            ForEach(model.preset.canvases) { canvas in
                                Rectangle().stroke(Color.purple, style: StrokeStyle(lineWidth: 1.5, dash: [5, 3]))
                                    .frame(width: canvas.width * geometry.size.width, height: canvas.height * geometry.size.height)
                                    .offset(x: canvas.x * geometry.size.width, y: canvas.y * geometry.size.height)
                            }
                        }
                    }
                    .clipShape(RoundedRectangle(cornerRadius: 6))
            } else {
                Text(model.previewError ?? "Sin vista previa todavía.").font(.caption).foregroundStyle(palette.muted)
                    .frame(maxWidth: .infinity, minHeight: 120)
            }
            Text(captureSummary).font(.caption).foregroundStyle(palette.muted)
        } header: {
            SectionHeader("Vista previa", info: "Lo que se va a grabar. En azul, la ventana o región elegida; en morado punteado, las vistas.") {
                IconButton("Actualizar vista previa", systemImage: "arrow.clockwise") { Task { await model.refreshPreview() } }
            }
        }
    }

    private var captureSummary: String {
        let preset = model.preset
        var parts = ["\(preset.codec == .hevc ? "HEVC" : "H.264") · hasta \(preset.framesPerSecond) fps · \(preset.maximumDimension) px"]
        if !preset.activeAdditionalDisplays.isEmpty { parts.append("+ \(preset.activeAdditionalDisplays.count) pantalla(s)") }
        if preset.countdownSeconds > 0 { parts.append("cuenta de \(preset.countdownSeconds) s") }
        return parts.joined(separator: " · ")
    }

    private var canvases: some View {
        Section {
            ForEach(model.preset.canvases) { canvas in
                HStack(spacing: 6) {
                    TextField("Nombre", text: canvasName(canvas.id))
                    TextField("X %", value: canvasPercent(canvas.id, \.x), format: .number).frame(width: 48)
                    TextField("Y %", value: canvasPercent(canvas.id, \.y), format: .number).frame(width: 48)
                    TextField("Ancho %", value: canvasPercent(canvas.id, \.width), format: .number).frame(width: 48)
                    TextField("Alto %", value: canvasPercent(canvas.id, \.height), format: .number).frame(width: 48)
                    IconButton("Quitar vista", systemImage: "minus.circle", role: .destructive) { model.removeCanvas(canvas.id) }
                }
                .labelsHidden()
            }
            if model.preset.canvases.isEmpty {
                Nu9veEmptyState("Sin vistas.", systemImage: "rectangle.dashed", compact: true)
            }
        } header: {
            SectionHeader("Vistas", count: model.preset.canvases.count, info: "Recortes con nombre sobre la pantalla grabada: X, Y, ancho y alto en %. Se guardan en el manifest y Clipper los aplica; no cuestan nada al grabar.") {
                IconButton("Añadir vista", systemImage: "plus") { model.addCanvas() }
                    .disabled(model.preset.canvases.count >= 12)
            }
        }
    }

    // MARK: - Audio

    private var computerAudio: some View {
        Section {
            Toggle("Grabar lo que suena en la computadora", isOn: field(\.systemAudioEnabled))
            Picker("Qué se graba", selection: field(\.systemAudioScope)) {
                Text("Todo lo que suena").tag(SystemAudioScope.all)
                Text("Sólo estas apps").tag(SystemAudioScope.onlyApps)
                Text("Todo excepto estas apps").tag(SystemAudioScope.excludeApps)
            }.disabled(!model.preset.systemAudioEnabled)
            if model.preset.systemAudioEnabled && model.preset.systemAudioScope != .all {
                let apps = appChoices(saved: model.preset.systemAudioBundleIDs)
                BoundedList(rows: apps.count) {
                    ForEach(apps) { app in
                        Toggle(app.name, isOn: membership(app.bundleID, in: \.systemAudioBundleIDs)).toggleStyle(.checkbox)
                    }
                }
            }
        } header: {
            SectionHeader("Audio de la computadora", info: "Va dentro de screen.mov y además en sources/system.mov. Nunca incluye el micrófono. Por app usa Core Audio (macOS pide «Grabación de audio del sistema»); una app debe haber abierto audio antes de grabar para poder incluirla.")
        }
    }

    private var microphone: some View {
        Section {
            Toggle("Grabar micrófono", isOn: field(\.microphoneEnabled))
            Group {
                Picker("Dispositivo", selection: Binding(get: { model.preset.microphoneDeviceID ?? "" }, set: { model.preset.microphoneDeviceID = $0.isEmpty ? nil : $0 })) {
                    Text("Predeterminado del sistema").tag("")
                    if let selected = model.preset.microphoneDeviceID, !model.microphones.contains(where: { $0.id == selected }) {
                        Text("Entrada guardada · actualizar para comprobar").tag(selected)
                    }
                    ForEach(model.microphones) { device in
                        Text(device.inputChannels > 1 ? "\(device.name) · \(device.inputChannels) entradas" : device.name).tag(device.id)
                    }
                }
                Picker("Entrada", selection: Binding(get: { model.preset.voice.channel ?? -1 }, set: { model.preset.voice.channel = $0 < 0 ? nil : $0 })) {
                    Text("Todas, como llegan").tag(-1)
                    ForEach(0..<max(selectedInputChannels, (model.preset.voice.channel ?? 0) + 1, 2), id: \.self) { Text("Entrada \($0 + 1) · mono").tag($0) }
                }
                if model.preset.voice.channel != nil {
                    Toggle(isOn: field(\.backupAllInputs)) {
                        HStack(spacing: 6) {
                            Text("Respaldar todas las entradas")
                            Nu9veInfoButton(verbatim: "Apagado, sources/mic.mov guarda sólo la entrada elegida. Encendido, guarda cada entrada de la interfaz, por si grabas algo más en las otras; ocupa más (~0.35 GB/h por entrada).")
                        }
                    }
                }
                Picker("Nivel de voz", selection: field(\.voice.level)) {
                    Text("Original").tag(VoiceLevelMode.off)
                    Text("Ganancia fija").tag(VoiceLevelMode.manual)
                    Text("Automático al detener").tag(VoiceLevelMode.auto)
                }
                if model.preset.voice.level == .manual {
                    AdjustmentRow(spec: Adjustment.voiceGain, value: field(\.voice.gainDB), fieldWidth: 72, editing: model.adjusting)
                }
                if model.preset.voice.level == .auto {
                    Stepper(String(format: "Habla objetivo: %.0f dBFS", model.preset.voice.targetDB),
                            value: field(\.voice.targetDB), in: VoiceProcessing.targetRange, step: 1)
                }
                Toggle("Limitador (techo -1 dBFS)", isOn: field(\.voice.limiter))
                    .disabled(!model.preset.voice.isActive)
                Picker("Uso", selection: field(\.microphonePurpose)) {
                    Text("Voz final").tag(MicrophonePurpose.voice)
                    Text("Referencia para sincronizar con cámara").tag(MicrophonePurpose.syncReference)
                }
            }
            .disabled(!model.preset.microphoneEnabled)
        } header: {
            SectionHeader("Micrófono", info: "Entrada, ganancia y limitador se aplican a mic.wav, a los medidores y a la prueba; sources/mic.mov conserva la entrada sin tocar. «Automático» mide toda la toma al detener y aplica una sola ganancia para que la voz quede en el objetivo (sin bombeo). Si cambias de dispositivo a mitad, continúa en otro segmento.")
        }
    }

    private var monitor: some View {
        Section {
            LevelRow(title: "Voz", level: model.monitorLevels.microphone,
                     detail: model.preset.microphoneEnabled ? (model.preset.voice.level == .auto ? "sin auto" : "como mic.wav") : "apagado")
            LevelRow(title: "Computadora", level: model.monitorLevels.system, detail: model.preset.systemAudioEnabled ? nil : "apagado")
            if model.preset.microphoneEnabled, model.microphonePermission != true {
                Nu9veBanner(.info, message: "Falta el permiso del micrófono.",
                            action: Nu9veInlineAction(model.microphonePermission == nil ? "Permitir…" : "Abrir Ajustes") { model.requestMicrophonePermission() })
            }
            ForEach(model.monitorNotes, id: \.self) { Nu9veBanner(.warning, message: $0) }
            Button(model.testingAudio ? "Probando…" : "Probar 3 s y escuchar") { model.runAudioTest() }
                .disabled(model.testingAudio || model.isBusy)
            if model.suggestedGainDB != nil {
                Button("Usar como ganancia fija") { model.applySuggestedGain() }
            }
            if let result = model.audioTestResult { Text(result).font(.caption).foregroundStyle(palette.muted).textSelection(.enabled) }
            Toggle("Escuchar en vivo", isOn: $model.listeningLive)
                .disabled(!model.preset.microphoneEnabled || model.isBusy)
                .help("La voz procesada, con audífonos")
        } header: {
            SectionHeader("Monitor", info: "Apunta a que tu voz normal ronde -12 dB: amarillo, sin llegar a rojo. El medidor de voz ya incluye entrada, ganancia y limitador (en automático muestra la señal sin ganancia; la prueba sí la aplica). «Escuchar en vivo» sólo corre con esta ventana abierta y nunca durante una grabación; usa audífonos para evitar realimentación.")
        }
    }

    // MARK: - Teclado y mouse

    private var input: some View {
        Group {
            Section {
                Picker("Teclado", selection: field(\.input.keyboard)) {
                    Text("No registrar").tag(KeyboardCapture.off)
                    Text("Sólo atajos y teclas especiales").tag(KeyboardCapture.shortcuts)
                    Text("Todo, incluido el texto").tag(KeyboardCapture.all)
                }
                Toggle("Clics", isOn: field(\.input.clicks)).help("Botón, doble clic, ⌘+clic y posición")
                Toggle("Scroll", isOn: field(\.input.scroll))
                Toggle("Posición del cursor", isOn: field(\.input.cursor)).help("Para zooms que siguen al mouse en Clipper")
                Picker("Portapapeles", selection: field(\.input.clipboard)) {
                    Text("No registrar").tag(ClipboardCapture.off)
                    Text("Tipo y nombres de archivo").tag(ClipboardCapture.names)
                    Text("Además vista previa corta del texto").tag(ClipboardCapture.preview)
                }
                if model.preset.input.keyboard != .off || model.preset.input.clipboard != .off {
                    if model.inputPermission {
                        Label("Monitoreo de entrada concedido", systemImage: "checkmark.circle").foregroundStyle(palette.muted)
                    } else {
                        Nu9veBanner(.warning, message: "Falta el permiso de Monitoreo de entrada: sin él no se registra el teclado ni el portapapeles.",
                                    action: Nu9veInlineAction("Permitir…") { model.requestInputPermission() })
                    }
                }
            } header: {
                SectionHeader("Qué se registra", info: "Se guarda en events.ndjson dentro de la sesión, en el mismo reloj que el video. Nunca se registra nada en campos de contraseña (Secure Input) ni mientras una app excluida está al frente. «Sólo atajos» guarda el ritmo de tecleo sin el texto. El portapapeles registra ⌘C, ⌘X y ⌘V con el tipo de contenido y nombres+extensión de archivos de Finder, nunca rutas, pesos ni lo que parece clave o token.")
            }
            if model.preset.input.isEnabled {
                Section {
                    ForEach(model.preset.input.excludedBundleIDs, id: \.self) { bundle in
                        LabeledContent(model.runningApps.first { $0.bundleID == bundle }?.name ?? bundle) {
                            IconButton("Dejar de excluir", systemImage: "minus.circle", role: .destructive) { toggleExcluded(bundle, false) }
                        }
                    }
                    if model.preset.input.excludedBundleIDs.isEmpty {
                        Nu9veEmptyState("Ninguna app excluida.", systemImage: "app.dashed", compact: true)
                    }
                } header: {
                    SectionHeader("Apps excluidas", count: model.preset.input.excludedBundleIDs.count, info: "Mientras una de estas apps está al frente no se registra teclado, mouse ni portapapeles.") {
                        Menu {
                            ForEach(model.runningApps.filter { !model.preset.input.excludedBundleIDs.contains($0.bundleID) }) { app in
                                Button(app.name) { toggleExcluded(app.bundleID, true) }
                            }
                        } label: { Image(systemName: "plus") }
                            .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                            .help("Excluir otra app").accessibilityLabel("Excluir otra app")
                    }
                }
            }
        }
    }

    // MARK: - Video

    private var video: some View {
        Section {
            Picker("Codec", selection: field(\.codec)) {
                Text("H.264 · compatible (hasta 4096 px)").tag(VideoCodec.h264)
                Text("HEVC · compacto").tag(VideoCodec.hevc)
            }
            Picker("Cuadros por segundo (máximo)", selection: field(\.framesPerSecond)) {
                ForEach([24, 25, 30, 50, 60], id: \.self) { Text("\($0)").tag($0) }
            }
            Picker("Dimensión máxima", selection: field(\.maximumDimension)) {
                ForEach([1280, 1920, 2560, 3840, 5120, 7680], id: \.self) { Text("\($0) px").tag($0) }
            }
            Stepper("Bitrate objetivo: \(model.preset.videoBitrateMbps) Mbps", value: field(\.videoBitrateMbps), in: 2...120)
        } header: {
            SectionHeader("Video", info: "SDR Rec.709 con encoder por hardware. Nunca se amplía la fuente. Las pantallas quietas no generan cuadros repetidos (VFR).")
        }
    }

    /// A field of the camera guide the next recording starts with (the same one the overlay keeps).
    private func guideField<Value>(_ path: WritableKeyPath<CameraGuide, Value>) -> Binding<Value> {
        Binding(get: {
            _ = cameraGuideData
            return OverlayPreferences.cameraGuide[keyPath: path]
        }, set: { value in
            var guide = OverlayPreferences.cameraGuide
            guide[keyPath: path] = value
            OverlayPreferences.cameraGuide = guide
        })
    }

    // MARK: - Almacenamiento

    @ViewBuilder private var library: some View {
        Section {
            LabeledContent("Carpeta") {
                HStack(spacing: 6) {
                    Text(AppModel.display(model.library.outputDirectory)).lineLimit(1).truncationMode(.middle).textSelection(.enabled)
                    Button("Cambiar…") { model.chooseOutput() }
                }
            }
            SpaceLabel(model: model)
            Toggle("Mostrar en Finder al terminar", isOn: Binding(get: { model.library.revealAfterRecording }, set: { model.setRevealAfterRecording($0) }))
            Toggle(isOn: field(\.compressAudioBackups)) {
                HStack(spacing: 6) {
                    Text("Comprimir respaldos de audio al finalizar")
                    Nu9veInfoButton(verbatim: "Captura en PCM fragmentado; al detener verifica audio y tiempos antes de sustituir sources/*.mov por ALAC sin pérdida. Conserva canales y calidad de 16 bits; con un layout no admitido (p. ej. seis entradas independientes) siguen en PCM. Requiere espacio temporal y tarda más al guardar; mic.wav y screen.mov conservan su formato.")
                }
            }
        } header: {
            SectionHeader("Biblioteca de sesiones", info: "Cada grabación crea una carpeta .devyat con screen.mov, mic.wav, events.ndjson/highlights.json si aplica, manifest.json y sources/ con los originales. Sin proyecto se llama devyat_fecha.devyat; con proyecto toma el nombre del archivo de media (26OCT24-195850_DEVYAT_03-48_MX-PROYECTO[].devyat). Cambiar la carpeta no mueve las sesiones existentes. La ruta se publica para nüün en ~/Library/Application Support/devyat/library.json.")
        }
    }

    /// The engine chosen by hand, or the installed one as it was found when Settings opened.
    private var nuunEngine: String {
        if let chosen = model.library.archiverScript { return AppModel.display(chosen) }
        switch model.installedNuun {
        case .found(let engine): return AppModel.display(engine)
        case .missing(let reason): return reason
        case nil: return "Buscando…"
        }
    }

    private var archive: some View {
        Section {
            if model.integrationCapabilities != nil {
                LabeledContent("Revisar") {
                    HStack(spacing: 6) {
                        Text(AppModel.display(model.reviewedFolder.path)).lineLimit(1).truncationMode(.middle)
                        IconButton("Otra carpeta", systemImage: "folder") { model.chooseReviewFolder() }
                        Button("Revisar") { model.reviewArchived() }.disabled(model.archiveReview == .loading)
                    }
                }
                switch model.archiveReview {
                case .idle:
                    EmptyView()
                case .loading:
                    ProgressView().controlSize(.small)
                case .unavailable(let reason):
                    Nu9veBanner(.warning, message: "No se pudo consultar el archivo: \(reason)")
                case .ready(let candidates):
                    if candidates.isEmpty {
                        Nu9veEmptyState("Ninguna sesión de esta carpeta tiene copia de archivo verificada.", systemImage: "archivebox", compact: true)
                    } else {
                        BoundedList(rows: candidates.count) {
                            ForEach(candidates) { candidate in
                                Text("\(candidate.url.lastPathComponent) · \(AppModel.bytes(candidate.bytes))")
                                    .font(.caption).lineLimit(1).truncationMode(.middle)
                            }
                        }
                    }
                }
            }
            if model.mediaManagerAvailable {
                Button("Abrir nüün para archivar o liberar…") { model.openMediaManager() }
            }
            LabeledContent("nüün") {
                HStack(spacing: 6) {
                    Text(nuunEngine)
                        .font(.caption).foregroundStyle(palette.muted).lineLimit(1).truncationMode(.middle)
                    Button("Cambiar…") { model.chooseArchiverScript() }.controlSize(.small)
                }
            }
        } header: {
            SectionHeader("Archivo con nüün", info: "Opcional. Consulta qué sesiones tienen copia de archivo verificada. Para liberar espacio, nüün revisa las dependencias y el reenlace de Clipper antes de retirar los originales; devyat nunca los borra.")
        }
    }

    // MARK: - Inicio

    @ViewBuilder private var startup: some View {
        Section {
            Toggle("Abrir devyat al iniciar sesión", isOn: Binding(get: { model.launchAtLogin }, set: { model.setLaunchAtLogin($0) }))
            if model.loginStatus == .requiresApproval {
                Button("Autorizar en Ajustes del Sistema…") { model.openLoginSettings() }
            }
        } header: {
            SectionHeader("Inicio", info: "Se abre en la barra de menú. Restaura el proyecto pendiente y la última sesión, y detecta sesiones incompletas; una grabación interrumpida no se reinicia sola.")
        }
        Section {
            if model.unfinishedSessions.isEmpty {
                Nu9veEmptyState("Ninguna sesión incompleta.", systemImage: "checkmark.circle", compact: true)
            } else {
                Button("Mostrar \(model.unfinishedSessions.count) sesiones incompletas…") { model.revealRecovery() }
            }
        } header: {
            SectionHeader("Recuperación", count: model.unfinishedSessions.count, info: "Las sesiones incompletas conservan sus fuentes. Usa devyat-session voice, backup o highlights para recuperar archivos fuera del bundle.")
        }
        UpdatesSection(updates: model.updates)
    }

    private var selectedInputChannels: Int {
        model.microphones.first { $0.id == model.preset.microphoneDeviceID }?.inputChannels ?? 0
    }

    // MARK: - Bindings

    private func field<T>(_ path: WritableKeyPath<RecordingPreset, T>) -> Binding<T> {
        Binding(get: { model.preset[keyPath: path] }, set: { model.preset[keyPath: path] = $0 })
    }

    private func regionField(_ path: WritableKeyPath<CaptureRegion, Double>) -> Binding<Double> {
        Binding(get: { model.preset.region[keyPath: path] }, set: { model.preset.region[keyPath: path] = $0 })
    }

    private func canvasName(_ id: UUID) -> Binding<String> {
        Binding(get: { model.preset.canvases.first { $0.id == id }?.name ?? "" },
                set: { value in updateCanvas(id) { $0.name = value } })
    }

    private func canvasPercent(_ id: UUID, _ path: WritableKeyPath<DevyatCore.Canvas, Double>) -> Binding<Double> {
        Binding(get: { ((model.preset.canvases.first { $0.id == id }?[keyPath: path] ?? 0) * 1000).rounded() / 10 },
                set: { value in updateCanvas(id) { $0[keyPath: path] = min(100, max(0, value)) / 100 } })
    }

    private func updateCanvas(_ id: UUID, _ change: (inout DevyatCore.Canvas) -> Void) {
        var preset = model.preset
        guard let index = preset.canvases.firstIndex(where: { $0.id == id }) else { return }
        change(&preset.canvases[index])
        model.preset = preset
    }

    private func appChoices(saved: [String]) -> [AppChoice] {
        let missing = saved.filter { id in !model.runningApps.contains { $0.bundleID == id } }.map { AppChoice(bundleID: $0, name: "\($0) · no abierta") }
        return model.runningApps + missing
    }

    private func membership(_ bundle: String, in path: WritableKeyPath<RecordingPreset, [String]>) -> Binding<Bool> {
        Binding(get: { model.preset[keyPath: path].contains(bundle) }, set: { enabled in
            var preset = model.preset
            preset[keyPath: path].removeAll { $0 == bundle }
            if enabled { preset[keyPath: path].append(bundle) }
            model.preset = preset
        })
    }

    private func toggleExcluded(_ bundle: String, _ excluded: Bool) {
        var preset = model.preset
        preset.input.excludedBundleIDs.removeAll { $0 == bundle }
        if excluded { preset.input.excludedBundleIDs.append(bundle) }
        model.preset = preset
    }
}
