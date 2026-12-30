import AppKit
import AVFoundation
import CoreMedia
import Foundation
import Nu9veJSON
import OSLog
import Nu9veSpeech
import DevyatCapture
import DevyatCore

/// Voice notes (N0 and N1): `notes.capture` from the pad, the shortcut, the menu or the panel. A note records the
/// microphone, is written as an element `note` (nu9ve-items-v1) with its audio in `<library>/Notes/<id>/`, and is
/// transcribed live when the system has `SpeechAnalyzer` (macOS 26).
@MainActor
final class NotesModel: ObservableObject {
    enum Phase: Equatable {
        case idle
        case capturing(NoteMode)
        /// The audio of the last note is being written; a new note waits for it.
        case saving
    }

    /// The session being recorded, when a note can take its microphone.
    struct SessionLink {
        let id: String
        /// Now, in µs of the session's clock.
        let nowUS: Int64
        /// A host time (ns) in µs of the session's clock.
        let sessionTime: @Sendable (Int64) -> Int64?
        /// Hands the session's microphone to the tap (nil takes it away); false if the session has no microphone.
        let tap: (@escaping @Sendable (CMSampleBuffer, CMTime) -> Void) -> Bool
        let untap: () -> Void
    }

    @Published private(set) var phase: Phase = .idle
    @Published private(set) var started: Date?
    @Published private(set) var recent: [VoiceNote] = []
    /// What the engine heard so far in the note being taken.
    @Published private(set) var live = ""
    /// The discreet notice of the menu bar: a note started, saved or saved without a transcript. Clears itself.
    @Published private(set) var flash: String?
    /// The last note's outcome, longer, for the panel and Settings.
    @Published private(set) var status: String?
    @Published private(set) var language: SpeechLanguageSetting.Resolved
    /// ⌘⇧8 could not be registered (another app has it).
    @Published var keyProblem: String?
    /// Notes being transcribed after their audio was saved.
    @Published private(set) var transcribing: Set<String> = []
    /// What is wrong with the microphone of the note being taken (or of the last one, while its bubble says so).
    @Published private(set) var micProblem: NoteMicProblem?
    /// The input the note being taken records with; nil in a session (its microphone) or before it opens.
    @Published private(set) var inputName: String?
    /// Why the last note was not saved, until the next one starts.
    @Published private(set) var discarded: NoteDiscard?
    /// What assistants changed (nu9ve-mcp-v1 §3), newest first, with whether each can still be undone.
    @Published private(set) var changes: [(change: AgentChanges.Change, canUndo: Bool, undone: Bool)] = []

    /// The library path, the preset's voice and microphone, and the session being recorded.
    var libraryPath: () -> String = { DevyatPaths.current.defaultLibrary.path }
    var voice: () -> (VoiceProcessing, String?) = { (VoiceProcessing(), nil) }
    var session: () -> SessionLink? = { nil }
    /// Keeps an input chosen from the bubble as the preset's microphone. Unset, the choice lasts while the preset
    /// keeps the input it had then (or until devyat quits).
    var chooseMicrophone: ((String) -> Void)?
    var onChange: (() -> Void)?

    /// «Quitar el silencio del principio y del final», on by default.
    static let trimKey = "notes.trimSilence"
    static var trimsSilence: Bool { ThemeStore.defaults.object(forKey: trimKey) as? Bool ?? true }

    static var transcriptionAvailable: Bool { NoteTranscriber.isAvailable }

    private let paths: DevyatPaths
    private let languageSetting: SpeechLanguageSetting
    private var current: Current?
    private var startTask: Task<Void, Never>?
    private var flashTask: Task<Void, Never>?
    private var hotKey = HotKeyNoteGesture()
    private var watchTask: Task<Void, Never>?
    /// An input chosen in the bubble, when the preset does not keep it, and the preset's input it replaces: a new
    /// choice in Settings wins over it.
    private var deviceOverride: (id: String, replaces: String?)?
    private var lastTrigger = "menu"

    private struct Current {
        let id: String
        let store: VoiceNotes
        let recorder: NoteRecorder
        let transcriber: NoteTranscriber?
        let link: SessionLink?
        let mode: NoteMode
        let trigger: String
        /// It hears through the session's microphone, which goes away with the session.
        var tapped = false
        /// The session ended and the note did not.
        var outlived = false
    }

