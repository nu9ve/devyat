import Foundation
import Nu9veItems
import Nu9veJSON
import Testing
@testable import DevyatCore

/// What the app wrote when it was called Stalker keeps opening, and comes along once.
private struct Home {
    let root: URL
    let paths: DevyatPaths
    init() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("devyat-former-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        paths = DevyatPaths(environment: [DevyatPaths.qaVariable: root.path])
    }
    func write(_ text: String, _ path: String) throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
    }
    func read(_ path: String) -> String? { try? String(contentsOf: root.appendingPathComponent(path), encoding: .utf8) }
    func exists(_ path: String) -> Bool { FileManager.default.fileExists(atPath: root.appendingPathComponent(path).path) }
    func remove() { try? FileManager.default.removeItem(at: root) }
}

private let support = "Library/Application Support/"

@Test func formerSettingsComeAlongOnceAndTheOriginalStays() throws {
    let home = try Home(); defer { home.remove() }
    var library = PresetLibrary(outputDirectory: home.paths.formerLibrary.path)
    library.lastCountry = "MX"
    try PresetStore(url: home.paths.formerSupport.appendingPathComponent("presets.json")).save(library)
    try LibraryPointer.publish(path: home.paths.formerLibrary.path, alsoPrevious: ["/Users/someone/Downloads"],
                               to: home.paths.formerSupport.appendingPathComponent("library.json"))
    let former = home.root.path + "/" + support + "Stalker/library.json"
    let old = try #require(home.read(support + "Stalker/library.json")).replacingOccurrences(of: "devyat-library/1", with: "stalker-library/1")
    try Data(old.utf8).write(to: URL(fileURLWithPath: former))
    try home.write("{}", support + "Stalker/scenes.json")
    try home.write("journal", support + "Stalker/retitle/a.json")
    try home.write("app", support + "Stalker/app-backups/Stalker.app/x")
    try home.write("{\"enabled\":true}", support + "nu9ve/controllers/_/stalker.json")
    try home.write("{\"speech.language\":\"en\"}", support + "nu9ve/settings/apps/stalker.json")
    try home.write("{}", "Movies/Stalker/Samples/samples.json")
    try home.write("{\"app\":\"stalker\",\"looks\":[]}", support + "nu9ve/lights/stalker.json")

    #expect(FormerData.adopt(paths: home.paths, environment: [:]).isEmpty)
    #expect(home.exists(support + "devyat/scenes.json") && home.exists(support + "devyat/retitle/a.json"))
    #expect(!home.exists(support + "devyat/app-backups") && !home.exists(support + "devyat/library.json.lock"))
    #expect(home.read(support + "nu9ve/controllers/_/devyat.json") == "{\"enabled\":true}")
    #expect(home.read(support + "nu9ve/settings/apps/devyat.json") == "{\"speech.language\":\"en\"}")
    #expect(home.exists("Movies/devyat/Samples/samples.json"))
    #expect(home.read(support + "nu9ve/lights/devyat.json") == "{\"app\":\"devyat\",\"looks\":[]}")
    #expect(home.exists(support + "Stalker/presets.json") && home.exists(support + "nu9ve/controllers/_/stalker.json"))

    // The default library moves to the new default; the former one stays among the earlier folders.
    let moved = try PresetStore(url: home.paths.presets).load(defaultOutput: home.paths.defaultLibrary.path,
                                                              legacyDefaultOutputs: [home.paths.formerLibrary.path])
    #expect(moved.outputDirectory == home.paths.defaultLibrary.path && moved.lastCountry == "MX")
    #expect(moved.movedFromOutput == home.paths.formerLibrary.path)
    let pointer = try LibraryPointer.publish(path: moved.outputDirectory, alsoPrevious: [home.paths.formerLibrary.path],
                                             to: home.paths.libraryPointer)
    #expect(pointer.schema == "devyat-library/1")
    #expect(pointer.previous == [home.paths.formerLibrary.path, "/Users/someone/Downloads"])

    // A second launch changes nothing.
    try home.write("mine", support + "devyat/scenes.json")
    #expect(FormerData.adopt(paths: home.paths, environment: [:]).isEmpty)
    #expect(home.read(support + "devyat/scenes.json") == "mine")
}

@Test func aNewInstallAdoptsNothing() throws {
    let home = try Home(); defer { home.remove() }
    #expect(FormerData.adopt(paths: home.paths, environment: [:]).isEmpty)
    #expect(try FileManager.default.contentsOfDirectory(atPath: home.root.path).isEmpty)
}

