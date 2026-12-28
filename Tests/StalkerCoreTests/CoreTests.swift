import Foundation
import Testing
import Nu9veTheme
@testable import StalkerCore

private func screens(_ count: Int = 1) -> [ScreenTarget] {
    (1...count).map { ScreenTarget(label: "test", width: 1920, height: 1080,
        geometry: ScreenGeometry(displayUUID: nil, x: 0, y: 0, width: 1920, height: 1080, pointPixelScale: 1), index: $0) }
}

private func temporaryDirectory() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-tests-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

@Test func presetsSurviveRelaunchIncludingDeviceAndRegion() throws {
    let directory = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: directory) }
    let url = directory.appendingPathComponent("presets.json")
    var library = PresetLibrary(outputDirectory: directory.path)
    var preset = library.presets[1]
    preset.microphoneDeviceID = "persistent-device-uid"
    preset.captureMode = .region
    preset.displayUUID = "persistent-display-uuid"
    preset.region = CaptureRegion(x: 25, y: 35, width: 900, height: 600)
    preset.codec = .hevc
    library.presets[1] = preset; library.selectedPresetID = preset.id
    try PresetStore(url: url).save(library)
    let restored = try PresetStore(url: url).load(defaultOutput: "/unused")
    #expect(restored == library)
    #expect(restored.selectedPreset?.microphonePurpose == .syncReference)
}

@Test func corruptAndFuturePresetsAreNeverOverwrittenOnLoad() throws {
    let directory = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: directory) }
    let url = directory.appendingPathComponent("presets.json")
    let original = Data("{\"schemaVersion\": 999, corrupt".utf8)
    try original.write(to: url)
    #expect(throws: (any Error).self) { try PresetStore(url: url).load(defaultOutput: directory.path) }
    #expect(try Data(contentsOf: url) == original)
    var future = PresetLibrary(outputDirectory: directory.path)
    future.schemaVersion = 999
    try AtomicJSON.write(future, to: url)
    #expect(throws: (any Error).self) { try PresetStore(url: url).load(defaultOutput: directory.path) }
}

@Test func duplicateAndDanglingPresetIdentitiesAreRejected() throws {
    var library = PresetLibrary(outputDirectory: "/tmp")
    library.presets[1].id = library.presets[0].id
    #expect(throws: (any Error).self) { try library.validate() }
    library = PresetLibrary(outputDirectory: "/tmp")
    library.selectedPresetID = UUID()
    #expect(throws: (any Error).self) { try library.validate() }
}

@Test func invalidCaptureCannotStartButWindowDraftCanBeSaved() throws {
    var preset = RecordingPreset()
    preset.captureMode = .window
    try preset.validate(requireTarget: false)
    #expect(throws: (any Error).self) { try preset.validate() }
    preset.captureMode = .region
    preset.region.width = .nan
    #expect(throws: (any Error).self) { try preset.validate() }
    preset.region.width = 640; preset.region.x = -1
    #expect(throws: (any Error).self) { try preset.validate() }
}

@Test func geometryPreservesAspectRatioWithoutUpscalingAndUsesEvenPixels() throws {
    let full = try VideoGeometry.dimensions(width: 6016, height: 3384, maximum: 3840)
    #expect(full.width == 3840)
    #expect(full.height == 2160)
    let small = try VideoGeometry.dimensions(width: 801, height: 601, maximum: 3840)
    #expect(small.width == 800 && small.height == 600)
    #expect(throws: (any Error).self) { try VideoGeometry.dimensions(width: .infinity, height: 5, maximum: 3840) }
}

@Test func multicamManifestKeepsSyncSeparateFromMix() throws {
    var preset = RecordingPreset(name: "Multicam")
    preset.microphonePurpose = .syncReference
    let manifest = SessionManifest(preset: preset, screens: screens(), source: "test")
    let microphone = try #require(manifest.tracks.first { $0.kind == .microphone })
    #expect(microphone.useForSync)
    #expect(!microphone.includeInMix)
    #expect(manifest.tracks.first { $0.kind == .systemAudio }?.includeInMix == true)
    #expect(manifest.tracks.first { $0.kind == .systemAudio }?.useForSync == false)
    try manifest.validate()
}

