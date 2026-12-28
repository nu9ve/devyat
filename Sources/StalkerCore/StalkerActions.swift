import Foundation
import Nu9veCommands
import Nu9veLights
import Nu9veMIDI
import Nu9veScene

// What Stalker does from a menu, a shortcut or a controller. The controller itself (reading, maps,
// lights) is `Nu9veMIDI`; this file is Stalker's catalog (nu9ve-interaction-v1 §1, in the shape of
// nu9ve-commands-v1 §1) and how each command shows its state.

public struct StalkerAction: Identifiable, Hashable, Sendable {
    public enum Kind: String, Sendable { case trigger, continuous }
    /// nu9ve-commands-v1 §1 (MCP v1 §2), the core's. `edit` only for what Stalker can take back by choosing again.
    public typealias Level = CommandLevel
    /// Stable: never changes nor is reused (`recording.toggle`). Maps, scene events and flows name it.
    public let id: String
    public let title: String
    public let group: String
    public let kind: Kind
    public let level: Level
    /// What fits on a keycap or a pad label.
    public let short: String?
    /// Only to show; the shortcut itself lives where it is registered.
    public let keys: String?
    /// What a command's argument names, when it takes one.
    public enum Argument: Sendable { case preset, scene, look, lightTarget, lightStep, noteMode }
    /// `preset.select` takes the preset's UUID; `scene.select`, the scene's id; `lights.look.select`, a look
    /// (`relax` or `relax/slow`); `lights.toggle`, a target; `lights.brightness`, a target and a direction
    /// (`LightsArgument`).
    public let argument: Argument?
    public var takesArgument: Bool { argument != nil }
    /// Surface §4: the agent sends `value` 1 on press and 0 on release (hold to talk).
    public let momentary: Bool

    public init(id: String, title: String, group: String, kind: Kind = .trigger, level: Level,
                short: String? = nil, keys: String? = nil, argument: Argument? = nil, momentary: Bool = false) {
        self.id = id; self.title = title; self.group = group; self.kind = kind; self.level = level
        self.short = short; self.keys = keys; self.argument = argument; self.momentary = momentary
    }

    // Starting a capture is work outside the app (screen, microphone, files): `act`, not irreversible.
    public static let toggleRecording = StalkerAction(id: "recording.toggle", title: "Grabar o detener", group: "Grabación",
                                                      level: .act, short: "Grabar", keys: "⌘⇧9")
    // A marker is written into the session and Stalker has no undo for it.
    public static let marker = StalkerAction(id: "recording.marker", title: "Marcador", group: "Grabación",
                                             level: .act, short: "Marca")
    public static let selectPreset = StalkerAction(id: "preset.select", title: "Elegir preset", group: "Presets",
                                                   level: .edit, short: "Preset", argument: .preset)
    public static let nextPreset = StalkerAction(id: "preset.next", title: "Preset siguiente", group: "Presets",
                                                 level: .edit, short: "→")
    public static let previousPreset = StalkerAction(id: "preset.previous", title: "Preset anterior", group: "Presets",
                                                     level: .edit, short: "←")

    // The scene (E1a). Showing a scene is `show`: nothing is written outside the session's own log.
    public static let sceneWindow = StalkerAction(id: "scene.window.toggle", title: "Ventana de escena", group: "Escena",
                                                  level: .show, short: "Escena", keys: "⌘⇧0")
    public static let selectScene = StalkerAction(id: "scene.select", title: "Escena", group: "Escena",
                                                  level: .show, short: "Escena", argument: .scene)
    public static let togglePiP = StalkerAction(id: "scene.pip.toggle", title: "Mostrar u ocultar PiP", group: "Escena",
                                                level: .show, short: "PiP")
    public static let nextPiPCorner = StalkerAction(id: "scene.pip.corner.next", title: "PiP a la esquina siguiente", group: "Escena",
                                                    level: .show, short: "Esquina")

    // The suite's lights (L1, nu9ve-lights-v1), through the agent. They change the room: `act`.
    public static let selectLook = StalkerAction(id: "lights.look.select", title: "Poner un look", group: "Luces",
                                                 level: .act, short: "Look", argument: .look)
    public static let toggleLights = StalkerAction(id: "lights.toggle", title: "Prender o apagar", group: "Luces",
                                                   level: .act, short: "Luz", argument: .lightTarget)
    public static let lightsBrightness = StalkerAction(id: "lights.brightness", title: "Brillo por pasos", group: "Luces",
                                                       level: .act, short: "Brillo", argument: .lightStep)

