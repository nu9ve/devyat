import Foundation
import Testing
@testable import DevyatCore
import Nu9veRegistry

private func temporaryDirectory() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("devyat-contract-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private let hermosillo = TimeZone(identifier: "America/Hermosillo")!
private let debloat = SessionProject(name: "debloateando mi tele", country: "MX")

/// The session of the contract fixture: createdAt 2026-10-25T02:58:50Z, 227.6182675 s.
private func finishedManifest(project: SessionProject? = debloat) throws -> SessionManifest {
    let screen = ScreenTarget(label: "test", width: 1920, height: 1080,
        geometry: ScreenGeometry(displayUUID: nil, x: 0, y: 0, width: 1920, height: 1080, pointPixelScale: 1))
    var manifest = SessionManifest(preset: RecordingPreset(), screens: [screen], source: "test")
    manifest.createdAt = try Date("2026-10-25T02:58:50Z", strategy: .iso8601)
    manifest.duration = MediaTime(value: 227_618_267_500, timescale: 1_000_000_000)
    manifest.screenAudio = ScreenAudioAttachment(state: .embedded, method: .live)
    manifest.status = .finalizing
    manifest.project = project
    return manifest
}

/// A bundle on disk with a few files, as the writer leaves it before `completed`.
private func bundle(in root: URL, _ manifest: SessionManifest) throws -> URL {
    var recording = manifest
    recording.status = .preparing
    let url = try SessionFiles.create(in: root, manifest: recording)
    try Data("video".utf8).write(to: url.appendingPathComponent("screen.mov"))
    try Data("voice".utf8).write(to: url.appendingPathComponent("mic.wav"))
    try Data("raw".utf8).write(to: url.appendingPathComponent("sources/mic.mov"))
    try AtomicJSON.write(manifest, to: url.appendingPathComponent("manifest.json"))
    return url
}

private func contents(_ url: URL) throws -> [String: Data] {
    var result: [String: Data] = [:]
    for name in ["screen.mov", "mic.wav", "sources/mic.mov"] { result[name] = try Data(contentsOf: url.appendingPathComponent(name)) }
    return result
}

@Test func contractFixtureProducesTheArchiveNameAndKeepsTheBundleByteForByte() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let manifest = try finishedManifest()
    let original = try bundle(in: root, manifest)
    let before = try contents(original)

    let (url, final) = try SessionFiles.complete(manifest, at: original, timeZone: hermosillo)

    #expect(url.lastPathComponent == "26OCT24-195850_DEVYAT_03-48_MX-DEBLOATEANDO-MI-TELE[].devyat")
    #expect(!FileManager.default.fileExists(atPath: original.path))
    #expect(try contents(url) == before)
    let stored = try AtomicJSON.read(SessionManifest.self, from: url.appendingPathComponent("manifest.json"))
    #expect(stored.status == .completed && final.status == .completed)
    #expect(stored.sessionID == manifest.sessionID && stored.project == debloat)
    #expect(stored.warnings.isEmpty)
    // Only manifest.json and the media remain: no temporary files left behind.
    #expect(Set(try FileManager.default.contentsOfDirectory(atPath: url.path)) == ["manifest.json", "screen.mov", "mic.wav", "sources"])
}

@Test func aCompletedBundleIsNeverRenamedOrRewrittenAgain() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let manifest = try finishedManifest()
    let (url, final) = try SessionFiles.complete(manifest, at: try bundle(in: root, manifest), timeZone: hermosillo)
    let bytes = try Data(contentsOf: url.appendingPathComponent("manifest.json"))
    var edited = final
    edited.project = SessionProject(name: "otro", country: "US")
    #expect(throws: (any Error).self) { try SessionFiles.complete(edited, at: url, timeZone: .gmt) }
    #expect(try Data(contentsOf: url.appendingPathComponent("manifest.json")) == bytes)
    #expect(FileManager.default.fileExists(atPath: url.path))
}

