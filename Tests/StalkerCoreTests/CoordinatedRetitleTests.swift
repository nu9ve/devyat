import Foundation
import Darwin
import Testing
@testable import StalkerCore

private final class RetitleFixture {
    let root: URL
    let source: URL
    let state: URL
    let registry: URL
    let editor: URL
    let catalog: URL
    let fds: [Int32]
    var request: [String: Any]
    var data: Data { get throws { try CoordinatedRetitle.encode(request) } }
    var environment: [String: String] { ["NUUN_RETITLE_LOCK_FDS": fds.map(String.init).joined(separator: ",")] }
    init(version: Int = 3) throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("retitle-\(UUID())").resolvingSymlinksInPath()
        source = root.appendingPathComponent("original.stalker")
        state = root.appendingPathComponent("producer")
        registry = root.appendingPathComponent("library.json")
        catalog = root.appendingPathComponent("catalog")
        editor = root.appendingPathComponent("editor.lock")
        try FileManager.default.createDirectory(at: source.appendingPathComponent("sources"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: catalog, withIntermediateDirectories: true)
        fds = [editor, catalog.appendingPathComponent("writer.lock")].map { open($0.path, O_RDWR | O_CREAT, 0o600) }
        for fd in fds { guard fd >= 0, flock(fd, LOCK_EX | LOCK_NB) == 0 else { throw CocoaError(.fileWriteUnknown) } }
        let screen = ScreenTarget(label: "fixture", width: 1920, height: 1080,
            geometry: ScreenGeometry(displayUUID: nil, x: 0, y: 0, width: 1920, height: 1080, pointPixelScale: 1))
        var m = SessionManifest(preset: RecordingPreset(), screens: [screen], source: "fixture")
        m.schemaVersion = version; m.status = .completed; m.screenAudio = ScreenAudioAttachment(state: .noSamples)
        m.createdAt = ISO8601DateFormatter().date(from: "2026-10-28T17:00:00Z")!
        m.captureTimeZone = "America/Hermosillo"; m.epochWallClock = "2026-10-28T17:00:00.123Z"
        m.epoch = MediaTime(value: 9_000_000_000, timescale: 1_000_000)
        m.duration = MediaTime(value: 227_618_267_500, timescale: 1_000_000_000)
        if version < 3 {
            m.timeOrigin = nil
            m.tracks = [.screen, .systemAudio, .microphone].map { TrackManifest(kind: $0) }
        }
        var object = try CoordinatedRetitle.json(AtomicJSON.encode(m))
        object["futureOptional"] = ["integer": Int64.max, "nested": ["keep", "all"]] as [String: Any]
        let raw = try CoordinatedRetitle.encode(object)
        try raw.write(to: source.appendingPathComponent("manifest.json"))
        for name in ["screen.mov", "mic.wav", "sources/mic.mov", "sources/system.mov", "events.ndjson", "highlights.json"] {
            try Data((0..<2048).map { UInt8($0 % 256) }).write(to: source.appendingPathComponent(name))
        }
        try AtomicJSON.write(LibraryPointer(path: root.path, previous: [], updatedAt: Date()), to: registry)
        request = ["schema": CoordinatedRetitle.capability, "operation_id": UUID().uuidString.lowercased(),
                   "path": source.path, "session_id": m.sessionID.uuidString.lowercased(),
                   "expected_manifest_sha256": CoordinatedRetitle.sha256(raw),
                   "project": ["version": 1, "name": "nuevo", "country": "mx"], "catalog_id": catalog.path]
    }
    func run(_ action: String = "apply", checkpoint: (String) throws -> Void = { _ in }) throws -> CoordinatedRetitle.Result {
        let output = try CoordinatedRetitle.operate(action: action, data: data, state: state, registry: registry,
            environment: environment, editorLock: editor, checkpoint: checkpoint)
        return try JSONDecoder().decode(CoordinatedRetitle.Result.self, from: output)
    }
    func bytes(_ bundle: URL) throws -> [String: Data] {
        var result: [String: Data] = [:]
        for name in ["screen.mov", "mic.wav", "sources/mic.mov", "sources/system.mov", "events.ndjson", "highlights.json"] {
            result[name] = try Data(contentsOf: bundle.appendingPathComponent(name))
        }
        return result
    }
    deinit { for fd in fds { close(fd) }; try? FileManager.default.removeItem(at: root) }
}

