import CryptoKit
import Foundation
import Nu9veItems
import Nu9veJSON
import Nu9veSettings
import Nu9veTranscript

// Voice notes (N0 and N1 of «Voz, notas y lo que se captura en la suite»): `notes.capture` records the
// microphone, the note is an element `note` of nu9ve-items-v1 written by devyat, its audio and transcript
// live in the library under `Notes/<id>/`, and the language heard comes from `speech.language`
// (nu9ve-settings-v1). This file knows no AVFoundation: the recorder and the engine are in DevyatCapture.

/// The two forms of `notes.capture`, its argument.
public enum NoteMode: String, CaseIterable, Sendable {
    /// One press starts, the next one stops.
    case toggle
    /// Records while the control (or the key) is held.
    case hold

    public var title: String {
        switch self {
        case .toggle: "Alternar"
        case .hold: "Mantener para hablar"
        }
    }

    /// No argument is the toggle (the menu, an agent before momentary actions).
    public init(argument: String?) { self = argument.flatMap(NoteMode.init(rawValue:)) ?? .toggle }
}

/// What one invocation of `notes.capture` does.
public enum NoteCommand {
    public enum Decision: Equatable, Sendable { case start(NoteMode), stop, none }

    /// `value` is surface §4's: 1 on press and 0 on release for a momentary action; nil from the menu, a shortcut,
    /// an agent before 0.5.2 or a plain press. Without a value a hold behaves as a toggle, so nothing is lost on an
    /// agent that does not send releases.
    public static func decide(argument: String?, value: Double?, capturing: Bool) -> Decision {
        let mode = NoteMode(argument: argument)
        guard let value else { return capturing ? .stop : .start(mode) }
        let down = value >= 0.5
        switch mode {
        case .toggle:
            guard down else { return .none }
            return capturing ? .stop : .start(.toggle)
        case .hold:
            if down { return capturing ? .none : .start(.hold) }
            return capturing ? .stop : .none
        }
    }
}

/// The global shortcut in both forms with one key: a short tap toggles, holding past `holdAfter` records until the
/// key goes up.
public struct HotKeyNoteGesture: Sendable {
    public static let holdAfter: TimeInterval = 0.45
    private var pressedAt: TimeInterval?
    /// The press that started the note being taken.
    private var startedByPress = false

    public init() {}

    public mutating func press(capturing: Bool, at time: TimeInterval) -> NoteCommand.Decision {
        guard pressedAt == nil else { return .none }   // key repeat
        pressedAt = time
        if capturing { startedByPress = false; return .stop }
        startedByPress = true
        return .start(.toggle)
    }

    /// When the key moved, by its event's own clock; `now` without one, or with one that cannot be right.
    public static func time(of event: TimeInterval?, now: TimeInterval) -> TimeInterval {
        guard let event, event > 0, event <= now, now - event < 60 else { return now }
        return event
    }

    public mutating func release(capturing: Bool, at time: TimeInterval) -> NoteCommand.Decision {
        defer { pressedAt = nil; startedByPress = false }
        guard let pressedAt, startedByPress, capturing else { return .none }
        return time - pressedAt >= Self.holdAfter ? .stop : .none
    }
}

/// A note as the menu shows it.
public struct VoiceNote: Identifiable, Equatable, Sendable {
    public let id: String
    public let created: Date
    public let text: String?
    public let language: String?
    public let duration: Double
    public let folder: URL
    public let audio: URL?
    /// Whether the transcript is in (`body.transcript`).
    public let transcribed: Bool
    /// The session it was taken during, if any.
    public let session: String?
    /// Written (`body.input: typed`, from an assistant or an automation) instead of said.
    public var typed: Bool = false
    /// `source.trigger`: `mcp` when an assistant wrote it.
    public var trigger: String? = nil
    /// The element's `tags`: the router's (`tipo:tarea`, `app:curado`…) and any other.
    public var tags: [String] = []