@Test func collisionsTakeTheNextNumberBeforeTheBracketsAndNothingIsReplaced() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let taken = root.appendingPathComponent("26OCT24-195850_DEVYAT_03-48_MX-DEBLOATEANDO-MI-TELE[].devyat")
    try FileManager.default.createDirectory(at: taken, withIntermediateDirectories: false)
    try Data("ajeno".utf8).write(to: taken.appendingPathComponent("keep"))
    let manifest = try finishedManifest()
    let (url, _) = try SessionFiles.complete(manifest, at: try bundle(in: root, manifest), timeZone: hermosillo)
    #expect(url.lastPathComponent == "26OCT24-195850_DEVYAT_03-48_MX-DEBLOATEANDO-MI-TELE-2[].devyat")
    #expect(try Data(contentsOf: taken.appendingPathComponent("keep")) == Data("ajeno".utf8))
}

@Test func withoutAProjectTheNameStaysAsBefore() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let manifest = try finishedManifest(project: nil)
    let original = try bundle(in: root, manifest)
    #expect(original.lastPathComponent.hasPrefix("devyat_"))
    let (url, final) = try SessionFiles.complete(manifest, at: original, timeZone: hermosillo)
    #expect(url == original && final.project == nil)
    let json = try String(contentsOf: url.appendingPathComponent("manifest.json"), encoding: .utf8)
    #expect(!json.contains("\"project\""))
}

@Test func aFailedCompletionLeavesTheSessionUnfinishedAndUnrenamed() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    var manifest = try finishedManifest()
    manifest.screenAudio = ScreenAudioAttachment(state: .pending)  // not a valid completed manifest
    let original = try bundle(in: root, manifest)
    let bytes = try Data(contentsOf: original.appendingPathComponent("manifest.json"))
    #expect(throws: (any Error).self) { try SessionFiles.complete(manifest, at: original, timeZone: hermosillo) }
    #expect(try Data(contentsOf: original.appendingPathComponent("manifest.json")) == bytes)
    #expect(try SessionFiles.unfinished(in: root).map(\.lastPathComponent) == [original.lastPathComponent])
}

/// A crash after the rename but before the final write leaves a renamed, `finalizing`
/// bundle: never `completed`, and listed for recovery.
@Test func aRenamedButUnfinishedBundleIsStillReportedForRecovery() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let manifest = try finishedManifest()
    let original = try bundle(in: root, manifest)
    let renamed = root.appendingPathComponent("26OCT24-195850_DEVYAT_03-48_MX-DEBLOATEANDO-MI-TELE[].devyat")
    try FileManager.default.moveItem(at: original, to: renamed)
    #expect(try AtomicJSON.read(SessionManifest.self, from: renamed.appendingPathComponent("manifest.json")).status == .finalizing)
    #expect(try SessionFiles.unfinished(in: root).map(\.lastPathComponent) == [renamed.lastPathComponent])
}

@Test func slugsAndDurationsMatchTheProducer() {
    #expect(MediaNaming.tag("debloateando mi tele") == "DEBLOATEANDO-MI-TELE")
    #expect(MediaNaming.tag("  Árbol — ñu!  ") == "ÁRBOL-ÑU")
    #expect(MediaNaming.tag("clipper-tui-intro-01") == "CLIPPER-TUI-INTRO-01")
    // `_` inside a part becomes `-` (nüün `eac3ce7`, same cases as its two engines).
    #expect(MediaNaming.tag("_a_b_") == "A-B")
    #expect(MediaNaming.tag("mi_proyecto") == "MI-PROYECTO")
    #expect(MediaNaming.tag("buscando baches_con dron") == "BUSCANDO-BACHES-CON-DRON")
    #expect(MediaNaming.tag("_mx_") == "MX")
    #expect(MediaNaming.tag("subaereo") == "SUBAEREO")
    // `slug()` keeps `_`: only the name changes.
    #expect(MediaNaming.slug("mi_proyecto") == "mi_proyecto")
    #expect(MediaNaming.bundleName(createdAt: Date(timeIntervalSince1970: 0), duration: nil,
                                   project: SessionProject(name: "mi_proyecto", country: "m_x"), timeZone: .gmt)
            == "70JAN01-000000_DEVYAT_00-00_M-X-MI-PROYECTO[].devyat")
    #expect(MediaNaming.bundleName(createdAt: Date(timeIntervalSince1970: 0), duration: nil,
                                   project: SessionProject(name: "mi_proyecto", country: "MX"), timeZone: .gmt)?
            .hasSuffix("_MX-MI-PROYECTO[].devyat") == true)
    #expect(MediaNaming.tag("a/../b") == "A-B")
    #expect(MediaNaming.tag("---") == nil && MediaNaming.tag("   ") == nil && MediaNaming.tag(String(repeating: "a", count: 161)) == nil)
    // Python's round(): half to even.
    #expect(MediaNaming.duration(seconds: 227.6182675) == "03-48")
    #expect(MediaNaming.duration(seconds: 0.5) == "00-00" && MediaNaming.duration(seconds: 1.5) == "00-02")
    #expect(MediaNaming.duration(seconds: 3725) == "62-05" && MediaNaming.duration(seconds: nil) == "00-00")
    #expect(MediaNaming.stamp(Date(timeIntervalSince1970: 0), timeZone: .gmt) == "70JAN01-000000")
}