    init(paths: DevyatPaths = .current) {
        self.paths = paths
        languageSetting = SpeechLanguageSetting(paths: paths)
        language = languageSetting.resolve()
    }

    var store: VoiceNotes? { VoiceNotes(paths: paths, library: URL(fileURLWithPath: libraryPath(), isDirectory: true)) }

    var isCapturing: Bool { if case .capturing = phase { true } else { false } }

    /// The voice's level now (dBFS), for the bubble's waveform; -120 without a note.
    var level: Float { current?.recorder.level ?? -120 }
    /// What started the note being taken (`hotkey`, `midi`, `menu`, `suite`…), for the bubble's hint.
    var currentTrigger: String? { current?.trigger }
    /// Whether the note being taken lives in the session being recorded.
    var inSession: Bool { current?.link != nil && current?.outlived == false }

    var actionState: ActionContext.NotesState {
        guard store != nil else { return .unavailable }
        switch phase {
        case .idle: return .idle
        case .capturing(let mode): return .capturing(mode)
        case .saving: return .saving
        }
    }

    /// Sample notes for a screen of the catalog (Screens.swift).
    func show(_ sample: [VoiceNote]) {
        precondition(DevyatScreens.isRunning)
        recent = sample
    }

    // MARK: - The command

    /// `notes.capture` from a control or the menu (`NoteCommand.decide`).
    func perform(argument: String?, value: Double?, trigger: String) {
        switch NoteCommand.decide(argument: argument, value: value, capturing: isCapturing) {
        case .start(let mode): start(mode, trigger: trigger)
        case .stop: stop()
        case .none: break
        }
    }

    /// The global shortcut: tap toggles, hold records until the key goes up. `time` is when the key moved.
    func hotKeyDown(at time: TimeInterval) {
        apply(hotKey.press(capturing: isCapturing, at: time), trigger: "hotkey")
    }

    func hotKeyUp(at time: TimeInterval) {
        apply(hotKey.release(capturing: isCapturing, at: time), trigger: "hotkey")
    }

    private func apply(_ decision: NoteCommand.Decision, trigger: String) {
        switch decision {
        case .start(let mode): start(mode, trigger: trigger)
        case .stop: stop()
        case .none: break
        }
    }

    // MARK: - Taking a note

    func start(_ mode: NoteMode, trigger: String) {
        guard phase == .idle else { return }
        begin(mode, trigger: trigger)
    }

    /// Starts a note; `phase` is idle, or capturing when an input chosen in the bubble replaces the note being taken.
    private func begin(_ mode: NoteMode, trigger: String) {
        guard let store else { show("No hay carpeta para las notas.", status: "NU9VE_ITEMS_DIR no es una ruta absoluta."); return }
        let link = session()
        let id: String
        do {
            id = try store.begin(trigger: trigger, during: link.map { VoiceNotes.During(session: $0.id, tUS: $0.nowUS) })
        } catch {
            show("No se pudo empezar la nota.", status: "No se pudo escribir la nota: \(error.localizedDescription)")
            return
        }
        var (voice, device) = self.voice()
        if let chosen = deviceOverride {
            if chosen.replaces == device { device = chosen.id } else { deviceOverride = nil }
        }
        let recorder = NoteRecorder(folder: store.folder(id), voice: voice)
        var transcriber: NoteTranscriber?
        if NoteTranscriber.isAvailable {
            let engine = NoteTranscriber()
            language = languageSetting.resolve()
            let firstHost = FirstHost()
            let sessionTime = link?.sessionTime
            engine.start(.buffers(recorder.speech), setting: language.value,
                         epochUS: { firstHost.value.flatMap { sessionTime?($0) } }) { [weak self] text in
                Task { @MainActor in self?.heard(text, note: id) }
            }
            transcriber = engine
            recorder.onFirstHost = { firstHost.value = $0 }
        }
        current = Current(id: id, store: store, recorder: recorder, transcriber: transcriber, link: link, mode: mode, trigger: trigger)
        phase = .capturing(mode); started = Date(); live = ""; status = nil
        micProblem = nil; inputName = nil; discarded = nil; lastTrigger = trigger
        show(link == nil ? "Nota…" : "Nota en la sesión…", status: nil, keep: true)
        onChange?()
        startTask = Task { [weak self] in
            guard let self else { return }
            if let link, link.tap({ sample, host in recorder.consume(sample, hostPTS: host) }) {
                if self.current?.id == id { self.current?.tapped = true }
                self.watch(id)
                return
            }
            do {
                let input = try await recorder.startOwn(deviceID: device)
                guard self.current?.id == id else { return }
                self.inputName = input.name
                if input.fellBack { self.micProblem = NoteMicProblem(.missingChosen, input: input.name) }
                self.watch(id)
            } catch {
                if !NoteRecorder.hasInput { self.micProblem = NoteMicProblem(.noDevice) }
                self.status = "No se pudo abrir el micrófono: \(error.localizedDescription)"
                if self.current?.id == id { self.stop() }
            }
        }
    }