    // A voice note (N0): it records the microphone and writes an element, so `act`. One command in two forms,
    // its argument (`NoteMode`): `toggle` starts and stops with one press each; `hold` records while held.
    public static let captureNote = StalkerAction(id: "notes.capture", title: "Nota de voz", group: "Notas",
                                                  level: .act, short: "Nota", keys: "⌘⇧8", argument: .noteMode,
                                                  momentary: true)

    /// The catalog, in the order Settings shows it.
    public static let catalog: [StalkerAction] = [toggleRecording, marker, selectPreset, nextPreset, previousPreset,
                                                  sceneWindow, selectScene, togglePiP, nextPiPCorner,
                                                  captureNote,
                                                  selectLook, toggleLights, lightsBrightness]

    public var isLights: Bool { group == "Luces" }

    /// What is offered now: the lights actions only while the agent serves lights (contract §8).
    public static func catalog(lights: Bool) -> [StalkerAction] { lights ? catalog : catalog.filter { !$0.isLights } }

    public static func find(_ id: String) -> StalkerAction? { catalog.first { $0.id == id } }

    /// This action as an entry of nu9ve-commands-v1 §1, with its named arguments when it takes them.
    public func command(arguments: [CommandArgument]? = nil) -> Command {
        Command(id: id, title: title, group: group, kind: kind == .continuous ? .continuous : .trigger, level: level,
                short: short, keys: keys, arguments: arguments)
    }

    /// nu9ve-commands-v1 §2: the catalog (`Nu9veCommands`), with the presets as the named arguments of
    /// `preset.select`. Stalker has no engine method for them yet, so no command has `run` or `mcp`: the
    /// catalog says what exists. `revision` is the core's, and changes whenever the catalog does.
    public static func commandsCatalog(presets: [(id: UUID, name: String)], scenes: [(id: String, name: String)] = [],
                                       lights: LightsSnapshot? = nil) -> CommandCatalog {
        func named(_ value: String, _ title: String) -> CommandArgument {
            CommandArgument(value: value, title: title.isEmpty ? value : String(title.prefix(120)))
        }
        let commands = catalog(lights: lights != nil).map { action -> Command in
            switch action.argument {
            case .preset?:
                return action.command(arguments: presets.prefix(128).map { named($0.id.uuidString, $0.name) })
            case .scene?:
                return action.command(arguments: scenes.prefix(128).map { named($0.id, $0.name) })
            case .noteMode?:
                return action.command(arguments: NoteMode.allCases.map { named($0.rawValue, $0.title) })
            case .look?, .lightTarget?, .lightStep?:
                let context = ActionContext(recording: .idle, canRecord: true, presets: [], selectedPreset: UUID(), lights: lights)
                return action.command(arguments: context.arguments(action).compactMap { $0 }.prefix(128).map { value in
                    named(value, lights?.argumentTitle(action, value) ?? value)
                })
            case nil:
                return action.command()
            }
        }
        return CommandCatalog(commands: commands)
    }

    /// The catalog as the data of a `commands` reply.
    public static func commandsDocument(presets: [(id: UUID, name: String)], scenes: [(id: String, name: String)] = [],
                                        lights: LightsSnapshot? = nil) -> Data {
        (try? commandsCatalog(presets: presets, scenes: scenes, lights: lights).encoded()) ?? Data()
    }
}

/// nu9ve-surface-v1 §3: the core's states, so the agent and the direct mode read the same.
public typealias ActionState = MIDIActionState

extension MIDIActionState {
    public var title: String {
        switch self {
        case .off: "No disponible"
        case .available: "Disponible"
        case .active: "Activo"
        case .warning: "En curso"
        }
    }
}

/// What the actions' states depend on, taken from the app at one moment.
public struct ActionContext: Equatable, Sendable {
    public enum Recording: Sendable { case idle, countdown, preparing, recording, stopping }
    public var recording: Recording
    public var canRecord: Bool
    public var presets: [UUID]
    public var selectedPreset: UUID
    /// Waiting for a second press to record with low space.
    public var confirming: Bool
    /// The scene (E1a): ids in order, the active one, whether its window shows and its PiP.
    public var scenes: [String]
    public var selectedScene: String?
    public var sceneWindowOpen: Bool
    /// The active scene has a PiP layer, and whether it shows.
    public var pip: Bool?
    /// The suite's lights; nil when the agent does not serve them (the lights actions are off).
    public var lights: LightsSnapshot?
    /// Voice notes (N0): whether they can be taken (a library and the microphone) and the one being taken.
    public var notes: NotesState

    public enum NotesState: Equatable, Sendable {
        /// No library to write to, or the microphone is denied.
        case unavailable
        case idle
        /// Taking a note, started in this form.
        case capturing(NoteMode)
        /// Saving the last one: a new note waits.
        case saving
    }

