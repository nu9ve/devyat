import Foundation

public struct PresetLibrary: Codable, Equatable, Sendable {
    public static let currentSchemaVersion = 2
    public var schemaVersion = PresetLibrary.currentSchemaVersion
    public var selectedPresetID: UUID
    public var presets: [RecordingPreset]
    public var outputDirectory: String
    /// Reveal the session folder in Finder as soon as it is saved.
    public var revealAfterRecording: Bool
    /// true once the user picked the folder; a default folder may move with a new default.
    public var outputDirectoryIsCustom: Bool?
    /// Offered for the next session, never applied to it without the user choosing it.
    public var lastProject: SessionProject?
    /// Default country for a new project (countries change far less than projects).
    public var lastCountry: String?
    /// Draft explicitly typed for the next capture, restored after relaunch.
    public var draftProjectName: String?
    public var draftProjectCountry: String?
    public var lastSessionPath: String?
    /// n-creator-utils `nu9ve.py`, used read-only to learn which sessions are archived.
    public var archiverScript: String?
    /// Not stored: the default folder this library left at load, to tell the user once.
    public var movedFromOutput: String?

    public init(outputDirectory: String) {
        let clean = RecordingPreset()
        var multicam = RecordingPreset(name: "Multicam")
        multicam.microphonePurpose = .syncReference
        var tutorial = RecordingPreset(name: "Tutorial")
        tutorial.input = InputCaptureSettings(keyboard: .shortcuts, mouse: true, clipboard: .names)
        presets = [clean, multicam, tutorial]
        selectedPresetID = clean.id
        self.outputDirectory = outputDirectory
        revealAfterRecording = false
    }

    private enum CodingKeys: String, CodingKey {
        case schemaVersion, selectedPresetID, presets, outputDirectory, revealAfterRecording
        case outputDirectoryIsCustom, lastProject, lastCountry, archiverScript, draftProjectName, draftProjectCountry, lastSessionPath
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        schemaVersion = try c.decode(Int.self, forKey: .schemaVersion)
        selectedPresetID = try c.decode(UUID.self, forKey: .selectedPresetID)
        presets = try c.decode([RecordingPreset].self, forKey: .presets)
        outputDirectory = try c.decode(String.self, forKey: .outputDirectory)
        revealAfterRecording = try c.decodeIfPresent(Bool.self, forKey: .revealAfterRecording) ?? false
        outputDirectoryIsCustom = try c.decodeIfPresent(Bool.self, forKey: .outputDirectoryIsCustom)
        lastProject = try c.decodeIfPresent(SessionProject.self, forKey: .lastProject)
        lastCountry = try c.decodeIfPresent(String.self, forKey: .lastCountry)
        lastSessionPath = try c.decodeIfPresent(String.self, forKey: .lastSessionPath)
        draftProjectName = try c.decodeIfPresent(String.self, forKey: .draftProjectName)
        draftProjectCountry = try c.decodeIfPresent(String.self, forKey: .draftProjectCountry)
        archiverScript = try c.decodeIfPresent(String.self, forKey: .archiverScript)
    }

    public var selectedPreset: RecordingPreset? { presets.first { $0.id == selectedPresetID } }

    public func validate() throws {
        guard schemaVersion == Self.currentSchemaVersion, !presets.isEmpty, presets.count <= 100,
              Set(presets.map(\.id)).count == presets.count, selectedPreset != nil,
              outputDirectory.hasPrefix("/"), archiverScript?.hasPrefix("/") ?? true else {
            throw RecorderError.invalidConfiguration("La biblioteca de presets no es válida o pertenece a una versión más reciente.")
        }
        for preset in presets { try preset.validate(requireTarget: false) }
        try lastProject?.validate()
    }
}

public struct PresetStore: Sendable {
    public let url: URL

    public init(url: URL) { self.url = url }

