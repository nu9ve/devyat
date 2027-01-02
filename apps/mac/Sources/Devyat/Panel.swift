import AppKit
import DevyatCore
import Nu9veControls
import Nu9vePeriod
import Nu9veTheme
import SwiftUI

/// The menu bar panel: one thing at a time (`PanelFace`). First the permissions, then what to record, then the
/// recording, then the session just saved.
struct RecorderMenu: View {
    @ObservedObject var model: AppModel
    /// Settings, on a page when one is asked for.
    var openSettings: (String?) -> Void
    var close: () -> Void = {}
    /// Draws the region to record; the panel steps aside meanwhile.
    var pickRegion: () -> Void = {}

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            switch model.panelFace {
            case .setup: SetupFace(model: model, close: close)
            case .ready: ReadyFace(model: model, openSettings: openSettings, pickRegion: pickRegion)
            case .recording: RecordingFace(model: model)
            case .saved: SavedFace(model: model)
            }
        }
        .padding(20).frame(width: 360)
    }
}

// MARK: - Parts

/// What went wrong, with its way out.
private struct PanelProblem: View {
    @ObservedObject var model: AppModel

    var body: some View {
        if let message = model.errorMessage {
            VStack(alignment: .leading, spacing: 8) {
                Nu9veBanner(.danger, message: message, onClose: { model.errorMessage = nil })
                if !model.remedies.isEmpty {
                    HStack(spacing: 8) {
                        ForEach(model.remedies.indices, id: \.self) { index in
                            Button(model.remedies[index].title) { model.remedies[index].perform() }
                        }
                    }
                }
            }
        }
    }
}

private struct PanelTitle: View {
    let text: String
    @Environment(\.devyatPalette) private var palette
    init(_ text: String) { self.text = text }
    var body: some View { Text(text).font(palette.display(22)).fixedSize(horizontal: false, vertical: true) }
}

/// The one big button of a face.
private struct PanelAction: View {
    let title: String
    var key: String?
    let action: () -> Void

    init(_ title: String, key: String? = nil, action: @escaping () -> Void) { self.title = title; self.key = key; self.action = action }

    var body: some View {
        Button(action: action) {
            Text(title).font(.title3).frame(maxWidth: .infinity)
                .overlay(alignment: .trailing) { if let key { Text(key).font(.callout).opacity(0.75).accessibilityHidden(true) } }
        }
        .buttonStyle(DevyatButtonStyle(prominent: true)).controlSize(.large)
    }
}

/// A quiet button of the last line.
private struct PanelLink: View {
    let title: String
    let action: () -> Void
    @Environment(\.devyatPalette) private var palette
    init(_ title: String, action: @escaping () -> Void) { self.title = title; self.action = action }
    var body: some View {
        Button(action: action) { Text(title).foregroundStyle(palette.muted).contentShape(Rectangle()) }.buttonStyle(.plain)
    }
}

/// On or off in the skin's shapes. The system's switch turns gray while the panel does not have the keyboard, and
/// then on and off look the same.
private struct PanelSwitch: ToggleStyle {
    @Environment(\.devyatPalette) private var palette