    public init(recording: Recording, canRecord: Bool, presets: [UUID], selectedPreset: UUID, confirming: Bool = false,
                scenes: [String] = [], selectedScene: String? = nil, sceneWindowOpen: Bool = false, pip: Bool? = nil,
                lights: LightsSnapshot? = nil, notes: NotesState = .idle) {
        self.recording = recording; self.canRecord = canRecord; self.presets = presets; self.selectedPreset = selectedPreset
        self.confirming = confirming
        self.scenes = scenes; self.selectedScene = selectedScene; self.sceneWindowOpen = sceneWindowOpen; self.pip = pip
        self.lights = lights; self.notes = notes
    }

    /// The arguments a command is offered with: presets or scenes, or one without.
    public func arguments(_ action: StalkerAction) -> [String?] {
        switch action.argument {
        case .preset?: presets.map { $0.uuidString }
        case .scene?: scenes
        case .look?: lights?.looks.map(\.id) ?? []
        case .lightTarget?: lights?.targets.map(\.id) ?? []
        case .lightStep?: lights?.targets.flatMap { [LightsArgument.step($0.id, up: true), LightsArgument.step($0.id, up: false)] } ?? []
        case .noteMode?: NoteMode.allCases.map(\.rawValue)
        case nil: [nil]
        }
    }

    public func state(_ action: String, argument: String? = nil) -> ActionState {
        let idle = recording == .idle
        switch action {
        case StalkerAction.toggleRecording.id:
            if !canRecord { return .off }
            switch recording {
            case .idle: return confirming ? .warning : .available
            case .recording: return .active
            case .countdown, .preparing, .stopping: return .warning
            }
        case StalkerAction.marker.id:
            return recording == .recording ? .available : .off
        case StalkerAction.selectPreset.id:
            guard let id = argument.flatMap(UUID.init(uuidString:)), presets.contains(id) else { return .off }
            if id == selectedPreset { return .active }
            return idle ? .available : .off
        case StalkerAction.nextPreset.id, StalkerAction.previousPreset.id:
            return idle && presets.count > 1 ? .available : .off
        case StalkerAction.sceneWindow.id:
            return sceneWindowOpen ? .active : .available
        case StalkerAction.selectScene.id:
            guard let argument, scenes.contains(argument) else { return .off }
            return argument == selectedScene ? .active : .available
        case StalkerAction.togglePiP.id:
            guard let pip else { return .off }
            return pip ? .active : .available
        case StalkerAction.nextPiPCorner.id:
            return pip == true ? .available : .off
        case StalkerAction.selectLook.id:
            guard let lights, let argument, let (look, _) = LightsArgument.look(argument), lights.view?.look(look) != nil else { return .off }
            return lights.lastLook == look ? .active : .available
        case StalkerAction.toggleLights.id:
            guard let lights, let argument, lights.isReachable(argument) else { return .off }
            return lights.isOn(argument) ? .active : .available
        case StalkerAction.lightsBrightness.id:
            guard let lights, let argument, let (target, _) = LightsArgument.step(argument), lights.isReachable(target) else { return .off }
            return .available
        case StalkerAction.captureNote.id:
            guard argument.map({ NoteMode(rawValue: $0) != nil }) ?? true else { return .off }
            switch notes {
            case .unavailable: return .off
            case .idle: return .available
            case .capturing: return .active
            case .saving: return .warning
            }
        default:
            return .off
        }
    }

    /// The light Stalker asks for, beyond surface §3's default for the state: a recording breathes.
    public func requestedLight(_ action: String, argument: String? = nil) -> MIDILight? {
        // The lights paint with their real color (the look's, or what the target shows), also through the agent.
        if let real = realColor(action, argument: argument) {
            return exact(MIDILight.forState(state(action, argument: argument), color: real), action, argument)
        }
        guard action == StalkerAction.toggleRecording.id || action == StalkerAction.captureNote.id,
              state(action, argument: argument) == .active else { return nil }
        return MIDILight(Self.defaultColor(action), motion: .pulse)
    }

    /// The light for a mapping: the action's color, dim while available, moving while it runs.
    public func light(_ mapping: MIDIMapping) -> MIDILight {
        let color = realColor(mapping.action, argument: mapping.argument) ?? mapping.color ?? Self.defaultColor(mapping.action)
        switch state(mapping.action, argument: mapping.argument) {
        case .off: return .off
        case .available: return exact(MIDILight(color, dim: true), mapping.action, mapping.argument)
        case .active:
            // A recording and a note being taken breathe; a chosen preset or scene is simply lit, the group shows which.
            let breathes = mapping.action == StalkerAction.toggleRecording.id || mapping.action == StalkerAction.captureNote.id
            return exact(MIDILight(color, motion: breathes ? .pulse : .solid), mapping.action, mapping.argument)
        case .warning: return MIDILight(.orange, motion: .flash)
        }
    }

