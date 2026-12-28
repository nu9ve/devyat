import AppKit
import AVFoundation
import NuMacShell
import Nu9vePeriod
import StalkerCore
import SwiftUI
import UniformTypeIdentifiers

/// Stalker's own samples (`stalker-samples/1`): the list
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
        var start: Double = 0
        var duration: Double = SampleLibrary.maxDuration
        var id: String { url.path }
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
        copy(pending.url, cut: (pending.start, pending.duration))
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
    @Environment(\.stalkerPalette) private var palette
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
                SectionHeader("Mis samples", count: samples.samples.count, loading: samples.adding, info: "Stalker copia cada sample a la carpeta Samples de su biblioteca (\(samples.library.folder.path)) y nunca depende del original. Hasta 30 s se copia entero; de un archivo más largo eliges un corte. Asignarlos a un pad llega con el sampler.") {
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
private struct CutSheet: View {
    @ObservedObject var samples: SamplesModel
    @Environment(\.stalkerPalette) private var palette

    var body: some View {
        if let pending = samples.pendingCut {
            let total = pending.probe.duration
            VStack(alignment: .leading, spacing: 14) {
                Text("Elegir un corte").font(.headline)
                Text("«\(pending.url.lastPathComponent)» dura \(SamplesSettings.time(total)). Stalker guarda sólo un corte de hasta 30 s.")
                    .fixedSize(horizontal: false, vertical: true)
                LabeledContent("Desde") {
                    HStack {
                        Slider(value: binding(\.start), in: 0...max(0, total - SampleLibrary.minDuration))
                        Text(SamplesSettings.time(pending.start)).monospacedDigit().frame(width: 64, alignment: .trailing)
                    }
                }
                LabeledContent("Duración") {
                    HStack {
                        Slider(value: binding(\.duration), in: SampleLibrary.minDuration...SampleLibrary.maxDuration)
                        Text(SamplesSettings.time(min(pending.duration, total - pending.start))).monospacedDigit().frame(width: 64, alignment: .trailing)
                    }
                }
                Text("Si el corte pasa del final, termina en el final.").font(.caption).foregroundStyle(palette.muted)
                HStack {
                    Spacer()
                    Button("Cancelar", role: .cancel) { samples.cancelCut() }.keyboardShortcut(.cancelAction)
                    Button("Guardar corte") { samples.confirmCut() }.keyboardShortcut(.defaultAction)
                }
            }
            .padding(20).frame(width: 420)
        }
    }

    private func binding(_ key: WritableKeyPath<SamplesModel.PendingCut, Double>) -> Binding<Double> {
        Binding(get: { samples.pendingCut?[keyPath: key] ?? 0 },
                set: { value in samples.pendingCut?[keyPath: key] = (value * 10).rounded() / 10 })
    }
}
