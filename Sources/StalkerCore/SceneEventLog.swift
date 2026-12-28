import Foundation

/// `scene.ndjson`: what was done live during a session (design §3). The app writes it, not the
/// capture engine: one line per action, opened at the first event and closed before the session is
/// finalized, so the recording path never waits on it. Raw MIDI goes to `midi.ndjson` (`MIDISessionLog`).
public final class SceneEventLog {
    public static let fileName = "scene.ndjson"

    /// A field's value: written as a JSON string, boolean, integer or list of numbers.
    public enum Value: Equatable, Sendable, ExpressibleByStringLiteral, ExpressibleByBooleanLiteral, ExpressibleByIntegerLiteral {
        case string(String), bool(Bool), int(Int64), numbers([Double])
        public init(stringLiteral value: String) { self = .string(value) }
        public init(booleanLiteral value: Bool) { self = .bool(value) }
        public init(integerLiteral value: Int64) { self = .int(value) }
        var json: Any {
            switch self {
            case .string(let v): v
            case .bool(let v): NSNumber(value: v)
            case .int(let v): NSNumber(value: v)
            case .numbers(let v): v.map { NSNumber(value: $0) }
            }
        }
    }

    public struct Event: Equatable, Sendable {
        /// `overlay`: the camera guide on the recorded screen; `recording`: written by Stalker at the start.
        public enum Source: String, Sendable { case midi, keyboard, menu, panel, overlay, recording }
        /// µs since the session epoch (stalker-clipper §3).
        public var t: Int64
        public var type: String
        public var source: Source
        /// Profile control id, or the address label, when it came from MIDI.
        public var control: String?
        public var fields: [String: Value]

        public init(t: Int64, type: String, source: Source, control: String? = nil, fields: [String: Value] = [:]) {
            self.t = t; self.type = type; self.source = source; self.control = control; self.fields = fields
        }

        public var line: Data {
            var object: [String: Any] = ["t": NSNumber(value: t), "type": type, "source": source.rawValue]
            if let control { object["control"] = control }
            for (key, value) in fields where object[key] == nil { object[key] = value.json }
            var data = (try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys, .withoutEscapingSlashes])) ?? Data()
            data.append(0x0a)
            return data
        }
    }

    public let url: URL
    private var handle: FileHandle?
    public private(set) var count = 0

    public init(session: URL) { url = session.appendingPathComponent(Self.fileName) }

    public func append(_ event: Event) throws {
        if handle == nil {
            if !FileManager.default.fileExists(atPath: url.path) {
                guard FileManager.default.createFile(atPath: url.path, contents: nil, attributes: [.posixPermissions: 0o644]) else {
                    throw RecorderError.storage("No se pudo crear \(Self.fileName).")
                }
            }
            handle = try FileHandle(forWritingTo: url)
            try handle?.seekToEnd()
        }
        try handle?.write(contentsOf: event.line)
        count += 1
    }

    /// Before the engine finalizes: the folder may be renamed right after.
    public func close() {
        try? handle?.synchronize()
        try? handle?.close()
        handle = nil
    }

    deinit { close() }
}