@Test func formerPreferencesComeAlongOnce() throws {
    let name = "devyat-former-\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    defaults.set("mine", forKey: "settingsSection")
    let former: [String: Any] = ["settingsSection": "input", "agents.notesText": true, "NSWindow Frame StalkerScene": "1 2 3 4"]
    FormerData.adoptDefaults(former, into: defaults)
    #expect(defaults.string(forKey: "settingsSection") == "mine")
    #expect(defaults.bool(forKey: "agents.notesText"))
    #expect(defaults.string(forKey: "NSWindow Frame DevyatScene") == "1 2 3 4")
    defaults.removeObject(forKey: "agents.notesText")
    FormerData.adoptDefaults(former, into: defaults)
    #expect(!defaults.bool(forKey: "agents.notesText"))
}

@Test func theFormerRecordGoesOnlyWhenItsAppIsGone() throws {
    let home = try Home(); defer { home.remove() }
    let environment = ["NU9VE_INSTALLED_DIR": home.root.appendingPathComponent("installed").path]
    func plist(_ id: String) -> String {
        "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>\(id)</string></dict></plist>"
    }
    try home.write("{\"bundle\":\"\(home.root.path)/devyat.app\"}", "installed/stalker.json")
    try home.write(plist(FormerData.bundleID), "devyat.app/Contents/Info.plist")
    FormerData.retireRecord(environment: environment)
    #expect(home.exists("installed/stalker.json"))
    try home.write(plist("app.nu9ve.devyat"), "devyat.app/Contents/Info.plist")
    FormerData.retireRecord(environment: environment)
    #expect(!home.exists("installed/stalker.json"))
}

@Test func formerNotesAreReadEditedAndDeletedWhereTheyAre() throws {
    let home = try Home(); defer { home.remove() }
    let notes = try #require(VoiceNotes(paths: home.paths, library: home.paths.defaultLibrary, environment: [:]))
    let former = try ItemsWriter(root: notes.itemsRoot, app: "stalker")
        .create(kind: "note", fields: ["privacy": "personal", "text": "Tarea: revisar", "body": ["input": "typed"]])
    let old = try #require(former["id"]?.stringValue)
    let new = try notes.begin(trigger: "hotkey", during: nil)
    #expect(Set(notes.recent().map(\.id)) == [old, new])
    try home.write("audio", "Movies/Stalker/Notes/\(old)/audio.m4a")
    #expect(notes.folder(old).path == home.root.path + "/Movies/Stalker/Notes/" + old)
    #expect(notes.folder(new).path == home.root.path + "/Movies/devyat/Notes/" + new)

    #expect(try notes.route(id: old, vocabulary: .standard(apps: [], projects: [], custom: ""))?.changed == true)
    #expect(Items.readApp(root: notes.itemsRoot, app: "stalker").items[old]?["tags"] == ["tipo:tarea"])
    #expect(Items.readApp(root: notes.itemsRoot, app: "devyat").items.keys.sorted() == [new])
    try FileManager.default.removeItem(at: notes.folder(old))
    try notes.delete(id: old)
    #expect(notes.recent().map(\.id) == [new])
}

@Test func formerSessionsOpenAndKeepTheirNameWhenTheProjectChanges() throws {
    let home = try Home(); defer { home.remove() }
    var manifest = SessionManifest(preset: RecordingPreset(), screens: [ScreenTarget(label: "Pantalla", width: 1920, height: 1080,
        geometry: ScreenGeometry(displayUUID: nil, x: 0, y: 0, width: 1920, height: 1080, pointPixelScale: 1))], source: "test")
    #expect(manifest.producer == "devyat")
    manifest.producer = "stalker"
    try manifest.validate()
    manifest.producer = "obs"
    #expect(throws: (any Error).self) { try manifest.validate() }

    try home.write("{", "Movies/Stalker/Stalker_2026-12-28_12-17-52.stalker/manifest.json")
    #expect(try SessionFiles.unfinished(in: home.paths.formerLibrary).count == 1)
    #expect(CaptureNames.isSchema("stalker-events/1", "events/1") && !CaptureNames.isSchema("stalker-events/2", "events/1"))

    let project = SessionProject(name: "nuevo", country: "MX")
    func name(_ producer: String) -> String? {
        MediaNaming.bundleName(createdAt: Date(timeIntervalSince1970: 0), duration: nil, project: project,
                               timeZone: TimeZone(identifier: "UTC")!, producer: producer)
    }
    #expect(name("stalker") == "70JAN01-000000_STALKER_00-00_MX-NUEVO[].stalker")
    #expect(name("devyat") == "70JAN01-000000_DEVYAT_00-00_MX-NUEVO[].devyat")
}
