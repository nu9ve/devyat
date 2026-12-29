import CryptoKit
import Foundation
import Nu9veItems
import Nu9veJSON
import Nu9veMIDI
import Nu9veSettings
import Nu9veTranscript
import Testing
@testable import DevyatCore

/// A QA root of its own: items, settings and the library all hang from it (DEVYAT_QA_ROOT).
private struct Sandbox {
    let root: URL
    let paths: DevyatPaths
    let notes: VoiceNotes

    init() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("devyat-notes-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        paths = DevyatPaths(environment: [DevyatPaths.qaVariable: root.path])
        notes = try #require(VoiceNotes(paths: paths, library: paths.defaultLibrary, environment: [:]))
    }

    func remove() { try? FileManager.default.removeItem(at: root) }

    /// Every line of the log, parsed.
    func lines() throws -> [JSONValue] {
        let log = notes.itemsRoot.appendingPathComponent("devyat/log", isDirectory: true)
        return try FileManager.default.contentsOfDirectory(atPath: log.path).sorted().flatMap { name in
            try String(contentsOf: log.appendingPathComponent(name), encoding: .utf8)
                .split(separator: "\n").map { try JSONValue(parsing: String($0)) }
        }
    }
}

private func n(_ value: Double) -> JSONValue { JSONValue.double(value)! }

@Suite struct NoteCommandTests {
    @Test func toggleStartsAndStopsOnPressesOnly() {
        #expect(NoteCommand.decide(argument: "toggle", value: 1, capturing: false) == .start(.toggle))
        #expect(NoteCommand.decide(argument: "toggle", value: 0, capturing: true) == .none, "the release of the press that started it")
        #expect(NoteCommand.decide(argument: "toggle", value: 1, capturing: true) == .stop)
        #expect(NoteCommand.decide(argument: nil, value: nil, capturing: false) == .start(.toggle), "menu, shortcut, plain press")
        #expect(NoteCommand.decide(argument: nil, value: nil, capturing: true) == .stop)
    }

    @Test func holdRecordsWhileHeld() {
        #expect(NoteCommand.decide(argument: "hold", value: 1, capturing: false) == .start(.hold))
        #expect(NoteCommand.decide(argument: "hold", value: 1, capturing: true) == .none, "a second press while held")
        #expect(NoteCommand.decide(argument: "hold", value: 0, capturing: true) == .stop)
        #expect(NoteCommand.decide(argument: "hold", value: 0, capturing: false) == .none)
        // An agent before momentary actions sends a press without a value: the hold behaves as a toggle.
        #expect(NoteCommand.decide(argument: "hold", value: nil, capturing: false) == .start(.hold))
        #expect(NoteCommand.decide(argument: "hold", value: nil, capturing: true) == .stop)
        #expect(NoteCommand.decide(argument: "unknown", value: nil, capturing: false) == .start(.toggle))
    }

    @Test func shortcutTapTogglesAndHoldStopsOnRelease() {
        var key = HotKeyNoteGesture()
        // Tap: starts, the release leaves it running; the next tap stops it.
        #expect(key.press(capturing: false, at: 10) == .start(.toggle))
        #expect(key.release(capturing: true, at: 10.1) == .none)
        #expect(key.press(capturing: true, at: 20) == .stop)
        #expect(key.release(capturing: false, at: 20.1) == .none)
        // Held past the threshold: the release stops it.
        #expect(key.press(capturing: false, at: 30) == .start(.toggle))
        #expect(key.press(capturing: true, at: 30.3) == .none, "key repeat")
        #expect(key.release(capturing: true, at: 30 + HotKeyNoteGesture.holdAfter + 0.1) == .stop)
    }

    @Test func aTapIsMeasuredByTheKeyAndNotByWhenTheAppGotToIt() {
        // A busy app gets to the release half a second late: still a tap.
        var key = HotKeyNoteGesture()
        let down = HotKeyNoteGesture.time(of: 10, now: 10.01), up = HotKeyNoteGesture.time(of: 10.12, now: 10.62)
        #expect(key.press(capturing: false, at: down) == .start(.toggle))
        #expect(key.release(capturing: true, at: up) == .none)
        // Without the key's own time, or with one that cannot be right, the present.
        for odd in [nil, 0, -1, 200.1, 100] as [TimeInterval?] {
            #expect(HotKeyNoteGesture.time(of: odd, now: 200) == 200)
        }
    }