@Test func projectMetadataIsOptionalAndVersioned() throws {
    var manifest = try finishedManifest()
    manifest.status = .completed
    let json = try String(decoding: AtomicJSON.encode(manifest), as: UTF8.self)
    #expect(json.contains(#""project" : {"#) && json.contains(#""version" : 1"#))
    // A later version with extra fields still decodes and validates.
    let future = json.replacingOccurrences(of: #""version" : 1"#, with: #""version" : 2, "profile" : "e64""#)
    let decoded = try JSONDecoder.iso8601.decode(SessionManifest.self, from: Data(future.utf8))
    try decoded.validate()
    #expect(decoded.project?.version == 2)
    var invalid = manifest
    invalid.project = SessionProject(name: "proyecto", country: " ")
    #expect(throws: (any Error).self) { try invalid.validate() }
}

@Test func defaultLibraryLeavesDownloadsUnlessThePersonChoseIt() throws {
    let directory = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: directory) }
    let url = directory.appendingPathComponent("presets.json")
    let store = PresetStore(url: url)
    var library = PresetLibrary(outputDirectory: "/Users/x/Downloads")
    try store.save(library)
    let moved = try store.load(defaultOutput: "/Users/x/Movies/devyat", legacyDefaultOutputs: ["/Users/x/Downloads"])
    #expect(moved.outputDirectory == "/Users/x/Movies/devyat" && moved.movedFromOutput == "/Users/x/Downloads")
    library.outputDirectoryIsCustom = true
    try store.save(library)
    let kept = try store.load(defaultOutput: "/Users/x/Movies/devyat", legacyDefaultOutputs: ["/Users/x/Downloads"])
    #expect(kept.outputDirectory == "/Users/x/Downloads" && kept.movedFromOutput == nil)
    // The last project round-trips but is a separate field from any session.
    library.lastProject = debloat; library.lastCountry = "MX"
    try store.save(library)
    #expect(try store.load(defaultOutput: "/x", legacyDefaultOutputs: []).lastProject == debloat)
}

@Test func libraryPointerRemembersEarlierFolders() throws {
    let directory = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: directory) }
    let url = directory.appendingPathComponent("library.json")
    try LibraryPointer.publish(path: "/Users/x/Movies/devyat", alsoPrevious: ["/Users/x/Downloads"], to: url)
    try LibraryPointer.publish(path: "/Volumes/SSD/Devyat", to: url)
    let pointer = try LibraryPointer.publish(path: "/Volumes/SSD/Devyat", to: url)
    #expect(pointer.schema == "devyat-library/1" && pointer.path == "/Volumes/SSD/Devyat")
    #expect(pointer.previous == ["/Users/x/Movies/devyat", "/Users/x/Downloads"])
}

@Test func spaceEstimateCountsEveryScreenAndAudioCopy() {
    var preset = RecordingPreset()
    preset.videoBitrateMbps = 24; preset.microphoneEnabled = true; preset.systemAudioEnabled = true
    #expect(LibrarySpace.bytesPerMinute(preset) == 180_000_000 + 4 * 11_520_000)
    #expect(LibrarySpace(availableBytes: 5_700_000_000, estimatedMinutes: 25).isLow)
    #expect(!LibrarySpace(availableBytes: 50_000_000_000, estimatedMinutes: 200).isLow)
    #expect(LibrarySpace.measure(URL(fileURLWithPath: "/private/tmp/devyat-\(UUID().uuidString)/a/b"), preset: preset) != nil)
}

// MARK: - Free archived sessions

private func completedBundle(in root: URL, project: SessionProject? = debloat) throws -> (URL, SessionManifest) {
    let manifest = try finishedManifest(project: project)
    return (try SessionFiles.complete(manifest, at: try bundle(in: root, manifest), timeZone: hermosillo).url, manifest)
}