@Test func importerContractRejectsTraversalAndBrokenTiming() throws {
    var manifest = SessionManifest(preset: RecordingPreset(), screens: screens(), source: "test")
    manifest.tracks[0].relativePath = "../../private.mov"
    #expect(throws: (any Error).self) { try manifest.validate() }
    manifest.tracks[0].relativePath = "screen.mov"
    manifest.tracks[0].acceptedSamples = 1
    manifest.tracks[0].firstPTS = MediaTime(value: 10, timescale: 10)
    manifest.tracks[0].lastEndPTS = MediaTime(value: 5, timescale: 10)
    #expect(throws: (any Error).self) { try manifest.validate() }
}

@Test func interruptedAndUnreadableSessionsAreDiscoverableWithoutMutation() throws {
    let directory = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: directory) }
    var manifest = SessionManifest(preset: RecordingPreset(), screens: screens(), source: "test")
    let unfinished = try SessionFiles.create(in: directory, manifest: manifest)
    manifest.sessionID = UUID(); manifest.status = .completed
    _ = try SessionFiles.create(in: directory, manifest: manifest)
    let broken = directory.appendingPathComponent("broken.stalker")
    try FileManager.default.createDirectory(at: broken, withIntermediateDirectories: false)
    let before = try Data(contentsOf: unfinished.appendingPathComponent("manifest.json"))
    let recovered = try SessionFiles.unfinished(in: directory)
    #expect(Set(recovered.map { $0.resolvingSymlinksInPath().standardizedFileURL.path }) ==
        Set([unfinished, broken].map { $0.resolvingSymlinksInPath().standardizedFileURL.path }))
    #expect(try Data(contentsOf: unfinished.appendingPathComponent("manifest.json")) == before)
}

@Test func completedSessionsRequireAFinalScreenAudioState() throws {
    var manifest = SessionManifest(preset: RecordingPreset(), screens: screens(), source: "test")
    manifest.status = .completed
    #expect(throws: (any Error).self) { try manifest.validate() }
    manifest.screenAudio = ScreenAudioAttachment(state: .embedded, method: .live)
    try manifest.validate()
}

/// A manifest written by 0.2 (v2): per-file origins and flat file names.
@Test func legacyV2ManifestStillDecodesAndKeepsItsPerFileOrigins() throws {
    let json = """
    {"schemaVersion":2,"producer":"stalker","producerVersion":"0.2.0","sessionID":"\(UUID().uuidString)",
     "createdAt":"2026-10-20T18:00:00Z","status":"completed","clock":"coremedia-host-clock",
     "screenAudio":{"state":"embedded","sourceTrackID":"systemAudio"},
     "preset":{"id":"\(UUID().uuidString)","name":"Clean","captureMode":"display","region":{"x":0,"y":0,"width":1280,"height":720},
       "microphoneEnabled":true,"systemAudioEnabled":true,"codec":"h264","framesPerSecond":30,"maximumDimension":3840,
       "videoBitrateMbps":24,"showsCursor":true,"showsMouseClicks":false,"microphonePurpose":"voice"},
     "tracks":[
       {"id":"screen","kind":"screen","relativePath":"screen.mov","streamIndex":0,"useForSync":false,"includeInMix":true,
        "firstPTS":{"value":2,"timescale":10},"lastEndPTS":{"value":30,"timescale":10},"acceptedSamples":5,"droppedSamples":0},
       {"id":"systemAudio","kind":"systemAudio","relativePath":"systemAudio.mov","streamIndex":0,"useForSync":false,"includeInMix":true,
        "firstPTS":{"value":3,"timescale":10},"lastEndPTS":{"value":30,"timescale":10},"acceptedSamples":5,"droppedSamples":0,
        "sampleRate":48000,"channels":2}],
     "warnings":[],"captureSource":"display:x","width":1920,"height":1080}
    """
    let decoder = JSONDecoder(); decoder.dateDecodingStrategy = .iso8601
    let manifest = try decoder.decode(SessionManifest.self, from: Data(json.utf8))
    try manifest.validate()
    #expect(!manifest.usesSessionOrigin && manifest.timeOrigin == nil)
    #expect(manifest.fileOrigin(of: manifest.tracks[1]) == MediaTime(value: 3, timescale: 10))
    #expect(manifest.preset.input == InputCaptureSettings() && manifest.preset.canvases.isEmpty)
    #expect(manifest.preset.voice == VoiceProcessing() && !manifest.preset.voice.isActive)
}