@Test(arguments: [1, 2, 3]) func coordinatedRetitlePreservesOldAndOptionalFields(version: Int) throws {
    let f = try RetitleFixture(version: version)
    let bytes = try f.bytes(f.source)
    var before = try CoordinatedRetitle.json(Data(contentsOf: f.source.appendingPathComponent("manifest.json")))
    #expect(try f.run("status").status == "not_found")
    let applied = try f.run()
    let target = URL(fileURLWithPath: try #require(applied.path))
    #expect(applied.status == "applied")
    #expect(try f.bytes(target) == bytes)
    before["project"] = f.request["project"]
    #expect(try CoordinatedRetitle.encode(before) == CoordinatedRetitle.encode(CoordinatedRetitle.json(Data(contentsOf: target.appendingPathComponent("manifest.json")))))
    #expect(try f.run("status") == applied)
    #expect(try f.run() == applied)
    let registry = try AtomicJSON.read(LibraryPointer.self, from: f.registry)
    #expect(registry.recentSession?.path == target.path)
    f.request["extraUnknownRequestField"] = true
    #expect(throws: (any Error).self) { try f.run("status") }
}

@Test(arguments: ["intent", "rename", "manifest", "registry", "applied"])
func interruptedRetitleRequiresExplicitRecovery(step: String) throws {
    let f = try RetitleFixture()
    let bytes = try f.bytes(f.source)
    struct Interrupted: Error {}
    #expect(throws: Interrupted.self) {
        try f.run { if $0 == step { throw Interrupted() } }
    }
    let status = try f.run("status")
    #expect(status.status == (step == "applied" ? "applied" : "pending"))
    // A read-only status cannot change the journal or finish an incomplete operation.
    let journal = f.state.appendingPathComponent((f.request["operation_id"] as! String) + ".json")
    let prior = try Data(contentsOf: journal)
    _ = try f.run("status")
    #expect(try Data(contentsOf: journal) == prior)
    let applied = try f.run()
    #expect(applied.status == "applied")
    #expect(try f.bytes(URL(fileURLWithPath: applied.path!)) == bytes)
}

@Test func coordinatedRetitleRejectsAuthorizationCASVersionsAndActiveWriter() throws {
    let f = try RetitleFixture()
    let before = try Data(contentsOf: f.source.appendingPathComponent("manifest.json"))
    #expect(throws: (any Error).self) {
        try CoordinatedRetitle.operate(action: "apply", data: f.data, state: f.state, registry: f.registry, environment: [:], editorLock: f.editor)
    }
    // Valid inode but no exclusive lock is insufficient.
    flock(f.fds[0], LOCK_UN)
    #expect(throws: (any Error).self) { try f.run() }
    flock(f.fds[0], LOCK_EX)
    let lock = try MutationLock(CoordinatedRetitle.sessionLock(f.source, id: f.request["session_id"] as! String))
    #expect(throws: (any Error).self) { try f.run() }
    lock.closeLock()
    f.request["expected_manifest_sha256"] = String(repeating: "a", count: 64)
    #expect(throws: (any Error).self) { try f.run() }
    f.request["expected_manifest_sha256"] = CoordinatedRetitle.sha256(before)
    var manifest = try CoordinatedRetitle.json(before); manifest["schemaVersion"] = 4
    try CoordinatedRetitle.encode(manifest).write(to: f.source.appendingPathComponent("manifest.json"))
    f.request["expected_manifest_sha256"] = CoordinatedRetitle.sha256(try Data(contentsOf: f.source.appendingPathComponent("manifest.json")))
    #expect(throws: (any Error).self) { try f.run() }
}

@Test func collisionNeverOverwritesAnotherBundleAndRecoveryRefusesNewRevision() throws {
    let f = try RetitleFixture()
    let first = f.root.appendingPathComponent("26OCT28-100000_STALKER_03-48_MX-NUEVO[].stalker")
    try FileManager.default.createDirectory(at: first, withIntermediateDirectories: false)
    let applied = try f.run()
    #expect(applied.path?.hasSuffix("NUEVO-2[].stalker") == true)
    #expect(try FileManager.default.contentsOfDirectory(atPath: first.path).isEmpty)
    let target = URL(fileURLWithPath: applied.path!)
    try Data("corrupt".utf8).write(to: target.appendingPathComponent("manifest.json"))
    #expect(throws: (any Error).self) { try f.run("status") }
}

@Test func collisionAfterIntentDoesNotPublishSuccess() throws {
    let f = try RetitleFixture()
    #expect(throws: (any Error).self) {
        try f.run { step in
            if step == "intent" {
                let target = f.root.appendingPathComponent("26OCT28-100000_STALKER_03-48_MX-NUEVO[].stalker")
                try FileManager.default.createDirectory(at: target, withIntermediateDirectories: false)
            }
        }
    }
    #expect(try f.run("status").status == "pending")
    #expect(FileManager.default.fileExists(atPath: f.source.path))
}

