import Foundation
import Nu9veScene

/// Stalker's scenes, in `Application Support/Stalker/scenes.json` next to the presets (design §5.1).
/// A missing file is the default set; an unreadable or future one is kept as it is and never rewritten,
/// like the presets.
public struct SceneStore: Sendable {
    public let url: URL

    public init(paths: StalkerPaths = .current) { url = paths.support.appendingPathComponent("scenes.json") }
    public init(url: URL) { self.url = url }

    public enum Loaded: Sendable {
        case scenes(SceneDocument)
        /// The file exists but is not usable: the defaults run and the file stays untouched.
        case unusable(SceneDocument, String)
        public var document: SceneDocument {
            switch self { case .scenes(let d), .unusable(let d, _): d }
        }
    }

    public func load() -> Loaded {
        guard FileManager.default.fileExists(atPath: url.path) else { return .scenes(Self.defaults) }
        do { return .scenes(try SceneDocument.decode(Data(contentsOf: url))) }
        catch { return .unusable(Self.defaults, "\(error)") }
    }

    /// Writes the defaults once so the person has a file to edit; never over an existing one.
    @discardableResult
    public func writeDefaultsIfMissing() throws -> Bool {
        guard !FileManager.default.fileExists(atPath: url.path) else { return false }
        try Durable.makeDirectory(url.deletingLastPathComponent())
        try Durable.replace(url, with: Self.defaults.encoded(), full: false)
        return true
    }

    /// Writes the scenes edited in Settings. The caller never saves over a file it could not read.
    public func save(_ document: SceneDocument) throws {
        try document.validate()
        try Durable.makeDirectory(url.deletingLastPathComponent())
        try Durable.replace(url, with: document.encoded(), full: false)
    }

    /// Screen alone, screen with the default camera as PiP, and the camera alone (design §5.1).
    public static let defaults = SceneDocument(scenes: [
        ScenePreset(id: "pantalla", name: "Pantalla", layers: [SceneLayer(source: .screen(display: nil))]),
        ScenePreset(id: "pantalla-pip", name: "Pantalla + PiP", layers: [
            SceneLayer(source: .screen(display: nil)),
            SceneLayer(source: .camera(uniqueID: nil), rect: SceneRect(0.72, 0.70, 0.25, 0.25), role: .pip, radius: 0.08, mirror: true),
        ], transition: SceneTransition(kind: .fade, ms: 250)),
        ScenePreset(id: "camara", name: "Cámara", layers: [
            SceneLayer(source: .background(id: "black")),
            SceneLayer(source: .camera(uniqueID: nil), fit: .fill, mirror: true),
        ], transition: SceneTransition(kind: .fade, ms: 250)),
    ])
}

extension SceneEventLog.Event {
    /// A scene change for `scene.ndjson` (design §3), with the same `t` as the rest of the session.
    public static func scene(_ event: SceneState.Event, t: Int64, source: Source, control: String?) -> SceneEventLog.Event {
        switch event {
        case .scene(let id, let transition):
            var fields: [String: SceneEventLog.Value] = ["scene": .string(id), "transition": .string(transition.kind.rawValue)]
            if transition.kind == .fade { fields["ms"] = .int(Int64(transition.ms)) }
            return SceneEventLog.Event(t: t, type: "scene", source: source, control: control, fields: fields)
        case .pip(let visible, let corner):
            return SceneEventLog.Event(t: t, type: "pip", source: source, control: control,
                                       fields: ["visible": .bool(visible), "corner": .string(corner.rawValue)])
        }
    }
}