private func envelope(_ rows: [[String: Any]]) throws -> Data {
    try JSONSerialization.data(withJSONObject: ["ok": true, "command": "captures", "data": ["sessions": rows, "pending": []]])
}

@Test func onlyArchivedCompletedSessionsOfThisLibraryCanBeFreed() throws {
    let root = try temporaryDirectory()
    let elsewhere = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root); try? FileManager.default.removeItem(at: elsewhere) }
    let (archived, manifest) = try completedBundle(in: root)
    let (notArchived, other) = try completedBundle(in: root, project: nil)
    let (outside, outsider) = try completedBundle(in: elsewhere)
    let recording = try bundle(in: root, try finishedManifest(project: nil))
    let rows: [[String: Any]] = [
        // The archiver reports lowercase UUIDs; devyat writes uppercase.
        ["path": archived.path, "session_id": manifest.sessionID.uuidString.lowercased(), "status": "completed", "archived": true],
        ["path": notArchived.path, "session_id": other.sessionID.uuidString, "status": "completed", "archived": false],
        ["path": outside.path, "session_id": outsider.sessionID.uuidString, "status": "completed", "archived": true],
        ["path": recording.path, "session_id": UUID().uuidString, "status": "completed", "archived": true],
        ["path": root.appendingPathComponent("broken.devyat").path, "status": "needs_review", "archived": false],
    ]
    let candidates = ArchivedSessions.releasable(try ArchivedSessions.parse(try envelope(rows)), library: root)
    #expect(candidates.map(\.url.lastPathComponent) == [archived.lastPathComponent])
    #expect(candidates.first?.project == debloat && (candidates.first?.bytes ?? 0) > 0)

    // Freeing re-checks: a selection the archiver no longer confirms is kept.
    var removed: [URL] = []
    let freed = try ArchivedSessions.free(candidates, current: []) { removed.append($0) }
    #expect(freed.isEmpty && removed.isEmpty)
    let confirmed = try ArchivedSessions.free(candidates, current: candidates) { removed.append($0) }
    #expect(confirmed == [candidates[0].url] && removed == confirmed)
}

@Test func archiverErrorsAreNeverAnEmptyList() async {
    #expect(throws: (any Error).self) { try ArchivedSessions.parse(Data(#"{"ok": false, "error": {"code": "capture_root_unavailable", "message": "x"}}"#.utf8)) }
    #expect(throws: (any Error).self) { try ArchivedSessions.parse(Data("Traceback (most recent call last)".utf8)) }
    await #expect(throws: (any Error).self) { try await ArchivedSessions.query(script: "/nonexistent/nu9ve.py", library: URL(fileURLWithPath: "/tmp")) }
    await #expect(throws: (any Error).self) { try await ArchivedSessions.query(script: "", library: URL(fileURLWithPath: "/tmp")) }
}

/// Real nüün `captures` (through `serve`) against a temporary library and an isolated catalog.
/// Skipped when nüün is not installed on this machine (registry §10).
@Test(.enabled(if: FileManager.default.fileExists(atPath: ArchivedSessions.defaultScript)))
func realArchiverSeesANewSessionAsNotArchived() async throws {
    // The archiver refuses state paths through symlinks such as /var → /private/var.
    let root = try realPath(temporaryDirectory())
    let state = try realPath(temporaryDirectory())
    defer { try? FileManager.default.removeItem(at: root); try? FileManager.default.removeItem(at: state) }
    let (url, manifest) = try completedBundle(in: root)
    let env = ["NU9VE_MEDIA_HOME": state.path]
    let statuses = try await ArchivedSessions.query(script: ArchivedSessions.defaultScript, library: root, environment: env)
    #expect(statuses.count == 1)
    #expect(statuses.first.map { URL(fileURLWithPath: $0.path).lastPathComponent } == url.lastPathComponent)
    #expect(statuses.first?.session_id.flatMap(UUID.init(uuidString:)) == manifest.sessionID)
    #expect(statuses.first?.status == "completed" && statuses.first?.archived == false)
    #expect(ArchivedSessions.releasable(statuses, library: root).isEmpty)
    await #expect(throws: (any Error).self) {
        try await ArchivedSessions.query(script: ArchivedSessions.defaultScript, library: root.appendingPathComponent("missing"), environment: env)
    }
}