    public init(id: String, created: Date, text: String?, language: String?, duration: Double, folder: URL, audio: URL?,
                transcribed: Bool, session: String?, typed: Bool = false, trigger: String? = nil, tags: [String] = []) {
        self.id = id; self.created = created; self.text = text; self.language = language; self.duration = duration
        self.folder = folder; self.audio = audio; self.transcribed = transcribed; self.session = session
        self.typed = typed; self.trigger = trigger; self.tags = tags
    }
}

/// Writes and reads devyat's notes: its folder of nu9ve-items-v1 and `<library>/Notes/<id>/`.
public struct VoiceNotes: Sendable {
    public static let app = "devyat"
    /// The folder of the notes taken when the app was called Stalker. The suite cloud and the other computers know
    /// them by it, so they stay there: read, edited and deleted like the rest. New ones go to `app`.
    static let formerApp = "stalker"
    public static let command = "notes.capture"
    public static let audioName = "audio.m4a"
    public static let transcriptName = "transcript.json"
    /// The raw microphone while a note is taken, and what it needs to be finished after a crash.
    public static let captureName = "capture.f32"
    public static let captureInfoName = "capture.json"

    /// `items/` (§1): under the home folder, or under the QA root, or `NU9VE_ITEMS_DIR`.
    public let itemsRoot: URL
    /// The session library: notes go to its `Notes` folder, in sight in Finder.
    public let library: URL
    /// The library of before the app changed its name, where its notes' folders stayed.
    let formerLibrary: URL?

    public init(itemsRoot: URL, library: URL, formerLibrary: URL? = nil) {
        self.itemsRoot = itemsRoot; self.library = library; self.formerLibrary = formerLibrary
    }

    /// The folders for this run. Nil when nu9ve-items-v1 §1 gives no folder (a relative `NU9VE_ITEMS_DIR`).
    public init?(paths: DevyatPaths, library: URL, environment: [String: String] = ProcessInfo.processInfo.environment) {
        var env = environment
        if env["HOME"] == nil { env["HOME"] = paths.home.path }
        guard let root = Items.directory(windows: false, environment: env, qaRoot: paths.qaRoot?.path) else { return nil }
        self.init(itemsRoot: URL(fileURLWithPath: root, isDirectory: true), library: library, formerLibrary: paths.formerLibrary)
    }

    public var notesFolder: URL { library.appendingPathComponent("Notes", isDirectory: true) }
    /// Where a note's files are: `Notes/<id>` of the library, or of the former one when only that has it.
    public func folder(_ id: String) -> URL {
        let own = notesFolder.appendingPathComponent(id, isDirectory: true)
        guard let formerLibrary, !FileManager.default.fileExists(atPath: own.path) else { return own }
        let former = formerLibrary.appendingPathComponent("Notes/\(id)", isDirectory: true)
        return FileManager.default.fileExists(atPath: former.path) ? former : own
    }

    /// Every note, with the former app's.
    public func items() -> [String: JSONValue] {
        Items.readApp(root: itemsRoot, app: Self.app).items
            .merging(Items.readApp(root: itemsRoot, app: Self.formerApp).items) { own, _ in own }
    }

    /// The writer of the folder that has the note, and the note.
    private func writer(of id: String) throws -> (ItemsWriter, JSONValue) {
        for app in [Self.app, Self.formerApp] where Items.readApp(root: itemsRoot, app: app).items[id] != nil {
            let writer = try ItemsWriter(root: itemsRoot, app: app)
            if let item = writer.read().items[id] { return (writer, item) }
        }
        throw ItemsWriterError.unknown(id)
    }

    /// The session a note was taken during: its id and the instant, in µs of the session's clock (recording v1 §5).
    public struct During: Equatable, Sendable {
        public let session: String
        public let tUS: Int64
        public init(session: String, tUS: Int64) { self.session = session; self.tUS = tUS }
    }