    /// Map §2 and surface §4: the lights' exact color goes in `rgb`, next to the closest of the nine in `color`
    /// (a profile without `feedback.rgb`, or an agent before 0.4.1, shows `color`). Only on a lit pad in the
    /// lights' own color: off and the orange warning carry none.
    private func exact(_ light: MIDILight, _ action: String, _ argument: String?) -> MIDILight {
        guard !light.isOff, light.color != .orange || light.motion != .flash,
              let hex = realHex(action, argument: argument), let rgb = MIDILight.RGB(hex: hex.lowercased()) else { return light }
        var out = light
        out.rgb = rgb
        return out
    }

    /// The lights' own color for a pad (L1-Stalker): the look's `color`, or the target's `preview` while it
    /// is lit. nil: the mapping's color or the action's.
    public func realColor(_ action: String, argument: String?) -> MIDIColor? {
        realHex(action, argument: argument).flatMap(LightColor.nearest)
    }

    /// `#rrggbb` of the look (its `color`) or of what the target shows (`preview`); nil otherwise.
    public func realHex(_ action: String, argument: String?) -> String? {
        guard let lights, let argument else { return nil }
        switch action {
        case StalkerAction.selectLook.id:
            guard let (id, _) = LightsArgument.look(argument), let look = lights.view?.look(id) else { return nil }
            return look.color
        case StalkerAction.toggleLights.id:
            return lights.preview(argument)
        case StalkerAction.lightsBrightness.id:
            return LightsArgument.step(argument).flatMap { lights.preview($0.target) }
        default:
            return nil
        }
    }

    public static func defaultColor(_ action: String) -> MIDIColor {
        switch action {
        case StalkerAction.toggleRecording.id: .red
        case StalkerAction.marker.id: .yellow
        case StalkerAction.selectPreset.id: .green
        case StalkerAction.selectScene.id, StalkerAction.sceneWindow.id: .blue
        case StalkerAction.togglePiP.id, StalkerAction.nextPiPCorner.id: .purple
        case StalkerAction.captureNote.id: .cyan
        case StalkerAction.selectLook.id, StalkerAction.toggleLights.id, StalkerAction.lightsBrightness.id: .yellow
        default: .white
        }
    }
}

/// Factory maps for the controllers that have a profile (design §2.3).
public enum ControllerFactory {
    /// Surface §5: while Stalker records, its record and marker controls stay Stalker's with another app
    /// in front.
    public static func defaultZones(profile: String) -> [MIDIZone]? {
        switch profile {
        case "novation-launchpad-pro": [MIDIZone(when: .recording, controls: ["left-8", "left-2", "left-5"])]
        case "pioneer-ddj-sb": [MIDIZone(when: .recording, controls: ["deck-1-play-pause", "deck-1-cue"])]
        default: nil
        }
    }

    /// A map from before zones (M0, build 12) gets the factory zones once. `zones: []` is the person's
    /// choice and stays. Returns whether anything changed.
    @discardableResult
    public static func addMissingZones(_ file: inout MIDIMapFile) -> Bool {
        var changed = false
        for index in file.devices.indices where file.devices[index].zones == nil {
            if let profile = file.devices[index].profile, let zones = defaultZones(profile: profile) {
                file.devices[index].zones = zones
                changed = true
            }
        }
        return changed
    }

    /// The row the favorite looks go to by themselves (decision of 2026-12-04; the second row, 2026-12-07):
    /// the scenes keep the bottom one.
    public static func favoriteLooksRow(profile: String?) -> [String]? {
        switch profile {
        case "novation-launchpad-pro": (1...8).map { "pad-2-\($0)" }
        default: nil
        }
    }

    /// A control learned for a voice note joins the device's `recording` zones (surface §5): notes are taken while
    /// recording, often with another app in front. Returns whether the map changed.
    @discardableResult
    public static func addToRecordingZones(_ device: inout MIDIDeviceMap, control: String) -> Bool {
        guard var zones = device.zones else { return false }
        var changed = false
        for index in zones.indices where zones[index].when == .recording && !zones[index].controls.contains(control) {
            zones[index].controls.append(control)
            changed = true
        }
        if changed { device.zones = zones }
        return changed
    }

