import Foundation

/// Exact rational timestamps. Seconds rendered in UI must never become the timing authority.
public struct MediaTime: Codable, Equatable, Sendable {
    public var value: Int64
    public var timescale: Int32

    public init(value: Int64, timescale: Int32) {
        self.value = value; self.timescale = timescale
    }

    public static let zero = MediaTime(value: 0, timescale: 1)

    public var seconds: Double { timescale > 0 ? Double(value) / Double(timescale) : .nan }
    public var isValid: Bool { timescale > 0 }
}

public enum TrackKind: String, Codable, CaseIterable, Sendable {
    case screen, systemAudio, microphone

    public var isAudio: Bool { self != .screen }
}

public enum SessionStatus: String, Codable, Sendable {
    case preparing, recording, finalizing, completed, interrupted, failed
}

public struct ScreenAudioAttachment: Codable, Equatable, Sendable {
    public enum State: String, Codable, Sendable {
        case pending, embedded, notRequested, noSamples, noOverlap, failed
    }
    /// `live`: written into screen.mov during capture. `remux`: rebuilt after stop
    /// from the independent system track because the live track could not continue.
    public enum Method: String, Codable, Sendable { case live, remux }
    public var state: State
    public var sourceTrackID = "systemAudio"
    public var method: Method?
    public init(state: State, method: Method? = nil) { self.state = state; self.method = method }
}

/// A span, in session time, where a track received no samples although it was active.
public struct TimeGap: Codable, Equatable, Sendable {
    public var start: MediaTime
    public var end: MediaTime
    public init(start: MediaTime, end: MediaTime) { self.start = start; self.end = end }
}

/// Where the captured content was on screen when recording started, in global
/// CoreGraphics points (origin at the top-left of the main display).
public struct ScreenGeometry: Codable, Equatable, Sendable {
    public var displayUUID: String?
    public var x: Double
    public var y: Double
    public var width: Double
    public var height: Double
    public var pointPixelScale: Double

    public init(displayUUID: String?, x: Double, y: Double, width: Double, height: Double, pointPixelScale: Double) {
        self.displayUUID = displayUUID; self.x = x; self.y = y
        self.width = width; self.height = height; self.pointPixelScale = pointPixelScale
    }
}

/// A screen resolved by the capture engine just before the session is created.
public struct ScreenTarget: Sendable {
    public var label: String
    public var width: Int
    public var height: Int
    public var geometry: ScreenGeometry
    /// 1-based position; track 1 is the primary screen (`screen`, `screen.mov`).
    public var index: Int

    public init(label: String, width: Int, height: Int, geometry: ScreenGeometry, index: Int = 1) {
        self.label = label; self.width = width; self.height = height; self.geometry = geometry; self.index = index
    }

    public var trackID: String { SessionLayout.trackID(kind: .screen, index: index) }
}

public struct TrackManifest: Codable, Equatable, Sendable {
    public var id: String
    public var kind: TrackKind
    public var relativePath: String
    public var streamIndex: Int = 0
    public var useForSync: Bool
    public var includeInMix: Bool
    /// First accepted sample in session time. In v3 it is informational: every
    /// file already starts at the session epoch.
    public var firstPTS: MediaTime?
    public var lastEndPTS: MediaTime?
    public var acceptedSamples: Int = 0
    public var droppedSamples: Int = 0
    /// Optional actual encoding of the independent audio source; probe remains authoritative.
    public var audioEncoding: String?
    public var sampleRate: Double?
    public var channels: UInt32?
    /// Microphone (rev. 1.5): the 0-based device inputs the file holds, in order, when it keeps
    /// fewer than the device delivered (`[0]` = input 1 only). Absent: every input as delivered.
    public var inputs: [Int]?
    /// Microphone (rev. 1.5): inputs the device delivered, when `inputs` is a subset.
    public var deviceChannels: UInt32?
    // v3 additions; absent in v1/v2 manifests.
    public var label: String?
    public var segment: Int?
    public var width: Int?
    public var height: Int?
    public var geometry: ScreenGeometry?
    public var gaps: [TimeGap]?
    /// Why the track stopped early or degraded. The rest of the session is unaffected.
    public var issue: String?
    /// The first frame is held from the epoch so the movie never opens on an empty edit.
    public var firstFrameHeld: Bool?
    /// Audio tracks: spans, in session time (ms), where the signal was above
    /// `activityThresholdDB` (raw, before voice gain; 300 ms hangover, ≥ 50 ms).
    public var activity: [TimeGap]?
    public var activityThresholdDB: Double?

