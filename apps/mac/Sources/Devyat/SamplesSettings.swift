import AppKit
import AVFoundation
import NuMacShell
import Nu9veControls
import Nu9veFormat
import Nu9vePeriod
import DevyatCore
import SwiftUI
import UniformTypeIdentifiers

/// devyat's own samples (`devyat-samples/1`): the list
/// in `<library>/Samples/samples.json`, adding (whole up to 30 s, a cut of a longer file), editing and removing.
/// Nothing plays them from a pad yet.
@MainActor
final class SamplesModel: ObservableObject {
    @Published private(set) var samples: [SampleEntry] = []
    @Published private(set) var missing: Set<String> = []
    @Published var problem: String?
    @Published var notice: String?
    /// A file longer than 30 s waiting for its cut.
    @Published var pendingCut: PendingCut?
    @Published private(set) var adding = false
    @Published private(set) var playing: String? {
        // nu9ve-sound-v1 §6: what «Al reproducir o grabar» listens to.
        didSet { playback = playing == nil ? nil : playback ?? PlaybackRegistry.shared.begin() }
    }
    private var playback: PlaybackToken?

    struct PendingCut: Identifiable {
        let url: URL
        let probe: SampleLibrary.Probe
        /// In tenths, never so late that less than the shortest cut is left.
        var start: Double = 0 { didSet { start = min(max(0, Self.tenths(start)), latestStart) } }
        /// What was asked for, which may go past the end of the file.
        private(set) var duration: Double = SampleLibrary.maxDuration
        var id: String { url.path }

        /// What is saved: what was asked for, up to the end of the file. Moving the start back gives it back.
        var kept: Double {
            get { min(duration, available) }
            set { duration = min(max(SampleLibrary.minDuration, Self.tenths(newValue)), SampleLibrary.maxDuration) }
        }

        private var latestStart: Double {
            max(0, ((probe.duration - SampleLibrary.minDuration - 1e-6) * 10).rounded(.down) / 10)
        }
        private var available: Double { min(SampleLibrary.maxDuration, probe.duration - start) }
        private static func tenths(_ seconds: Double) -> Double { (seconds * 10).rounded() / 10 }

        init(url: URL, probe: SampleLibrary.Probe) {
            self.url = url
            self.probe = probe
        }

        /// As the suite's controls take them (nu9ve-controls-v1 §3): a tenth a step, a second with ⇧.
        var startSpec: ParamSpec {
            ParamSpec(id: "sample.start", label: "Desde", min: 0, max: latestStart, step: 0.1, defaultValue: 0,
                      largeSteps: 10, format: .timecode)
        }
        /// Ends where the file does, so the figure is always what is saved.
        var durationSpec: ParamSpec {
            ParamSpec(id: "sample.duration", label: "Duración", min: SampleLibrary.minDuration, max: available, step: 0.1,
                      defaultValue: available, largeSteps: 10, format: .timecode)
        }
    }

    /// The session library, read each time: changing it in Biblioteca moves where new samples go.
    private let libraryPath: () -> String
    private var player: AVAudioPlayer?
    private var queue: [URL] = []

    init(libraryPath: @escaping () -> String) {
        self.libraryPath = libraryPath
    }

    var library: SampleLibrary { SampleLibrary(library: URL(fileURLWithPath: libraryPath(), isDirectory: true)) }

    func reload() {
        let library = library
        do {
            samples = try library.load().samples
            missing = Set(samples.filter { !library.isPresent($0) }.map(\.id))
        } catch {
            problem = "No se pudo leer \(SampleLibrary.indexName): \(error.localizedDescription)"
        }
    }