@Test func v3LayoutAcceptsSegmentsAndRejectsEverythingElse() throws {
    var preset = RecordingPreset()
    preset.canvases = [Canvas(name: "terminal", x: 0, y: 0, width: 0.5, height: 1)]
    var manifest = SessionManifest(preset: preset, screens: screens(2), source: "test")
    #expect(manifest.tracks.map(\.relativePath) == ["screen.mov", "screen-2.mov", "sources/system.mov", "sources/mic.mov"])
    #expect(manifest.fileOrigin(of: manifest.tracks[2]) == .zero)
    let segment = manifest.addSegment(of: .microphone)
    #expect(segment.id == "microphone-2" && segment.relativePath == "sources/mic-2.mov" && segment.useForSync)
    #expect(manifest.canvases?.first?.trackID == "screen")
    try manifest.validate()
    for bad in ["sources/../screen.mov", "/tmp/mic.mov", "sources/mic-0.mov", "mic.mov", "sources/mic.wav"] {
        var copy = manifest
        copy.tracks[3].relativePath = bad
        #expect(throws: (any Error).self) { try copy.validate() }
    }
    var badOutput = manifest
    badOutput.outputs?.voice = "../voice.wav"
    #expect(throws: (any Error).self) { try badOutput.validate() }
}


@Test func version1LibrariesMigrateAndKeepTheDurableDefaultFolder() throws {
    let directory = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: directory) }
    let url = directory.appendingPathComponent("presets.json")
    let id = UUID().uuidString
    let json = """
    {"schemaVersion":1,"selectedPresetID":"\(id)","outputDirectory":"/Users/x/Movies/Stalker","presets":[
      {"id":"\(id)","name":"Clean","captureMode":"display","region":{"x":0,"y":0,"width":1280,"height":720},
       "microphoneEnabled":true,"systemAudioEnabled":true,"codec":"h264","framesPerSecond":30,"maximumDimension":3840,
       "videoBitrateMbps":24,"showsCursor":true,"showsMouseClicks":true,"microphonePurpose":"voice"}]}
    """
    try Data(json.utf8).write(to: url)
    // ~/Movies/Stalker (0.2) is the default again; 0.3's ~/Downloads moves to it.
    let library = try PresetStore(url: url).load(defaultOutput: "/Users/x/Movies/Stalker", legacyDefaultOutputs: ["/Users/x/Downloads"])
    #expect(library.schemaVersion == 2 && library.outputDirectory == "/Users/x/Movies/Stalker" && library.movedFromOutput == nil)
    #expect(library.presets[0].showsMouseClicks && library.presets[0].systemAudioScope == .all)
    #expect(library.presets[0].input.keyboard == .off && !library.revealAfterRecording)
    #expect(try Data(contentsOf: url) == Data(json.utf8))
}

@Test func presetRulesGuardHardwareEncodingAndAppScopes() throws {
    var preset = RecordingPreset()
    preset.maximumDimension = 5120
    #expect(throws: (any Error).self) { try preset.validate() }
    preset.codec = .hevc
    try preset.validate()
    preset.systemAudioScope = .onlyApps
    #expect(throws: (any Error).self) { try preset.validate() }
    try preset.validate(requireTarget: false)
    preset.systemAudioBundleIDs = ["com.apple.Safari"]
    try preset.validate()
    preset.canvases = [Canvas(name: "fuera", x: 0.8, y: 0, width: 0.5, height: 0.5)]
    #expect(throws: (any Error).self) { try preset.validate() }
    preset.canvases = []
    preset.displayUUID = "A"; preset.additionalDisplayUUIDs = ["A"]
    #expect(throws: (any Error).self) { try preset.validate() }
    preset.captureMode = .window
    #expect(preset.activeAdditionalDisplays.isEmpty)
    preset.voice.gainDB = 60
    #expect(throws: (any Error).self) { try preset.validate() }
    preset.voice = VoiceProcessing(channel: 0, level: .auto, targetDB: -12)
    try preset.validate(requireTarget: false)
}