    /// Starts a note: its element (rev 1, without audio yet) and its folder. Written at the start so a note cut by a
    /// crash is found and finished at the next launch (`unfinished`).
    @discardableResult
    public func begin(trigger: String, during: During?) throws -> String {
        var fields: JSONObject = [
            "privacy": "personal",
            "source": ["trigger": .string(trigger), "command": .string(Self.command)],
            "body": ["input": "voice", "duration_s": 0],
        ]
        if let during {
            fields["refs"] = [["rel": "during", "target": ["app": .string(Self.app), "kind": "session", "id": .string(during.session)],
                               "t_us": .int64(max(0, during.tUS))]]
        }
        let item = try ItemsWriter(root: itemsRoot, app: Self.app).create(kind: "note", fields: fields)
        let id = item["id"]!.stringValue!
        try FileManager.default.createDirectory(at: folder(id), withIntermediateDirectories: true,
                                                attributes: [.posixPermissions: 0o700])
        return id
    }

    /// The audio is in: `files` gets `audio.m4a` with its `sha256` and `bytes`, and `body.duration_s`.
    @discardableResult
    public func attachAudio(id: String, duration: Double) throws -> JSONValue {
        let (writer, last) = try writer(of: id)
        let audio = try Self.file(role: "audio", url: folder(id).appendingPathComponent(Self.audioName))
        var body = last["body"]?.objectValue ?? JSONObject()
        body["input"] = "voice"
        body["duration_s"] = JSONValue.double(max(0, duration.isFinite ? duration : 0)) ?? 0
        return try writer.update(id: id, changes: ["files": [audio], "body": .object(body)])
    }

    /// The transcript is in: `transcript.json` (validated, nu9ve-transcript-v1 §2.4), and the element gets
    /// `text`, `language` and `body.transcript`.
    @discardableResult
    public func attachTranscript(id: String, transcript: JSONValue) throws -> JSONValue {
        if let problem = Transcript.problem(of: transcript) { throw NoteError.transcript(problem) }
        let url = folder(id).appendingPathComponent(Self.transcriptName)
        try Durable.replace(url, with: transcript.canonicalData, full: false)
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
        let (writer, last) = try writer(of: id)
        var files = (last["files"]?.arrayValue ?? []).filter { $0["role"]?.stringValue != "transcript" }
        files.append(try Self.file(role: "transcript", url: url))
        var body = last["body"]?.objectValue ?? JSONObject()
        var info: JSONObject = ["model": .string(transcript["model"]?.stringValue ?? transcript["provider"]?.stringValue ?? "speech"),
                                "final": true]
        info["revision"] = transcript["revision"]?.stringValue.map(JSONValue.string) ?? .null
        body["transcript"] = .object(info)
        let text = Self.itemText(transcript["text"]?.stringValue ?? "")
        let language = transcript["language"]?.stringValue.flatMap(Self.itemLanguage)
        return try writer.update(id: id, changes: ["files": .array(files), "body": .object(body),
                                                   "text": text.map(JSONValue.string) ?? .null,
                                                   "language": language.map(JSONValue.string) ?? .null])
    }

    /// Runs the router on a note's text as it is now and, when its tags change, writes them as a new version (under
    /// `writer.lock`, items §3: the writer rereads the latest version and sets only `tags` on it). Returns the routing,
    /// the tags the note has (or would have) and whether they changed; nil for an unknown or deleted note. `dryRun`
    /// reads without the writer and writes nothing.
    @discardableResult
    public func route(id: String, vocabulary: NoteVocabulary, dryRun: Bool = false) throws -> (routing: NoteRouting, tags: [String], changed: Bool)? {
        guard let item = items()[id], item["deleted"]?.boolValue != true, item["kind"]?.stringValue == "note" else { return nil }
        let routing = NoteRouter.route(item["text"]?.stringValue, vocabulary: vocabulary)
        let existing = (item["tags"]?.arrayValue ?? []).compactMap(\.stringValue)
        let tags = NoteRouter.merged(existing: existing, routed: routing.tags)
        guard tags != existing else { return (routing, tags, false) }
        if !dryRun { try writer(of: id).0.update(id: id, changes: ["tags": .array(tags.map(JSONValue.string))]) }
        return (routing, tags, true)
    }