    /// Version 1 libraries migrate in memory; the file is rewritten only on the next save.
    /// A library still on an earlier default folder (one the user never picked) moves to
    /// the current default. Sessions already recorded stay where they are.
    public func load(defaultOutput: String, legacyDefaultOutputs: [String] = []) throws -> PresetLibrary {
        guard FileManager.default.fileExists(atPath: url.path) else {
            return PresetLibrary(outputDirectory: defaultOutput)
        }
        var library = try JSONDecoder().decode(PresetLibrary.self, from: Data(contentsOf: url))
        if library.schemaVersion == 1 { library.schemaVersion = PresetLibrary.currentSchemaVersion }
        if library.schemaVersion == PresetLibrary.currentSchemaVersion, library.outputDirectoryIsCustom != true,
           library.outputDirectory != defaultOutput, legacyDefaultOutputs.contains(library.outputDirectory) {
            library.movedFromOutput = library.outputDirectory
            library.outputDirectory = defaultOutput
        }
        try library.validate()
        return library
    }

    public func save(_ library: PresetLibrary) throws {
        try library.validate()
        // The user's setup survives a power loss. Plain fsync: saves are debounced and may land
        // while a capture writes to the same drive, where F_FULLFSYNC would stall it.
        try Durable.makeDirectory(url.deletingLastPathComponent())
        try Durable.replace(url, with: AtomicJSON.encode(library), full: false)
    }
}

/// `~/Library/Application Support/Stalker/library.json`: where Stalker records new
/// sessions, for other apps (n-creator-utils) to read. Stalker is the only writer.
public struct LibraryPointer: Codable, Equatable, Sendable {
    public static let schema = "stalker-library/1"
    public var schema = LibraryPointer.schema
    /// Folder that receives new sessions.
    public var path: String
    /// Earlier folders that may still hold sessions (never moved by Stalker), newest first.
    public var previous: [String]
    public var updatedAt: Date
    /// Latest completed session with a project: n-creator-utils may suggest its project
    /// for an SD imported soon after (same day, nearby hours). A suggestion, never applied alone.
    public var recentSession: RecentSession?

    public struct RecentSession: Codable, Equatable, Sendable {
        public var sessionID: UUID
        public var path: String
        public var project: String
        public var country: String
        public var createdAt: Date
        public var endedAt: Date?
        public init(sessionID: UUID, path: String, project: String, country: String, createdAt: Date, endedAt: Date?) {
            self.sessionID = sessionID; self.path = path; self.project = project; self.country = country
            self.createdAt = createdAt; self.endedAt = endedAt
        }
        public init?(_ manifest: SessionManifest, at url: URL) {
            guard let project = manifest.project else { return nil }
            self.init(sessionID: manifest.sessionID, path: url.path, project: project.name, country: project.country,
                      createdAt: manifest.createdAt, endedAt: manifest.endedAt)
        }
    }

    /// Rewrites the pointer only when the folder changed; the old one goes to `previous`.
    @discardableResult
    public static func publish(path: String, alsoPrevious extra: [String] = [], recent: RecentSession? = nil,
                               to url: URL, now: Date = Date()) throws -> LibraryPointer {
        let exclusion = try MutationLock(url.appendingPathExtension("lock"))
        defer { exclusion.closeLock() }
        let current = try? AtomicJSON.read(LibraryPointer.self, from: url)
        var previous = extra + [current?.path].compactMap { $0 } + (current?.previous ?? [])
        var seen: Set<String> = [path]
        previous = previous.filter { seen.insert($0).inserted }
        let pointer = LibraryPointer(path: path, previous: Array(previous.prefix(20)), updatedAt: now,
                                     recentSession: recent ?? current?.recentSession)
        if let current, current.path == pointer.path, current.previous == pointer.previous,
           current.recentSession == pointer.recentSession { return current }
        try Durable.replace(url, with: AtomicJSON.encode(pointer))
        return pointer
    }
}

public enum AtomicJSON {
    public static func encode<T: Encodable>(_ value: T) throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        encoder.dateEncodingStrategy = .iso8601
        return try encoder.encode(value)
    }

    public static func write<T: Encodable>(_ value: T, to url: URL) throws {
        try write(data: encode(value), to: url)
    }

    public static func write(data: Data, to url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: url, options: .atomic)
    }

    public static func read<T: Decodable>(_ type: T.Type, from url: URL) throws -> T {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try decoder.decode(type, from: Data(contentsOf: url))
    }
}