    @Test func catalogEntryAndStates() throws {
        let action = try #require(DevyatAction.find("notes.capture"))
        #expect(action.level == .act && action.momentary && action.argument == .noteMode && action.kind == .trigger)
        let base = ActionContext(recording: .idle, canRecord: true, presets: [UUID()], selectedPreset: UUID())
        #expect(base.arguments(action) == ["toggle", "hold"])
        var context = base
        context.notes = .unavailable
        #expect(context.state(action.id, argument: "toggle") == .off)
        context.notes = .idle
        #expect(context.state(action.id, argument: "hold") == .available)
        #expect(context.state(action.id, argument: "nope") == .off)
        context.notes = .capturing(.hold)
        #expect(context.state(action.id, argument: "toggle") == .active)
        #expect(context.requestedLight(action.id, argument: "toggle")?.motion == .pulse, "a note being taken breathes")
        context.notes = .saving
        #expect(context.state(action.id, argument: "toggle") == .warning)
        let command = DevyatAction.commandsCatalog(presets: []).commands.first { $0.id == "notes.capture" }
        #expect(command?.arguments?.map(\.value) == ["toggle", "hold"])
    }

    @Test func launchpadFactoryHoldsANoteOnQuantiseInTheRecordingZone() throws {
        let launchpad = try #require(MIDIProfile.bundled().first { $0.id == "novation-launchpad-pro" })
        let device = ControllerFactory.device(for: launchpad, presets: [])
        let mapping = try #require(device.mappings.first { $0.control == "left-5" })
        #expect(mapping.action == "notes.capture" && mapping.argument == "hold")
        #expect(device.zones?.first?.controls.contains("left-5") == true)

        var learned = MIDIDeviceMap(match: "Launchpad", profile: launchpad.id)
        learned.zones = [MIDIZone(when: .recording, controls: ["left-8"])]
        #expect(ControllerFactory.addToRecordingZones(&learned, control: "pad-8-8"))
        #expect(learned.zones?.first?.controls == ["left-8", "pad-8-8"])
        #expect(!ControllerFactory.addToRecordingZones(&learned, control: "pad-8-8"), "once")
        var noZones = MIDIDeviceMap(match: "x", profile: nil)
        #expect(!ControllerFactory.addToRecordingZones(&noZones, control: "a"), "a map without zones keeps none")
    }
}

@Suite struct VoiceNotesTests {
    @Test func foldersFollowTheQARoot() throws {
        let box = try Sandbox()
        defer { box.remove() }
        #expect(box.notes.itemsRoot.path == box.root.path + "/Library/Application Support/nu9ve/items")
        #expect(box.notes.notesFolder.path == box.root.path + "/Movies/devyat/Notes")
        // NU9VE_ITEMS_DIR replaces the root; a relative one gives no folder at all.
        let custom = VoiceNotes(paths: box.paths, library: box.paths.defaultLibrary, environment: ["NU9VE_ITEMS_DIR": "/tmp/x-items"])
        #expect(custom?.itemsRoot.path == "/tmp/x-items")
        #expect(VoiceNotes(paths: box.paths, library: box.paths.defaultLibrary, environment: ["NU9VE_ITEMS_DIR": "rel"]) == nil)
    }

