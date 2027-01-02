import AppKit
import Combine
import CoreMedia
import Nu9veAccount
import Nu9veAgentOffer
import Nu9veMIDI
import Nu9vePeriod
import NuMacShell
import SwiftUI
import ServiceManagement
import DevyatCore
import Nu9veScene
import DevyatCapture

enum RecordingState: String {
    case idle = "Listo", countdown = "Por empezar…", preparing = "Preparando…", recording = "Grabando", stopping = "Guardando…"
}

@MainActor
final class AppModel: ObservableObject {
    @Published var library: PresetLibrary
    @Published private(set) var state: RecordingState = .idle {
        didSet {
            lights.recordingChanged(state == .recording)
            // nu9ve-sound-v1 §6: devyat's own recording quiets its sounds at once; the signal file follows.
            DevyatSounds.shared.recording = state != .idle
        }
    }
    @Published var errorMessage: String? { didSet { obstacle = nil } }
    /// What the error is about when the person can fix it here: the panel and Settings put its button next to it.
    @Published private(set) var obstacle: RecordingObstacle?
    @Published var notice: String?
    @Published private(set) var screenPermission = true
    /// nil when macOS has not asked yet.
    @Published private(set) var microphonePermission: Bool?
    /// The screen permission was asked for from here: macOS applies it when devyat opens again.
    @Published private(set) var askedScreenPermission = false
    /// The last session, as the panel tells it.
    @Published private(set) var lastSummary: SessionSummary?
    /// It was just saved and the panel has not shown it yet.
    @Published private(set) var unseenSession = false
    /// Whether there is a newer devyat (AppUpdates.swift).
    let updates = AppUpdates.checker()
    /// At launch, on coming back and when the panel opens: at most once a day, and never while something is recorded.
    func lookForUpdates() {
        guard !isBusy, !notes.isCapturing else { return }
        Task { await updates.checkIfDue() }
    }
    /// Puts the menu bar panel in sight (StatusItemController), without taking the keyboard.
    var presentPanel: (() -> Void)?
    var panelFace: PanelFace { PanelFace(busy: isBusy, screenPermission: screenPermission, unseenSession: unseenSession) }
    /// Nothing recorded nor noted yet: devyat introduces itself with the panel.
    var isNew: Bool { library.lastSessionPath == nil && notes.recent.isEmpty }
    @Published private(set) var elapsed: Double = 0
    @Published private(set) var countdownRemaining = 0
    @Published private(set) var liveIssues: [String] = []
    @Published private(set) var microphoneReceived = false
    @Published private(set) var systemAudioReceived = false
    @Published private(set) var microphoneLevel: Float = 0
    @Published private(set) var systemLevel: Float = 0
    @Published private(set) var lastSession: URL?
    @Published private(set) var sources: [SourceChoice] = []
    @Published private(set) var displays: [SourceChoice] = []
    @Published private(set) var microphones: [AudioDeviceChoice] = []
    @Published private(set) var runningApps: [AppChoice] = []
    @Published private(set) var refreshing = false
    @Published private(set) var unfinishedSessions: [URL] = []
    @Published private(set) var persistenceAvailable = true
    /// The suite agent (nu9ve-agent-v1 §5), from the binary in the bundle: Configuración → Controles shows it.
    @Published private(set) var agent = SuiteAgentStatus.unavailable
    @Published private(set) var agentBusy = false
    /// «Se actualizó el agente a 0.8.0», once and without interrupting (§3.1), or what went wrong installing it.
    @Published var agentNotice: String?
    private let agentBinary = SuiteAgent.binary()
    /// Offers the agent when there is none (§3.2); nil in a build without the binary.
    let agentOffer = SuiteAgent.binary().map { DevyatAgentOffer.make(binary: $0) }
    /// Where the offer's sheet may show: over Settings, never by opening it, and never from the countdown until the
    /// session is saved.
    var mayOfferAgent: Bool { settingsVisible && !isBusy }
    @Published private(set) var preview: SourcePreview?
    @Published private(set) var previewError: String?
    @Published private(set) var monitorLevels = AudioMonitor.Levels(microphone: nil, system: nil)
    @Published private(set) var monitorNotes: [String] = []
    @Published private(set) var testingAudio = false {
        // It records and then plays what it heard (nu9ve-sound-v1 §6).
        didSet { audioTestToken = testingAudio ? PlaybackRegistry.shared.begin() : nil }
    }
    private var audioTestToken: PlaybackToken?
    @Published private(set) var audioTestResult: String?
    @Published private(set) var suggestedGainDB: Double?
    @Published var listeningLive = false {
        didSet { monitor?.setListening(listeningLive) }
    }
    @Published private(set) var inputPermission = InputEventRecorder.hasKeyboardPermission
    /// Project of the next session only. Empty: no project, the session works as before.
    @Published var projectName = "" { didSet { saveProjectDraft() } }
    @Published var projectCountry = "" { didSet { saveProjectDraft() } }
    @Published private(set) var loginStatus = SMAppService.mainApp.status
    @Published private(set) var space: LibrarySpace?
    @Published private(set) var archiveReview: ArchiveReview = .idle
    @Published private(set) var reviewFolder: URL?
    /// The session just recorded; completed changes require the coordinator guards.
    @Published private(set) var lastFinished: FinishedSession?
    /// Project names known to n-creator-utils (SD imports), newest first.
    @Published private(set) var archiveProjects: [String] = []
    @Published private(set) var integrationCapabilities: ArchivedSessions.IntegrationCapabilities?
    var canRetitle: Bool { integrationCapabilities?.canRetitle == true }
    var mediaManagerAvailable: Bool {
        FileManager.default.fileExists(atPath: FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Applications/nuun.app").path)
    }
    private var projectsLoadedAt: Date?
    /// Global CoreGraphics rect of the menu bar item; the stop click is trimmed from the input log.
    var statusItemFrame: (() -> CGRect?)?

    private let store: PresetStore
    private let engine = CaptureEngine()
    /// devyat's windows that go into the video while the screen records (a voice note shown in it); [] none.
    func showInVideo(windows: [Int]) async { await engine.showInVideo(windows: windows) }
    /// The voice's level while recording (dBFS), for the overlay; nil without a microphone.
    var voiceLevel: Float? { state == .recording ? engine.voiceLevel : nil }
    /// nu9ve-recording-v1 producer: `preparing` from the countdown, `idle` once the session is written.
    let signal = RecordingSignalPublisher.forDevyat()
    /// Announced as `preparing` and handed to the engine, so the signal and the manifest share it.
    private var pendingSessionID = UUID()
    private let notifier = SessionNotifier()
    private var healthTask: Task<Void, Never>?
    /// `presets.json`, once the page rests.
    private lazy var saves = SettledSave(after: .milliseconds(350)) { [weak self] in self?.persist() }
    private var stopTask: Task<Void, Never>?
    /// Whether the last stop ended in a failure: its sound is `error`, not `success`.
    private var stopFailed = false
    private var countdownTask: Task<Void, Never>?
    private var monitorTask: Task<Void, Never>?
    private var activity: NSObjectProtocol?
    private var pendingCaptureFailure: String?
    private var monitor: AudioMonitor?
    @Published private(set) var settingsVisible = false
    /// The MIDI controller (design §2). Off until «Controles» is switched on.
    let controller = ControllerModel()
    private var controllerWatch: [AnyCancellable] = []
    /// The live scene (E1a): its window, sources and state. Nothing runs while its window is closed.
    let scene = SceneController()
    private var sceneWatch: AnyCancellable?
    /// The suite's lights, through the agent (L1-devyat); nothing without an agent 0.4.0.
    let lights = LightsModel()
    /// Configuración › Cuenta, only with an agent that serves `cloud_v1` (nu9ve-agent-v1 §5.2).
    /// The agent of this home, as with the lights; a QA run without its own `NU9VE_ENGINES_DIR` shows no account.
    let account = SuiteAccountStore(client: SuiteAccountStore.defaultClient(isQA: DevyatPaths.current.isQA,
                                                                            home: DevyatPaths.current.home))
    /// devyat's own samples, in the Samples folder of the session library (S0).
    lazy var samples = SamplesModel { [unowned self] in self.library.outputDirectory }
    /// Voice notes (N0 and N1): `notes.capture`, their element and their audio in the library's Notes folder.
    let notes = NotesModel()
    private var notesWatch: AnyCancellable?
    private var lightsWatch: AnyCancellable?
    /// `scene.ndjson` of the session being recorded; opened at the first marker.
    private var sceneLog: SceneEventLog?
    /// The session's raw MIDI (`midi.ndjson`), only if a controller was played.
    private var midiLog: MIDISessionLog?
    @Published private(set) var markerCount = 0
    /// Low space, first press on the controller: a second press before this records.
    private var lowSpaceArmedUntil: Date?

    /// Durable library for originals, outside Downloads.
    /// With `DEVYAT_QA_ROOT` everything below lives under that folder instead of the home folder.
    static let paths = DevyatPaths.current
    static let defaultOutputPath = paths.defaultLibrary.path
    /// Default of 0.3; a library still there (never picked by hand) moves to the new default.
    static let downloadsPath = paths.legacyDownloads.path
    private let pointerURL: URL

    init() {
        store = PresetStore(url: Self.paths.presets)
        pointerURL = Self.paths.libraryPointer
        do { library = try store.load(defaultOutput: Self.defaultOutputPath, legacyDefaultOutputs: [Self.paths.formerLibrary.path, Self.downloadsPath]) }
        catch {
            library = PresetLibrary(outputDirectory: Self.defaultOutputPath)
            persistenceAvailable = false
            errorMessage = "No se pudieron leer los presets. El archivo original se conserva. \(error.localizedDescription)"
        }
        projectName = library.draftProjectName ?? ""
        projectCountry = library.draftProjectCountry ?? library.lastCountry ?? ""
        if let moved = library.movedFromOutput {
            notice = "Las sesiones nuevas se guardan en \(Self.display(library.outputDirectory)). Las anteriores siguen en \(Self.display(moved))."
            persist()
        }
        publishLibrary(alsoPrevious: library.movedFromOutput.map { [$0] } ?? [])
        if let root = Self.paths.qaRoot {
            notice = "Modo QA: datos de devyat en \(root.path). Las luces usan esa raíz salvo que se indique otro registro."
        }
        engine.signal = signal
        engine.onFailure = { [weak self] message in
            guard let self else { return }
            if self.state == .preparing { self.pendingCaptureFailure = message }
            else if self.state == .recording { Task { await self.stop(failure: message) } }
        }
        engine.onIssue = { [weak self] message in
            guard let self, !self.liveIssues.contains(message) else { return }
            self.liveIssues.append(message)
        }
        if let path = library.lastSessionPath {
            let url = URL(fileURLWithPath: path)
            if let manifest = try? AtomicJSON.read(SessionManifest.self, from: url.appendingPathComponent("manifest.json")),
               (try? manifest.validate()) != nil {
                lastSession = url
                lastSummary = SessionSummary(manifest, at: url)
                if manifest.status == .completed { lastFinished = FinishedSession(manifest: manifest, url: url) }
            }
        }
        // A catalog capture (Screens.swift) shows only its own sample data: no agent, no nüün, no devices.
        guard !DevyatScreens.isRunning else { return }
        refreshPermissions()
        refreshRecovery()
        connectNotes()
        connectController()
        startAgent()
    }

    // MARK: - Voice notes

    private func connectNotes() {
        notes.libraryPath = { [unowned self] in self.library.outputDirectory }
        notes.voice = { [unowned self] in (self.preset.voice, self.preset.microphoneDeviceID) }
        notes.chooseMicrophone = { [unowned self] in self.preset.microphoneDeviceID = $0 }
        notes.session = { [unowned self] in self.noteSessionLink() }
        notes.onChange = { [weak self] in DispatchQueue.main.async { self?.controller.refresh() } }
        notesWatch = notes.objectWillChange.sink { [weak self] _ in self?.objectWillChange.send() }
        notes.reload()
        notes.recover()
    }

    /// While recording, a note takes the session's microphone and lives on its clock.
    private func noteSessionLink() -> NotesModel.SessionLink? {
        guard state == .recording, let epoch = signal.last?.epoch else { return nil }
        let now = CMClockGetTime(CMClockGetHostTimeClock()).convertScale(1_000_000_000, method: .roundTowardZero).value
        guard let nowUS = RecordingSignal.sessionTime(epoch: epoch, nowNS: now) else { return nil }
        let engine = engine
        return NotesModel.SessionLink(
            id: pendingSessionID.uuidString.lowercased(), nowUS: nowUS,
            sessionTime: { RecordingSignal.sessionTime(epoch: epoch, nowNS: $0) },
            tap: { tap in engine.tapMicrophone(tap) },
            untap: { engine.tapMicrophone(nil) })
    }

    var launchAtLogin: Bool { loginStatus == .enabled || loginStatus == .requiresApproval }

    func setLaunchAtLogin(_ enabled: Bool) {
        // The login item is system state shared with the production install.
        guard !Self.paths.isQA else { errorMessage = "En modo QA no se cambia el inicio de sesión."; return }
        guard Bundle.main.bundleURL.pathExtension == "app" else {
            errorMessage = "Instala y abre devyat.app para configurar el inicio de sesión."; return
        }
        do {
            if enabled { try SMAppService.mainApp.register() }
            else { try SMAppService.mainApp.unregister() }
        } catch { errorMessage = "No se pudo cambiar el inicio de sesión: \(error.localizedDescription)" }
        loginStatus = SMAppService.mainApp.status
    }

    func openLoginSettings() { SMAppService.openSystemSettingsLoginItems() }

    private func saveProjectDraft() {
        library.draftProjectName = projectName
        library.draftProjectCountry = projectCountry
        scheduleSave()
    }

    func openMediaManager() {
        let url = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Applications/nuun.app")
        guard FileManager.default.fileExists(atPath: url.path) else {
            errorMessage = "Abre nüün para revisar el plan de liberación con dependencias y reenlace de Clipper."; return
        }
        NSWorkspace.shared.open(url)
    }

    var isBusy: Bool { state != .idle }
    var preset: RecordingPreset {
        get { library.selectedPreset ?? RecordingPreset() }
        set {
            guard !isBusy, let index = library.presets.firstIndex(where: { $0.id == library.selectedPresetID }) else { return }
            let old = library.presets[index]
            library.presets[index] = newValue; scheduleSave()
            if Self.audioSignature(old) != Self.audioSignature(newValue) { restartMonitor() }
            else if old.voice != newValue.voice { monitor?.update(voice: newValue.voice) }
            if Self.pictureSignature(old) != Self.pictureSignature(newValue) { schedulePreview() }
        }
    }
    var clockText: String {
        let value = Int(max(0, elapsed))
        return String(format: "%02d:%02d:%02d", value / 3600, (value / 60) % 60, value % 60)
    }

    // MARK: - Controller

    // MARK: - The suite agent (nu9ve-agent-v1)

    /// At launch: the bundled agent updates an older installed one by itself (§3.1) and, with none, the offer waits
    /// for Settings (§3.2, `mayOfferAgent`); then §5's state. Never installs one without «Activar».
    private func startAgent() {
        Task {
            if let agentOffer {
                await agentOffer.start()
                if let version = agentOffer.updatedVersion {
                    agentNotice = agentOffer.text.updated(to: version)
                    agentOffer.updatedVersion = nil
                }
            }
            await refreshAgent()
        }
    }

    /// Whether an `agentNotice` says something failed («No se pudo…», «No se arrancó…»): a danger banner, not information.
    static func agentNoticeIsFailure(_ notice: String) -> Bool { notice.hasPrefix("No se") }

    func refreshAgent() async {
        let status = await SuiteAgent.state(binary: agentBinary)
        if status != agent { agent = status }
    }

    /// «Activar» ended well: the controller finds the new agent by itself (its socket appears) and connects.
    func agentActivated() async {
        await refreshAgent()
        account.checkAvailability()
    }

    /// «Actualizar» (§3), chosen by the person.
    func updateAgent() {
        guard let binary = agentBinary, !agentBusy else { return }
        agentBusy = true
        Task {
            do {
                let result = try await SuiteAgent.install(binary: binary)
                switch result["action"] as? String {
                case "update": agentNotice = "Se actualizó el agente a \(result["version"] as? String ?? "")."
                default: agentNotice = nil
                }
            } catch {
                agentNotice = "No se pudo actualizar el agente: \(error.localizedDescription)"
            }
            agentBusy = false
            await refreshAgent()
        }
    }

    /// «Arrancar» (§5): the installed agent starts by its LaunchAgent; the controller finds its socket and connects.
    func startInstalledAgent() {
        guard let binary = agentBinary, !agentBusy else { return }
        agentBusy = true
        Task {
            do {
                let result = try await SuiteAgent.start(binary: binary)
                agentNotice = result["started"] as? Bool == true ? nil
                    : "No se arrancó el agente (\(result["reason"] as? String ?? "sin motivo"))."
            } catch {
                agentNotice = "No se pudo arrancar el agente: \(error.localizedDescription)"
            }
            agentBusy = false
            await refreshAgent()
        }
    }

    private func connectController() {
        controller.context = { [unowned self] in self.actionContext }
        controller.presetName = { [unowned self] id in self.library.presets.first { $0.id == id }?.name }
        controller.sceneName = { [unowned self] id in self.scene.document.scene(id)?.name }
        controller.lightsTitle = { [unowned self] action, argument in self.lights.snapshot?.argumentTitle(action, argument) }
        lights.onChange = { [weak self] in self?.controller.refresh() }
        lightsWatch = lights.objectWillChange.sink { [weak self] _ in self?.objectWillChange.send() }
        scene.onEvent = { [unowned self] event in self.logScene(event) }
        scene.onChange = { [weak self] in self?.controller.refresh() }
        // The menu bar item and Settings watch the model: the scene's changes reach them through it.
        sceneWatch = scene.objectWillChange.sink { [weak self] _ in self?.objectWillChange.send() }
        controller.onRaw = { [unowned self] port, profile, message, ms in self.logMIDI(port: port, profile: profile, message, ms: ms) }
        controller.perform = { [unowned self] action, argument, control, value in
            self.perform(action, argument: argument, source: .midi, control: control, value: value)
        }
        // After the change lands: @Published publishes before the value is stored.
        let refresh: () -> Void = { [weak self] in DispatchQueue.main.async { self?.controller.refresh() } }
        controllerWatch = [
            $state.removeDuplicates().sink { [weak self] state in
                refresh()
                DispatchQueue.main.async { self?.controller.recordRaw(state == .recording) }
            },
            // Names too: the agent shows them in the catalog (surface §4).
            $library.map { [$0.selectedPresetID.uuidString] + $0.presets.map { "\($0.id)\u{0}\($0.name)" } }.removeDuplicates().sink { _ in refresh() },
            $persistenceAvailable.removeDuplicates().sink { _ in refresh() },
        ]
        controller.start()
        lights.start()
    }

    var actionContext: ActionContext {
        let recording: ActionContext.Recording = switch state {
        case .idle: .idle
        case .countdown: .countdown
        case .preparing: .preparing
        case .recording: .recording
        case .stopping: .stopping
        }
        return ActionContext(recording: recording, canRecord: persistenceAvailable, presets: library.presets.map(\.id),
                             selectedPreset: library.selectedPresetID,
                             confirming: lowSpaceArmedUntil.map { $0 > Date() } ?? false,
                             scenes: scene.document.scenes.map(\.id), selectedScene: scene.state.scene,
                             sceneWindowOpen: scene.windowOpen,
                             pip: scene.scene.hasPiP ? scene.state.pipVisible : nil,
                             lights: lights.snapshot, notes: notes.actionState)
    }

    /// devyat's catalog (DevyatAction): what a control, the menu or a key asks for.
    /// `value` is a momentary control's 1 (press) or 0 (release), surface §4; nil for a plain press.
    func perform(_ action: String, argument: String? = nil, source: SceneEventLog.Event.Source, control: String? = nil,
                 value: Double? = nil) {
        // Only `notes.capture` listens to the release of a momentary control.
        if value == 0, action != DevyatAction.captureNote.id { return }
        switch action {
        case DevyatAction.captureNote.id:
            notes.perform(argument: argument, value: value, trigger: source == .midi ? "midi" : source == .keyboard ? "hotkey" : "menu")
        case DevyatAction.toggleRecording.id where source == .midi && state == .idle:
            startFromController()
        case DevyatAction.toggleRecording.id: toggleRecording()
        case DevyatAction.marker.id: addMarker(source: source, control: control)
        case DevyatAction.selectPreset.id:
            if let id = argument.flatMap(UUID.init(uuidString:)), library.presets.contains(where: { $0.id == id }) { selectPreset(id) }
        case DevyatAction.nextPreset.id, DevyatAction.previousPreset.id:
            guard !isBusy, library.presets.count > 1,
                  let index = library.presets.firstIndex(where: { $0.id == library.selectedPresetID }) else { return }
            let step = action == DevyatAction.nextPreset.id ? 1 : -1
            let count = library.presets.count
            selectPreset(library.presets[(index + step + count) % count].id)
        case DevyatAction.sceneWindow.id: scene.toggleWindow()
        case DevyatAction.selectScene.id:
            guard let argument else { break }
            let before = scene.state.scene
            pendingSceneSource = (source, control); scene.apply(.select(argument))
            // A scene with `lights` puts its look when it is chosen (scenes.json).
            if scene.state.scene != before, let look = scene.document.scene(argument)?.lights {
                pendingSceneSource = nil
                perform(DevyatAction.selectLook.id, argument: look.argument, source: source, control: control)
            }
        case DevyatAction.selectLook.id, DevyatAction.toggleLights.id, DevyatAction.lightsBrightness.id:
            guard let command = lights.snapshot?.command(action, argument: argument) else { break }
            lights.run(command)
            appendScene { SceneEventLog.Event(t: $0, type: "lights", source: source, control: control, fields: command.logFields) }
        case DevyatAction.togglePiP.id: pendingSceneSource = (source, control); scene.apply(.togglePiP)
        case DevyatAction.nextPiPCorner.id: pendingSceneSource = (source, control); scene.apply(.nextCorner)
        default: break
        }
        pendingSceneSource = nil
    }

    /// Who asked for the scene change being applied, for its line in `scene.ndjson`.
    private var pendingSceneSource: (SceneEventLog.Event.Source, String?)?

    /// A controller is played live, often with devyat in the background: a modal dialog there is
    /// hidden and holds every later press. Low space asks for a second press within 4 s instead,
    /// with the button flashing and the notice in the menu.
    private func startFromController() {
        refreshSpace()
        guard let space, space.isLow else { beginRecording(); return }
        if let until = lowSpaceArmedUntil, until > Date() {
            lowSpaceArmedUntil = nil
            beginRecording(lowSpaceConfirmed: true)
            return
        }
        lowSpaceArmedUntil = Date().addingTimeInterval(4)
        let minutes = space.estimatedMinutes.map { " (≈ \($0) min)" } ?? ""
        notice = "Queda poco espacio: \(Self.bytes(space.availableBytes)) libres\(minutes). Pulsa otra vez para grabar."
        controller.refresh()
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(4))
            guard let self, let until = self.lowSpaceArmedUntil, until <= Date() else { return }
            self.lowSpaceArmedUntil = nil
            self.controller.refresh()
        }
    }

    /// A marker at this instant of the session, in `scene.ndjson` (design §3). Only while recording.
    func addMarker(source: SceneEventLog.Event.Source, control: String? = nil) {
        if appendScene({ SceneEventLog.Event(t: $0, type: "marker", source: source, control: control) }) {
            markerCount += 1
            DevyatSounds.shared.play(.marker)
        }
    }

    /// Any line of `scene.ndjson` at this instant of the session (the camera guide's `pip_layout`); only while recording.
    func logScene(_ make: (Int64) -> SceneEventLog.Event) { appendScene(make) }

    /// A scene change, logged with the session's `t` while recording (design §3); otherwise nothing.
    private func logScene(_ event: SceneState.Event) {
        let (source, control) = pendingSceneSource ?? (.menu, nil)
        appendScene { SceneEventLog.Event.scene(event, t: $0, source: source, control: control) }
    }

    /// A controller message during the recording, in `midi.ndjson` with the session's `t` (decision of 2026-11-28).
    private func logMIDI(port: String, profile: String?, _ message: MIDIMessage, ms: UInt64) {
        guard state == .recording, let session = lastSession, let epoch = signal.last?.epoch,
              let t = RecordingSignal.sessionTime(epoch: epoch, nowNS: Int64(ms) * 1_000_000) else { return }
        if midiLog == nil { midiLog = MIDISessionLog(session: session) }
        do { try midiLog?.record(message, t: t, device: port, profile: profile) } catch {
            let issue = "MIDI no guardado: \(error.localizedDescription)"
            if !liveIssues.contains(issue) { liveIssues.append(issue) }
        }
    }

    @discardableResult
    private func appendScene(_ make: (Int64) -> SceneEventLog.Event) -> Bool {
        guard state == .recording, let session = lastSession, let epoch = signal.last?.epoch else { return false }
        let now = CMClockGetTime(CMClockGetHostTimeClock()).convertScale(1_000_000_000, method: .roundTowardZero).value
        guard let t = RecordingSignal.sessionTime(epoch: epoch, nowNS: now) else { return false }
        if sceneLog == nil { sceneLog = SceneEventLog(session: session) }
        do {
            try sceneLog?.append(make(t))
            return true
        } catch {
            let issue = "Evento de escena no guardado: \(error.localizedDescription)"
            if !liveIssues.contains(issue) { liveIssues.append(issue) }
            return false
        }
    }

    // MARK: - Presets

    func selectPreset(_ id: UUID) {
        guard !isBusy else { return }
        library.selectedPresetID = id; sources = []; errorMessage = nil; scheduleSave()
        restartMonitor(); schedulePreview()
        if settingsVisible { Task { await refreshSources() } }
    }

    func duplicatePreset() {
        guard !isBusy else { return }
        var copy = preset
        copy.id = UUID(); copy.name = String(copy.name.prefix(90)) + " copia"
        library.presets.append(copy); library.selectedPresetID = copy.id; scheduleSave()
    }

    func removePreset() {
        guard !isBusy, library.presets.count > 1 else { return }
        library.presets.removeAll { $0.id == library.selectedPresetID }
        library.selectedPresetID = library.presets[0].id; scheduleSave()
    }

    func chooseOutput() {
        guard !isBusy else { return }
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true; panel.canChooseFiles = false
        panel.canCreateDirectories = true; panel.allowsMultipleSelection = false
        panel.prompt = "Guardar sesiones aquí"
        NSApp.activate()
        guard panel.runModal() == .OK, let url = panel.url, url.path != library.outputDirectory else { return }
        library.outputDirectory = url.path; library.outputDirectoryIsCustom = true
        scheduleSave(); refreshRecovery(); refreshSpace(); publishLibrary()
        archiveReview = .idle; reviewFolder = nil
        notice = "Las sesiones nuevas se guardan en \(Self.display(url.path)). Las existentes no se movieron."
        samples.stop(); samples.reload()
        notes.reload()
    }

    /// Tells other apps (n-creator-utils) where new sessions go: library.json.
    private func publishLibrary(alsoPrevious: [String] = [], recent: LibraryPointer.RecentSession? = nil) {
        do { try LibraryPointer.publish(path: library.outputDirectory, alsoPrevious: alsoPrevious, recent: recent, to: pointerURL) }
        catch { errorMessage = "No se pudo publicar la ruta de la biblioteca: \(error.localizedDescription)" }
    }

    func refreshSpace() {
        guard !DevyatScreens.isRunning else { return }
        let choices = CaptureEngine.microphones()
        let selected = choices.first { $0.id == preset.microphoneDeviceID }
        let channels = selected?.inputChannels ?? choices.map(\.inputChannels).max() ?? 2
        let rate = selected?.sampleRate ?? choices.compactMap(\.sampleRate).max() ?? 48_000
        space = LibrarySpace.measure(URL(fileURLWithPath: library.outputDirectory), preset: preset,
                                     microphoneChannels: max(2, channels), microphoneSampleRate: max(48_000, rate))
    }

    static func display(_ path: String) -> String {
        let home = Self.paths.home.path
        return path.hasPrefix(home + "/") ? "~" + path.dropFirst(home.count) : path
    }

    // MARK: - Project

    /// The project typed for the next session; `nil` without a name.
    var sessionProject: SessionProject? {
        let project = SessionProject(name: projectName, country: projectCountry)
        return project.name.isEmpty ? nil : project
    }

    /// Offered, never applied without this explicit choice.
    func useLastProject() {
        guard state != .stopping, state != .preparing, let last = library.lastProject else { return }
        projectName = last.name; projectCountry = last.country
    }

    /// Last devyat project first, then the archive's projects, without repeats.
    var projectSuggestions: [String] {
        var seen = Set<String>()
        return ([library.lastProject?.name].compactMap { $0 } + archiveProjects)
            .filter { seen.insert(MediaNaming.tag($0) ?? $0).inserted }.prefix(10).map { $0 }
    }

    func useSuggestion(_ name: String) {
        guard state != .stopping, state != .preparing else { return }
        projectName = name
        if projectCountry.isEmpty { projectCountry = library.lastProject?.country ?? library.lastCountry ?? "" }
    }

    /// Cheap and read-only; refreshed at most every 5 minutes when the panel opens.
    func loadProjectSuggestions() {
        guard !DevyatScreens.isRunning else { return }
        if let projectsLoadedAt, Date().timeIntervalSince(projectsLoadedAt) < 300 { return }
        projectsLoadedAt = Date()
        integrationCapabilities = nil
        archiveProjects = []
        let chosen = library.archiverScript
        Task {
            let result = await Task.detached(priority: .utility) {
                let script = chosen ?? ArchivedSessions.defaultScript
                let capabilities = try? await ArchivedSessions.capabilities(script: script)
                let names = capabilities == nil ? [] : ((try? await ArchivedSessions.projects(script: script)) ?? [])
                return (capabilities, names)
            }.value
            guard chosen == library.archiverScript else { return }
            integrationCapabilities = result.0
            archiveProjects = result.1
        }
    }

    var projectPreview: String? {
        guard let project = sessionProject else { return nil }
        guard (try? project.validate()) != nil else { return "Escribe proyecto y país (letras o números)." }
        return MediaNaming.bundleName(createdAt: Date(), duration: nil, project: project, timeZone: .current)?
            .replacingOccurrences(of: "_00-00_", with: "_MM-SS_")
    }

    func setRevealAfterRecording(_ value: Bool) {
        library.revealAfterRecording = value; scheduleSave()
    }

    // MARK: - Sources and preview

    func refreshSources() async {
        guard !isBusy, !refreshing, !DevyatScreens.isRunning else { return }
        refreshing = true
        defer { refreshing = false }
        refreshPermissions()
        microphones = CaptureEngine.microphones()
        runningApps = CaptureEngine.runningApplications()
        // Without the permission there is nothing to list, and it is not an error: the page offers it.
        guard screenPermission else { sources = []; displays = []; return }
        do {
            // Again when the mode changed while they were being read, so the list is always the chosen one's.
            var mode: CaptureMode
            repeat {
                mode = preset.captureMode
                let choices = try await CaptureEngine.sources(mode: mode)
                if preset.captureMode == mode { sources = choices }
                displays = mode == .window ? try await CaptureEngine.sources(mode: .display) : choices
            } while preset.captureMode != mode
        } catch { fail(error) }
    }

    /// An error on screen, with what to do about it when it is known.
    private func fail(_ error: Error) {
        errorMessage = error.localizedDescription
        obstacle = (error as? RecorderError)?.obstacle
    }

    func refreshPermissions() {
        guard !DevyatScreens.isRunning else { return }
        let screen = CaptureEngine.hasScreenPermission, microphone = CaptureEngine.microphonePermission
        if screenPermission != screen { screenPermission = screen }
        if microphonePermission != microphone { microphonePermission = microphone }
    }

    /// What to record, from the panel: its windows or displays are read at once.
    func chooseMode(_ mode: CaptureMode) {
        guard !isBusy, preset.captureMode != mode else { return }
        preset.captureMode = mode
        sources = []; errorMessage = nil
        Task { await refreshSources() }
    }

    func refreshMicrophones() {
        guard !isBusy, !DevyatScreens.isRunning else { return }
        microphones = CaptureEngine.microphones()
    }

    func chooseSource(_ id: String) {
        if id == "__default" {
            var current = preset
            if current.captureMode == .window {
                current.windowApplicationBundleID = nil; current.windowTitle = nil
            } else { current.displayUUID = nil }
            preset = current; return
        }
        guard let choice = sources.first(where: { $0.id == id }) else { return }
        if obstacle == .sourceMissing { errorMessage = nil }
        var current = preset
        if current.captureMode == .window {
            current.windowApplicationBundleID = choice.applicationBundleID
            current.windowTitle = choice.windowTitle
        } else {
            current.displayUUID = choice.displayUUID
            current.additionalDisplayUUIDs.removeAll { $0 == choice.displayUUID }
        }
        preset = current
    }

    var selectedSourceID: String {
        sources.first { choice in
            preset.captureMode == .window
                ? choice.applicationBundleID == preset.windowApplicationBundleID && choice.windowTitle == preset.windowTitle
                : choice.displayUUID == preset.displayUUID
        }?.id ?? (hasSavedSource ? "__saved" : "__default")
    }

    private var hasSavedSource: Bool {
        preset.captureMode == .window ? preset.windowTitle != nil : preset.displayUUID != nil
    }

    var savedSourceLabel: String {
        preset.captureMode == .window ? (preset.windowTitle ?? "Ventana guardada") : "Pantalla guardada · actualizar para verificar"
    }

    func toggleAdditionalDisplay(_ uuid: String, enabled: Bool) {
        var current = preset
        current.additionalDisplayUUIDs.removeAll { $0 == uuid }
        if enabled && current.additionalDisplayUUIDs.count < 3 { current.additionalDisplayUUIDs.append(uuid) }
        preset = current
    }

    func refreshPreview() async {
        guard settingsVisible, !isBusy else { return }
        do { preview = try await CaptureEngine.preview(preset: preset); previewError = nil }
        catch { preview = nil; previewError = error.localizedDescription }
    }

    private var previewTask: Task<Void, Never>?
    private func schedulePreview() {
        guard settingsVisible else { return }
        previewTask?.cancel()
        previewTask = Task { [weak self] in
            do { try await Task.sleep(for: .milliseconds(400)) } catch { return }
            await self?.refreshPreview()
        }
    }

    /// - Parameter then: once a region was drawn or the choice cancelled.
    func pickRegion(then: (() -> Void)? = nil) {
        guard !isBusy, let screen = CaptureEngine.targetScreen(for: preset) else { return }
        let current = preset.captureMode == .region ? preset.region : nil
        RegionSelector.select(on: screen, initial: current.map { CGRect(x: $0.x, y: $0.y, width: $0.width, height: $0.height) }) { [weak self] rect in
            defer { then?() }
            guard let self, let rect else { return }
            var updated = self.preset
            updated.captureMode = .region
            updated.region = CaptureRegion(x: rect.minX, y: rect.minY, width: rect.width, height: rect.height)
            self.preset = updated
        }
    }

    // MARK: - Canvases

    func addCanvas() {
        var current = preset
        guard current.canvases.count < 12 else { return }
        current.canvases.append(Canvas(name: "Vista \(current.canvases.count + 1)"))
        preset = current
    }

    func removeCanvas(_ id: UUID) {
        var current = preset
        current.canvases.removeAll { $0.id == id }
        preset = current
    }

    // MARK: - Recording

    func toggleRecording() {
        switch state {
        case .idle: beginRecording()
        case .countdown: cancelCountdown()
        case .recording: Task { await stop() }
        default: break
        }
    }

    /// QuickTime-style: one click on the menu bar item while recording stops and saves.
    func stopFromStatusItem() {
        guard state == .recording else { return }
        let frame = statusItemFrame?()
        Task { await stop(trim: frame) }
    }

    /// - Parameter lowSpaceConfirmed: the person already confirmed low space without a dialog (a
    ///   controller's second press); otherwise a dialog asks.
    func beginRecording(lowSpaceConfirmed: Bool = false) {
        guard state == .idle, persistenceAvailable else { return }
        errorMessage = nil; unseenSession = false
        if let project = sessionProject {
            do { try project.validate() } catch { errorMessage = error.localizedDescription; showProblem(); return }
        }
        // Before the countdown: what is missing is said at once, with its button.
        refreshPermissions()
        if let missing = preset.obstacle(screen: screenPermission, microphone: microphonePermission,
                                         connected: preset.microphoneDeviceID == nil ? nil : CaptureEngine.microphones().map(\.id)) {
            fail(RecorderError.blocked(missing, missing.message))
            showProblem()
            return
        }
        refreshSpace()
        if let space, space.isLow, !lowSpaceConfirmed, !confirmLowSpace(space) { return }
        // Before the recording signal says `quiet`, so it sounds; with no countdown the capture waits for it to end,
        // so it never lands in the video (decision of 2026-12-15).
        let sounded = DevyatSounds.shared.play(.recordingStarts)
        pendingSessionID = UUID()
        signal.preparing(sessionID: pendingSessionID, captures: preset.signalCaptures)
        let seconds = preset.countdownSeconds
        guard seconds > 0 else {
            Task {
                if sounded { try? await Task.sleep(for: Self.startSoundTail) }
                await start()
            }
            return
        }
        state = .countdown; countdownRemaining = seconds; errorMessage = nil
        countdownTask = Task { [weak self] in
            for remaining in stride(from: seconds, to: 0, by: -1) {
                self?.countdownRemaining = remaining
                do { try await Task.sleep(for: .seconds(1)) } catch { return }
            }
            guard let self, self.state == .countdown else { return }
            await self.start()
        }
    }

    /// A recording can be asked for with a key or a pad, with nothing of devyat on screen: what stopped it is shown.
    private func showProblem() {
        guard !settingsVisible else { return }
        DispatchQueue.main.async { [weak self] in self?.presentPanel?() }
    }

    /// The ways out of what stopped the recording, the main one first.
    var remedies: [Nu9veInlineAction] {
        switch obstacle {
        case .screenPermission: [Nu9veInlineAction("Permitir…") { self.requestPermission() }]
        case .microphonePermission:
            [Nu9veInlineAction("Abrir Ajustes") { self.openMicrophoneSettings() }, Nu9veInlineAction("Grabar sin voz") {
                self.preset.microphoneEnabled = false
                self.beginRecording()
            }]
        case .microphoneMissing:
            [Nu9veInlineAction("Usar el del sistema") {
                self.preset.microphoneDeviceID = nil
                self.errorMessage = nil
            }]
        case .sourceMissing, nil: []
        }
    }

    private func confirmLowSpace(_ space: LibrarySpace) -> Bool {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "Queda poco espacio para grabar"
        let minutes = space.estimatedMinutes.map { " (≈ \($0) min con este preset)" } ?? ""
        alert.informativeText = "\(Self.display(library.outputDirectory)) tiene \(Self.bytes(space.availableBytes)) libres\(minutes). Si se llena, la grabación se detiene y se guarda lo grabado."
        alert.addButton(withTitle: "Grabar de todos modos")
        alert.addButton(withTitle: "Cancelar")
        NSApp.activate()
        return alert.runModal() == .alertFirstButtonReturn
    }

    static func bytes(_ value: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: value, countStyle: .file)
    }

    func cancelCountdown() {
        guard state == .countdown else { return }
        countdownTask?.cancel(); countdownTask = nil
        state = .idle; countdownRemaining = 0
        signal.idle()
        DevyatSounds.shared.play(.countdownCancelled)
    }

    /// How long the start sound lasts, so a recording with no countdown starts after it.
    static let startSoundTail: Duration = .milliseconds(320)

    private func start() async {
        guard state == .idle || state == .countdown, persistenceAvailable else { return }
        stopMonitor()
        state = .preparing; errorMessage = nil; notice = nil; elapsed = 0; liveIssues = []
        sceneLog = nil; midiLog = nil; markerCount = 0
        microphoneReceived = false; systemAudioReceived = false; microphoneLevel = 0; systemLevel = 0
        pendingCaptureFailure = nil
        saves.cancel()
        do {
            let project = sessionProject.flatMap { (try? $0.validate()) == nil ? nil : $0 }
            if let project { library.lastProject = project; library.lastCountry = project.country }
            try store.save(library)
            let snapshot = preset
            let url = try await engine.start(preset: snapshot, directory: URL(fileURLWithPath: library.outputDirectory, isDirectory: true),
                                             project: project, sessionID: pendingSessionID)
            lastSession = url; library.lastSessionPath = url.path; scheduleSave()
            activity = ProcessInfo.processInfo.beginActivity(options: [.userInitiated, .idleSystemSleepDisabled], reason: "Grabando pantalla y audio")
            state = .recording
            if let pendingCaptureFailure {
                await stop(failure: pendingCaptureFailure)
                return
            }
            healthTask = Task { [weak self] in
                while !Task.isCancelled {
                    guard let self, self.state == .recording else { break }
                    if let progress = await self.engine.health() {
                        self.elapsed = progress.elapsedSeconds
                        self.microphoneReceived = progress.microphoneReceived
                        self.systemAudioReceived = progress.systemAudioReceived
                        self.microphoneLevel = progress.microphoneLevel
                        self.systemLevel = progress.systemLevel
                        for issue in progress.issues where !self.liveIssues.contains(issue) { self.liveIssues.append(issue) }
                    }
                    do { try await Task.sleep(for: .seconds(1)) } catch { break }
                }
            }
        } catch {
            state = .idle; refreshRecovery(); restartMonitor()
            fail(error)
            signal.idle()
            showProblem()
        }
    }

    func stop(failure: String? = nil, trim: CGRect? = nil) async {
        if let stopTask { await stopTask.value; return }
        guard state == .recording else { return }
        // Whatever is typed when stopping is the session's project; an incomplete one is dropped.
        var project = sessionProject
        if let candidate = project, (try? candidate.validate()) == nil {
            project = nil
            liveIssues.append("El proyecto necesita país; la sesión se guardó sin proyecto. Puedes ponérselo después.")
        }
        if let project { library.lastProject = project; library.lastCountry = project.country; scheduleSave() }
        state = .stopping; healthTask?.cancel(); healthTask = nil
        // Before the engine finalizes and may rename the folder.
        let markers = markerCount
        let isFirst = lastSummary == nil
        sceneLog?.close(); sceneLog = nil
        controller.recordRaw(false)
        midiLog?.close(); midiLog = nil
        stopFailed = false
        let task = Task { @MainActor in
            defer {
                if let activity = self.activity { ProcessInfo.processInfo.endActivity(activity) }
                self.notes.sessionEnded()
                self.activity = nil; self.state = .idle; self.refreshRecovery(); self.restartMonitor()
                self.signal.idle()
                // The next session starts without a project; the last one is only offered.
                self.projectName = ""; self.refreshSpace()
            }
            do {
                let finished = try await self.engine.stop(failure: failure, trim: trim, project: .some(project),
                                                             handOver: { await self.notes.sessionEnding() })
                let result = finished.manifest
                self.lastSession = finished.url
                self.library.lastSessionPath = finished.url.path; self.scheduleSave()
                self.lastFinished = result.status == .completed ? finished : nil
                self.lastSummary = SessionSummary(result, at: finished.url, markers: markers)
                self.unseenSession = true
                if let recent = LibraryPointer.RecentSession(result, at: finished.url) { self.publishLibrary(recent: recent) }
                if let failure = result.failure { self.errorMessage = failure; self.stopFailed = true }
                if let url = self.lastSession {
                    if self.library.revealAfterRecording { NSWorkspace.shared.activateFileViewerSelecting([url]) }
                    self.notifier.sessionSaved(at: url, failed: result.failure != nil,
                        detail: result.failure ?? self.lastSummary.map { "\($0.clock) · \($0.contents)" } ?? "")
                }
            } catch {
                self.errorMessage = "No se pudo finalizar la sesión. Se conservaron los archivos parciales. \(error.localizedDescription)"
                self.stopFailed = true
            }
        }
        stopTask = task
        await task.value
        stopTask = nil
        // The first one is shown, so it is known where it went; so is any that ended badly.
        if isFirst || stopFailed { showProblem() }
        // After the capture closed and the signal went idle: the end never lands in the video.
        // Nor in a note that goes on: its microphone would hear it.
        if !notes.isCapturing { DevyatSounds.shared.play(.recordingSaved(failed: stopFailed)) }
    }

    /// The panel closed: the session it had just told is no longer news.
    func panelClosed() {
        if !isBusy, unseenSession { unseenSession = false }
    }

    /// «Última sesión»: the panel tells it again, with its files and its project.
    func tellLastSession() { if lastSummary == nil { revealSession() } else { unseenSession = true } }

    func recordAnother() { unseenSession = false; errorMessage = nil }

    func revealSession() {
        if let lastSession { NSWorkspace.shared.activateFileViewerSelecting([lastSession]) }
    }

    func revealRecovery() { NSWorkspace.shared.activateFileViewerSelecting(unfinishedSessions) }

    /// macOS asks the first time; after that, only its Settings can change it.
    func requestMicrophonePermission() {
        guard CaptureEngine.microphonePermission == nil else { openMicrophoneSettings(); return }
        Task {
            _ = await CaptureEngine.requestMicrophonePermission()
            refreshPermissions(); restartMonitor()
        }
    }

    func openMicrophoneSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone") { NSWorkspace.shared.open(url) }
    }

    /// macOS gives the screen permission to an app when it opens: this closes devyat and opens it again.
    func relaunch() {
        let app = Bundle.main.bundleURL
        guard app.pathExtension == "app", !Self.paths.isQA else { NSApp.terminate(nil); return }
        let wait = Process()
        wait.executableURL = URL(fileURLWithPath: "/bin/sh")
        wait.arguments = ["-c", "while kill -0 \"$0\" 2>/dev/null; do sleep 0.2; done; open \"$1\"",
                          String(ProcessInfo.processInfo.processIdentifier), app.path]
        do { try wait.run() } catch { errorMessage = "Cierra devyat y vuelve a abrirla para usar el permiso."; return }
        NSApp.terminate(nil)
    }

    func requestPermission() {
        askedScreenPermission = true
        if !CaptureEngine.requestScreenPermission(),
           let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
            NSWorkspace.shared.open(url)
        }
    }

    func requestInputPermission() {
        InputEventRecorder.requestKeyboardPermission()
        inputPermission = InputEventRecorder.hasKeyboardPermission
        if !inputPermission, let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent") {
            NSWorkspace.shared.open(url)
        }
    }

    /// Completed retitle delegates to nüün; devyat publishes only a verified ACK.
    func nameLastSession() {
        guard canRetitle, state == .idle, let finished = lastFinished else { return }
        let current = finished.manifest.project
        let alert = NSAlert()
        alert.messageText = current == nil ? "Proyecto de la última sesión" : "Cambiar proyecto de la última sesión"
        alert.informativeText = "nüün comprobará archivo, planes y dependencias de Clipper. Al aplicar confirmas que no hay consumidores externos (Final Cut, Atlas u otros hosts) usando esta sesión y que reiniciaste las apps actualizadas. Un intento interrumpido puede requerir recuperación antes de continuar."
        let name = NSTextField(string: current?.name ?? (projectName.isEmpty ? (library.lastProject?.name ?? "") : projectName))
        name.placeholderString = "Proyecto"
        let country = NSTextField(string: current?.country ?? (projectCountry.isEmpty ? (library.lastCountry ?? "") : projectCountry))
        country.placeholderString = "País (MX)"
        let stack = NSStackView(views: [name, country])
        stack.orientation = .vertical; stack.alignment = .leading
        stack.frame = NSRect(x: 0, y: 0, width: 280, height: 52)
        name.frame.size.width = 280; country.frame.size.width = 80
        alert.accessoryView = stack
        alert.addButton(withTitle: "Confirmar y coordinar")
        alert.addButton(withTitle: "Cancelar")
        NSApp.activate()
        alert.window.initialFirstResponder = name
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        let project = SessionProject(name: name.stringValue, country: country.stringValue)
        do { try project.validate() } catch { errorMessage = error.localizedDescription; return }
        guard project != current else { return }
        let chosen = library.archiverScript, url = finished.url
        Task {
            let result = await Task.detached(priority: .utility) { () -> Result<(URL, SessionManifest), Error> in
                let script = chosen ?? ArchivedSessions.defaultScript
                do { return .success(try await RetitleClient.run(script: script, directory: url, project: project)) }
                catch { return .failure(error) }
            }.value
            switch result {
            case .success(let (newURL, manifest)):
                lastFinished = FinishedSession(manifest: manifest, url: newURL); lastSession = newURL
                lastSummary = SessionSummary(manifest, at: newURL)
                library.lastSessionPath = newURL.path
                library.lastProject = project; library.lastCountry = project.country; scheduleSave()
                notice = "Sesión renombrada: \(newURL.lastPathComponent)"; errorMessage = nil
            case .failure(let error):
                errorMessage = "Retitle sin confirmar: \(error.localizedDescription)"
            }
        }
    }

    // MARK: - Free archived sessions

    enum ArchiveReview: Equatable {
        case idle, loading
        /// The archiver could not answer: nothing is offered.
        case unavailable(String)
        case ready([ArchivedSessions.Candidate])
    }

    /// The installed nüün, as Settings shows it; nil until it is looked for. An engine chosen by hand
    /// (`library.archiverScript`) wins over it.
    @Published private(set) var installedNuun: NuunBackend.Lookup?

    /// Off the main actor and only when Settings opens: it checks the signature of the whole app.
    private func findNuun() {
        Task {
            let found = await Task.detached(priority: .utility) { NuunBackend.look() }.value
            if installedNuun != found { installedNuun = found }
        }
    }

    func chooseArchiverScript() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true; panel.canChooseDirectories = false; panel.allowsMultipleSelection = false
        panel.prompt = "Usar este motor de nüün"
        panel.message = "Sin elegir, devyat usa la nüün instalada. Elige nuun-engine (dentro de nuun.app) o, para desarrollo, nu9ve.py."
        panel.treatsFilePackagesAsDirectories = true
        NSApp.activate()
        guard panel.runModal() == .OK, let url = panel.url else { return }
        library.archiverScript = url.path; scheduleSave(); archiveReview = .idle
        integrationCapabilities = nil; archiveProjects = []; projectsLoadedAt = nil
        loadProjectSuggestions()
    }

    func chooseReviewFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true; panel.canChooseFiles = false; panel.allowsMultipleSelection = false
        panel.prompt = "Revisar esta carpeta"
        NSApp.activate()
        guard panel.runModal() == .OK, let url = panel.url else { return }
        reviewFolder = url
        reviewArchived()
    }

    var reviewedFolder: URL { reviewFolder ?? URL(fileURLWithPath: library.outputDirectory, isDirectory: true) }

    /// Read-only: asks n-creator-utils which sessions here have a verified archive copy.
    func reviewArchived() {
        guard archiveReview != .loading else { return }
        archiveReview = .loading
        let chosen = library.archiverScript, folder = reviewedFolder
        Task {
            let result = await Task.detached(priority: .utility) { () -> Result<[ArchivedSessions.Candidate], Error> in
                let script = chosen ?? ArchivedSessions.defaultScript
                do { return .success(ArchivedSessions.releasable(try await ArchivedSessions.query(script: script, library: folder), library: folder)) }
                catch { return .failure(error) }
            }.value
            switch result {
            case .success(let candidates): archiveReview = .ready(candidates)
            case .failure(let error): archiveReview = .unavailable(error.localizedDescription)
            }
        }
    }

    // MARK: - Settings visibility, monitor and audio test

    func settingsBecameVisible() {
        Task { await refreshAgent() }
        account.checkAvailability()
        projectsLoadedAt = nil
        loadProjectSuggestions()
        findNuun()
        loginStatus = SMAppService.mainApp.status
        refreshRecovery()
        settingsVisible = true
        controller.settingsBecameVisible()
        refreshSpace()
        inputPermission = InputEventRecorder.hasKeyboardPermission
        refreshMicrophones()
        runningApps = CaptureEngine.runningApplications()
        Task { await refreshSources(); await refreshPreview() }
        restartMonitor()
    }

    func settingsBecameHidden() {
        controller.settingsBecameHidden()
        scene.stopPreview()
        settingsVisible = false
        stopMonitor()
        preview = nil; previewTask?.cancel()
    }

    func runAudioTest() {
        guard let monitor, !testingAudio, state == .idle else { return }
        testingAudio = true; suggestedGainDB = nil
        audioTestResult = "Grabando 3 s… habla normal y reproduce algo en la computadora."
        let target = preset.voice.targetDB
        Task {
            let result = await monitor.test()
            testingAudio = false
            var lines = ["Voz procesada: \(Self.describe(result.microphonePeak)) · Computadora: \(Self.describe(result.systemPeak))."]
            if let speech = result.speechDB, let suggested = result.suggestedGainDB {
                lines.append(String(format: "Tu voz llega a %.0f dBFS; para %.0f dB hacen falta %+.0f dB (aplicados en la prueba: %+.0f dB).",
                                    speech, target, suggested, result.appliedGainDB))
                suggestedGainDB = suggested
            } else if result.microphonePeak != nil {
                lines.append("No hubo voz suficiente para medir; habla al menos 1 s.")
            }
            audioTestResult = lines.joined(separator: "\n")
        }
    }

    /// Uses the gain measured by the last test as the fixed manual gain.
    func applySuggestedGain() {
        guard let suggestedGainDB else { return }
        var current = preset
        current.voice.level = .manual
        current.voice.gainDB = (suggestedGainDB * 2).rounded() / 2
        preset = current
        audioTestResult = String(format: "Ganancia fija de %+.1f dB aplicada. Los medidores ya la muestran.", current.voice.gainDB)
    }

    private static func describe(_ peak: Float?) -> String {
        guard let peak else { return "apagado" }
        guard peak > 0.0005 else { return "silencio" }
        let db = 20 * log10(Double(peak))
        return String(format: "pico %.0f dBFS%@", db, db > -1 ? " (¡satura!)" : "")
    }

    /// The meters listen only while their page is in sight: no other one opens the microphone.
    func audioPage(visible: Bool) {
        audioPageVisible = visible
        if visible { restartMonitor() } else { listeningLive = false; stopMonitor() }
    }
    private var audioPageVisible = false

    private func restartMonitor() {
        listeningLive = false
        guard settingsVisible, audioPageVisible, state == .idle, !DevyatScreens.isRunning else { return }
        monitorTask?.cancel()
        monitorTask = Task { [weak self] in
            do { try await Task.sleep(for: .milliseconds(300)) } catch { return }
            guard let self, self.settingsVisible, self.audioPageVisible, self.state == .idle else { return }
            self.monitor?.stop()
            let monitor = AudioMonitor { levels in Task { @MainActor [weak self] in self?.monitorLevels = levels } }
            self.monitor = monitor
            self.monitorNotes = await monitor.start(preset: self.preset)
        }
    }

    private func stopMonitor() {
        monitorTask?.cancel(); monitorTask = nil
        monitor?.stop(); monitor = nil
        monitorLevels = AudioMonitor.Levels(microphone: nil, system: nil)
    }

    private static func audioSignature(_ preset: RecordingPreset) -> String {
        "\(preset.microphoneEnabled)|\(preset.microphoneDeviceID ?? "")|\(preset.systemAudioEnabled)|\(preset.systemAudioScope)|\(preset.systemAudioBundleIDs)"
    }

    private static func pictureSignature(_ preset: RecordingPreset) -> String {
        "\(preset.captureMode)|\(preset.displayUUID ?? "")|\(preset.windowApplicationBundleID ?? "")|\(preset.windowTitle ?? "")|\(preset.region.x),\(preset.region.y),\(preset.region.width),\(preset.region.height)|\(preset.showsCursor)"
    }

    // MARK: - Persistence

    func restorePresets() {
        guard !persistenceAvailable else { return }
        do {
            let backup = store.url.deletingLastPathComponent().appendingPathComponent("presets-unreadable-\(UUID().uuidString).json")
            try FileManager.default.copyItem(at: store.url, to: backup)
            try store.save(library)
            persistenceAvailable = true; errorMessage = nil
            notice = "Presets restablecidos. Se conservó una copia del archivo anterior."
        } catch { errorMessage = error.localizedDescription }
    }

    func flushPreferences() { saves.cancel(); persist(); scene.flushEdits() }

    /// A slider of the preset is moving: it applies live and is saved once, when it ends.
    func adjusting(_ now: Bool) { saves.editing(now) }

    private func scheduleSave() { saves.changed() }

    private func persist() {
        guard persistenceAvailable else { return }
        do { try store.save(library) } catch { errorMessage = "No se pudo guardar el preset: \(error.localizedDescription)" }
    }

    private func refreshRecovery() {
        do {
            let pointer = try? AtomicJSON.read(LibraryPointer.self, from: pointerURL)
            let paths = Array(Set([library.outputDirectory] + (pointer?.previous ?? [])))
            unfinishedSessions = try SessionFiles.unfinished(in: URL(fileURLWithPath: library.outputDirectory))
            for path in paths where path != library.outputDirectory {
                unfinishedSessions += (try? SessionFiles.unfinished(in: URL(fileURLWithPath: path))) ?? []
            }
        }
        catch { errorMessage = "No se pudo revisar el destino: \(error.localizedDescription)" }
    }
}