    /// The notes as the router and the digest read them: every live note, newest first, with its element.
    public func all() -> [(note: VoiceNote, item: JSONValue)] {
        items().values
            .filter { $0["kind"]?.stringValue == "note" && $0["deleted"]?.boolValue != true }
            .compactMap { item in note(item).map { ($0, item) } }
            .sorted { ($0.note.created, $0.note.id) > ($1.note.created, $1.note.id) }
    }

    /// Deletes a note: the version with `deleted` (which purges its text from the log, §3.1), then its folder to the
    /// Trash, where it can still be taken back.
    public func delete(id: String) throws {
        try writer(of: id).0.delete(id: id)
        let folder = folder(id)
        if FileManager.default.fileExists(atPath: folder.path) { try FileManager.default.trashItem(at: folder, resultingItemURL: nil) }
    }

    /// The notes, newest first, deleted ones left out.
    public func recent(limit: Int = 10) -> [VoiceNote] {
        items().values
            .filter { $0["kind"]?.stringValue == "note" && $0["deleted"]?.boolValue != true }
            .compactMap(note)
            .sorted { ($0.created, $0.id) > ($1.created, $1.id) }
            .prefix(max(0, limit)).map { $0 }
    }

    /// Voice notes cut before their audio was written (the app quit or crashed while taking them). A written note has
    /// no audio and is never one.
    public func unfinished() -> [String] {
        items().values
            .filter { $0["kind"]?.stringValue == "note" && $0["deleted"]?.boolValue != true
                && $0["body"]?["input"]?.stringValue != "typed"
                && !($0["files"]?.arrayValue ?? []).contains { $0["role"]?.stringValue == "audio" } }
            .compactMap { $0["id"]?.stringValue }.sorted()
    }

    func note(_ item: JSONValue) -> VoiceNote? {
        guard let id = item["id"]?.stringValue, let created = item["created_at"]?.stringValue.flatMap(Self.date) else { return nil }
        let files = item["files"]?.arrayValue ?? []
        let audio = files.first { $0["role"]?.stringValue == "audio" }?["path"]?.stringValue.map { URL(fileURLWithPath: $0) }
        let session = item["refs"]?.arrayValue?.first { $0["rel"]?.stringValue == "during" }?["target"]?["id"]?.stringValue
        return VoiceNote(id: id, created: created, text: item["text"]?.stringValue, language: item["language"]?.stringValue,
                         duration: item["body"]?["duration_s"]?.numberValue?.double ?? 0, folder: folder(id), audio: audio,
                         transcribed: item["body"]?["transcript"]?.objectValue != nil, session: session,
                         typed: item["body"]?["input"]?.stringValue == "typed", trigger: item["source"]?["trigger"]?.stringValue,
                         tags: (item["tags"]?.arrayValue ?? []).compactMap(\.stringValue))
    }

    /// §2.3: the absolute path, its `sha256` and its size.
    static func file(role: String, url: URL) throws -> JSONValue {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var hash = SHA256()
        var bytes: Int64 = 0
        while let chunk = try handle.read(upToCount: 1 << 20), !chunk.isEmpty {
            hash.update(data: chunk)
            bytes += Int64(chunk.count)
        }
        let digest = hash.finalize().map { String(format: "%02x", $0) }.joined()
        return ["role": .string(role), "path": .string(url.standardizedFileURL.path), "sha256": .string(digest), "bytes": .int64(bytes)]
    }

