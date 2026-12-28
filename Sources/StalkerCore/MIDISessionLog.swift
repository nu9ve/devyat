import Foundation
import Nu9veMIDI

/// `midi.ndjson`: the raw MIDI of a session, compact (user's decision, 2026-11-28). Only when a controller is
/// there and was used: the file is created at the first message, so a session nobody played has none. Only the
/// changes: a control that repeats its value is not written again. Without the clock and without channel
/// pressure: `MIDIMessage` keeps only notes, control changes and pitch bend.
///
/// One line per message: `{"t": µs since the session epoch, "k": "note"|"cc"|"pb", "ch": 1–16, "n": number,
/// "v": value}`; the first line names the device: `{"t", "device": port, "profile": id or null}`, again when
/// the device changes. Like `scene.ndjson`, the app writes it and the capture engine never waits on it.
public final class MIDISessionLog {
    public static let fileName = "midi.ndjson"

    public let url: URL
    private var handle: FileHandle?
    private var device: String?
    private var last: [MIDIKey: UInt16] = [:]
    public private(set) var count = 0

    public init(session: URL) { url = session.appendingPathComponent(Self.fileName) }

    /// Writes the message if it changes something. Returns whether a line was written.
    @discardableResult
    public func record(_ message: MIDIMessage, t: Int64, device port: String, profile: String?) throws -> Bool {
        guard last[message.key] != message.value || device != port else { return false }
        var lines = Data()
        if device != port {
            device = port
            last = [:]
            lines += Self.line(["t": NSNumber(value: t), "device": port, "profile": profile ?? NSNull()])
        }
        last[message.key] = message.value
        let kind: String = switch message.key.kind {
        case .note: "note"
        case .cc: "cc"
        case .pitchBend: "pb"
        }
        lines += Self.line(["t": NSNumber(value: t), "k": kind, "ch": Int(message.key.channel) + 1,
                            "n": Int(message.key.number), "v": Int(message.value)])
        try write(lines)
        count += 1
        return true
    }

    private func write(_ data: Data) throws {
        if handle == nil {
            if !FileManager.default.fileExists(atPath: url.path) {
                guard FileManager.default.createFile(atPath: url.path, contents: nil, attributes: [.posixPermissions: 0o644]) else {
                    throw RecorderError.storage("No se pudo crear \(Self.fileName).")
                }
            }
            handle = try FileHandle(forWritingTo: url)
            try handle?.seekToEnd()
        }
        try handle?.write(contentsOf: data)
    }

    private static func line(_ object: [String: Any]) -> Data {
        var data = (try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys, .withoutEscapingSlashes])) ?? Data()
        data.append(0x0a)
        return data
    }

    /// Before the engine finalizes: the folder may be renamed right after.
    public func close() {
        try? handle?.synchronize()
        try? handle?.close()
        handle = nil
    }

    deinit { close() }
}