    func choose() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true; panel.canChooseDirectories = false; panel.allowsMultipleSelection = true
        panel.allowedContentTypes = [.wav, .aiff, .audio, UTType(filenameExtension: "caf"), UTType(filenameExtension: "m4a")].compactMap { $0 }
        panel.prompt = "Agregar"
        NSApp.activate()
        guard panel.runModal() == .OK else { return }
        add(panel.urls)
    }

    /// Short files go straight in; each long one asks for its cut, one at a time.
    func add(_ urls: [URL]) {
        queue.append(contentsOf: urls)
        next()
    }

    private func next() {
        guard pendingCut == nil, !adding, !queue.isEmpty else { return }
        let url = queue.removeFirst()
        do {
            let probe = try SampleLibrary.probe(url)
            if probe.needsCut { pendingCut = PendingCut(url: url, probe: probe) } else { copy(url, cut: nil) }
        } catch {
            problem = error.localizedDescription
            next()
        }
    }

    func confirmCut() {
        guard let pending = pendingCut else { return }
        pendingCut = nil
        copy(pending.url, cut: (pending.start, pending.kept))
    }

    func cancelCut() {
        pendingCut = nil
        next()
    }

    private func copy(_ url: URL, cut: (start: Double, duration: Double)?) {
        adding = true; problem = nil
        let library = library
        Task {
            let result = await Task.detached { Result { try library.add(url, cut: cut) } }.value
            adding = false
            switch result {
            case .success(.added(let entry)): notice = "«\(entry.name)» está en tus samples."
            case .success(.duplicate(let entry)): notice = "Ese audio ya está como «\(entry.name)»: no se copió otra vez."
            case .failure(let error): problem = error.localizedDescription
            }
            reload()
            next()
        }
    }

    func update(_ id: String, _ change: @escaping (inout SampleEntry) -> Void) {
        do { _ = try library.update(id, change); reload() } catch { problem = error.localizedDescription }
    }

    func remove(_ entry: SampleEntry) {
        if playing == entry.id { stop() }
        do {
            try library.remove(entry.id)
            notice = "«\(entry.name)» se quitó; el archivo está en la Papelera."
            reload()
        } catch { problem = error.localizedDescription }
    }

    func reveal(_ entry: SampleEntry) {
        NSWorkspace.shared.activateFileViewerSelecting([library.url(of: entry)])
    }

    func revealFolder() {
        let folder = library.folder
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        NSWorkspace.shared.open(folder)
    }

    /// A preview in Settings, at the sample's gain. The pads come in S1.
    func toggle(_ entry: SampleEntry) {
        if playing == entry.id { stop(); return }
        stop()
        do {
            let player = try AVAudioPlayer(contentsOf: library.url(of: entry))
            player.volume = Float(pow(10, min(entry.gain, 0) / 20))
            player.numberOfLoops = entry.mode == .loop ? -1 : 0
            player.play()
            self.player = player
            playing = entry.id
            if entry.mode != .loop {
                let id = entry.id
                Task { [weak self] in
                    try? await Task.sleep(for: .seconds(entry.duration + 0.1))
                    if self?.playing == id { self?.stop() }
                }
            }
        } catch { problem = "No se pudo reproducir «\(entry.name)»." }
    }

    func stop() {
        player?.stop(); player = nil; playing = nil
    }
}

/// Configuración → Samples.
struct SamplesSettings: View {
    @ObservedObject var samples: SamplesModel
    @Environment(\.devyatPalette) private var palette
    @State private var dropping = false

    var body: some View {
        Form {
            if let problem = samples.problem {
                Section { Nu9veBanner(.danger, message: problem, onClose: { samples.problem = nil }) }
            }
            Section {
                if let notice = samples.notice { Nu9veBanner(.info, message: notice, onClose: { samples.notice = nil }) }
                if samples.samples.isEmpty, !samples.adding {
                    Nu9veEmptyState("Todavía no hay samples. Arrastra aquí WAV, AIFF, CAF o M4A.", systemImage: "music.note",
                                    action: Nu9veInlineAction("Agregar…") { samples.choose() }, compact: true)
                }
                ForEach(samples.samples) { entry in row(entry) }
            } header: {
                SectionHeader("Mis samples", count: samples.samples.count, loading: samples.adding, info: "devyat copia cada sample a la carpeta Samples de su biblioteca (\(samples.library.folder.path)) y nunca depende del original. Hasta 30 s se copia entero; de un archivo más largo eliges un corte. Asignarlos a un pad llega con el sampler.") {
                    IconButton("Agregar samples", systemImage: "plus") { samples.choose() }.disabled(samples.adding)
                    IconButton("Mostrar carpeta en Finder", systemImage: "folder") { samples.revealFolder() }
                }
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
        .overlay {
            if dropping { RoundedRectangle(cornerRadius: 8).stroke(palette.accent, lineWidth: 3).padding(6).allowsHitTesting(false) }
        }
        .dropDestination(for: URL.self) { urls, _ in
            samples.add(urls.filter(\.isFileURL))
            return true
        } isTargeted: { dropping = $0 }
        .onAppear { samples.reload() }
        .onDisappear { samples.stop() }
        .sheet(item: $samples.pendingCut) { _ in CutSheet(samples: samples) }
    }

    @ViewBuilder private func row(_ entry: SampleEntry) -> some View {
        let isMissing = samples.missing.contains(entry.id)
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Button { samples.toggle(entry) } label: {
                    Image(systemName: samples.playing == entry.id ? "stop.fill" : "play.fill").frame(width: 16)
                }
                .buttonStyle(.borderless).disabled(isMissing)
                .accessibilityLabel(samples.playing == entry.id ? "Detener" : "Escuchar")
                TextField("Nombre", text: Binding(get: { entry.name }, set: { name in
                    let trimmed = name.trimmingCharacters(in: .whitespaces)
                    if !trimmed.isEmpty { samples.update(entry.id) { $0.name = trimmed } }
                }))
                .textFieldStyle(.plain)
                Spacer()
                Text(Self.describe(entry)).font(.caption.monospacedDigit()).foregroundStyle(palette.muted)
            }
            HStack {
                Picker("Modo", selection: Binding(get: { entry.mode }, set: { mode in samples.update(entry.id) { $0.mode = mode } })) {
                    Text("Una vez").tag(SampleEntry.Mode.oneShot)
                    Text("En bucle").tag(SampleEntry.Mode.loop)
                    Text("Mientras se mantiene").tag(SampleEntry.Mode.hold)
                }
                .labelsHidden().fixedSize()
                Stepper(String(format: "%+.0f dB", entry.gain), value: Binding(get: { entry.gain }, set: { gain in samples.update(entry.id) { $0.gain = gain } }),
                        in: -24...12, step: 1)
                    .fixedSize()
                Spacer()
                Button("Mostrar") { samples.reveal(entry) }.disabled(isMissing)
                Button("Quitar", role: .destructive) { samples.remove(entry) }
            }
            if isMissing {
                Nu9veBanner(.danger, message: "El archivo ya no está en la carpeta Samples.")
            } else if let origin = entry.origin, let start = origin.start, let duration = origin.duration, let path = origin.path {
                Text("Corte de \(URL(fileURLWithPath: path).lastPathComponent), de \(Self.time(start)) a \(Self.time(start + duration))")
                    .font(.caption).foregroundStyle(palette.muted).lineLimit(1).truncationMode(.middle)
            }
        }
        .padding(.vertical, 2)
    }