    /// `text` of §2: up to 64 KiB, without control characters other than line breaks and tabs; nil when empty.
    static func itemText(_ text: String) -> String? {
        let clean = Transcript.clean(text, allowLines: true)
        guard !clean.isEmpty else { return nil }
        var out = ""
        var size = 0
        for character in clean {
            let count = String(character).utf8.count
            guard size + count <= Items.maxText else { break }
            out.append(character); size += count
        }
        return out
    }

    /// `language` of §2, or nil when the engine gave something else.
    static func itemLanguage(_ tag: String) -> String? {
        let parts = tag.split(separator: "-", omittingEmptySubsequences: false)
        guard let first = parts.first, (2...3).contains(first.count), first.allSatisfy({ $0.isASCII && $0.isLowercase }),
              parts.dropFirst().allSatisfy({ (2...8).contains($0.count) && $0.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber) } })
        else { return nil }
        return tag
    }

    public static func date(_ text: String) -> Date? {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = formatter.date(from: text) { return date }
        formatter.formatOptions = [.withInternetDateTime]
        return formatter.date(from: text)
    }
}

public enum NoteError: Error, LocalizedError, Equatable {
    case transcript(String)
    case noFolder

    public var errorDescription: String? {
        switch self {
        case .transcript(let code): "La transcripción no es válida (\(code))."
        case .noFolder: "No hay carpeta de elementos (NU9VE_ITEMS_DIR no es absoluta)."
        }
    }
}

/// The language a note is heard in: `speech.language` of nu9ve-settings-v1, resolved through devyat's layers.
/// devyat runs without a person's profile, so its layers are `apps/devyat.json` and `machine.json`, then the
/// catalog's default (`es`). Settings writes the `app` layer: the voice of devyat, apart from its interface.
public struct SpeechLanguageSetting: Sendable {
    public static let key = "speech.language"
    public let root: URL?

    public init(root: URL?) { self.root = root }

    public init(paths: DevyatPaths, environment: [String: String] = ProcessInfo.processInfo.environment) {
        var env = environment
        if env["HOME"] == nil { env["HOME"] = paths.home.path }
        root = Settings.directory(windows: false, environment: env, qaRoot: paths.qaRoot?.path)
            .map { URL(fileURLWithPath: $0, isDirectory: true) }
    }

    public struct Resolved: Equatable, Sendable {
        /// A BCP 47 tag or `auto`.
        public let value: String
        public let layer: Settings.Layer
        /// Problems of the layers read, to show.
        public let problems: [String]
    }

    public func resolve() -> Resolved {
        guard let root else { return Resolved(value: "es", layer: .default, problems: []) }
        let read = Settings.readLayers(root: root, app: VoiceNotes.app, profileID: nil)
        let problems = read.flatMap { layer in
            (layer.read.problem.map { ["\(layer.url.lastPathComponent): \($0)"] } ?? [])
                + layer.read.problems.filter { $0.key == Self.key }.map { "\(layer.url.lastPathComponent) · \($0.key): \($0.problem)" }
        }
        guard let resolved = Settings.resolve(Settings.entries(read), key: Self.key),
              let value = resolved.value.stringValue else { return Resolved(value: "es", layer: .default, problems: problems) }
        return Resolved(value: value, layer: resolved.layer, problems: problems)
    }

    /// Sets devyat's own value (`apps/devyat.json`); nil goes back to what it inherits.
    public func set(_ value: String?) throws {
        guard let root, let path = Settings.layerFile(.app, app: VoiceNotes.app, profileID: nil) else { throw NoteError.noFolder }
        try Settings.write(root: root, path: path, changes: [Self.key: value.map(JSONValue.string) ?? .null])
    }

    /// What Settings says about where a value comes from.
    public static func origin(_ layer: Settings.Layer) -> String {
        switch layer {
        case .app, .profileApp: "de devyat"
        case .profile: "del perfil"
        case .machine: "de esta Mac"
        case .default: "de la suite"
        case .clip, .project: "del proyecto"
        }
    }
}