    @Test func aNoteDuringASessionIsAPersonalElementWithItsAudioAndTranscript() throws {
        let box = try Sandbox()
        defer { box.remove() }
        let session = "ded6fcd1-7019-42e1-835e-c25896147a7f"
        let id = try box.notes.begin(trigger: "midi", during: .init(session: session, tUS: 812_400_000))
        let folder = box.notes.folder(id)
        #expect(FileManager.default.fileExists(atPath: folder.path))
        #expect(box.notes.unfinished() == [id], "without audio it is a note to finish")

        let audio = Data((0..<4096).map { UInt8($0 % 251) })
        try audio.write(to: folder.appendingPathComponent(VoiceNotes.audioName))
        try box.notes.attachAudio(id: id, duration: 6.4)
        #expect(box.notes.unfinished().isEmpty)

        let transcript = Transcript.normalize([
            "contract": "nu9ve-transcript/1", "language": "es-MX", "provider": "apple_speech", "model": "SpeechTranscriber",
            "revision": "26.5", "duration": n(6.4), "text": "Claude, revisa la escena.",
            "words": [["start": n(0.2), "end": n(0.6), "word": "Claude,"]], "segments": [], "events": [],
        ])
        let item = try box.notes.attachTranscript(id: id, transcript: transcript)

        // Every line of the log passes the contract (§2.5) and the versions go 1, 2, 3.
        let lines = try box.lines()
        #expect(lines.count == 3)
        for line in lines { #expect(Items.problem(of: line) == nil, "\(line.canonicalText)") }
        #expect(lines.compactMap { $0["rev"]?.numberValue?.int64 } == [1, 2, 3])

        #expect(item["kind"]?.stringValue == "note")
        #expect(item["app"]?.stringValue == "devyat")
        #expect(item["privacy"]?.stringValue == "personal")
        #expect(item["source"]?["trigger"]?.stringValue == "midi")
        #expect(item["source"]?["command"]?.stringValue == "notes.capture")
        #expect(item["text"]?.stringValue == "Claude, revisa la escena.")
        #expect(item["language"]?.stringValue == "es-MX")
        #expect(item["body"]?["input"]?.stringValue == "voice")
        #expect(item["body"]?["duration_s"]?.numberValue?.double == 6.4)
        #expect(item["body"]?["transcript"]?["model"]?.stringValue == "SpeechTranscriber")
        #expect(item["body"]?["transcript"]?["revision"]?.stringValue == "26.5")
        #expect(item["body"]?["transcript"]?["final"]?.boolValue == true)

        let ref = try #require(item["refs"]?.arrayValue?.first)
        #expect(ref["rel"]?.stringValue == "during")
        #expect(ref["target"]?["app"]?.stringValue == "devyat")
        #expect(ref["target"]?["kind"]?.stringValue == "session")
        #expect(ref["target"]?["id"]?.stringValue == session)
        #expect(ref["t_us"]?.numberValue?.int64 == 812_400_000)

        // Files: absolute paths in the library (§2.3), with their sha256 and size.
        let files = try #require(item["files"]?.arrayValue)
        #expect(files.map { $0["role"]?.stringValue } == ["audio", "transcript"])
        let audioFile = files[0]
        #expect(audioFile["path"]?.stringValue == folder.appendingPathComponent("audio.m4a").standardizedFileURL.path)
        #expect(audioFile["sha256"]?.stringValue == SHA256.hash(data: audio).map { String(format: "%02x", $0) }.joined())
        #expect(audioFile["bytes"]?.numberValue?.int64 == 4096)
        let written = try Data(contentsOf: folder.appendingPathComponent("transcript.json"))
        #expect(Transcript.problem(of: written) == nil)
        #expect(files[1]["sha256"]?.stringValue == SHA256.hash(data: written).map { String(format: "%02x", $0) }.joined())

        let listed = try #require(box.notes.recent().first)
        #expect(listed.id == id && listed.text == "Claude, revisa la escena." && listed.transcribed && listed.session == session)
        #expect(listed.duration == 6.4)
    }

    @Test func aNoteAloneHasNoRefsAndAnInvalidTranscriptIsRefused() throws {
        let box = try Sandbox()
        defer { box.remove() }
        let id = try box.notes.begin(trigger: "hotkey", during: nil)
        let first = try #require(box.notes.recent().first)
        #expect(first.session == nil && first.text == nil && !first.transcribed)
        #expect(try box.lines().first?["refs"] == nil)
        #expect(throws: NoteError.self) {
            try box.notes.attachTranscript(id: id, transcript: ["contract": "nu9ve-transcript/1", "duration": -1, "text": "",
                                                                "words": [], "segments": []])
        }
        // An empty transcript is still a transcript: the note says nothing was heard.
        let empty = Transcript.normalize(["contract": "nu9ve-transcript/1", "duration": 1, "text": "", "words": [], "segments": []])
        try FileManager.default.createDirectory(at: box.notes.folder(id), withIntermediateDirectories: true)
        let item = try box.notes.attachTranscript(id: id, transcript: empty)
        #expect(item["text"] == .null && item["body"]?["transcript"]?["final"]?.boolValue == true)
    }

    @Test func deletingPurgesTheTextAndTrashesTheFolder() throws {
        let box = try Sandbox()
        defer { box.remove() }
        let id = try box.notes.begin(trigger: "menu", during: nil)
        let transcript = Transcript.normalize(["contract": "nu9ve-transcript/1", "duration": 1, "text": "secreto",
                                               "words": [], "segments": []])
        try box.notes.attachTranscript(id: id, transcript: transcript)
        try box.notes.delete(id: id)
        #expect(box.notes.recent().isEmpty)
        #expect(!FileManager.default.fileExists(atPath: box.notes.folder(id).path))
        let lines = try box.lines()
        #expect(lines.count == 1, "§3.1: the earlier versions are purged")
        #expect(lines[0]["deleted"]?.boolValue == true)
        #expect(!lines.map(\.canonicalText).joined().contains("secreto"))
    }