    /// Puts the favorite looks, in order, on the free pads of their row. A pad that holds another action
    /// (learned or from the factory) keeps it and is skipped; a pad with a look follows the favorites, and
    /// one left over is cleared. Returns whether the map changed.
    @discardableResult
    public static func syncFavoriteLooks(_ device: inout MIDIDeviceMap, favorites: [String]) -> Bool {
        guard let row = favoriteLooksRow(profile: device.profile) else { return false }
        let look = StalkerAction.selectLook.id
        let before = device.mappings
        var remaining = favorites[...]
        for control in row {
            let current = device.mappings.first { $0.control == control }
            if let current, current.action != look { continue }
            if let next = remaining.popFirst() {
                if current?.argument != next { device.assign(.control(control), action: look, argument: next) }
            } else if current != nil {
                device.mappings.removeAll { $0.control == control }
            }
        }
        return device.mappings != before
    }

    public static func device(for profile: MIDIProfile, presets: [UUID], scenes: [String] = []) -> MIDIDeviceMap {
        var device = MIDIDeviceMap(match: profile.ports.first ?? profile.name, profile: profile.id)
        func set(_ control: String, _ action: StalkerAction, _ argument: String? = nil) {
            guard profile.control(control) != nil else { return }
            device.assign(.control(control), action: action.id, argument: argument)
        }
        switch profile.id {
        case "novation-launchpad-pro":
            // Edges for what exists today; the 64 pads stay free for scenes and effects (E1a, E2).
            set("left-8", .toggleRecording)          // Record
            set("left-2", .marker)                   // Click
            set("top-3", .previousPreset)            // ←
            set("top-4", .nextPreset)                // →
            for (index, id) in presets.prefix(8).enumerated() { set("right-\(index + 1)", .selectPreset, id.uuidString) }
            // The scene: its window on User, PiP on Double and Duplicate, the scenes on the bottom row.
            set("top-8", .sceneWindow)
            set("left-7", .togglePiP)
            set("left-6", .nextPiPCorner)
            // A voice note while held, on Quantise; it joins the recording zone, so it works with another app in front.
            set("left-5", .captureNote, NoteMode.hold.rawValue)
            for (index, id) in scenes.prefix(8).enumerated() { set("pad-1-\(index + 1)", .selectScene, id) }
            device.zones = defaultZones(profile: profile.id)
        case "pioneer-ddj-sb":
            set("deck-1-play-pause", .toggleRecording)
            set("deck-1-cue", .marker)
            for (index, id) in presets.prefix(4).enumerated() { set("deck-1-hot-cue-pad-\(index + 1)", .selectPreset, id.uuidString) }
            device.zones = defaultZones(profile: profile.id)
        default:
            break
        }
        return device
    }
}

/// Stalker's controller map. Surface §6: it lives with every app's map, in
/// `nu9ve/controllers/_/stalker.json` (`_`: Stalker runs without a person's profile), where the agent
/// reads it; direct mode reads the same file, so there is one truth. `NU9VE_CONTROLLERS_DIR` replaces the
/// folder, and QA mode keeps it in the QA root. The 0.5 build-12 file (`Stalker/controllers.json`) is
/// copied once and left as it was.
public struct ControllerStore: Sendable {
    public let url: URL
    public let legacy: URL?

    public init(paths: StalkerPaths = .current, environment: [String: String] = ProcessInfo.processInfo.environment) {
        let folder: URL
        if let over = environment["NU9VE_CONTROLLERS_DIR"], over.hasPrefix("/") {
            folder = URL(fileURLWithPath: over, isDirectory: true)
        } else {
            folder = paths.home.appendingPathComponent("Library/Application Support/nu9ve/controllers", isDirectory: true)
        }
        url = folder.appendingPathComponent("_/stalker.json")
        legacy = paths.support.appendingPathComponent("controllers.json")
    }

    public init(url: URL, legacy: URL? = nil) { self.url = url; self.legacy = legacy }

    /// A missing file is the default (off); an unreadable one is an error, so it is never overwritten blindly.
    public func load() throws -> MIDIMapFile {
        if FileManager.default.fileExists(atPath: url.path) { return try MIDIMapFile.decode(Data(contentsOf: url)) }
        if let legacy, FileManager.default.fileExists(atPath: legacy.path) {
            let file = try MIDIMapFile.decode(Data(contentsOf: legacy))
            try save(file)
            return file
        }
        return MIDIMapFile()
    }

    public func save(_ file: MIDIMapFile) throws {
        try Durable.makeDirectory(url.deletingLastPathComponent())
        try Durable.replace(url, with: file.encoded(), full: false)
    }
}