// MARK: - A note that is worth keeping

/// The checks of a voice note's signal, with their thresholds. The levels are RMS in dBFS of the voice before its gain,
/// as `NoteRecorder.level` and `NoteRecorder.rmsDB` measure them.
public enum NoteSignal {
    /// Digital silence, or almost: what an unplugged, muted or switched-off input gives (0, or under −100 dBFS). A real
    /// analog microphone never goes this low, not even in a quiet room: its own noise sits between −60 and −75 dBFS.
    public static let silentDB: Float = -90
    /// When the microphone is first judged: long enough for a device to wake and deliver its first buffers.
    public static let checkAfter: TimeInterval = 1.2
    /// Under this all along, the voice is very low (the bubble's waveform stays flat: its floor is −55 dBFS).
    public static let quietDB: Float = -55
    /// A pause to think before speaking is normal: «very low» is said only past this.
    public static let quietAfter: TimeInterval = 4
    /// A note shorter than this is a pad or key touched by mistake.
    public static let minimumDuration: TimeInterval = 0.7

    /// What the bubble says about the microphone `elapsed` seconds into the note, given the loudest buffer so far
    /// (`peakDB`, −120 before any buffer).
    public static func check(peakDB: Float, elapsed: TimeInterval) -> NoteMicProblem.Kind? {
        if elapsed >= checkAfter, peakDB <= silentDB { return .silent }
        if elapsed >= quietAfter, peakDB < quietDB { return .quiet }
        return nil
    }

    /// Why a finished note is not kept, or nil to keep it. `activity` is whether the audio rose over its own noise
    /// (`SilenceTrim.plan` found something); `heard` the text the live engine gave; `transcribes`, whether there is
    /// an engine at all (without one, a note is never dropped for lacking text).
    public static func discard(duration: Double, peakDB: Float, activity: Bool, heard: String, transcribes: Bool) -> NoteDiscard? {
        if duration < minimumDuration { return .tooShort }
        if peakDB <= silentDB { return .noSignal }
        if transcribes, !activity, heard.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return .noVoice }
        return nil
    }
}

/// A note that was not saved, and what the bubble and the panel say.
public enum NoteDiscard: Equatable, Sendable {
    case tooShort, noSignal, noVoice

    /// The bubble's last word, short.
    public var flash: String {
        switch self {
        case .tooShort, .noVoice: "Nada que guardar"
        case .noSignal: "Sin señal del micrófono"
        }
    }

    public var status: String {
        switch self {
        case .tooShort: "La nota duró menos de un segundo y no se guardó (un toque sin querer)."
        case .noSignal: "No llegó señal del micrófono y la nota no se guardó."
        case .noVoice: "No se oyó voz ni texto y la nota no se guardó."
        }
    }
}

/// Something wrong with the microphone of the note being taken, for the bubble.
public struct NoteMicProblem: Equatable, Sendable {
    public enum Kind: Equatable, Sendable {
        /// There is no input to record with.
        case noDevice
        /// The preset's input is not connected; the note records with another one.
        case missingChosen
        /// Nothing reaches the note: digital silence.
        case silent
        /// A signal, but very low all along. The note is recorded and kept.
        case quiet
    }

    public var kind: Kind
    /// The input the note records with, when known (not the session's).
    public var input: String?

    public init(_ kind: Kind, input: String? = nil) { self.kind = kind; self.input = input }

    public var message: String {
        let name = input.map { "«\($0)»" }
        switch kind {
        case .noDevice: return "No hay micrófono conectado."
        case .missingChosen:
            return "El micrófono del preset no está: se graba con \(name ?? "el del sistema")."
        case .silent:
            return "Sin señal \(name.map { "de \($0)" } ?? "del micrófono"): ¿está conectado y sin silenciar?"
        case .quiet:
            return "Se oye muy bajo\(name.map { " en \($0)" } ?? ""): ¿es el micrófono que querías?"
        }
    }