// MARK: - Sample data

extension AppModel {
    /// What a screen of the catalog shows (nu9ve-screens-v1), written here and never read from this Mac.
    struct Sample {
        var state = RecordingState.idle
        var elapsed: Double = 0
        var voice: Float = 0
        var system: Float = 0
        var markers = 0
        var microphones: [AudioDeviceChoice] = []
        var apps: [AppChoice] = []
        var sources: [SourceChoice] = []
        var space: LibrarySpace?
        var preview: SourcePreview?
        var preset = RecordingPreset()
        var project = ""
        var summary: SessionSummary?
        var note: VoiceNote?
        var screenPermission = true
    }

    func show(_ sample: Sample) {
        precondition(DevyatScreens.isRunning)
        saves.cancel(); state = sample.state; elapsed = sample.elapsed; markerCount = sample.markers
        microphoneLevel = sample.voice; systemLevel = sample.system
        microphoneReceived = sample.voice > 0; systemAudioReceived = sample.system > 0
        lastSession = sample.summary?.folder
        lastSummary = sample.summary; unseenSession = sample.summary != nil && sample.state == .idle
        screenPermission = sample.screenPermission; microphonePermission = sample.screenPermission ? true : nil
        library.presets = [sample.preset]; library.selectedPresetID = sample.preset.id
        projectName = sample.project; projectCountry = sample.project.isEmpty ? "" : "MX"
        notes.show(sample.note.map { [$0] } ?? [])
        microphones = sample.microphones; runningApps = sample.apps
        sources = sample.sources; displays = sample.sources
        space = sample.space; preview = sample.preview
        errorMessage = nil; notice = nil
    }
}