    @Test func recentIsNewestFirstAndLimited() throws {
        let box = try Sandbox()
        defer { box.remove() }
        var ids: [String] = []
        for _ in 0..<3 {
            ids.append(try box.notes.begin(trigger: "menu", during: nil))
            Thread.sleep(forTimeInterval: 0.01)
        }
        #expect(box.notes.recent(limit: 2).map(\.id) == [ids[2], ids[1]])
    }
}

@Suite struct SpeechLanguageTests {
    @Test func spanishByDefaultThenTheMachineThenDevyat() throws {
        let box = try Sandbox()
        defer { box.remove() }
        let setting = SpeechLanguageSetting(paths: box.paths, environment: [:])
        #expect(setting.root?.path == box.root.path + "/Library/Application Support/nu9ve/settings")
        #expect(setting.resolve() == .init(value: "es", layer: .default, problems: []))

        let root = try #require(setting.root)
        try Settings.write(root: root, path: "machine.json", changes: ["speech.language": "en"])
        #expect(setting.resolve().value == "en")
        #expect(setting.resolve().layer == .machine)

        try setting.set("pt-BR")
        #expect(setting.resolve() == .init(value: "pt-BR", layer: .app, problems: []))
        let written = try JSONValue(parsing: Data(contentsOf: root.appendingPathComponent("apps/devyat.json")))
        #expect(written["values"]?["speech.language"]?.stringValue == "pt-BR")

        try setting.set(nil)
        #expect(setting.resolve().layer == .machine, "back to what it inherits")
    }

    @Test func aBadValueIsShownAndDoesNotCount() throws {
        let box = try Sandbox()
        defer { box.remove() }
        let setting = SpeechLanguageSetting(paths: box.paths, environment: [:])
        let root = try #require(setting.root)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("apps"), withIntermediateDirectories: true)
        try Data(#"{"contract":"nu9ve-settings/1","values":{"speech.language":"Español!"}}"#.utf8)
            .write(to: root.appendingPathComponent("apps/devyat.json"))
        let resolved = setting.resolve()
        #expect(resolved.value == "es" && resolved.layer == .default)
        #expect(resolved.problems == ["devyat.json · speech.language: bad_value"])
        #expect(throws: (any Error).self) { try setting.set("no es una etiqueta") }
    }
}

// MARK: - Notes worth keeping, the microphone check and the silence at the ends

@Suite struct NoteSignalTests {
    @Test func theMicrophoneIsJudgedAfterItsFirstSecondAndALowVoiceOnlyLater() {
        // Before 1.2 s nothing is said: a device may still be waking.
        #expect(NoteSignal.check(peakDB: -120, elapsed: 0.8) == nil)
        // Digital silence (unplugged, muted) past 1.2 s.
        #expect(NoteSignal.check(peakDB: -120, elapsed: 1.3) == .silent)
        #expect(NoteSignal.check(peakDB: -95, elapsed: 2) == .silent)
        // A real microphone in a quiet room (−70 dBFS of its own noise) is not silence…
        #expect(NoteSignal.check(peakDB: -70, elapsed: 2) == nil)
        // …but if nothing rose over −55 after 4 s, the voice is very low: said, never blocked.
        #expect(NoteSignal.check(peakDB: -70, elapsed: 4.5) == .quiet)
        #expect(NoteSignal.check(peakDB: -40, elapsed: 30) == nil)
        #expect(NoteMicProblem(.quiet).blocks == false && NoteMicProblem(.silent).blocks)
    }

    @Test func aTouchByMistakeSilenceAndNoVoiceWithoutTextAreNotKept() {
        // The two empty notes of 2026-12-14 (pad touches): 0.01 s and 0.12 s.
        #expect(NoteSignal.discard(duration: 0.0107, peakDB: -30, activity: true, heard: "", transcribes: true) == .tooShort)
        #expect(NoteSignal.discard(duration: 0.117, peakDB: -30, activity: true, heard: "", transcribes: true) == .tooShort)
        #expect(NoteSignal.discard(duration: 5, peakDB: -120, activity: false, heard: "", transcribes: true) == .noSignal)
        #expect(NoteSignal.discard(duration: 5, peakDB: -60, activity: false, heard: " ", transcribes: true) == .noVoice)
        // Something heard, or a voice in the audio, or no engine to hear it: kept.
        #expect(NoteSignal.discard(duration: 5, peakDB: -60, activity: false, heard: "hola", transcribes: true) == nil)
        #expect(NoteSignal.discard(duration: 5, peakDB: -50, activity: true, heard: "", transcribes: true) == nil)
        #expect(NoteSignal.discard(duration: 5, peakDB: -60, activity: false, heard: "", transcribes: false) == nil)
        #expect(NoteSignal.discard(duration: 0.8, peakDB: -30, activity: true, heard: "sí", transcribes: true) == nil)
    }

