import Foundation

/// A saved session as the panel tells it: its name, how long it is and what each file holds.
public struct SessionSummary: Equatable, Sendable {
    public struct File: Equatable, Sendable, Identifiable {
        public enum Kind: Sendable { case screen, voice, input, scene }
        public var id: String { name }
        public let kind: Kind
        /// What it holds, in the person's words.
        public let title: String
        /// Its name in the folder.
        public let name: String

        public init(kind: Kind, title: String, name: String) { self.kind = kind; self.title = title; self.name = name }
    }

    public let folder: URL
    public let project: String?
    public let created: Date
    public let seconds: Double
    public let files: [File]
    public let warnings: [String]
    public let failure: String?

    public init(folder: URL, project: String? = nil, created: Date, seconds: Double, files: [File], warnings: [String] = [],
                failure: String? = nil) {
        self.folder = folder; self.project = project; self.created = created; self.seconds = seconds
        self.files = files; self.warnings = warnings; self.failure = failure
    }

    public init(_ session: SessionManifest, at folder: URL, markers: Int = 0) {
        self.folder = folder
        project = session.project?.name
        created = session.createdAt
        seconds = session.duration?.seconds ?? 0
        warnings = session.warnings
        failure = session.failure
        var files: [File] = []
        let withSound = session.screenAudio?.state == .embedded
        for (index, track) in session.tracks(of: .screen).enumerated() {
            files.append(File(kind: .screen, title: index > 0 ? "Pantalla \(index + 1)" : withSound ? "Pantalla y sonido" : "Pantalla",
                              name: track.relativePath))
        }
        if let voice = session.outputs?.voice { files.append(File(kind: .voice, title: "Voz", name: voice)) }
        if let events = session.outputs?.events, (session.outputs?.eventCount ?? 0) > 0 {
            files.append(File(kind: .input, title: "Teclas y clics", name: events))
        }
        if markers > 0 {
            files.append(File(kind: .scene, title: markers == 1 ? "1 marcador" : "\(markers) marcadores", name: SceneEventLog.fileName))
        }
        self.files = files
    }

    /// What was recorded, in a line: «Pantalla y sonido, voz».
    public var contents: String {
        files.enumerated().map { $0.offset == 0 ? $0.element.title : $0.element.title.lowercased() }.joined(separator: ", ")
    }

    /// `4:12`, or `1:02:05` from an hour on.
    public var clock: String {
        let value = seconds.isFinite ? Int(max(0, seconds)) : 0
        return value >= 3600
            ? String(format: "%d:%02d:%02d", value / 3600, (value / 60) % 60, value % 60)
            : String(format: "%d:%02d", value / 60, value % 60)
    }
}

extension LibrarySpace {
    /// How long there is room for: «≈ 40 min», «≈ 31 h»; nil without an estimate.
    public var room: String? {
        estimatedMinutes.map { $0 < 120 ? "≈ \($0) min" : "≈ \($0 / 60) h" }
    }
}
