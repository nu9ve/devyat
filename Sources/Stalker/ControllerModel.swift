import AppKit
import Combine
import Nu9veMIDI
import Nu9veSurface
import OSLog
import StalkerCore

/// The MIDI controller in Stalker (design §2 and §7). With the suite's agent (nu9ve-surface-v1) the
/// agent owns the controller: Stalker declares its catalog, sends its states and runs the actions it
/// receives. Without it (direct mode, surface §1) Stalker opens CoreMIDI itself, as in M0: only when
/// «Controles» is on, by events, with learning and its own lights.
@MainActor
final class ControllerModel: ObservableObject {
    enum Learning: Equatable {
        case idle
        /// Nothing should be touched while noisy controls are found.
        case baseline(action: String, argument: String?)
        case listening(action: String, argument: String?)
        case found(action: String, argument: String?, target: MIDITarget, label: String, displaces: String?)
    }

    @Published private(set) var file: MIDIMapFile
    @Published private(set) var portName: String?
    @Published private(set) var profile: MIDIProfile?
    @Published private(set) var learning: Learning = .idle
    @Published private(set) var lastMessage: String?
    @Published private(set) var sources: [String] = []
    @Published var problem: String?
    /// What each control shows now, for the map in Settings.
    @Published private(set) var lights: [String: MIDILight] = [:]
    /// Who has the controller; nil while «Controles» is off.
    @Published private(set) var surfaceMode: SurfaceClient.Mode?
    /// Agent mode: the devices where Stalker has the page now (surface §5).
    @Published private(set) var pages: Set<String> = []
    /// The suite page sends actions to Stalker (surface §12.3): with «Controles» off Stalker still connects to the
    /// agent, only to receive them. It paints nothing: with its map off the agent gives it no page.
    @Published private(set) var suiteLinked = false

    /// Runs an action. Returns false when it does not apply now.
    /// `value`: a momentary action's 1 on press and 0 on release (surface §4); nil for a plain press.
    var perform: ((_ action: String, _ argument: String?, _ control: String?, _ value: Double?) -> Void)?
    /// The app's state, for the lights.
    var context: (() -> ActionContext)?
    /// Every message from the controller while recording (the session's `midi.ndjson`): the port, its
    /// profile, the message and its host time in ms.
    var onRaw: ((_ port: String, _ profile: String?, MIDIMessage, UInt64) -> Void)?
    /// Agent mode: the controller's input alone, while recording, for `midi.ndjson`. Never sends.
    private var rawInput: MIDIConnection?
    private var recordingRaw = false

    private let store: ControllerStore
    /// nu9ve-agent-v1 §1; nil: no agent can exist, always direct.
    private let agentFolder: URL?
    private var surface: SurfaceClient?
    private var connection: MIDIConnection?
    /// Agent mode: the controller's input alone, only while learning (C3d §5). CoreMIDI lets several
    /// apps read one controller; only painting needs a single owner.
    private var learnInput: MIDIConnection?
    private var reader = MIDIReader(profile: nil)
    private var board: MIDILightBoard?
    private var explorer = MIDIExplorer(quietMS: 400)
    private var learnTimer: Timer?
    private var learnStarted = Date()
    private var blinkTimer: Timer?
    private var blinkPhase = true
    private var settingsVisible = false
    /// `controllers/`, watched by events for `suite.json` (surface §12.2: nüün edits it).
    private var suiteWatch: DispatchSourceFileSystemObject?
    private let profiles: [MIDIProfile]
    /// False in the tests (practices §7): they never open CoreMIDI, which would touch the person's
    /// controller and could step on the agent. Direct mode then stays closed.
    private let opensMIDI: Bool
    /// Between `leave` and the end: nothing more goes to the controller, not even a refresh.
    private(set) var leaving = false
    /// Practices §7: one `controller` log per app, read with `log stream --predicate 'category == "controller"'`.
    private let log = Logger(subsystem: "app.nu9ve.stalker", category: "controller")

    init(store: ControllerStore = ControllerStore(),
         agentFolder: URL? = SurfaceClient.agentFolder(home: StalkerPaths.current.home),
         profiles: [MIDIProfile] = MIDIProfile.bundled(),
         opensMIDI: Bool = true) {
        self.store = store; self.agentFolder = agentFolder; self.profiles = profiles; self.opensMIDI = opensMIDI
        do { file = try store.load() } catch {
            file = MIDIMapFile()
            problem = "No se pudo leer controllers.json; se conserva y no se escribe. \(error.localizedDescription)"
            writable = false
        }
        if writable, ControllerFactory.addMissingZones(&file) { save() }
    }