@Test func highlightRunsNeverCrossAppOrPrivacyBoundaries() {
    for boundary in [InputEventKind.app, .gap] {
        var events = [key(0, "a", chars: "a"), key(10, "ArrowDown", code: 125)]
        for t: Int64 in [20, 30] {
            var click = InputEvent(t: t, type: .mouse)
            click.phase = "down"; click.pt = [10, 10]
            events.append(click)
        }
        var split = InputEvent(t: 40, type: boundary)
        split.bundle = "new.app"; split.until = 45; split.reason = "secureInput"
        events.append(split)
        events.append(key(50, "b", chars: "b"))
        events.append(key(60, "ArrowDown", code: 125))
        var click = InputEvent(t: 70, type: .mouse)
        click.phase = "down"; click.pt = [10, 10]; events.append(click)
        let highlights = HighlightDeriver.derive(events)
        #expect(highlights.typingRuns.map(\.text) == ["a", "b"])
        #expect(highlights.keySequences.isEmpty)
        #expect(highlights.clickBursts.isEmpty)
    }
}

private func key(_ t: Int64, _ key: String, code: Int = 0, chars: String? = nil, mods: [String] = [], repeated: Bool = false) -> InputEvent {
    var event = InputEvent(t: t, type: .key)
    event.phase = "down"; event.key = key; event.code = code; event.chars = chars; event.mods = mods; event.isRepeat = repeated
    return event
}

@Test func highlightsFindCommandsShortcutsNavigationAndClicks() throws {
    var app = InputEvent(t: 0, type: .app); app.bundle = "com.apple.Terminal"; app.name = "Terminal"
    var events = [app]
    // "git statsu" ⌫⌫ "us" ⏎ → submitted command "git status"
    var t: Int64 = 1_000_000
    for character in "git statsu" {
        events.append(key(t, String(character), code: 1, chars: String(character))); t += 100_000
    }
    events.append(key(t, "Backspace", code: 51)); t += 100_000
    events.append(key(t, "Backspace", code: 51)); t += 100_000
    for character in "us" { events.append(key(t, String(character), code: 1, chars: String(character))); t += 100_000 }
    events.append(key(t, "Return", code: 36))
    events.append(key(5_000_000, "p", code: 35, chars: "p", mods: ["shift", "cmd"]))
    events.append(key(5_000_100, "p", code: 35, mods: ["shift", "cmd"], repeated: true))
    for (index, arrow) in ["ArrowDown", "ArrowDown", "ArrowDown", "Return"].enumerated() {
        events.append(key(7_000_000 + Int64(index) * 300_000, arrow, code: 125))
    }
    for index in 0..<3 {
        var click = InputEvent(t: 10_000_000 + Int64(index) * 200_000, type: .mouse)
        click.phase = "down"; click.button = "left"; click.pt = [100 + Double(index), 100]; click.n = [0.1, 0.1]; click.track = "screen"
        events.append(click)
    }
    var commandClick = InputEvent(t: 12_000_000, type: .mouse)
    commandClick.phase = "down"; commandClick.button = "left"; commandClick.mods = ["cmd"]; commandClick.pt = [500, 500]
    events.append(commandClick)
    var gap = InputEvent(t: 13_000_000, type: .gap); gap.until = 14_000_000; gap.reason = "secureInput"
    events.append(gap)
    let highlights = HighlightDeriver.derive(events, end: 20_000_000)
    let run = try #require(highlights.typingRuns.first)
    #expect(run.text == "git status" && run.submitted && run.app == "com.apple.Terminal" && run.keystrokes == 14)
    #expect(highlights.shortcuts.map(\.combo) == ["⇧⌘P"])
    #expect(highlights.keySequences.first?.symbols == "↓ ↓ ↓ ⏎")
    #expect(highlights.clickBursts.first?.count == 3)
    #expect(highlights.modifiedClicks.first?.combo == "⌘+clic")
    #expect(highlights.apps == [.init(start: 0, end: 20_000_000, bundle: "com.apple.Terminal", name: "Terminal")])
    #expect(highlights.gaps == [.init(start: 13_000_000, end: 14_000_000, reason: "secureInput")])
}