    public init(kind: TrackKind, useForSync: Bool = false, includeInMix: Bool = true) {
        id = kind.rawValue; self.kind = kind
        relativePath = "\(kind.rawValue).mov"
        self.useForSync = useForSync; self.includeInMix = includeInMix
    }
}

public struct ManifestCanvas: Codable, Equatable, Sendable {
    public var id: UUID
    public var name: String
    public var trackID: String
    /// Normalized 0...1 over the track's picture, top-left origin.
    public var rect: [Double]
}

/// What was done to produce the voice file, so importers know it is not the raw source.
public struct VoiceRendering: Codable, Equatable, Sendable {
    public var channel: Int?
    public var channels: Int
    public var level: VoiceLevelMode
    /// Gain actually applied (manual value, or the one computed in auto).
    public var appliedGainDB: Double
    public var targetDB: Double?
    /// Speech level measured before gain (90th percentile of 50 ms window peaks).
    public var measuredSpeechDB: Double?
    public var limiterCeilingDB: Double?
    public var limitedSamples: Int

    public init(channel: Int?, channels: Int, level: VoiceLevelMode, appliedGainDB: Double, targetDB: Double?,
                measuredSpeechDB: Double?, limiterCeilingDB: Double?, limitedSamples: Int) {
        self.channel = channel; self.channels = channels; self.level = level; self.appliedGainDB = appliedGainDB
        self.targetDB = targetDB; self.measuredSpeechDB = measuredSpeechDB; self.limiterCeilingDB = limiterCeilingDB
        self.limitedSamples = limitedSamples
    }
}

/// Files derived at stop. Each one can be regenerated from the sources.
public struct SessionOutputs: Codable, Equatable, Sendable {
    public var voice: String?
    public var voiceRendering: VoiceRendering?
    public var events: String?
    public var eventCount: Int?
    public var highlights: String?
    public init() {}
}

public enum SessionLayout {
    public static let sourcesDirectory = "sources"
    public static let events = "events.ndjson"
    public static let highlights = "highlights.json"
    public static let voiceWAV = "mic.wav"
    public static let voiceCAF = "mic.caf"

    public static func trackID(kind: TrackKind, index: Int) -> String {
        index <= 1 ? kind.rawValue : "\(kind.rawValue)-\(index)"
    }

    public static func path(kind: TrackKind, index: Int) -> String {
        let suffix = index <= 1 ? "" : "-\(index)"
        switch kind {
        case .screen: return "screen\(suffix).mov"
        case .systemAudio: return "\(sourcesDirectory)/system\(suffix).mov"
        case .microphone: return "\(sourcesDirectory)/mic\(suffix).mov"
        }
    }