    func makeBody(configuration: Configuration) -> some View {
        let on = configuration.isOn
        Button { configuration.isOn.toggle() } label: {
            Group {
                if palette.skin == .glass {
                    Capsule().fill(on ? palette.accent : palette.ink.opacity(0.18))
                        .frame(width: 34, height: 20)
                        .overlay(alignment: on ? .trailing : .leading) {
                            Circle().fill(.white).shadow(color: .black.opacity(0.25), radius: 1, y: 0.5).padding(2)
                        }
                        .animation(.easeOut(duration: 0.12), value: on)
                } else {
                    Rectangle().fill(palette.surface).frame(width: 16, height: 16)
                        .overlay {
                            if palette.skin == .win9x { Win9xBevel(isRaised: false) } else { Rectangle().strokeBorder(palette.skin == .classicMac ? palette.ink : palette.accentText, lineWidth: 1) }
                        }
                        .overlay { if on { Image(systemName: "checkmark").font(.system(size: 10, weight: .black)).foregroundStyle(palette.accentText) } }
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityRepresentation { Toggle(isOn: configuration.$isOn) { configuration.label } }
    }
}

// MARK: - Permissions

private struct SetupFace: View {
    @ObservedObject var model: AppModel
    let close: () -> Void
    @Environment(\.devyatPalette) private var palette

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            PanelTitle("Antes de grabar")
            Spacer()
            Button(action: close) { Image(systemName: "xmark").foregroundStyle(palette.muted).padding(4).contentShape(Rectangle()) }
                .buttonStyle(.plain).accessibilityLabel("Cerrar")
        }
        Text("macOS pide tu permiso una sola vez. Lo que grabas se queda en esta Mac.")
            .foregroundStyle(palette.muted).fixedSize(horizontal: false, vertical: true)
        VStack(alignment: .leading, spacing: 14) {
            step("Pantalla", model.askedScreenPermission ? "Actívalo en Ajustes y vuelve a abrir devyat." : "Para grabar lo que ves y lo que suena.",
                 done: model.screenPermission, action: model.askedScreenPermission ? "Abrir Ajustes" : "Permitir") { model.requestPermission() }
            step("Micrófono", "Opcional: para grabar tu voz y dictar notas.",
                 done: model.microphonePermission == true, action: model.microphonePermission == nil ? "Permitir" : "Abrir Ajustes") {
                model.requestMicrophonePermission()
            }
        }
        // What is granted in System Settings shows here by itself.
        .task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                model.refreshPermissions()
            }
        }
        if model.askedScreenPermission { PanelAction("Volver a abrir devyat") { model.relaunch() } }
        HStack {
            Spacer()
            PanelLink("Salir") { NSApp.terminate(nil) }
        }
    }

    private func step(_ title: String, _ detail: String, done: Bool, action: String, perform: @escaping () -> Void) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).fontWeight(.semibold)
                Text(detail).font(.callout).foregroundStyle(palette.muted).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            if done {
                Label("Permitido", systemImage: "checkmark").font(.callout).foregroundStyle(palette.muted)
            } else {
                Button(action, action: perform).buttonStyle(DevyatButtonStyle(prominent: title == "Pantalla" && !model.askedScreenPermission))
            }
        }
    }
}

// MARK: - Choose and record