    /// 50 ms windows: `lead` of noise, `voice` of speech, `tail` of noise.
    private func windows(lead: Int, voice: Int, tail: Int, noise: Float = -65, speech: Float = -25) -> [Float] {
        Array(repeating: noise, count: lead) + Array(repeating: speech, count: voice) + Array(repeating: noise, count: tail)
    }

    @Test func theSilenceOfTheEndsIsCutWithAMargin() throws {
        // 2 s of room, 3 s of voice, 1.5 s of room, at 48 kHz.
        let plan = try #require(SilenceTrim.plan(windowsDB: windows(lead: 40, voice: 60, tail: 30), sampleRate: 48_000, frames: 312_000))
        #expect(plan == (96_000 - 9_600)..<(240_000 + 9_600))
        // Digital zero around the voice: the same.
        let zero = try #require(SilenceTrim.plan(windowsDB: windows(lead: 40, voice: 60, tail: 30, noise: -120), sampleRate: 48_000, frames: 312_000))
        #expect(zero == plan)
    }

    @Test func aShortSilenceOrNoVoiceIsLeftAlone() {
        // The voice from the start and to the end: nothing to cut.
        #expect(SilenceTrim.plan(windowsDB: windows(lead: 0, voice: 60, tail: 0), sampleRate: 48_000, frames: 144_000) == nil)
        // Under the margin and a tenth: kept.
        #expect(SilenceTrim.plan(windowsDB: windows(lead: 5, voice: 60, tail: 5), sampleRate: 48_000, frames: 168_000) == nil)
        // Only room noise, or a constant hum: no voice, nothing cut, no activity.
        #expect(SilenceTrim.plan(windowsDB: Array(repeating: -60, count: 100), sampleRate: 48_000, frames: 240_000) == nil)
        #expect(!SilenceTrim.activity(Array(repeating: -60, count: 100) + [-55, -57]))
        // A click (one window) in the room is not a voice.
        var click = Array(repeating: Float(-65), count: 100); click[30] = -20
        #expect(!SilenceTrim.activity(click))
    }

    @Test func aVoiceUnderTheNoiseOfItsOwnStartIsKeptWhole() throws {
        // A quiet voice (−48) over a noisy room (−62) still stands out 14 dB and is found.
        let plan = try #require(SilenceTrim.plan(windowsDB: windows(lead: 30, voice: 40, tail: 30, noise: -62, speech: -48),
                                                 sampleRate: 48_000, frames: 240_000))
        #expect(plan.lowerBound == 72_000 - 9_600 && plan.upperBound == 168_000 + 9_600)
    }

    @Test func theTranscriptMovesWithTheCut() throws {
        let transcript = try JSONValue(parsing: """
            {"contract":"nu9ve-transcript/1","provider":"apple_speech","model":"SpeechTranscriber","duration":6.5,
             "epoch_us":5000000,"text":"hola mundo",
             "words":[{"start":2.0,"end":2.4,"word":"hola"},{"start":2.5,"end":3.0,"word":"mundo"}],
             "segments":[{"start":2.0,"end":3.0,"text":"hola mundo"}],"events":[]}
            """)
        let moved = VoiceNotes.shifted(transcript, by: 1.8, duration: 1.4)
        #expect(Transcript.problem(of: moved) == nil)
        #expect(moved["duration"]?.numberValue?.double == 1.4)
        #expect(moved["epoch_us"]?.numberValue?.int64 == 6_800_000)
        let words = try #require(moved["words"]?.arrayValue)
        #expect(abs((words[0]["start"]?.numberValue?.double ?? 0) - 0.2) < 1e-9)
        #expect(abs((words[1]["end"]?.numberValue?.double ?? 0) - 1.2) < 1e-9)
        let segment = try #require(moved["segments"]?.arrayValue?.first)
        #expect(abs((segment["start"]?.numberValue?.double ?? 0) - 0.2) < 1e-9)
        #expect(moved["text"]?.stringValue == "hola mundo")
    }
}