/// Foundation's resolvingSymlinksInPath turns /private/var back into /var.
private func realPath(_ url: URL) throws -> URL {
    guard let resolved = realpath(url.path, nil) else { throw CocoaError(.fileNoSuchFile) }
    defer { free(resolved) }
    return URL(fileURLWithPath: String(cString: resolved), isDirectory: true)
}

private extension JSONDecoder {
    static var iso8601: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }
}

// MARK: - Project decided at the end

@Test func completedRetitleWithoutCoordinatorIsRejected() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let manifest = try finishedManifest(project: nil)
    let (url, _) = try SessionFiles.complete(manifest, at: try bundle(in: root, manifest))
    let before = try Data(contentsOf: url.appendingPathComponent("manifest.json"))
    #expect(throws: (any Error).self) { try SessionFiles.retitle(at: url, project: debloat) }
    #expect(try Data(contentsOf: url.appendingPathComponent("manifest.json")) == before)
}

@Test func onlyCompletedSessionsCanBeNamedLater() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let unfinished = try bundle(in: root, try finishedManifest(project: nil))
    #expect(throws: (any Error).self) { try SessionFiles.retitle(at: unfinished, project: debloat, timeZone: hermosillo) }
    #expect(FileManager.default.fileExists(atPath: unfinished.path))
}

@Test func libraryPointerCarriesTheRecentProjectForTheNextImport() throws {
    let directory = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: directory) }
    let url = directory.appendingPathComponent("library.json")
    var manifest = try finishedManifest()
    manifest.status = .completed
    let recent = try #require(LibraryPointer.RecentSession(manifest, at: URL(fileURLWithPath: "/lib/x.devyat")))
    try LibraryPointer.publish(path: "/lib", recent: recent, to: url)
    // Re-publishing the folder keeps the recent session.
    let pointer = try LibraryPointer.publish(path: "/lib", to: url)
    #expect(pointer.recentSession == recent && pointer.recentSession?.project == "debloateando mi tele")
    #expect(LibraryPointer.RecentSession(try finishedManifest(project: nil), at: url) == nil)
}

@Test(.enabled(if: FileManager.default.fileExists(atPath: ArchivedSessions.defaultScript)))
func realArchiverListsProjectsFromAnIsolatedCatalog() async throws {
    let state = try realPath(temporaryDirectory())
    defer { try? FileManager.default.removeItem(at: state) }
    // Every call goes through `serve` (§10.3), with EngineClient.
    #expect(try await ArchivedSessions.projects(script: ArchivedSessions.defaultScript, environment: ["NU9VE_MEDIA_HOME": state.path]).isEmpty)
    // An isolated catalog has no stalker_executable: answered, and nothing is authorized.
    let capabilities = try await ArchivedSessions.capabilities(script: ArchivedSessions.defaultScript, environment: ["NU9VE_MEDIA_HOME": state.path])
    #expect(!capabilities.canRetitle)
}

@Test func sixChannelStorageEstimateIncludesTheDerivedVoiceAndNativeRate() {
    var preset = RecordingPreset()
    let video: Int64 = 180_000_000
    let system: Int64 = 23_040_000
    #expect(LibrarySpace.bytesPerMinute(preset, microphoneChannels: 6) == video + system + 69_120_000)
    preset.voice.channel = 0 // the backup keeps input 1 alone: mono backup + mono voice
    #expect(LibrarySpace.bytesPerMinute(preset, microphoneChannels: 6) == video + system + 11_520_000)
    #expect(LibrarySpace.bytesPerMinute(preset, microphoneChannels: 6, microphoneSampleRate: 96_000) == video + system + 23_040_000)
    preset.backupAllInputs = true
    #expect(LibrarySpace.bytesPerMinute(preset, microphoneChannels: 6) == video + system + 40_320_000)
    #expect(LibrarySpace.bytesPerMinute(preset, microphoneChannels: 6, microphoneSampleRate: 96_000) == video + system + 80_640_000)
    // Finalization compression does not reduce the live PCM space requirement.
    preset.compressAudioBackups = true
    #expect(LibrarySpace.bytesPerMinute(preset, microphoneChannels: 6) == video + system + 40_320_000)
}