private struct ReadyFace: View {
    @ObservedObject var model: AppModel
    let openSettings: (String?) -> Void
    let pickRegion: () -> Void
    @Environment(\.devyatPalette) private var palette

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            PanelTitle("devyat")
            Spacer()
            presets
        }
        VStack(alignment: .leading, spacing: 10) {
            Nu9veSegments("Qué se graba", selection: Binding(get: { model.preset.captureMode }, set: { model.chooseMode($0) }),
                          options: [.init(.display, "Pantalla"), .init(.window, "Ventana"), .init(.region, "Región")])
            source
        }
        VStack(alignment: .leading, spacing: 12) {
            row("Tu voz", isOn: field(\.microphoneEnabled)) { if model.preset.microphoneEnabled { microphones } }
            row("Lo que suena", isOn: field(\.systemAudioEnabled)) {
                if model.preset.systemAudioEnabled, let apps = systemAudio { Text(apps).lineLimit(1) }
            }
            if let input = model.preset.inputSummary {
                Text(input).font(.callout).foregroundStyle(palette.muted).lineLimit(1)
            }
            ProjectLine(model: model)
        }
        PanelProblem(model: model)
        if !model.notes.isCapturing { UpdateNotice(updates: model.updates) }
        if let notice = model.notice { Nu9veBanner(.info, message: notice, onClose: { model.notice = nil }) }
        if model.persistenceAvailable {
            PanelAction(model.preset.countdownSeconds > 0 ? "Grabar en \(model.preset.countdownSeconds) s" : "Grabar", key: "⌘⇧9") { model.toggleRecording() }
        } else {
            Button("Restablecer presets conservando copia") { model.restorePresets() }
        }
        NotePart(notes: model.notes)
        footer
            .onAppear {
                model.refreshPermissions(); model.refreshSpace(); model.loadProjectSuggestions()
                Task { await model.refreshSources() }
            }
    }

    private var presets: some View {
        Menu {
            Picker("Preset", selection: Binding(get: { model.library.selectedPresetID }, set: { model.selectPreset($0); Task { await model.refreshSources() } })) {
                ForEach(model.library.presets) { Text($0.name).tag($0.id) }
            }.pickerStyle(.inline).labelsHidden()
            Divider()
            Button("Editar presets…") { openSettings("recording") }
        } label: { Text(model.preset.name) }
            .menuStyle(.borderlessButton).fixedSize().tint(palette.muted).help("Preset: lo que se graba y cómo")
    }

    @ViewBuilder private var source: some View {
        switch model.preset.captureMode {
        case .display, .window:
            Menu {
                Picker("Fuente", selection: Binding(get: { model.selectedSourceID }, set: { model.chooseSource($0) })) {
                    if model.preset.captureMode == .display { Text("Pantalla principal").tag("__default") }
                    if model.selectedSourceID == "__saved" { Text(model.savedSourceLabel).tag("__saved") }
                    ForEach(model.sources) { Text($0.label).tag($0.id) }
                }.pickerStyle(.inline).labelsHidden()
            } label: {
                HStack {
                    Text(sourceTitle).lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 8)
                    Image(systemName: "chevron.up.chevron.down").font(.caption).foregroundStyle(palette.muted)
                }
            }
            .menuStyle(.button).menuIndicator(.hidden).buttonStyle(DevyatButtonStyle())
            .accessibilityLabel(model.preset.captureMode == .window ? "Ventana: \(sourceTitle)" : "Pantalla: \(sourceTitle)")
            if !model.preset.activeAdditionalDisplays.isEmpty {
                let count = model.preset.activeAdditionalDisplays.count
                Text(count == 1 ? "Y otra pantalla." : "Y otras \(count) pantallas.").font(.callout).foregroundStyle(palette.muted)
            }
        case .region:
            HStack {
                Text("\(Int(model.preset.region.width)) × \(Int(model.preset.region.height)) puntos").foregroundStyle(palette.muted)
                Spacer()
                Button("Dibujarla…", action: pickRegion)
            }
        }
    }

    private var sourceTitle: String {
        switch model.selectedSourceID {
        case "__default": model.preset.captureMode == .window ? "Elige una ventana…" : "Pantalla principal"
        case "__saved": model.preset.captureMode == .window ? model.savedSourceLabel : "Pantalla guardada"
        case let id: model.sources.first { $0.id == id }?.label ?? ""
        }
    }

    private func row(_ title: String, isOn: Binding<Bool>, @ViewBuilder detail: () -> some View) -> some View {
        HStack(spacing: 10) {
            Text(title)
            Spacer(minLength: 0)
            detail().font(.callout).foregroundStyle(palette.muted)
            Toggle(title, isOn: isOn).labelsHidden().toggleStyle(PanelSwitch())
        }
    }

    private var microphones: some View {
        Menu {
            Picker("Micrófono", selection: Binding(get: { model.preset.microphoneDeviceID ?? "" },
                                                  set: { model.preset.microphoneDeviceID = $0.isEmpty ? nil : $0 })) {
                Text("El del sistema").tag("")
                ForEach(model.microphones) { Text($0.name).tag($0.id) }
            }.pickerStyle(.inline).labelsHidden()
            Divider()
            Button("Nivel y canales…") { openSettings("audio") }
        } label: { Text(microphoneName).lineLimit(1) }
            .menuStyle(.borderlessButton).fixedSize(horizontal: true, vertical: false).tint(palette.muted)
    }

    private var microphoneName: String {
        guard let id = model.preset.microphoneDeviceID else { return "Micrófono del sistema" }
        guard let name = model.microphones.first(where: { $0.id == id })?.name else { return "No conectado" }
        return name.count > 24 ? name.prefix(23) + "…" : name
    }

    /// Which apps, only when it is not everything.
    private var systemAudio: String? {
        let preset = model.preset
        let names = preset.systemAudioBundleIDs.map { id in model.runningApps.first { $0.bundleID == id }?.name ?? id }
        return switch preset.systemAudioScope {
        case .all: nil
        case .onlyApps: names.isEmpty ? "Ninguna app elegida" : "Sólo " + names.joined(separator: ", ")
        case .excludeApps: names.isEmpty ? nil : "Menos " + names.joined(separator: ", ")
        }
    }

    private var footer: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !model.unfinishedSessions.isEmpty {
                let count = model.unfinishedSessions.count
                PanelLink(count == 1 ? "Revisar 1 sesión incompleta…" : "Revisar \(count) sesiones incompletas…") { model.revealRecovery() }
            }
            HStack(spacing: 14) {
                if model.lastSession != nil { PanelLink("Última sesión") { model.tellLastSession() } }
                if let space = model.space, let room = space.room {
                    Text(space.isLow ? "Queda poco: \(room)" : "Caben \(room)").foregroundStyle(space.isLow ? palette.warning : palette.muted)
                        .help("\(AppModel.bytes(space.availableBytes)) libres en \(AppModel.display(model.library.outputDirectory))")
                }
                Spacer(minLength: 0)
                PanelLink("Configuración") { openSettings(nil) }
                PanelLink("Salir") { NSApp.terminate(nil) }
            }
        }
        .font(.callout)
    }

    private func field(_ path: WritableKeyPath<RecordingPreset, Bool>) -> Binding<Bool> {
        Binding(get: { model.preset[keyPath: path] }, set: { model.preset[keyPath: path] = $0; model.errorMessage = nil })
    }
}