@Test func shortcutsLevelKeepsTypingRhythmWithoutContent() {
    let events = (0..<4).map { InputEvent(t: Int64($0) * 150_000, type: .typing) }
    let run = HighlightDeriver.derive(events).typingRuns.first
    #expect(run?.keystrokes == 4 && run?.text == nil && run?.submitted == false)
}

@Test func eventLogToleratesATruncatedLastLineAndRequiresAHeader() throws {
    let directory = try temporaryDirectory()
    defer { try? FileManager.default.removeItem(at: directory) }
    let url = directory.appendingPathComponent("events.ndjson")
    let header = InputEventsHeader(sessionID: UUID(), keyboard: .shortcuts, mouse: true, keyboardLayout: "com.apple.keylayout.Spanish",
        screens: [InputScreen(track: "screen", rect: [0, 0, 1512, 982], scale: 2)])
    let event = InputEvent(t: 10, type: .typing)
    let encoder = InputEventLog.encoder()
    try (encoder.encode(header) + Data([0x0A]) + encoder.encode(event) + Data("\n{\"t\":".utf8)).write(to: url)
    let contents = try InputEventLog.read(url)
    #expect(contents.header == header && contents.events == [event] && contents.skippedLines == 1)
    try (encoder.encode(event) + Data([0x0A])).write(to: url)
    #expect(throws: (any Error).self) { try InputEventLog.read(url) }
    #expect(KeyNames.combo(mods: ["cmd", "ctrl", "opt", "shift"], key: "ArrowUp") == "⌃⌥⇧⌘↑")
}

@Test func inputSettingsFrom030SplitTheMouseSwitchAndKeepClipboardOff() throws {
    let legacy = Data(#"{"keyboard":"shortcuts","mouse":true,"excludedBundleIDs":["com.1password.1password"]}"#.utf8)
    let settings = try JSONDecoder().decode(InputCaptureSettings.self, from: legacy)
    #expect(settings.clicks && settings.scroll && settings.cursor && settings.clipboard == .off)
    #expect(settings.excludedBundleIDs == ["com.1password.1password"])
    var updated = settings
    updated.scroll = false; updated.clipboard = .names
    #expect(try JSONDecoder().decode(InputCaptureSettings.self, from: JSONEncoder().encode(updated)) == updated)
    #expect(InputCaptureSettings(clipboard: .names).isEnabled && !InputCaptureSettings().isEnabled)
}

@Test func clipboardSummaryKeepsNamesNotPathsAndWithholdsSecrets() {
    let finder = ClipboardSummary.Snapshot(types: ["public.file-url", "public.utf8-plain-text"], text: nil,
        files: [("demo.mov", false), ("Clips", true), ("intro.MP4", false)])
    let files = ClipboardSummary.describe(finder, level: .names)
    #expect(files.kinds == ["files"] && files.fileCount == 3 && files.textChars == nil && files.preview == nil)
    #expect(files.files == [ClipboardFile(name: "demo.mov", ext: "mov", dir: nil), ClipboardFile(name: "Clips", ext: nil, dir: true),
                            ClipboardFile(name: "intro.MP4", ext: "mp4", dir: nil)])
    let command = ClipboardSummary.Snapshot(types: ["public.utf8-plain-text"], text: "git status\ngit add .", files: [])
    let names = ClipboardSummary.describe(command, level: .names)
    #expect(names.kinds == ["text"] && names.textChars == 20 && names.textLines == 2 && names.preview == nil)
    #expect(ClipboardSummary.describe(command, level: .preview).preview == "git status ⏎ git add .")
    let long = ClipboardSummary.Snapshot(types: ["public.utf8-plain-text"], text: String(repeating: "palabra ", count: 30), files: [])
    #expect(ClipboardSummary.describe(long, level: .preview).preview?.count == 80)
    let token = ClipboardSummary.Snapshot(types: ["public.utf8-plain-text"], text: "export KEY=sk-proj-a8F3kQ9zL2mN7xV4bR6t", files: [])
    let secret = ClipboardSummary.describe(token, level: .preview)
    #expect(secret.preview == nil && secret.redacted == "secretLike" && secret.textChars != nil)
    let hidden = ClipboardSummary.Snapshot(types: ["public.utf8-plain-text", "org.nspasteboard.ConcealedType"], text: nil, files: [])
    let concealed = ClipboardSummary.describe(hidden, level: .preview)
    #expect(concealed.redacted == "concealed" && concealed.textChars == nil)
    let url = ClipboardSummary.Snapshot(types: ["public.url", "public.utf8-plain-text"], text: "https://example.com/a", files: [])
    #expect(ClipboardSummary.describe(url, level: .names).kinds == ["url"])
    // Same content → same fingerprint; different content → different.
    #expect(ClipboardSummary.describe(finder, level: .names).fingerprint == files.fingerprint)
    #expect(names.fingerprint != files.fingerprint)
}