    /// The microphone check (`NoteSignal.check`) while the note runs: silence or a very low voice, said in the bubble
    /// and cleared as soon as the voice arrives.
    private func watch(_ id: String) {
        watchTask?.cancel()
        let opened = Date()
        watchTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(250))
                guard let self, let note = self.current, note.id == id, self.isCapturing else { return }
                let found = NoteSignal.check(peakDB: note.recorder.peakLevel, elapsed: Date().timeIntervalSince(opened))
                let problem: NoteMicProblem? = switch found {
                case let kind?: NoteMicProblem(kind, input: self.inputName)
                // «The preset's input is not here» stays while nothing else is wrong.
                case nil: self.micProblem?.kind == .missingChosen ? self.micProblem : nil
                }
                if problem != self.micProblem { self.micProblem = problem }
            }
        }
    }

    // MARK: - Fixing the microphone from the bubble

    /// The inputs the bubble offers, the current one left out.
    func otherInputs() -> [AudioDeviceChoice] {
        CaptureEngine.microphones().filter { $0.name != inputName }
    }

    /// Whether the bubble can offer another input: not in a session, whose microphone is the recording's.
    var canChooseInput: Bool { current?.link == nil }

    /// An input chosen in the bubble: kept as the preset's when the app allows, and used at once. The note being
    /// taken (silent, or with the wrong input) is replaced by a new one with it; after a note that was not saved, a
    /// new one starts.
    func useInput(_ id: String) {
        if let chooseMicrophone { chooseMicrophone(id); deviceOverride = nil } else { deviceOverride = (id, voice().1) }
        if isCapturing, let note = current {
            watchTask?.cancel()
            let starting = startTask
            current = nil; startTask = nil
            Task {
                await starting?.value
                note.link?.untap()
                _ = await note.recorder.finish()
                note.transcriber?.cancel()
                try? note.store.delete(id: note.id)
                // Idle for an instant (the bubble sees it on its next turn, already capturing again): a note that
                // cannot begin leaves everything idle.
                phase = .idle
                begin(.toggle, trigger: note.trigger)
                if phase == .idle { finish() }
            }
        } else if phase == .idle {
            start(.toggle, trigger: lastTrigger)
        }
    }

    /// Settings on the page of the microphone (Audio) or of the notes; the note being taken ends.
    func openSettings(_ page: String = "audio") {
        if isCapturing { stop() }
        micProblem = nil
        ThemeStore.defaults.set(page, forKey: "settingsSection")
        NSApp.activate()
        // The app delegate's `showSettings`, as the app menu's Settings item.
        NSApp.sendAction(Selector(("showSettings")), to: nil, from: nil)
    }

    /// The bubble is gone: what it said about the microphone is no longer needed.
    func dismissProblem() {
        guard phase == .idle else { return }
        micProblem = nil
    }

    private func heard(_ text: String, note: String) {
        guard current?.id == note else { return }
        live = text
    }

    func stop() {
        guard isCapturing, let note = current else { return }
        watchTask?.cancel(); watchTask = nil
        phase = .saving
        onChange?()
        Task {
            await startTask?.value
            startTask = nil
            note.link?.untap()
            let taken = await note.recorder.finish()
            current = nil
            await save(note, taken: taken)
        }
    }

    /// Writes the audio and the element, then lets the transcript finish on its own. A note with nothing in it (a
    /// touch by mistake, no signal, no voice and no text) is not kept (`NoteSignal.discard`); the silence of its ends
    /// is cut when Settings says so (`SilenceTrim`), and its transcript moved to match.
    private func save(_ note: Current, taken: NoteRecorder.Taken) async {
        let store = note.store, id = note.id
        let heard = note.transcriber?.partial ?? live
        guard taken.frames > 0 else {
            note.transcriber?.cancel()
            try? store.delete(id: id)
            if micProblem == nil, taken.failure == nil { micProblem = NoteMicProblem(.silent, input: inputName) }
            discarded = .noSignal
            finish()
            show(micProblem?.kind == .noDevice ? "Sin micrófono" : "Nota vacía",
                 status: "La nota no recibió audio del micrófono\(taken.failure.map { ": \($0)" } ?? "") y no se guardó.")
            return
        }
        let folder = store.folder(id)
        let analysis = await Task.detached(priority: .userInitiated) { try? NoteAudio.analyze(folder) }.value
        if let analysis, let reason = NoteSignal.discard(duration: analysis.duration, peakDB: max(taken.peakDB, analysis.peakDB),
                                                         activity: analysis.activity, heard: heard,
                                                         transcribes: note.transcriber != nil) {
            note.transcriber?.cancel()
            try? store.delete(id: id)
            if reason == .noSignal { micProblem = NoteMicProblem(.silent, input: inputName) }
            discarded = reason
            finish()
            show(reason.flash, status: reason.status)
            return
        }
        let keep = Self.trimsSilence ? analysis?.trimmed : nil
        let rendered = await Task.detached(priority: .userInitiated) { () -> Result<NoteAudio.Rendered, any Error> in
            Result {
                let measured = try analysis ?? NoteAudio.analyze(folder)
                // A cut that fails leaves the capture in place: the note is saved whole.
                let done = try NoteAudio.render(folder, analysis: measured, trimming: keep)
                try store.attachAudio(id: id, duration: done.duration)
                return done
            }
        }.value
        finish()
        switch rendered {
        case .failure(let error):
            note.transcriber?.cancel()
            show("Nota sin guardar", status: "No se pudo guardar el audio de la nota: \(error.localizedDescription). Se reintenta al abrir devyat.")
        case .success(let audio):
            let duration = audio.duration
            reload()
            guard let transcriber = note.transcriber else {
                show("Nota guardada · \(Self.clock(duration))",
                     status: "Nota guardada sin transcripción: la voz a texto en vivo necesita macOS 26.")
                return
            }
            show("Nota guardada · \(Self.clock(duration))", status: nil)
            transcribing.insert(id)
            // The engine heard the whole note: its times move with the cut.
            let outcome = await transcriber.finish(duration: taken.duration).map { result in
                result.map { audio.trimmed ? VoiceNotes.shifted($0, by: audio.offset, duration: duration) : $0 }
            }
            transcribing.remove(id)
            record(outcome, id: id, store: store, duration: duration)
        }
    }

    private func record(_ outcome: Result<JSONValue, any Error>?, id: String, store: VoiceNotes, duration: Double) {
        switch outcome {
        case .success(let transcript)?:
            do {
                let item = try store.attachTranscript(id: id, transcript: transcript)
                let text = item["text"]?.stringValue ?? ""
                status = text.isEmpty ? "Nota de \(Self.clock(duration)) guardada: no se oyó texto." : "«\(Self.excerpt(text, 120))»"
                route(id, store: store)
            } catch {
                status = "Nota guardada sin transcripción: \(error.localizedDescription)"
            }
        case .failure(let error)?:
            status = "Nota guardada sin transcripción: \(Self.describe(error))"
        case nil:
            status = "Nota guardada sin transcripción: el motor de voz no terminó a tiempo."
        }
        reload()
    }

    // MARK: - Sorting itself

    /// nüün's project names, asked for in the background at most every 10 minutes: the router never waits for them.
    private var nuunProjects: [String] = []
    private var nuunProjectsAt: Date?

    /// The router on a note whose text just arrived (`NoteRouter`): its tags as another version of its element. A
    /// note without tags of the router stays as it was. A failure only goes to the log: the note is already saved.
    private func route(_ id: String, store: VoiceNotes) {
        refreshNuunProjects()
        let vocabulary = NoteVocabulary.current(projects: nuunProjects, defaults: AgentAccess.defaults(paths: paths))
        do { try store.route(id: id, vocabulary: vocabulary) }
        catch { Logger(subsystem: "app.nu9ve.devyat", category: "notes").error("route: \(error.localizedDescription, privacy: .public)") }
    }

    /// «Clasificar las notas que ya hay» in Settings: the router on every note, as `devyat-session notes classify`.
    func classifyAll() {
        guard let store else { return }
        refreshNuunProjects()
        let vocabulary = NoteVocabulary.current(projects: nuunProjects, defaults: AgentAccess.defaults(paths: paths))
        Task {
            let (changed, failed) = await Task.detached(priority: .userInitiated) { () -> (Int, Int) in
                var changed = 0, failed = 0
                for (note, _) in store.all() {
                    do { if try store.route(id: note.id, vocabulary: vocabulary)?.changed == true { changed += 1 } } catch { failed += 1 }
                }
                return (changed, failed)
            }.value
            status = (changed == 0 ? "Ninguna nota cambió de etiquetas." : "\(changed) \(changed == 1 ? "nota cambió" : "notas cambiaron") de etiquetas.")
                + (failed > 0 ? " \(failed) no se pudieron escribir." : "")
            reload()
        }
    }

    private func refreshNuunProjects() {
        if let nuunProjectsAt, Date().timeIntervalSince(nuunProjectsAt) < 600 { return }
        nuunProjectsAt = Date()
        Task {
            let names = await Task.detached(priority: .utility) { () -> [String]? in
                let script = NuunBackend.locate()
                guard !script.isEmpty else { return nil }
                return try? await ArchivedSessions.projects(script: script, timeout: 10)
            }.value
            if let names { nuunProjects = names }
        }
    }

    private func finish() {
        phase = .idle; started = nil; live = ""
        onChange?()
    }

    // MARK: - After a quit or a crash

    /// Finishes notes cut before their audio was written, then transcribes the recent ones without a transcript.
    func recover() {
        guard let store else { return }
        refreshNuunProjects()
        let available = NoteTranscriber.isAvailable
        let setting = languageSetting.resolve().value
        let trim = Self.trimsSilence
        Task {
            let ids = store.unfinished().filter { $0 != current?.id }
            for id in ids {
                let folder = store.folder(id)
                let outcome = await Task.detached(priority: .utility) { () -> Bool in
                    do {
                        if NoteAudio.hasCapture(folder) {
                            let analysis = try NoteAudio.analyze(folder)
                            if NoteSignal.discard(duration: analysis.duration, peakDB: analysis.peakDB, activity: analysis.activity,
                                                  heard: "", transcribes: false) != nil {
                                try store.delete(id: id)
                                return false
                            }
                            let keep = trim ? analysis.trimmed : nil
                            let done = try NoteAudio.render(folder, analysis: analysis, trimming: keep)
                            try store.attachAudio(id: id, duration: done.duration)
                            return true
                        }
                        if FileManager.default.fileExists(atPath: folder.appendingPathComponent(VoiceNotes.audioName).path) {
                            let file = try? AVAudioFile(forReading: folder.appendingPathComponent(VoiceNotes.audioName))
                            let duration = file.map { Double($0.length) / max(1, $0.processingFormat.sampleRate) } ?? 0
                            try store.attachAudio(id: id, duration: duration)
                            return true
                        }
                        try store.delete(id: id)
                    } catch {}
                    return false
                }.value
                if outcome { status = "Se recuperó una nota que quedó a medias." }
            }
            reload()
            guard available else { return }
            for note in store.recent(limit: 5) where !note.transcribed && note.audio != nil && current?.id != note.id {
                guard let audio = note.audio, FileManager.default.fileExists(atPath: audio.path) else { continue }
                let transcriber = NoteTranscriber()
                transcriber.start(.file(audio), setting: setting)
                transcribing.insert(note.id)
                let outcome = await transcriber.finish(duration: note.duration, timeout: .seconds(120))
                transcribing.remove(note.id)
                record(outcome, id: note.id, store: store, duration: note.duration)
            }
        }
    }

    /// Before quitting: the note being taken is saved (its transcript, if it does not arrive in time, is made at the
    /// next launch).
    func finishBeforeQuit() async {
        if isCapturing { stop() }
        while phase != .idle { try? await Task.sleep(for: .milliseconds(50)) }
    }

    /// The session is ending: the note goes on, and one that hears through the session's microphone opens its own
    /// before that one closes. Without another, it ends here and is saved.
    func sessionEnding() async {
        await startTask?.value
        guard isCapturing, let note = current, note.link != nil else { return }
        if note.tapped {
            do {
                let input = try await note.recorder.takeOver(deviceID: voice().1)
                guard current?.id == note.id else { return }
                inputName = input.name
            } catch {
                guard current?.id == note.id else { return }
                stop()
                status = "La nota terminó con la grabación: no se pudo abrir el micrófono (\(error.localizedDescription))."
                return
            }
        }
        note.link?.untap()
        current?.tapped = false
        current?.outlived = true
        onChange?()
        objectWillChange.send()
    }

    /// The session's microphone is gone: a note that could not get its own (`sessionEnding`) is saved here.
    func sessionEnded() {
        if isCapturing, current?.tapped == true { stop() }
    }

    // MARK: - The list

    func reload() {
        recent = store?.recent(limit: 12) ?? []
    }

    /// The engine's context as the app runs it: what assistants change goes through the same code as `nu9ve mcp`.
    var engineContext: DevyatEngineContext { .standard(paths: paths) }

    func reloadChanges() {
        let all = engineContext.changes.all()
        let undone = AgentChanges.undone(all)
        let live = Set(store?.recent(limit: .max).map(\.id) ?? [])
        changes = all.reversed().map { change in
            (change, change.tool == "note_create" && !undone.contains(change.id) && live.contains(change.noteID), undone.contains(change.id))
        }
    }

    /// «Deshacer» on a change in Settings: the same undo an assistant asks for, written as the person's.
    func undo(_ change: AgentChanges.Change) {
        Task.detached { [context = engineContext] in
            let engine = DevyatEngine.server(version: "app", context: context)
            let request = #"{"id":1,"method":"agent_undo","params":{"change_id":"\#(change.id)","agent":"Tú, desde devyat"}}"#
            let reply = await engine.respond(Data(request.utf8))
            let ok = String(decoding: reply, as: UTF8.self).contains(#""ok":true"#)
            await MainActor.run {
                self.status = ok ? "Cambio deshecho: la nota escrita por el asistente se borró." : "No se pudo deshacer el cambio."
                self.reload(); self.reloadChanges()
            }
        }
    }

    func reveal(_ note: VoiceNote) {
        let target = note.audio.flatMap { FileManager.default.fileExists(atPath: $0.path) ? $0 : nil } ?? note.folder
        NSWorkspace.shared.activateFileViewerSelecting([target])
    }

    func revealFolder() {
        guard let folder = store?.notesFolder else { return }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        NSWorkspace.shared.activateFileViewerSelecting([folder])
    }

    func delete(_ note: VoiceNote) {
        do {
            try store?.delete(id: note.id)
            status = "Nota borrada; su carpeta está en la Papelera."
        } catch {
            status = "No se pudo borrar la nota: \(error.localizedDescription)"
        }
        reload()
    }

    // MARK: - Language

    func refreshLanguage() { language = languageSetting.resolve() }

    /// devyat's own `speech.language`; nil inherits (the machine, then the suite's `es`).
    func setLanguage(_ value: String?) {
        do { try languageSetting.set(value) } catch { status = "No se pudo guardar el idioma de la voz: \(error.localizedDescription)" }
        refreshLanguage()
    }

    // MARK: - Notices

    private func show(_ flash: String, status: String?, keep: Bool = false) {
        self.flash = flash
        if let status { self.status = status }
        flashTask?.cancel()
        guard !keep else { return }
        flashTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(4))
            guard !Task.isCancelled else { return }
            self?.flash = nil
        }
    }

    nonisolated static func clock(_ seconds: Double) -> String {
        let value = Int(max(0, seconds).rounded())
        return String(format: "%d:%02d", value / 60, value % 60)
    }

    nonisolated static func excerpt(_ text: String, _ limit: Int) -> String {
        let flat = text.replacingOccurrences(of: "\n", with: " ")
        return flat.count > limit ? String(flat.prefix(limit - 1)) + "…" : flat
    }

    nonisolated static func describe(_ error: any Error) -> String {
        switch error as? SpeechEngineError {
        case .unavailable?: "la voz a texto en vivo necesita macOS 26."
        case .unsupportedLanguage(let tag)?: "el sistema no tiene el idioma «\(tag)»."
        case .failed(let message)?: message
        case nil: error.localizedDescription
        }
    }
}

/// The host time of a note's first sample, set on the recorder's queue and read once the note ends.
final class FirstHost: @unchecked Sendable {
    private let lock = NSLock()
    private var stored: Int64?
    var value: Int64? {
        get { lock.withLock { stored } }
        set { lock.withLock { if stored == nil { stored = newValue } } }
    }
}