/// Optional project of the session: its country is asked for once it has a name.
private struct ProjectLine: View {
    @ObservedObject var model: AppModel
    @Environment(\.devyatPalette) private var palette

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 10) {
                Text("Proyecto")
                Spacer(minLength: 0)
                TextField("Opcional", text: $model.projectName).textFieldStyle(.plain).multilineTextAlignment(.trailing)
                if !model.projectName.isEmpty {
                    TextField("País", text: $model.projectCountry).textFieldStyle(.plain).frame(width: 34)
                }
                if !model.projectSuggestions.isEmpty {
                    Menu {
                        ForEach(model.projectSuggestions, id: \.self) { name in Button(name) { model.useSuggestion(name) } }
                    } label: { Text("") }.menuStyle(.borderlessButton).fixedSize().accessibilityLabel("Proyectos conocidos")
                }
            }
            if !model.projectName.isEmpty, model.sessionProject.map({ (try? $0.validate()) == nil }) ?? true {
                Text("Escribe proyecto y país (MX) con letras o números.").font(.callout).foregroundStyle(palette.muted)
            }
        }
        .help(model.projectPreview.map { "La carpeta se llamará \($0)" } ?? "La carpeta de la grabación llevará su nombre")
    }
}

/// The voice notes in the panel: take one, and the last one. The rest are in the right-click menu.
private struct NotePart: View {
    @ObservedObject var notes: NotesModel
    @Environment(\.devyatPalette) private var palette

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button { notes.perform(argument: NoteMode.toggle.rawValue, value: nil, trigger: "menu") } label: {
                Text(notes.isCapturing ? "Terminar nota" : "Nota de voz").frame(maxWidth: .infinity)
                    .overlay(alignment: .trailing) { Text("⌘⇧8").font(.callout).foregroundStyle(palette.muted).accessibilityHidden(true) }
            }
            .disabled(notes.phase == .saving || notes.store == nil)
            if notes.isCapturing {
                caption(notes.live.isEmpty ? (NotesModel.transcriptionAvailable ? "Escuchando…" : "Grabando sin transcripción (macOS 26)")
                    : "«\(NotesModel.excerpt(notes.live, 160))»").lineLimit(3)
            } else if let status = notes.status {
                caption(status).lineLimit(3)
            } else if let note = notes.recent.first {
                Button { notes.reveal(note) } label: { caption(NoteRow.title(note)).lineLimit(1).contentShape(Rectangle()) }
                    .buttonStyle(.plain).help("Mostrar en Finder")
                    .contextMenu {
                        Button("Mostrar en Finder") { notes.reveal(note) }
                        Button("Borrar…") { NoteRow.confirmDelete(note) { notes.delete(note) } }
                    }
            }
        }
    }

    private func caption(_ text: String) -> Text { Text(text).font(.callout).foregroundStyle(palette.muted) }
}