@Test func exportRetitleFixtureWhenRequested() throws {
    guard let directory = ProcessInfo.processInfo.environment["STALKER_RETITLE_EXPORT"] else { return }
    let f = try RetitleFixture()
    let output = URL(fileURLWithPath: directory)
    try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
    try Data(contentsOf: f.source.appendingPathComponent("manifest.json")).write(to: output.appendingPathComponent("stalker-v3.json"))
}

@Test(arguments: ["recording", "finalizing", "interrupted", "failed"])
func coordinatedRetitleNeverMutatesUnfinishedSessions(status: String) throws {
    let f = try RetitleFixture()
    var manifest = try CoordinatedRetitle.json(Data(contentsOf: f.source.appendingPathComponent("manifest.json")))
    manifest["status"] = status
    let raw = try CoordinatedRetitle.encode(manifest)
    try raw.write(to: f.source.appendingPathComponent("manifest.json"))
    f.request["expected_manifest_sha256"] = CoordinatedRetitle.sha256(raw)
    #expect(throws: (any Error).self) { try f.run() }
    #expect(try f.run("status").status == "not_found")
    #expect(try Data(contentsOf: f.source.appendingPathComponent("manifest.json")) == raw)
}

@Test func mismatchedInheritedFDsAndUnknownProjectVersionAreRejected() throws {
    let f = try RetitleFixture()
    #expect(throws: (any Error).self) {
        try CoordinatedRetitle.operate(action: "apply", data: f.data, state: f.state, registry: f.registry,
            environment: ["NUUN_RETITLE_LOCK_FDS": f.fds.reversed().map(String.init).joined(separator: ",")], editorLock: f.editor)
    }
    f.request["project"] = ["version": 2, "name": "future", "country": "mx"]
    #expect(throws: (any Error).self) { try f.run() }
}

@Test func interruptedSessionBlocksOtherOperationIDsAndUnrecognizedBytes() throws {
    let f = try RetitleFixture()
    struct Crash: Error {}
    #expect(throws: Crash.self) { try f.run { if $0 == "intent" { throw Crash() } } }
    let originalID = f.request["operation_id"]
    f.request["operation_id"] = UUID().uuidString.lowercased()
    #expect(throws: (any Error).self) { try f.run() }
    f.request["operation_id"] = originalID
    var raw = try CoordinatedRetitle.json(Data(contentsOf: f.source.appendingPathComponent("manifest.json")))
    raw["editorialChange"] = "must not adopt"
    try CoordinatedRetitle.encode(raw).write(to: f.source.appendingPathComponent("manifest.json"))
    #expect(throws: (any Error).self) { try f.run() }
    #expect(try f.run("status").status == "pending")
}

@Test func unsafeBundleOrManifestLinkIsRejected() throws {
    let f = try RetitleFixture()
    let link = f.root.appendingPathComponent("linked.stalker")
    try FileManager.default.createSymbolicLink(at: link, withDestinationURL: f.source)
    f.request["path"] = link.path
    #expect(throws: (any Error).self) { try f.run() }
    f.request["path"] = f.source.path
    let manifest = f.source.appendingPathComponent("manifest.json")
    let outside = f.root.appendingPathComponent("manifest.json")
    try FileManager.default.moveItem(at: manifest, to: outside)
    try FileManager.default.createSymbolicLink(at: manifest, withDestinationURL: outside)
    #expect(throws: (any Error).self) { try f.run() }
}

@Test func manifestPatchPreservesUnknownNumericLexemesAndRejectsDuplicateKeys() throws {
    let project = SessionProject(name: "new", country: "mx")
    let unknown = "  \"future\": [18446744073709551615, 1.234567890123456789, {\"quoted\": \"a}b\"}]  "
    let raw = Data(("{\n" + unknown + ", \"project\": {\"name\":\"old\"}\n}").utf8)
    let patched = try ManifestProjectPatch.apply(project, to: raw)
    #expect(String(decoding: patched, as: UTF8.self).contains(unknown))
    #expect(try JSONDecoder().decode(SessionProject.self, from: CoordinatedRetitle.encode(CoordinatedRetitle.json(patched)["project"] as! [String: Any])) == project)
    let duplicate = Data("{\"project\":null,\"project\":null}".utf8)
    #expect(throws: (any Error).self) { try ManifestProjectPatch.apply(project, to: duplicate) }
}