    /// After `perform` and `context` are set: the factory map needs the presets.
    func start() {
        leaving = false
        watchSuite()
        if file.enabled { engage() } else { linkSuite() }
    }

    // MARK: - The suite page (surface §12)

    private var suiteFile: URL { SuitePageLink.url(controllers: store.url.deletingLastPathComponent().deletingLastPathComponent()) }

    /// With «Controles» off: connected to the agent while the suite page sends actions to Stalker, and not
    /// otherwise. Never opens CoreMIDI.
    private func linkSuite() {
        let wanted = SuitePageLink.sendsActions(to: "stalker", suiteFile: suiteFile)
        if suiteLinked != wanted { suiteLinked = wanted }
        guard !file.enabled, !leaving else { return }
        if wanted, surface == nil, agentFolder != nil {
            log.info("página de la suite: conectado sólo para sus acciones")
            startSurface()
        } else if !wanted, let surface {
            log.info("página de la suite: sin acciones para Stalker; desconectado")
            surface.stop()
            self.surface = nil; surfaceMode = nil; pages = []
        }
    }

    private func watchSuite() {
        guard suiteWatch == nil else { return }
        let folder = suiteFile.deletingLastPathComponent()
        let fd = Darwin.open(folder.path, O_EVTONLY)
        guard fd >= 0 else { return }
        let source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: fd, eventMask: [.write, .rename, .delete], queue: .main)
        source.setEventHandler { [weak self] in MainActor.assumeIsolated { self?.linkSuite() } }
        source.setCancelHandler { Darwin.close(fd) }
        suiteWatch = source
        source.resume()
    }

    var agentMode: Bool { surfaceMode == .agent || surfaceMode == .waiting }

    /// Surface §8: an app without a map for any device does not connect. Without one yet, direct mode
    /// finds the controller and writes its factory map; the agent is asked right after.
    private func engage() {
        if file.devices.isEmpty { surfaceMode = .direct; open(); return }
        startSurface()
    }

    private func startSurface() {
        guard surface == nil, let folder = agentFolder else {
            if surface == nil, file.enabled { surfaceMode = .direct; open() }
            return
        }
        let client = SurfaceClient(app: "stalker", profileID: nil, catalog: catalogItems(), states: surfaceStates(), agentFolder: folder)
        client.onMode = { [weak self] mode in self?.modeChanged(mode) }
        client.onDevices = { [weak self] devices in self?.agentDevices(devices) }
        client.onPage = { [weak self] device, has in
            guard let self else { return }
            self.log.info("página · \(device, privacy: .public): \(has ? "de Stalker" : "de otra app", privacy: .public)")
            if has { self.pages.insert(device) } else { self.pages.remove(device) }
        }
        client.onAction = { [weak self] action in
            guard let self else { return }
            let state = self.context?().state(action.action, argument: action.argument).rawValue ?? "?"
            self.log.info("agente · \(action.control, privacy: .public) → \(action.action, privacy: .public) \(action.argument ?? "", privacy: .public) (\(action.via, privacy: .public), \(state, privacy: .public))")
            self.perform?(action.action, action.argument, action.control, action.value)
        }
        if hidden { client.setHidden(true) }
        surface = client
        client.start()
    }

    /// Surface §1 and §7: the agent first; let go of the controller before it opens it.
    private func modeChanged(_ mode: SurfaceClient.Mode) {
        log.info("superficie: \(String(describing: mode), privacy: .public)")
        surfaceMode = mode
        switch mode {
        case .agent: closeConnection()
        case .waiting: break
        case .direct: pages = []; if file.enabled { open() } else { portName = nil; profile = nil; sources = [] }
        }
    }

    /// In agent mode the map and the rows show the device the agent opened that Stalker has a map for.
    private func agentDevices(_ devices: [SurfaceClient.Device]) {
        for device in devices {
            log.info("aparato · \(device.device, privacy: .public) \(device.port, privacy: .public) perfil \(device.profile ?? "—", privacy: .public) modeOK \(device.modeOK, privacy: .public)")
        }
        guard agentMode else { return }
        let found = devices.first { device in file.devices.contains { $0.matches(port: device.port) } } ?? devices.first
        portName = found?.port
        profile = found?.profile.flatMap { id in profiles.first { $0.id == id } }
            ?? found.flatMap { device in profiles.first { $0.matches(port: device.port) } }
        sources = devices.map(\.port)
        refresh()
    }

    /// Call when Stalker comes to the front: the page follows it (surface §5), and it is no longer hidden.
    func focus() { guard !leaving else { return }; hidden = false; surface?.focus() }

    /// Surface §7.1 and §12.3: Stalker opened hidden by the suite page, to receive an action, says so (in `hello`,
    /// or at once if already connected) and does not take the page. Closing a window never sends it: Stalker's
    /// actions serve without one (the exception of §7.1), so it keeps the page in the menu bar.
    private var hidden = false
    func startedHidden() {
        guard !hidden else { return }
        hidden = true
        surface?.setHidden(true)
    }

    private func catalogItems() -> [SurfaceClient.Item] {
        guard let context = context?() else { return [] }
        return StalkerAction.catalog(lights: context.lights != nil).map { action in
            SurfaceClient.Item(id: action.id, title: action.title, group: action.group,
                               kind: action.kind == .continuous ? .continuous : .trigger,
                               color: ActionContext.defaultColor(action.id),
                               arguments: context.arguments(action).compactMap { $0 }.map { ($0, argumentTitle(action, $0)) },
                               momentary: action.momentary)
        }
    }

    private func surfaceStates() -> [SurfaceClient.State] {
        guard let context = context?() else { return [] }
        return StalkerAction.catalog(lights: context.lights != nil).flatMap { action -> [SurfaceClient.State] in
            let arguments = context.arguments(action)
            return arguments.map { argument in
                SurfaceClient.State(action.id, argument: argument, context.state(action.id, argument: argument),
                                    light: context.requestedLight(action.id, argument: argument))
            }
        }
    }

    private var writable = true

    // MARK: - On and off

    var enabled: Bool { file.enabled }

    func setEnabled(_ on: Bool) {
        guard on != file.enabled else { return }
        file.enabled = on
        save()
        if on {
            leaving = false
            // Connected only for the suite page: say hello again, now with a map (and in direct mode first if
            // there is no device yet, to find it).
            if let surface { surface.stop(); self.surface = nil; surfaceMode = nil; pages = [] }
            engage()
        } else {
            leave { [weak self] in self?.leaving = false; self?.linkSuite() }
        }
    }

    private func open() {
        guard connection == nil, opensMIDI, !leaving else { return }
        let connection = MIDIConnection(name: "Stalker")
        connection.choose = { [weak self] names in self?.choose(names) }
        connection.onChange = { [weak self] port in self?.connected(port) }
        connection.onMessage = { [weak self] message, ms in self?.received(message, atMS: ms) }
        self.connection = connection
        connection.open()
        if !connection.isOpen { problem = "No se pudo abrir CoreMIDI."; self.connection = nil }
    }

    private func closeConnection() {
        cancelLearning()
        if var board { connection?.send(board.darken()); self.board = board }
        stopBlink()
        connection?.close()
        connection = nil; board = nil; portName = nil; profile = nil; lastMessage = nil
    }

    /// Practices §7, on quit or when «Controles» goes off: every input closed (learning, the session's raw
    /// MIDI), then with the agent every action `off`, effects out, a moment and `bye`
    /// (`SurfaceClient.leave`); in direct mode everything dark and the same moment before closing CoreMIDI,
    /// so the last frame is not lost. `then` runs when it is safe to quit. From here on nothing more is sent.
    func leave(then: @escaping @MainActor () -> Void) {
        guard !leaving else { then(); return }
        leaving = true
        log.info("salir · modo \(self.surfaceMode.map { String(describing: $0) } ?? "apagado", privacy: .public)")
        cancelLearning()
        recordingRaw = false
        rawInput?.close(); rawInput = nil
        stopBlink()
        let finish: @MainActor () -> Void = { [weak self] in
            guard let self else { then(); return }
            self.surface = nil; self.surfaceMode = nil; self.pages = []
            self.connection?.close()
            self.connection = nil; self.board = nil; self.portName = nil; self.profile = nil; self.lastMessage = nil
            then()
        }
        if let surface {
            surface.leave(then: finish)
        } else if var board, let connection {
            connection.send(board.darken()); self.board = board
            Task { @MainActor in
                try? await Task.sleep(for: SurfaceClient.leaveDelay)
                finish()
            }
        } else {
            finish()
        }
    }

    /// The last word, from `applicationWillTerminate`: if `leave` did not run, at least `bye` and dark.
    func shutdown() {
        suiteWatch?.cancel(); suiteWatch = nil
        rawInput?.close(); rawInput = nil
        surface?.stop(); surface = nil
        closeConnection()
    }

    // MARK: - Device

    /// Which source to use: the first mapped device that is present, else one with a profile.
    private func choose(_ names: [String]) -> String? {
        sources = names
        for device in file.devices { if let name = names.first(where: device.matches) { return name } }
        return names.first { name in profiles.contains { $0.matches(port: name) } }
    }

    private func connected(_ port: MIDIConnection.Port?) {
        cancelLearning()
        stopBlink()
        guard let port else { portName = nil; profile = nil; board = nil; return }
        portName = port.name
        profile = device(for: port.name).profile.flatMap { id in profiles.first { $0.id == id } }
            ?? profiles.first { $0.matches(port: port.name) }
        if file.device(port: port.name) == nil { addDevice(port.name) }
        reader = MIDIReader(profile: profile)
        board = profile.map(MIDILightBoard.init)
        if var board {
            connection?.send(board.forget())
            self.board = board
        }
        refresh()
    }

    /// Uses this source from now on, with its factory map if it has a profile.
    func use(_ name: String) {
        if file.device(port: name) == nil { addDevice(name) }
        if let index = file.devices.firstIndex(where: { $0.matches(port: name) }), index > 0 {
            let device = file.devices.remove(at: index)
            file.devices.insert(device, at: 0)
            save()
        }
        connection?.rescan()
    }

    private func addDevice(_ name: String) {
        let presets = context?().presets ?? [], scenes = context?().scenes ?? []
        let device = profiles.first { $0.matches(port: name) }.map { ControllerFactory.device(for: $0, presets: presets, scenes: scenes) }
            ?? MIDIDeviceMap(match: name, profile: nil)
        file.devices.append(device)
        save()
        // Now there is a map: ask for the agent (surface §8).
        if file.enabled, surface == nil { startSurface() }
    }

    private func device(for port: String) -> MIDIDeviceMap { file.device(port: port) ?? MIDIDeviceMap(match: port, profile: nil) }

    var currentDevice: MIDIDeviceMap? { portName.flatMap(file.device) }

    func restoreFactory() {
        guard let portName, let index = file.devices.firstIndex(where: { $0.matches(port: portName) }) else { return }
        let presets = context?().presets ?? [], scenes = context?().scenes ?? []
        file.devices[index] = profile.map { ControllerFactory.device(for: $0, presets: presets, scenes: scenes) }
            ?? MIDIDeviceMap(match: portName, profile: nil)
        save(); refresh()
    }

    // MARK: - Input

    private func received(_ message: MIDIMessage, atMS ms: UInt64) {
        if settingsVisible { lastMessage = describe(message) }
        if recordingRaw, let port = portName { onRaw?(port, profile?.id, message, ms) }
        // With the agent, actions come from it; this input only learns.
        if agentMode {
            if case .baseline = learning { explorer.feed(atMS: ms, message) }
            if case .listening = learning { explorer.feed(atMS: ms, message) }
            return
        }
        switch learning {
        case .baseline, .listening:
            explorer.feed(atMS: ms, message)
            return
        case .found:
            return   // nothing fires until the person assigns or cancels
        case .idle:
            break
        }
        guard let device = currentDevice else { return }
        for reading in reader.read(message, atMS: ms) where reading.gesture == .press || reading.gesture == .release {
            let control = reading.control ?? MIDIAddress(reading.key).label
            guard let mapping = device.mapping(for: reading.key, profile: profile) else {
                if reading.gesture == .press { log.info("\(control, privacy: .public): sin acción") }
                continue
            }
            // A momentary action (hold to talk) hears the press as 1 and the release as 0, like through the agent.
            let momentary = StalkerAction.find(mapping.action)?.momentary == true
            guard reading.gesture == .press || momentary else { continue }
            let value: Double? = momentary ? (reading.gesture == .press ? 1 : 0) : nil
            let state = context?().state(mapping.action, argument: mapping.argument).rawValue ?? "?"
            log.info("\(control, privacy: .public) → \(mapping.action, privacy: .public) \(mapping.argument ?? "", privacy: .public) \(value.map { "= \($0)" } ?? "", privacy: .public) (\(state, privacy: .public))")
            perform?(mapping.action, mapping.argument, control, value)
        }
    }

    private func describe(_ message: MIDIMessage) -> String {
        let name = profile?.control(key: message.key)?.label
        return [name, message.key.label, "\(message.value)"].compactMap { $0 }.joined(separator: " · ")
    }

    /// While recording, the raw messages go to `onRaw`. In direct mode Stalker already reads the controller;
    /// with the agent it opens the input alone (CoreMIDI lets several apps read one controller), only for the
    /// recording, and closes it at the end.
    func recordRaw(_ on: Bool) {
        recordingRaw = on && file.enabled && !leaving
        if recordingRaw, opensMIDI, agentMode, rawInput == nil, learnInput == nil, let port = portName {
            let input = MIDIConnection(name: "Stalker · sesión")
            input.choose = { names in names.first { $0 == port } }
            input.onMessage = { [weak self] message, ms in
                guard let self, self.recordingRaw, let port = self.portName else { return }
                self.onRaw?(port, self.profile?.id, message, ms)
            }
            input.open()
            rawInput = input
        } else if !recordingRaw {
            rawInput?.close(); rawInput = nil
        }
    }

    func settingsBecameVisible() { settingsVisible = true }
    func settingsBecameHidden() { settingsVisible = false; lastMessage = nil; cancelLearning() }

    // MARK: - Lights

    /// Called whenever the app's state changes. Sends only what changed.
    func refresh() {
        guard !leaving else { return }
        if let surface {
            surface.setCatalog(catalogItems())
            surface.update(surfaceStates())
        }
        syncFavoriteLooks()
        guard let device = currentDevice, let context = context?() else { return }
        var lights: [String: MIDILight] = [:]
        for mapping in device.mappings {
            guard case .control(let id)? = mapping.target else { continue }
            lights[id] = context.light(mapping)
        }
        // Agent mode: the agent paints; the map in Settings still shows what Stalker asks for.
        guard var board else { if self.lights != lights { self.lights = lights }; return }
        connection?.send(board.update(lights))
        self.board = board
        if self.lights != lights { self.lights = lights }
        board.needsBlink ? startBlink() : stopBlink()
    }

    /// The favorite looks follow the person's favorites on their row of pads. Only with the agent's view of
    /// the lights: without it nothing is known, and the row is left as it is.
    private func syncFavoriteLooks() {
        guard writable, let view = context?().lights?.view else { return }
        let favorites = view.favorites.filter { view.look($0) != nil }
        var changed = false
        for index in file.devices.indices where ControllerFactory.syncFavoriteLooks(&file.devices[index], favorites: favorites) {
            changed = true
        }
        // The agent rereads the file by itself (surface §6).
        if changed { save() }
    }

    /// Every lit control for two seconds, then back to the app's state.
    func testLights() {
        guard !leaving, var board, let profile else { return }
        let colors = MIDIColor.allCases
        var lights: [String: MIDILight] = [:]
        for (index, control) in profile.controls.filter(profile.isLit).enumerated() { lights[control.id] = MIDILight(colors[index % colors.count]) }
        connection?.send(board.update(lights))
        self.board = board
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))
            self?.refresh()
        }
    }

    /// Only for profiles that cannot blink by themselves, and only while something blinks.
    private func startBlink() {
        guard blinkTimer == nil else { return }
        blinkTimer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.leaving, let board = self.board else { return }
                self.blinkPhase.toggle()
                self.connection?.send(board.blink(phase: self.blinkPhase))
            }
        }
    }

    private func stopBlink() { blinkTimer?.invalidate(); blinkTimer = nil; blinkPhase = true }

    // MARK: - Mapping

    func mapping(_ action: String, argument: String? = nil) -> MIDIMapping? {
        currentDevice?.mappings(action: action, argument: argument).first
    }

    func label(_ mapping: MIDIMapping) -> String {
        switch mapping.target {
        case .control(let id)?: return profile?.control(id)?.label ?? "\(id) · no disponible"
        case .address(let address)?: return address.label
        case nil: return "—"
        }
    }

    func remove(_ action: String, argument: String? = nil) {
        updateDevice { $0.remove(action: action, argument: argument) }
    }

    private func updateDevice(_ change: (inout MIDIDeviceMap) -> Void) {
        guard let portName, let index = file.devices.firstIndex(where: { $0.matches(port: portName) }) else { return }
        change(&file.devices[index])
        // The agent rereads the file by itself (surface §6).
        save(); refresh()
    }

    private func save() {
        guard writable else { return }
        do { try store.save(file) } catch { problem = "No se pudo guardar controllers.json. \(error.localizedDescription)" }
    }

    // MARK: - Learning (design §2.6)

    /// Direct mode, or with the agent by reading the input alone while learning.
    var canLearn: Bool { portName != nil && (connection != nil || surfaceMode == .agent) }

    func learn(_ action: String, argument: String? = nil) {
        guard canLearn else { return }
        if surfaceMode == .agent, opensMIDI, learnInput == nil, let port = portName {
            let input = MIDIConnection(name: "Stalker · aprender")
            input.choose = { names in names.first { $0 == port } }
            input.onMessage = { [weak self] message, ms in self?.received(message, atMS: ms) }
            input.open()   // never sends: the agent paints
            learnInput = input
        }
        explorer.clear()
        explorer.startBaseline(nowMS: MIDIConnection.nowMS(), lengthMS: 1500)
        learning = .baseline(action: action, argument: argument)
        learnStarted = Date()
        learnTimer?.invalidate()
        learnTimer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.pollLearning() }
        }
    }

    private func pollLearning() {
        let now = MIDIConnection.nowMS()
        if Date().timeIntervalSince(learnStarted) > 15 { cancelLearning(); return }
        switch learning {
        case .baseline(let action, let argument):
            if explorer.baselineLeftMS(nowMS: now) == nil { learning = .listening(action: action, argument: argument) }
        case .listening(let action, let argument):
            let want: MIDIWant = StalkerAction.find(action)?.kind == .continuous ? .continuous : .button
            guard let found = explorer.poll(nowMS: now, want: want) else { return }
            let control = profile?.control(key: found.key).map { profile!.primary($0) }
            let target: MIDITarget = control.map { .control($0.id) } ?? .address(MIDIAddress(found.key))
            let label = control.map { "\($0.label) · \(found.key.label)" } ?? found.key.label
            let displaced = currentDevice?.mappings.first { $0.target == target }
                .flatMap { $0.action == action && $0.argument == argument ? nil : $0 }
            learning = .found(action: action, argument: argument, target: target, label: label,
                              displaces: displaced.map { title($0.action, $0.argument) })
            learnTimer?.invalidate(); learnTimer = nil
            closeLearnInput()
        case .found, .idle:
            learnTimer?.invalidate(); learnTimer = nil
        }
    }

    func confirmLearning() {
        guard case .found(let action, let argument, let target, _, _) = learning else { return }
        updateDevice { device in
            device.assign(target, action: action, argument: argument)
            // A note is taken while recording, with another app in front: its control joins the recording zone.
            if action == StalkerAction.captureNote.id, case .control(let id) = target {
                ControllerFactory.addToRecordingZones(&device, control: id)
            }
        }
        learning = .idle
    }

    private func closeLearnInput() { learnInput?.close(); learnInput = nil }

    func cancelLearning() {
        closeLearnInput()
        learnTimer?.invalidate(); learnTimer = nil
        if learning != .idle { learning = .idle; explorer.clear() }
    }

    /// The action's title, with the preset's or the scene's name for `preset.select` and `scene.select`.
    var presetName: ((UUID) -> String?)?
    var sceneName: ((String) -> String?)?
    var lightsTitle: ((StalkerAction, String) -> String?)?
    func title(_ action: String, _ argument: String?) -> String {
        let base = StalkerAction.find(action)?.title ?? action
        guard let argument, let found = StalkerAction.find(action) else { return base }
        return "\(base): \(argumentTitle(found, argument))"
    }

    func argumentTitle(_ action: StalkerAction, _ argument: String) -> String {
        switch action.argument {
        case .preset?: UUID(uuidString: argument).flatMap { presetName?($0) } ?? "preset eliminado"
        case .scene?: sceneName?(argument) ?? "escena eliminada"
        case .look?, .lightTarget?, .lightStep?: lightsTitle?(action, argument) ?? argument
        case .noteMode?: NoteMode(rawValue: argument)?.title ?? argument
        case nil: argument
        }
    }
}

extension MIDIAddress {
    var label: String { key.label }
}