// MARK: - Recording

private struct RecordingFace: View {
    @ObservedObject var model: AppModel
    @Environment(\.devyatPalette) private var palette

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(model.state.rawValue).foregroundStyle(palette.muted)
            Text(model.state == .countdown ? "\(model.countdownRemaining)" : model.clockText).font(palette.display(44)).monospacedDigit()
        }
        .accessibilityElement(children: .combine)
        if model.state == .recording {
            VStack(alignment: .leading, spacing: 12) {
                if model.preset.microphoneEnabled {
                    level("Tu voz", model.microphoneLevel, waiting: model.microphoneReceived ? nil : "Sin señal todavía")
                }
                if model.preset.systemAudioEnabled {
                    level("Lo que suena", model.systemLevel, waiting: model.systemAudioReceived ? nil : "En silencio")
                }
            }
            ForEach(model.liveIssues, id: \.self) { Nu9veBanner(.warning, message: $0) }
        }
        switch model.state {
        case .countdown: PanelAction("Cancelar", key: "⌘⇧9") { model.cancelCountdown() }
        case .recording:
            PanelAction("Detener y guardar", key: "⌘⇧9") { model.toggleRecording() }
            NotePart(notes: model.notes)
            Button { model.addMarker(source: .panel) } label: {
                Text(model.markerCount > 0 ? "Marcador (\(model.markerCount))" : "Marcador").frame(maxWidth: .infinity)
            }
            ProjectLine(model: model)
        default: EmptyView()
        }
    }

    private func level(_ title: String, _ peak: Float, waiting: String?) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(title)
                Spacer()
                if let waiting { Text(waiting).font(.callout).foregroundStyle(palette.muted) }
            }
            Nu9veLevelMeter(verbatim: title, level: waiting == nil ? 20 * log10(max(Double(peak), 0.000_001)) : nil, peak: .held)
        }
    }
}

// MARK: - Saved

private struct SavedFace: View {
    @ObservedObject var model: AppModel
    @Environment(\.devyatPalette) private var palette

    var body: some View {
        if let session = model.lastSummary {
            VStack(alignment: .leading, spacing: 4) {
                Text(session.failure == nil ? "Grabación guardada" : "La grabación se cortó").foregroundStyle(palette.muted)
                Text(session.clock).font(palette.display(44)).monospacedDigit()
                if let project = session.project { Text(project).font(.headline) }
            }
            .accessibilityElement(children: .combine)
            VStack(alignment: .leading, spacing: 8) {
                ForEach(session.files) { file in
                    HStack(alignment: .firstTextBaseline) {
                        Text(file.title)
                        Spacer(minLength: 12)
                        Text(file.name).font(.callout).foregroundStyle(palette.muted)
                    }
                }
            }
            ForEach(session.warnings, id: \.self) { Nu9veBanner(.warning, message: $0) }
            PanelProblem(model: model)
            PanelAction("Mostrar en Finder") { model.revealSession() }
            Button { model.recordAnother() } label: { Text("Grabar otra").frame(maxWidth: .infinity) }
            if session.project == nil, model.canRetitle {
                Button { model.nameLastSession() } label: { Text("Ponerle proyecto…").frame(maxWidth: .infinity) }
            }
        }
    }
}