    /// Only the contract's leaf names are accepted. Importers must repeat this check.
    static func isValid(path: String, kind: TrackKind) -> Bool {
        switch kind {
        case .screen: path.wholeMatch(of: #/screen(-[1-9][0-9]?)?\.mov/#) != nil
        case .systemAudio: path.wholeMatch(of: #/sources/system(-[1-9][0-9]{0,2})?\.mov/#) != nil
        case .microphone: path.wholeMatch(of: #/sources/mic(-[1-9][0-9]{0,2})?\.mov/#) != nil
        }
    }
}

public struct SessionManifest: Codable, Sendable {
    public static let currentSchemaVersion = 3
    public static let sessionOrigin = "sessionEpoch"
    public var schemaVersion = SessionManifest.currentSchemaVersion
    public var producer = CaptureNames.producer
    public var producerVersion = "0.5.2"
    public var screenAudio: ScreenAudioAttachment?
    public var sessionID: UUID
    public var createdAt: Date
    public var endedAt: Date?
    /// RFC3339 with milliseconds, sampled next to the capture epoch. Display/grouping only.
    public var epochWallClock: String?
    public var captureTimeZone: String?
    public var status: SessionStatus = .preparing
    public var preset: RecordingPreset
    public var clock = "coremedia-host-clock"
    /// v3: `sessionEpoch` — t=0 of every file is the epoch. Absent in v1/v2 (per-file origin at firstPTS).
    public var timeOrigin: String?
    public var epoch: MediaTime?
    public var duration: MediaTime?
    public var tracks: [TrackManifest]
    public var canvases: [ManifestCanvas]?
    public var outputs: SessionOutputs?
    public var warnings: [String] = []
    public var failure: String?
    public var captureSource: String
    public var width: Int
    public var height: Int
    /// Optional, absent when the session was recorded without a project (revision 1.2).
    public var project: SessionProject?

    public init(preset: RecordingPreset, screens: [ScreenTarget], source: String) {
        sessionID = UUID(); createdAt = Date(); self.preset = preset
        timeOrigin = Self.sessionOrigin
        screenAudio = ScreenAudioAttachment(state: preset.systemAudioEnabled ? .pending : .notRequested)
        captureSource = source
        width = screens.first?.width ?? 0; height = screens.first?.height ?? 0
        tracks = screens.enumerated().map { index, screen in
            var track = TrackManifest(kind: .screen)
            track.id = SessionLayout.trackID(kind: .screen, index: index + 1)
            track.relativePath = SessionLayout.path(kind: .screen, index: index + 1)
            track.label = screen.label; track.width = screen.width; track.height = screen.height
            track.geometry = screen.geometry
            return track
        }
        if preset.systemAudioEnabled { tracks.append(Self.audioTrack(.systemAudio, segment: 1, preset: preset)) }
        if preset.microphoneEnabled { tracks.append(Self.audioTrack(.microphone, segment: 1, preset: preset)) }
        canvases = preset.canvases.map {
            ManifestCanvas(id: $0.id, name: $0.name, trackID: "screen", rect: [$0.x, $0.y, $0.width, $0.height])
        }
        outputs = SessionOutputs()
    }

    private static func audioTrack(_ kind: TrackKind, segment: Int, preset: RecordingPreset) -> TrackManifest {
        var track = kind == .microphone
            ? TrackManifest(kind: .microphone, useForSync: true, includeInMix: preset.microphonePurpose == .voice)
            : TrackManifest(kind: .systemAudio)
        track.id = SessionLayout.trackID(kind: kind, index: segment)
        track.relativePath = SessionLayout.path(kind: kind, index: segment)
        track.segment = segment
        return track
    }

    public var usesSessionOrigin: Bool { schemaVersion >= 3 }

    /// Session time of t=0 inside the track's file: `T_session = T_file + origin`.
    public func fileOrigin(of track: TrackManifest) -> MediaTime? {
        usesSessionOrigin ? .zero : track.firstPTS
    }

    public func tracks(of kind: TrackKind) -> [TrackManifest] { tracks.filter { $0.kind == kind } }

    /// Appends the next file segment of an audio track (format change mid-session).
    public mutating func addSegment(of kind: TrackKind) -> TrackManifest {
        let next = tracks(of: kind).count + 1
        let track = Self.audioTrack(kind, segment: next, preset: preset)
        tracks.append(track)
        return track
    }

    public func validate() throws {
        guard (1...Self.currentSchemaVersion).contains(schemaVersion), CaptureNames.isProducer(producer), width >= 2, height >= 2 else {
            throw RecorderError.storage("Manifest de sesión incompatible.")
        }
        guard !tracks(of: .screen).isEmpty, tracks.first?.kind == .screen,
              Set(tracks.map(\.id)).count == tracks.count,
              Set(tracks.map(\.relativePath)).count == tracks.count else {
            throw RecorderError.storage("Tracks duplicados o pantalla ausente.")
        }
        if schemaVersion < 3 {
            guard Set(tracks.map(\.kind)).count == tracks.count,
                  tracks.allSatisfy({ $0.relativePath == "\($0.kind.rawValue).mov" }) else {
                throw RecorderError.storage("Ruta o estadísticas de track inválidas.")
            }
        } else {
            guard timeOrigin == Self.sessionOrigin,
                  tracks.allSatisfy({ SessionLayout.isValid(path: $0.relativePath, kind: $0.kind) }) else {
                throw RecorderError.storage("Ruta de track fuera del contrato v3.")
            }
        }
        for track in tracks {
            guard track.streamIndex == 0, track.acceptedSamples >= 0, track.droppedSamples >= 0 else {
                throw RecorderError.storage("Ruta o estadísticas de track inválidas.")
            }
            if let first = track.firstPTS, let end = track.lastEndPTS {
                guard first.isValid, end.isValid, first.seconds >= 0, end.seconds >= first.seconds else {
                    throw RecorderError.storage("Timestamps de track inválidos.")
                }
            } else if track.acceptedSamples > 0 {
                throw RecorderError.storage("Track con muestras sin timestamps.")
            }
            for gap in (track.gaps ?? []) + (track.activity ?? []) where !(gap.start.isValid && gap.end.isValid && gap.end.seconds > gap.start.seconds) {
                throw RecorderError.storage("Hueco o actividad de track inválido.")
            }
        }
        if let duration, !(duration.isValid && duration.seconds >= 0) {
            throw RecorderError.storage("Duración inválida.")
        }
        if let epoch, !epoch.isValid { throw RecorderError.storage("Reloj inválido.") }
        if schemaVersion >= 2, status == .completed, screenAudio == nil || screenAudio?.state == .pending {
            throw RecorderError.storage("El respaldo con audio no tiene resultado de finalización.")
        }
        if let outputs {
            guard [nil, SessionLayout.voiceWAV, SessionLayout.voiceCAF].contains(outputs.voice),
                  [nil, SessionLayout.events].contains(outputs.events),
                  [nil, SessionLayout.highlights].contains(outputs.highlights) else {
                throw RecorderError.storage("Archivo derivado fuera del contrato.")
            }
        }
        try project?.validate()
        for canvas in canvases ?? [] {
            guard canvas.rect.count == 4, canvas.rect.allSatisfy({ $0.isFinite && $0 >= 0 && $0 <= 1 + 1e-6 }),
                  tracks.contains(where: { $0.id == canvas.trackID && $0.kind == .screen }) else {
                throw RecorderError.storage("Vista inválida en el manifest.")
            }
        }
    }
}

public enum SessionFiles {
    public static func create(in directory: URL, manifest: SessionManifest) throws -> URL {
        try LibraryDestination.validate(directory)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyy-MM-dd_HH-mm-ss"
        formatter.locale = Locale(identifier: "en_US_POSIX")
        let base = "devyat_\(formatter.string(from: manifest.createdAt))"
        var session: URL?
        for attempt in 1...99 {
            let name = attempt == 1 ? "\(base).devyat" : "\(base)_\(attempt).devyat"
            let candidate = directory.appendingPathComponent(name, isDirectory: true)
            do {
                try FileManager.default.createDirectory(at: candidate, withIntermediateDirectories: false)
                session = candidate; break
            } catch CocoaError.fileWriteFileExists { continue }
        }
        guard let session else { throw RecorderError.storage("No se pudo crear una carpeta de sesión nueva.") }
        try FileManager.default.createDirectory(at: session.appendingPathComponent(SessionLayout.sourcesDirectory), withIntermediateDirectories: false)
        try AtomicJSON.write(manifest, to: session.appendingPathComponent("manifest.json"))
        return session
    }

    /// Marks a finished session `completed`, the last write it ever gets.
    ///
    /// Order: every file is flushed; with a project the folder is renamed atomically
    /// to its contract name (`-N[]` if taken); then manifest.json is replaced in one
    /// atomic rename with `status: completed`. An interruption leaves the previous
    /// `finalizing` manifest, so a bundle is never `completed` half-way. A rename
    /// that fails for another reason keeps the current name with a warning.
    public static func complete(_ manifest: SessionManifest, at directory: URL,
                                timeZone: TimeZone = .current) throws -> (url: URL, manifest: SessionManifest) {
        let exclusion = try MutationLock(CoordinatedRetitle.sessionLock(directory, id: manifest.sessionID.uuidString.lowercased()))
        defer { exclusion.closeLock() }
        var final = manifest
        final.status = .completed
        try final.validate()
        let marker = directory.appendingPathComponent("manifest.json")
        if let current = try? AtomicJSON.read(SessionManifest.self, from: marker) {
            guard current.status != .completed else { throw RecorderError.storage("La sesión ya está completa; no se reescribe.") }
            guard current.sessionID == final.sessionID else { throw RecorderError.storage("La carpeta pertenece a otra sesión.") }
        }
        try Durable.syncTree(directory)
        var url = directory
        if let project = final.project {
            do {
                for attempt in 1...99 {
                    guard let name = MediaNaming.bundleName(createdAt: final.createdAt, duration: final.duration,
                                                            project: project, timeZone: timeZone, attempt: attempt,
                                                            producer: final.producer) else { break }
                    if name == directory.lastPathComponent { break }
                    let candidate = directory.deletingLastPathComponent().appendingPathComponent(name, isDirectory: true)
                    if try Durable.renameExclusive(directory, to: candidate) {
                        url = candidate
                        try Durable.sync(directory.deletingLastPathComponent(), full: false)
                        break
                    }
                }
                if url == directory, ["devyat_", "Stalker_"].contains(where: directory.lastPathComponent.hasPrefix) {
                    final.warnings.append("No hubo un nombre libre para la carpeta del proyecto; se conservó \(directory.lastPathComponent).")
                }
            } catch {
                final.warnings.append("No se pudo renombrar la carpeta: \(error.localizedDescription) Se conservó \(directory.lastPathComponent).")
            }
        }
        try Durable.replace(url.appendingPathComponent("manifest.json"), with: AtomicJSON.encode(final))
        return (url, final)
    }

    /// Completed metadata may only be changed through nüün with inherited exclusion.
    @available(*, deprecated, message: "Use RetitleClient through nüün")
    public static func retitle(at directory: URL, project: SessionProject,
                               timeZone: TimeZone = .current) throws -> (url: URL, manifest: SessionManifest) {
        throw RecorderError.storage("Retitle requiere coordinación vigente de nüün; archived:false no autoriza escribir.")
    }

    /// Inspect only. Finder metadata left after nüün release is not an interrupted capture.
    public static func unfinished(in directory: URL) throws -> [URL] {
        guard FileManager.default.fileExists(atPath: directory.path) else { return [] }
        return try FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: [.isDirectoryKey, .isSymbolicLinkKey])
            .filter { url in
                guard CaptureNames.isBundle(url.lastPathComponent),
                      let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey]) else { return false }
                return values.isDirectory == true && values.isSymbolicLink != true
            }
            .filter { url in
                if let manifest = try? AtomicJSON.read(SessionManifest.self, from: url.appendingPathComponent("manifest.json")) {
                    return manifest.status != .completed
                }
                // An empty/malformed capture is still reviewable. Ignore only clear
                // Finder leftovers, containing metadata and no media or manifest.
                let walker = FileManager.default.enumerator(at: url, includingPropertiesForKeys: nil)
                let hasMetadata = walker?.contains { entry in
                    guard let file = entry as? URL else { return false }
                    return file.lastPathComponent == ".DS_Store" || file.lastPathComponent.hasPrefix("._")
                } ?? false
                return !(hasMetadata && isFinderResidue(url))
            }.sorted { $0.lastPathComponent > $1.lastPathComponent }
    }

    private static func isFinderResidue(_ directory: URL) -> Bool {
        guard let entries = try? FileManager.default.contentsOfDirectory(at: directory,
            includingPropertiesForKeys: [.isDirectoryKey, .isSymbolicLinkKey]) else { return false }
        return entries.allSatisfy { url in
            guard let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey]),
                  values.isSymbolicLink != true else { return false }
            if values.isDirectory == true { return isFinderResidue(url) }
            return url.lastPathComponent == ".DS_Store" || url.lastPathComponent.hasPrefix("._")
        }
    }
}