    /// Whether, as things are, nothing useful is being recorded.
    public var blocks: Bool { kind == .noDevice || kind == .silent }
}

/// The silence at the start and the end of a note, cut from its audio with a short margin.
public enum SilenceTrim {
    /// The analysis window: 50 ms, as `VoiceLevelAnalyzer`'s.
    public static let window: Double = 0.05
    /// What is kept around the voice, so a soft consonant or a breath is not clipped.
    public static let margin: Double = 0.2
    /// Sound must stand this far over the note's own noise (its 10th percentile) to count.
    public static let overNoiseDB: Float = 10
    /// A note whose loud part (95th percentile) is not this far over its noise has no voice: nothing is cut.
    public static let contrastDB: Float = 12
    /// A cut shorter than this is not worth it.
    public static let minimumCut: Double = 0.1

    /// The part of a note to keep, in frames, from the RMS (dBFS) of each `window` of it; nil when nothing is cut
    /// (no voice to find, or the silence is too short).
    public static func plan(windowsDB: [Float], sampleRate: Double, frames: Int64) -> Range<Int64>? {
        guard let found = sound(windowsDB) else { return nil }
        let win = Int64((sampleRate * window).rounded())
        let pad = Int64((sampleRate * margin).rounded())
        let cutMin = Int64((sampleRate * minimumCut).rounded())
        var start = max(0, Int64(found.lowerBound) * win - pad)
        var end = min(frames, Int64(found.upperBound) * win + pad)
        if start < cutMin { start = 0 }
        if frames - end < cutMin { end = frames }
        guard end > start, start > 0 || end < frames else { return nil }
        return start..<end
    }

    /// Whether the note rose over its own noise anywhere.
    public static func activity(_ windowsDB: [Float]) -> Bool { sound(windowsDB) != nil }

    /// The windows from the first to the last with sound (two in a row, so a click is not a voice).
    static func sound(_ db: [Float]) -> Range<Int>? {
        guard db.count >= 2 else { return nil }
        let sorted = db.sorted()
        let noise = sorted[sorted.count / 10]
        let loud = sorted[min(sorted.count - 1, sorted.count * 95 / 100)]
        guard loud - noise >= contrastDB else { return nil }
        let threshold = min(loud - 6, max(noise + overNoiseDB, loud - 35))
        let on = db.map { $0 >= threshold }
        guard let first = on.indices.dropLast().first(where: { on[$0] && on[$0 + 1] }),
              let last = on.indices.dropFirst().last(where: { on[$0] && on[$0 - 1] }) else { return nil }
        return first..<(last + 1)
    }
}

extension VoiceNotes {
    /// A transcript of the whole note moved to its trimmed audio: every time `offset` seconds earlier, `duration` the
    /// trimmed length, `epoch_us` later by the same, and the normal form again (nu9ve-transcript-v1 §3).
    public static func shifted(_ transcript: JSONValue, by offset: Double, duration: Double) -> JSONValue {
        guard var doc = transcript.objectValue, offset.isFinite, duration.isFinite else { return transcript }
        func move(_ key: String) {
            guard let rows = doc[key]?.arrayValue else { return }
            doc[key] = .array(rows.map { row in
                guard var object = row.objectValue else { return row }
                for field in ["start", "end"] {
                    if let value = object[field]?.numberValue?.double {
                        object[field] = JSONValue.double(max(0, value - offset)) ?? 0
                    }
                }
                return .object(object)
            })
        }
        move("words"); move("segments"); move("events")
        doc["duration"] = JSONValue.double(max(0, duration)) ?? 0
        if let epoch = doc["epoch_us"]?.numberValue?.int64 { doc["epoch_us"] = .int64(epoch + Int64((offset * 1_000_000).rounded())) }
        let moved = JSONValue.object(doc)
        guard Transcript.shapeProblem(moved) == nil else { return transcript }
        return Transcript.normalize(moved)
    }
}