@Test func offlineExternalLibraryNeverCreatesAFolderOnTheSystemDisk() throws {
    let root = URL(fileURLWithPath: "/Volumes/Devyat-offline-\(UUID().uuidString)/Library")
    let manifest = try finishedManifest()
    #expect(throws: (any Error).self) { try SessionFiles.create(in: root, manifest: manifest) }
    #expect(!FileManager.default.fileExists(atPath: root.path))
    #expect(LibrarySpace.measure(root, preset: RecordingPreset()) == nil)
}

@Test func finderResidueAfterReleaseIsIgnoredButDamagedCapturesRemainVisible() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let residue = root.appendingPathComponent("released.devyat")
    try FileManager.default.createDirectory(at: residue.appendingPathComponent("sources"), withIntermediateDirectories: true)
    try Data([0]).write(to: residue.appendingPathComponent(".DS_Store"))
    #expect(try SessionFiles.unfinished(in: root).isEmpty)
    try Data([1]).write(to: residue.appendingPathComponent("sources/mic.mov"))
    #expect(try SessionFiles.unfinished(in: root).map { $0.resolvingSymlinksInPath().standardizedFileURL.path } == [residue.resolvingSymlinksInPath().standardizedFileURL.path])
    // Symlinked bundles are not captures produced in this library.
    try FileManager.default.createSymbolicLink(at: root.appendingPathComponent("link.devyat"), withDestinationURL: residue)
    #expect(try SessionFiles.unfinished(in: root).map { $0.resolvingSymlinksInPath().standardizedFileURL.path } == [residue.resolvingSymlinksInPath().standardizedFileURL.path])
}

@Test func projectDraftAndCompressionPreferenceSurviveRelaunchWithoutApplyingTheLastProject() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let store = PresetStore(url: root.appendingPathComponent("presets.json"))
    var library = PresetLibrary(outputDirectory: root.path)
    library.lastProject = debloat
    library.draftProjectName = "escrito por mí"
    library.draftProjectCountry = "MX"
    library.lastSessionPath = root.appendingPathComponent("last.devyat").path
    library.presets[0].compressAudioBackups = true
    try store.save(library)
    let restored = try store.load(defaultOutput: root.path)
    #expect(restored.draftProjectName == "escrito por mí" && restored.draftProjectCountry == "MX")
    #expect(restored.selectedPreset?.compressAudioBackups == true)
    #expect(restored.lastSessionPath == library.lastSessionPath)
    library.draftProjectName = nil
    try store.save(library)
    #expect(try store.load(defaultOutput: root.path).draftProjectName == nil)
    // 0.4 presets have neither the draft nor compression preference.
    let data = try AtomicJSON.encode(RecordingPreset())
    var json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
    json.removeValue(forKey: "compressAudioBackups")
    #expect(try JSONDecoder().decode(RecordingPreset.self, from: JSONSerialization.data(withJSONObject: json)).compressAudioBackups == false)
}

@Test func archiveConfirmationAloneNoLongerAllowsDirectRemoval() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let (url, manifest) = try completedBundle(in: root)
    let rows: [[String: Any]] = [["path": url.path, "session_id": manifest.sessionID.uuidString,
                               "status": "completed", "archived": true]]
    let candidates = ArchivedSessions.releasable(try ArchivedSessions.parse(try envelope(rows)), library: root)
    #expect(throws: (any Error).self) { try ArchivedSessions.free(candidates, current: candidates) }
    #expect(FileManager.default.fileExists(atPath: url.path))
}