    static func describe(_ entry: SampleEntry) -> String {
        let channels = entry.channels == 1 ? "mono" : entry.channels == 2 ? "estéreo" : "\(entry.channels) canales"
        return "\(time(entry.duration)) · \(channels) · \(String(format: "%g", entry.sampleRate / 1000)) kHz"
    }

    static func time(_ seconds: Double) -> String {
        let minutes = Int(seconds) / 60
        let rest = seconds - Double(minutes * 60)
        return minutes > 0 ? String(format: "%d:%04.1f", minutes, rest) : String(format: "%.1f s", rest)
    }
}

/// The cut of a file longer than 30 s: where it starts and how long it lasts.
///
/// Return and Esc belong to a figure while someone writes in it: the first one takes or drops what was typed and leaves
/// it, and only the next one saves the cut or closes the sheet.
struct CutSheet: View {
    @ObservedObject var samples: SamplesModel
    @Environment(\.devyatPalette) private var palette
    @FocusState private var writing: Bool

    var body: some View {
        if let pending = samples.pendingCut {
            VStack(alignment: .leading, spacing: 14) {
                Text("Elegir un corte").font(.headline)
                Text("«\(pending.url.lastPathComponent)» dura \(SamplesSettings.time(pending.probe.duration)). devyat guarda sólo un corte de hasta 30 s.")
                    .fixedSize(horizontal: false, vertical: true)
                row(pending.startSpec, \.start)
                row(pending.durationSpec, \.kept)
                Text("La duración llega, como mucho, hasta el final del archivo.").font(.caption).foregroundStyle(palette.muted)
                HStack {
                    Spacer()
                    Button("Cancelar", role: .cancel) { samples.cancelCut() }.keyboardShortcut(writing ? nil : .cancelAction)
                    Button("Guardar corte") { samples.confirmCut() }.keyboardShortcut(writing ? nil : .defaultAction)
                }
            }
            .padding(20).frame(width: 420)
            // The window gives the keyboard to the first figure: Return would not save until it is left.
            .onAppear { DispatchQueue.main.async { writing = false } }
        }
    }

    private func row(_ spec: ParamSpec, _ key: WritableKeyPath<SamplesModel.PendingCut, Double>) -> some View {
        let value = Binding(get: { samples.pendingCut?[keyPath: key] ?? spec.defaultValue },
                            set: { samples.pendingCut?[keyPath: key] = $0 })
        return HStack(spacing: 10) {
            Text(spec.label).frame(width: 64, alignment: .leading).accessibilityHidden(true)
            Nu9veSlider(value: value, spec: spec)
            Nu9veNumberField(value: value, spec: spec).frame(width: 84)
                .focused($writing)
                .onSubmit { writing = false }
        }
    }
}
