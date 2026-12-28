import Foundation
import Nu9veMIDI
import Nu9veCommands
import Testing
@testable import StalkerCore

private let a = UUID(), b = UUID(), c = UUID()
private func context(_ recording: ActionContext.Recording, selected: UUID = a, canRecord: Bool = true) -> ActionContext {
    ActionContext(recording: recording, canRecord: canRecord, presets: [a, b, c], selectedPreset: selected)
}
private let launchpad = MIDIProfile.bundled().first { $0.id == "novation-launchpad-pro" }!

/// `python3 -I commands-examples.py --validate <catalog.json>`: exit 0 and the faces (§4) as JSON, or exit 1
/// with the problem on stderr.
func validatedFaces(_ document: Data, reference: URL) throws -> [String: Any] {
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-catalog-\(UUID().uuidString).json")
    try document.write(to: file)
    defer { try? FileManager.default.removeItem(at: file) }
    let process = Process()
    process.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
    process.arguments = ["-I", reference.path, "--validate", file.path]
    let output = Pipe(), errors = Pipe()
    process.standardOutput = output; process.standardError = errors
    try process.run()
    let data = output.fileHandleForReading.readDataToEndOfFile()
    let problem = String(decoding: errors.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
    process.waitUntilExit()
    #expect(process.terminationStatus == 0, "\(problem)")
    return try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
}

@Suite struct StalkerActions {
    @Test func catalogIDsAreUniqueAndStable() {
        let ids = StalkerAction.catalog.map(\.id)
        #expect(Set(ids).count == ids.count)
        #expect(ids == ["recording.toggle", "recording.marker", "preset.select", "preset.next", "preset.previous",
                        "scene.window.toggle", "scene.select", "scene.pip.toggle", "scene.pip.corner.next",
                        "notes.capture", "lights.look.select", "lights.toggle", "lights.brightness"])
        #expect(StalkerAction.catalog(lights: false).count == 10, "without the agent's lights, no lights actions")
    }

    @Test func everyCommandHasALevelAndAShortLabel() {
        #expect(StalkerAction.catalog.map(\.level) == [.act, .act, .edit, .edit, .edit, .show, .show, .show, .show, .act, .act, .act, .act])
        #expect(StalkerAction.catalog.allSatisfy { ($0.short?.count ?? 0) <= 24 })
    }

    /// nu9ve-commands-v1 §2: the catalog passes the core's reference (`catalog_problem`), and its surface face
    /// (§4) is what Stalker says in `hello`. Skipped without a Python 3.
    @Test(.enabled(if: FileManager.default.isExecutableFile(atPath: "/usr/bin/python3")))
    func catalogPassesTheCoreReference() throws {
        let document = StalkerAction.commandsDocument(presets: [(a, "Clean"), (b, "Multicam"), (c, "")],
                                                      scenes: [("pantalla", "Pantalla"), ("camara", "Cámara")])
        let reference = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("vendor/nu9ve-core/scripts/commands-examples.py")
        let faces = try validatedFaces(document, reference: reference)
        #expect((faces["mcp_tools"] as? [Any])?.isEmpty == true, "no command runs in an engine yet")
        let surface = try #require(faces["surface_catalog"] as? [[String: Any]])
        #expect(surface.map { $0["id"] as? String } == StalkerAction.catalog(lights: false).map(\.id))
        let presets = try #require(surface.first { $0["id"] as? String == "preset.select" }?["arguments"] as? [[String: String]])
        #expect(presets.map { $0["title"] } == ["Clean", "Multicam", c.uuidString])
        let scenes = try #require(surface.first { $0["id"] as? String == "scene.select" }?["arguments"] as? [[String: String]])
        #expect(scenes.map { $0["value"] } == ["pantalla", "camara"])
        // The revision follows the catalog: renaming a preset changes it.
        func revision(_ doc: Data) throws -> String? { (try JSONSerialization.jsonObject(with: doc) as? [String: Any])?["revision"] as? String }
        #expect(try revision(document) != revision(StalkerAction.commandsDocument(presets: [(a, "Otro"), (b, "Multicam"), (c, "")])))
    }

    /// The same check in Swift, without Python: `Nu9veCommands` finds no problem and reads back what it wrote.
    @Test func catalogPassesTheCoreValidator() throws {
        let catalog = StalkerAction.commandsCatalog(presets: [(a, "Clean"), (b, "")], scenes: [("pantalla", "Pantalla")])
        #expect(catalog.problem == nil)
        let read = try CommandCatalog(validating: try catalog.encoded())
        #expect(read == catalog)
        #expect(read.revision == CommandCatalog.revision(of: read.commands))
        #expect(read.commands.map(\.id) == StalkerAction.catalog(lights: false).map(\.id))
        #expect(read.commands.allSatisfy { $0.run == nil && !$0.offersMCP })
        #expect(read.commands.first { $0.id == "preset.select" }?.arguments?.map(\.title) == ["Clean", b.uuidString])
    }

    @Test func sceneCommandsFollowTheScene() {
        var context = context(.recording)
        context.scenes = ["pantalla", "camara"]; context.selectedScene = "camara"
        #expect(context.arguments(StalkerAction.selectScene) == ["pantalla", "camara"])
        #expect(context.state("scene.select", argument: "camara") == .active)
        #expect(context.state("scene.select", argument: "pantalla") == .available, "scenes change while recording")
        #expect(context.state("scene.select", argument: "gone") == .off)
        #expect(context.state("scene.window.toggle") == .available)
        context.sceneWindowOpen = true
        #expect(context.state("scene.window.toggle") == .active)
        #expect(context.state("scene.pip.toggle") == .off && context.state("scene.pip.corner.next") == .off, "no PiP in this scene")
        context.pip = false
        #expect(context.state("scene.pip.toggle") == .available && context.state("scene.pip.corner.next") == .off)
        context.pip = true
        #expect(context.state("scene.pip.toggle") == .active && context.state("scene.pip.corner.next") == .available)
    }

    @Test func theLaunchpadFactoryPutsScenesOnTheBottomRow() {
        let device = ControllerFactory.device(for: launchpad, presets: [a], scenes: ["pantalla", "pantalla-pip", "camara"])
        func action(_ control: String) -> (String, String?)? {
            device.mappings.first { $0.target == .control(control) }.map { ($0.action, $0.argument) }
        }
        #expect(action("pad-1-1")?.0 == "scene.select" && action("pad-1-1")?.1 == "pantalla")
        #expect(action("pad-1-3")?.1 == "camara" && action("pad-1-4") == nil)
        #expect(action("top-8")?.0 == "scene.window.toggle")
        #expect(action("left-7")?.0 == "scene.pip.toggle" && action("left-6")?.0 == "scene.pip.corner.next")
        #expect(action("top-5") == nil, "Session stays the agent's page control")
    }

    @Test func statesFollowTheRecording() {
        #expect(context(.idle).state("recording.toggle") == .available)
        #expect(context(.recording).state("recording.toggle") == .active)
        for busy in [ActionContext.Recording.countdown, .preparing, .stopping] { #expect(context(busy).state("recording.toggle") == .warning) }
        #expect(context(.idle, canRecord: false).state("recording.toggle") == .off)
        var confirming = context(.idle); confirming.confirming = true
        #expect(confirming.state("recording.toggle") == .warning, "low space: the button flashes until the second press")
        #expect(context(.idle).state("recording.marker") == .off)
        #expect(context(.recording).state("recording.marker") == .available)
        #expect(context(.idle).state("unknown.action") == .off)
    }

    @Test func presetsLightAsAGroup() {
        let idle = context(.idle, selected: b)
        #expect([a, b, c].map { idle.state("preset.select", argument: $0.uuidString) } == [.available, .active, .available])
        // Recording: only the chosen one stays lit, the others cannot be chosen.
        let recording = context(.recording, selected: b)
        #expect([a, b, c].map { recording.state("preset.select", argument: $0.uuidString) } == [.off, .active, .off])
        #expect(idle.state("preset.select", argument: UUID().uuidString) == .off, "a deleted preset")
        #expect(idle.light(MIDIMapping(.control("right-2"), action: "preset.select", argument: b.uuidString)) == MIDILight(.green))
        #expect(idle.light(MIDIMapping(.control("right-1"), action: "preset.select", argument: a.uuidString)) == MIDILight(.green, dim: true))
    }

    @Test func recordingBreathesAndBusyFlashes() {
        let record = MIDIMapping(.control("left-8"), action: "recording.toggle")
        #expect(context(.idle).light(record) == MIDILight(.red, dim: true))
        #expect(context(.recording).light(record) == MIDILight(.red, motion: .pulse))
        #expect(context(.stopping).light(record) == MIDILight(.orange, motion: .flash))
        var custom = record; custom.color = .blue
        #expect(context(.idle).light(custom) == MIDILight(.blue, dim: true))
    }

    @Test func theLaunchpadFactoryUsesTheEdgesAndLeavesThePads() {
        let device = ControllerFactory.device(for: launchpad, presets: [a, b, c])
        #expect(device.match == "Launchpad Pro Standalone Port" && device.profile == launchpad.id)
        #expect(device.mappings(action: "recording.toggle").first?.control == "left-8")
        #expect(device.mappings(action: "recording.marker").first?.control == "left-2")
        #expect([a, b, c].map { device.mappings(action: "preset.select", argument: $0.uuidString).first?.control } == ["right-1", "right-2", "right-3"])
        #expect(!device.mappings.contains { $0.control?.hasPrefix("pad-") == true })
        #expect(device.zones == [MIDIZone(when: .recording, controls: ["left-8", "left-2", "left-5"])],
                "Record, Click and the voice note stay Stalker's while it records")
        #expect(!device.mappings.contains { $0.control == launchpad.pageControl }, "the page control is the suite's")
        #expect(device.conflicts.isEmpty)
        // The DDJ-SB has a v1 profile: mappings, no lights.
        let ddj = MIDIProfile.bundled().first { $0.id == "pioneer-ddj-sb" }!
        #expect(ControllerFactory.device(for: ddj, presets: [a]).mappings.count == 3)
    }

    @Test func aMapFromBeforeZonesGetsThemOnceAndAnEmptyListStays() {
        var device = ControllerFactory.device(for: launchpad, presets: [a])
        device.zones = nil
        var mine = device; mine.match = "Otro"; mine.zones = []
        var file = MIDIMapFile(enabled: true, devices: [device, mine, MIDIDeviceMap(match: "V25", profile: nil)])
        #expect(ControllerFactory.addMissingZones(&file))
        #expect(file.devices[0].zones == ControllerFactory.defaultZones(profile: launchpad.id))
        #expect(file.devices[1].zones == [], "the person removed them")
        #expect(file.devices[2].zones == nil, "no profile, no factory zones")
        #expect(!ControllerFactory.addMissingZones(&file), "only once")
    }

    @Test func recordingAsksForABreathingLight() {
        #expect(context(.recording).requestedLight("recording.toggle") == MIDILight(.red, motion: .pulse))
        #expect(context(.idle).requestedLight("recording.toggle") == nil, "the agent's default for the state")
        #expect(context(.recording).requestedLight("recording.marker") == nil)
    }

    @Test func theMapMovesToTheSuiteFolderOnce() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-map-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let paths = StalkerPaths(environment: ["STALKER_QA_ROOT": root.path])
        let store = ControllerStore(paths: paths, environment: [:])
        #expect(store.url.path.hasSuffix("Library/Application Support/nu9ve/controllers/_/stalker.json"))
        #expect(store.url.path.hasPrefix(root.standardizedFileURL.path), "QA keeps it in the QA root")
        let old = MIDIMapFile(enabled: true, devices: [ControllerFactory.device(for: launchpad, presets: [a])])
        try FileManager.default.createDirectory(at: store.legacy!.deletingLastPathComponent(), withIntermediateDirectories: true)
        try old.encoded().write(to: store.legacy!)
        #expect(try store.load() == old)
        #expect(FileManager.default.fileExists(atPath: store.url.path), "copied to the suite folder")
        #expect(FileManager.default.fileExists(atPath: store.legacy!.path), "the old file is left as it was")
        let overridden = ControllerStore(paths: paths, environment: ["NU9VE_CONTROLLERS_DIR": "/tmp/maps"])
        #expect(overridden.url.path == "/tmp/maps/_/stalker.json")
    }

    @Test func theStoreKeepsTheMapAndAMissingFileIsOff() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-controllers-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = ControllerStore(url: folder.appendingPathComponent("controllers.json"))
        #expect(try store.load() == MIDIMapFile())
        #expect(try store.load().enabled == false)
        let file = MIDIMapFile(enabled: true, devices: [ControllerFactory.device(for: launchpad, presets: [a])])
        try store.save(file)
        #expect(try store.load() == file)
        try Data("{".utf8).write(to: store.url)
        #expect(throws: (any Error).self) { try store.load() }
    }


    @Test func markersAreOneLineEachWithSessionTime() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-scene-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let log = SceneEventLog(session: folder)
        try log.append(.init(t: 12_500_000, type: "marker", source: .midi, control: "left-2"))
        try log.append(.init(t: 13_000_000, type: "marker", source: .menu))
        log.close()
        let text = try String(contentsOf: folder.appendingPathComponent("scene.ndjson"), encoding: .utf8)
        #expect(text == """
            {"control":"left-2","source":"midi","t":12500000,"type":"marker"}
            {"source":"menu","t":13000000,"type":"marker"}

            """)
        #expect(log.count == 2)
    }
}

/// The favorite looks go by themselves to the second row of pads (decision of 2026-12-04, row of 2026-12-07).
@Test func favoriteLooksFollowTheSecondRow() {
    let look = StalkerAction.selectLook.id
    var device = ControllerFactory.device(for: launchpad, presets: [a], scenes: ["pantalla"])
    func row() -> [String?] { (1...8).map { i in device.mappings.first { $0.control == "pad-2-\(i)" }.map { "\($0.action) \($0.argument ?? "")" } } }

    #expect(ControllerFactory.syncFavoriteLooks(&device, favorites: ["calido", "frio"]))
    #expect(row() == ["\(look) calido", "\(look) frio", nil, nil, nil, nil, nil, nil])
    #expect(device.mappings.first { $0.control == "pad-1-1" }?.action == StalkerAction.selectScene.id, "the scenes keep the bottom row")
    #expect(!ControllerFactory.syncFavoriteLooks(&device, favorites: ["calido", "frio"]), "nothing to change")

    // A pad learned for another action keeps it; the favorites skip it.
    device.assign(.control("pad-2-2"), action: StalkerAction.marker.id)
    #expect(ControllerFactory.syncFavoriteLooks(&device, favorites: ["calido", "frio", "noche"]))
    #expect(row() == ["\(look) calido", "\(StalkerAction.marker.id) ", "\(look) frio", "\(look) noche", nil, nil, nil, nil])

    // A favorite taken away clears its pad; the order follows the favorites.
    #expect(ControllerFactory.syncFavoriteLooks(&device, favorites: ["noche"]))
    #expect(row() == ["\(look) noche", "\(StalkerAction.marker.id) ", nil, nil, nil, nil, nil, nil])

    // More than fit: the first ones.
    #expect(ControllerFactory.syncFavoriteLooks(&device, favorites: (1...10).map { "l\($0)" }))
    #expect(row().compactMap { $0 }.count == 8 && row()[7] == "\(look) l7")

    // A controller without a row for them is left alone.
    let ddj = MIDIProfile.bundled().first { $0.id == "pioneer-ddj-sb" }!
    var other = ControllerFactory.device(for: ddj, presets: [a])
    #expect(!ControllerFactory.syncFavoriteLooks(&other, favorites: ["calido"]))
}