@Test func tripleCopyIsOneItemAndEveryPasteIsLinkedToWhatWasCopied() {
    func clip(_ t: Int64, _ op: String, _ id: Int, files: [String] = []) -> InputEvent {
        var event = InputEvent(t: t, type: .clipboard)
        event.op = op; event.clip = id; event.kinds = files.isEmpty ? ["text"] : ["files"]
        event.files = files.map { ClipboardFile(name: $0, ext: URL(fileURLWithPath: $0).pathExtension, dir: nil) }
        return event
    }
    var app = InputEvent(t: 0, type: .app); app.bundle = "com.apple.finder"
    let events = [app,
        clip(1_000_000, "copy", 1, files: ["demo.mov"]), clip(1_300_000, "copy", 1, files: ["demo.mov"]), clip(1_600_000, "copy", 1, files: ["demo.mov"]),
        clip(5_000_000, "paste", 1), clip(9_000_000, "paste", 1),
        clip(12_000_000, "change", 2), clip(15_000_000, "paste", 7)]
    let items = HighlightDeriver.derive(events).clipboard
    #expect(items.count == 3)
    #expect(items[0].repeats == 3 && items[0].files?.first?.name == "demo.mov" && items[0].pastes.map(\.t) == [5_000_000, 9_000_000])
    #expect(items[0].app == "com.apple.finder")
    #expect(items[1].op == "change" && items[1].pastes.isEmpty)
    #expect(items[2].op == "existing" && items[2].clip == 7 && items[2].pastes.count == 1)
}

@Test func durableReplaceWritesPrivateFilesAndLeavesNoTemporary() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("durable-\(UUID().uuidString)")
    defer { try? FileManager.default.removeItem(at: folder) }
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let url = folder.appendingPathComponent("state.json")
    try Durable.replace(url, with: Data("uno".utf8))
    try Durable.replace(url, with: Data("dos".utf8), full: false)
    #expect(try String(contentsOf: url, encoding: .utf8) == "dos")
    let mode = try FileManager.default.attributesOfItem(atPath: url.path)[.posixPermissions] as? Int
    #expect(mode == 0o600)
    #expect(try FileManager.default.contentsOfDirectory(atPath: folder.path) == ["state.json"])
}

@Test func durableReplaceKeepsTheDestinationWhenTheTemporaryCannotBeCreated() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("durable-\(UUID().uuidString)")
    defer {
        try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.path)
        try? FileManager.default.removeItem(at: folder)
    }
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let url = folder.appendingPathComponent("state.json")
    try Durable.replace(url, with: Data("uno".utf8))
    try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: folder.path)
    #expect(throws: RecorderError.self) { try Durable.replace(url, with: Data("dos".utf8)) }
    #expect(try String(contentsOf: url, encoding: .utf8) == "uno")
}