@Test func nuunEngineRequestsMatchTheCLICalls() throws {
    func decoded(_ arguments: [String]) throws -> [String: Any] {
        let (method, params) = try NuunBackend.call(for: arguments)
        return ["method": method, "params": params]
    }
    #expect(try decoded(["captures", "/lib"])["method"] as? String == "captures")
    #expect((try decoded(["captures", "/lib"])["params"] as? [String: String]) == ["root": "/lib"])
    #expect(try decoded(["projects"])["method"] as? String == "projects")
    #expect(try decoded(["integration-capabilities"])["method"] as? String == "integration_capabilities")
    #expect(try decoded(["retitle-operations"])["method"] as? String == "retitle_operations")
    let retitle = try decoded(["retitle-capture", "op", "/lib/a.devyat", "sid", "sha", "--project", #"{"version":1,"name":"x","country":"MX"}"#])
    #expect(retitle["method"] as? String == "retitle_capture")
    let params = try #require(retitle["params"] as? [String: Any])
    #expect(params["operation_id"] as? String == "op" && params["session_id"] as? String == "sid")
    #expect(params["expected_manifest_sha256"] as? String == "sha" && (params["project"] as? [String: Any])?["country"] as? String == "MX")
    #expect(throws: RecorderError.self) { try NuunBackend.call(for: ["release", "/lib"]) }
    #expect(NuunBackend.isLegacyScript("/x/nu9ve.py") && !NuunBackend.isLegacyScript("/x/nuun-engine"))
    #expect(NuunBackend.locate(environment: ["NUUN_ENGINE": "/bin/echo"]) == "/bin/echo")
}

/// Registry §10: the engine comes from installed/nuun.json, never from /Applications or a checkout.
@Test func nuunIsFoundThroughTheInstalledRegistryOnly() throws {
    let root = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: root) }
    let installed = root.appendingPathComponent("installed")
    let none = ["HOME": root.path, "NU9VE_INSTALLED_DIR": installed.path]
    #expect(NuunBackend.locate(environment: none) == "")
    #expect(NuunBackend.unavailableReason(environment: none)?.contains("no está instalada") == true)
    // An app bundle with its engine, announced in the registry.
    let bundle = root.appendingPathComponent("nuun.app")
    let engine = bundle.appendingPathComponent("Contents/Resources/backend/nuun-engine")
    try FileManager.default.createDirectory(at: engine.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data("#!/bin/sh\n".utf8).write(to: engine)
    chmod(engine.path, 0o755)
    let record = InstalledApp(app: "nuun", appVersion: "0.2.0", bundle: bundle.path,
                              engine: "Contents/Resources/backend/nuun-engine", serve: .lines,
                              profileArgument: false, teamID: nil, writtenAt: "2026-11-29T00:00:00Z")
    try InstalledApps.publish(record, in: installed)
    let found = NuunBackend.locate(environment: none)
    #expect(URL(fileURLWithPath: found).resolvingSymlinksInPath() == engine.resolvingSymlinksInPath())
    #expect(NuunBackend.unavailableReason(environment: none) == nil)
    #expect(NuunBackend.look(environment: none) == .found(found))
    // NUUN_ENGINE still wins, for QA.
    #expect(NuunBackend.locate(environment: none.merging(["NUUN_ENGINE": "/bin/echo"]) { $1 }) == "/bin/echo")
    // A bundle that was removed reads as not installed.
    try FileManager.default.removeItem(at: bundle)
    #expect(NuunBackend.locate(environment: none) == "")
}

/// nüün `5eb2dee`: its `serve` child answers `retitle_operations` and takes the `retitle_capture` write, so
/// devyat no longer needs `rpc`. Against an isolated catalog nothing is authorized, but the answer is nüün's
/// own refusal, never `read_only`. Skipped when nüün is not installed.
@Test(.enabled(if: FileManager.default.fileExists(atPath: ArchivedSessions.defaultScript)))
func realArchiverTakesTheRetitleThroughServe() async throws {
    let root = try realPath(temporaryDirectory())
    let state = try realPath(temporaryDirectory())
    defer { try? FileManager.default.removeItem(at: root); try? FileManager.default.removeItem(at: state) }
    let env = ["NU9VE_MEDIA_HOME": state.path]
    let script = ArchivedSessions.defaultScript
    let listing = try CoordinatedRetitle.json(try await ArchivedSessions.run(script: script, arguments: ["retitle-operations"],
                                                                             environment: env, timeout: 20))
    #expect(listing["ok"] as? Bool == true)
    #expect((listing["data"] as? [Any])?.isEmpty == true)
    let (url, manifest) = try completedBundle(in: root)
    let before = try Data(contentsOf: url.appendingPathComponent("manifest.json"))
    let project = #"{"version":1,"name":"x","country":"MX"}"#
    let answer = try CoordinatedRetitle.json(try await ArchivedSessions.run(script: script,
        arguments: ["retitle-capture", UUID().uuidString.lowercased(), url.path, manifest.sessionID.uuidString.lowercased(),
                    CoordinatedRetitle.sha256(before), "--project", project], environment: env, timeout: 30))
    #expect(answer["ok"] as? Bool == false)
    let code = (answer["error"] as? [String: Any])?["code"] as? String
    #expect(code != nil && code != "read_only")
    #expect(try Data(contentsOf: url.appendingPathComponent("manifest.json")) == before)
}