@Test func themeRecordFallsBackFieldByField() {
    let defaults = StalkerAppearanceRecord.defaults
    #expect(StalkerAppearanceRecord.read(nil) == defaults)
    #expect(defaults.mode == .system && defaults.themeSkin == .glass && defaults.era == .tinted && defaults.icon == .bender)
    #expect(defaults.base.hex == "#C8102E")
    let kept = StalkerAppearanceRecord.fromLegacy(mode: "dark", skin: "neon", base: "#5E7A4A", era: "future", icon: nil)
    #expect(kept.mode == .dark && kept.themeSkin == .glass && kept.base.hex == "#5E7A4A" && kept.era == .tinted)
    #expect(StalkerAppearanceRecord.fromLegacy(mode: nil, skin: nil, base: nil, era: "original", icon: nil).era == .original)
    #expect(StalkerAppearanceRecord.fromLegacy(mode: "light", skin: "nope", base: "rojo", era: nil, icon: nil).base == defaults.base)
    #expect(StalkerAppearanceRecord.read(Data("no es json".utf8)) == defaults)
}

/// Build 23 and before kept five loose keys: the first read writes them as one record and removes them, once.
@Test func theLooseKeysMoveIntoTheRecordOnce() throws {
    let suite = "app.nu9ve.stalker.test.\(UUID().uuidString)"
    let store = try #require(UserDefaults(suiteName: suite))
    defer { store.removePersistentDomain(forName: suite) }
    #expect(StalkerAppearanceRecord.load(from: store) == StalkerAppearanceRecord.defaults)
    #expect(store.data(forKey: StalkerAppearanceRecord.key) == nil, "nothing saved, nothing written")

    for (key, value) in zip(StalkerAppearanceRecord.legacyKeys, ["dark", "win9x", "#5E7A4A", "original", "original"]) {
        store.set(value, forKey: key)
    }
    store.set("cristal", forKey: "settingsSection")
    let moved = StalkerAppearanceRecord.load(from: store)
    #expect(moved.mode == .dark && moved.themeSkin == .win9x && moved.base.hex == "#5E7A4A")
    #expect(moved.era == .original && moved.icon == .original && moved.contrast == .neutral)
    #expect(StalkerAppearanceRecord.legacyKeys.allSatisfy { store.object(forKey: $0) == nil })
    #expect(store.string(forKey: "settingsSection") == "cristal", "other keys stay")
    let saved = try #require(store.data(forKey: StalkerAppearanceRecord.key))
    #expect(String(decoding: saved, as: UTF8.self).hasPrefix(##"{"base":"#5E7A4A","contrast":"neutral""##))

    // A stray loose key later never overwrites the record.
    store.set("light", forKey: "theme.mode")
    #expect(StalkerAppearanceRecord.load(from: store) == moved)
}

/// Keys from a newer app survive a write; Restablecer keeps them and nothing else.
@Test func theRecordKeepsWhatItDoesNotRead() {
    let newer = Data(#"{"version":1,"skin":"terminal","mode":"light","future":{"x":1},"texture":"dither"}"#.utf8)
    let record = StalkerAppearanceRecord.read(newer)
    #expect(record.themeSkin == .terminal && record.texture == .dither)
    #expect(String(decoding: record.data, as: UTF8.self).contains(#""future":{"x":1}"#))
    let reset = record.reset(to: StalkerAppearanceRecord.defaults)
    #expect(reset.themeSkin == .glass && reset.texture == .auto && reset.unknown == record.unknown)
}

@Test func themeModeFollowsTheSystemUnlessTheSkinFixesIt() {
    func record(_ mode: String, _ skin: String) -> AppearanceRecord {
        StalkerAppearanceRecord.fromLegacy(mode: mode, skin: skin, base: nil, era: nil, icon: nil)
    }
    let system = StalkerAppearanceRecord.defaults
    #expect(system.followsSystem && system.isDark(systemDark: true) && !system.isDark(systemDark: false))
    let terminal = record("light", "terminal")
    #expect(terminal.isDark(systemDark: false) && !terminal.followsSystem)
    // A tinted Macintosh starts light in system mode; choosing dark still wins. Windows 9x follows the system.
    let mac = record("system", "classicMac")
    #expect(!mac.isDark(systemDark: true) && !mac.followsSystem)
    #expect(record("dark", "classicMac").isDark(systemDark: false))
    let win = record("system", "win9x")
    #expect(win.followsSystem && win.isDark(systemDark: true))
    #expect(StalkerTheme.presets.allSatisfy { ThemeColor(hex: $0.hex) != nil })
    #expect(Set(StalkerTheme.presets.map { StalkerTheme.name($0) }).count == StalkerTheme.presets.count)
}
