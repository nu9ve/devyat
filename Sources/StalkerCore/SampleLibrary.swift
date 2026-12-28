import AVFoundation
import CryptoKit
import Foundation

/// One sample of Stalker's own library (`stalker-samples/1`).
public struct SampleEntry: Codable, Equatable, Identifiable, Sendable {
    public enum Mode: String, Codable, CaseIterable, Sendable {
        /// Plays once to the end.
        case oneShot = "one_shot"
        /// Repeats until the pad is pressed again.
        case loop
        /// Plays while the pad is held.
        case hold
    }

    /// Where a sample came from, when it was not added whole from a file of the person's.
    public struct Origin: Codable, Equatable, Sendable {
        /// The app that published it (S2), or nil for a file picked by hand.
        public var app: String?
        public var id: String?
        /// The original file, as it was when added.
        public var path: String?
        public var sha256: String
        /// The stretch of the original that was kept, in seconds (§5.2).
        public var start: Double?
        public var duration: Double?

        public init(app: String? = nil, id: String? = nil, path: String? = nil, sha256: String, start: Double? = nil, duration: Double? = nil) {
            self.app = app; self.id = id; self.path = path; self.sha256 = sha256; self.start = start; self.duration = duration
        }
    }

    public var id: String
    public var name: String
    /// Relative to the `Samples` folder.
    public var file: String
    public var sha256: String
    public var duration: Double
    public var channels: Int
    public var sampleRate: Double
    /// dB applied when it plays (S1).
    public var gain: Double
    public var mode: Mode
    public var tags: [String]
    public var origin: Origin?
    public var added: Date

    public init(id: String, name: String, file: String, sha256: String, duration: Double, channels: Int, sampleRate: Double,
                gain: Double = 0, mode: Mode = .oneShot, tags: [String] = [], origin: Origin? = nil, added: Date = Date()) {
        self.id = id; self.name = name; self.file = file; self.sha256 = sha256; self.duration = duration
        self.channels = channels; self.sampleRate = sampleRate; self.gain = gain; self.mode = mode; self.tags = tags
        self.origin = origin; self.added = added
    }
}

public struct SampleIndex: Codable, Equatable, Sendable {
    public static let contract = "stalker-samples/1"
    public var contract: String
    public var samples: [SampleEntry]

    public init(samples: [SampleEntry] = []) {
        contract = Self.contract
        self.samples = samples
    }
}

public enum SampleError: Error, Equatable, LocalizedError {
    case unreadable(String)
    case unsupported(String)
    case badCut
    case notFound(String)

    public var errorDescription: String? {
        switch self {
        case .unreadable(let name): "No se pudo leer «\(name)» como audio."
        case .unsupported(let ext): "Stalker admite WAV, AIFF, CAF y M4A, no «.\(ext)»."
        case .badCut: "El corte tiene que empezar dentro del archivo y durar entre 0,1 y 30 s."
        case .notFound(let id): "No hay un sample «\(id)»."
        }
    }
}

/// Stalker's sample library: `<library>/Samples/` with its `samples.json`, written only by Stalker. Files are
/// always copied in, never referenced (§5.2): a file of up to `maxDuration` whole, a longer one as a cut.
public struct SampleLibrary: Sendable {
    public static let folderName = "Samples"
    public static let indexName = "samples.json"
    public static let maxDuration: Double = 30
    public static let minDuration: Double = 0.1
    public static let extensions: Set<String> = ["wav", "wave", "aif", "aiff", "aifc", "caf", "m4a"]

    public let folder: URL
    public var indexURL: URL { folder.appendingPathComponent(Self.indexName) }

    public init(library: URL) {
        folder = library.appendingPathComponent(Self.folderName, isDirectory: true)
    }

    public init(folder: URL) {
        self.folder = folder
    }

    /// What a file to add is, read before copying: the UI asks for a cut when it is too long.
    public struct Probe: Equatable, Sendable {
        public var duration: Double
        public var channels: Int
        public var sampleRate: Double
        public var needsCut: Bool { duration > SampleLibrary.maxDuration + 0.0005 }
    }

    public enum Added: Equatable, Sendable {
        case added(SampleEntry)
        /// The same audio is already in the library: nothing was copied.
        case duplicate(SampleEntry)
    }

    public func load() throws -> SampleIndex {
        guard FileManager.default.fileExists(atPath: indexURL.path) else { return SampleIndex() }
        return try AtomicJSON.read(SampleIndex.self, from: indexURL)
    }

    public func save(_ index: SampleIndex) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try AtomicJSON.write(index, to: indexURL)
    }

    public static func probe(_ url: URL) throws -> Probe {
        let ext = url.pathExtension.lowercased()
        guard extensions.contains(ext) else { throw SampleError.unsupported(ext) }
        do {
            let file = try AVAudioFile(forReading: url)
            let format = file.fileFormat
            return Probe(duration: Double(file.length) / format.sampleRate, channels: Int(format.channelCount), sampleRate: format.sampleRate)
        } catch {
            throw SampleError.unreadable(url.lastPathComponent)
        }
    }

    /// Copies `source` in. A file longer than `maxDuration` needs `cut` (start and duration in seconds); without
    /// one it keeps the first `maxDuration` seconds. A cut is written as 24-bit PCM CAF.
    public func add(_ source: URL, name: String? = nil, cut: (start: Double, duration: Double)? = nil,
                    app: String? = nil, appID: String? = nil, now: Date = Date()) throws -> Added {
        let probe = try Self.probe(source)
        let sourceHash = try Self.sha256(of: source)
        var index = try load()
        let range = try Self.range(probe: probe, cut: cut)
        if let existing = index.samples.first(where: { sample in
            if let range { return sample.origin?.sha256 == sourceHash && sample.origin?.start == range.start && sample.origin?.duration == range.duration }
            return sample.sha256 == sourceHash || (sample.origin?.sha256 == sourceHash && sample.origin?.start == nil)
        }) {
            return .duplicate(existing)
        }

        let id = UUID().uuidString.lowercased()
        let title = name?.trimmingCharacters(in: .whitespacesAndNewlines).nonEmpty
            ?? source.deletingPathExtension().lastPathComponent
        let stem = (MediaNaming.slug(title) ?? "sample").prefix(60)
        let ext = range == nil ? source.pathExtension.lowercased() : "caf"
        let fileName = "\(stem)-\(id.prefix(8)).\(ext)"
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let destination = folder.appendingPathComponent(fileName)
        let temporary = folder.appendingPathComponent(".\(fileName).tmp-\(id.prefix(8)).\(ext)")
        defer { try? FileManager.default.removeItem(at: temporary) }

        if let range {
            try Self.writeCut(of: source, start: range.start, duration: range.duration, to: temporary)
        } else {
            try FileManager.default.copyItem(at: source, to: temporary)
        }
        try FileManager.default.moveItem(at: temporary, to: destination)

        let stored = range == nil ? probe : try Self.probe(destination)
        let storedHash = range == nil ? sourceHash : try Self.sha256(of: destination)
        let origin: SampleEntry.Origin? = (range == nil && app == nil) ? nil
            : SampleEntry.Origin(app: app, id: appID, path: source.path, sha256: sourceHash, start: range?.start, duration: range?.duration)
        let entry = SampleEntry(id: id, name: title, file: fileName, sha256: storedHash, duration: stored.duration,
                                channels: stored.channels, sampleRate: stored.sampleRate, origin: origin,
                                // Whole seconds: the index keeps ISO 8601 without fractions.
                                added: Date(timeIntervalSince1970: now.timeIntervalSince1970.rounded(.down)))
        index.samples.append(entry)
        do { try save(index) } catch {
            try? FileManager.default.removeItem(at: destination)
            throw error
        }
        return .added(entry)
    }

    /// Changes what the person can edit: name, gain, mode and tags. The file and its hash stay.
    public func update(_ id: String, _ change: (inout SampleEntry) -> Void) throws -> SampleEntry {
        var index = try load()
        guard let position = index.samples.firstIndex(where: { $0.id == id }) else { throw SampleError.notFound(id) }
        var entry = index.samples[position]
        let (file, hash, duration, channels, rate, origin, added) = (entry.file, entry.sha256, entry.duration, entry.channels, entry.sampleRate, entry.origin, entry.added)
        change(&entry)
        entry.id = id; entry.file = file; entry.sha256 = hash; entry.duration = duration
        entry.channels = channels; entry.sampleRate = rate; entry.origin = origin; entry.added = added
        entry.gain = min(max(entry.gain, -24), 12)
        index.samples[position] = entry
        try save(index)
        return entry
    }

    /// Takes a sample out of the index and moves its file to the Trash (recoverable), not a hard delete.
    public func remove(_ id: String, discard: (URL) throws -> Void = { try FileManager.default.trashItem(at: $0, resultingItemURL: nil) }) throws {
        var index = try load()
        guard let entry = index.samples.first(where: { $0.id == id }) else { throw SampleError.notFound(id) }
        index.samples.removeAll { $0.id == id }
        try save(index)
        let file = url(of: entry)
        if FileManager.default.fileExists(atPath: file.path) {
            try? discard(file)
        }
    }

    public func url(of entry: SampleEntry) -> URL { folder.appendingPathComponent(entry.file) }

    /// False when the file was moved or deleted outside Stalker.
    public func isPresent(_ entry: SampleEntry) -> Bool { FileManager.default.fileExists(atPath: url(of: entry).path) }

    // MARK: Helpers

    static func range(probe: Probe, cut: (start: Double, duration: Double)?) throws -> (start: Double, duration: Double)? {
        guard let cut else { return probe.needsCut ? (0, maxDuration) : nil }
        let start = max(0, cut.start)
        guard start < probe.duration, cut.duration >= minDuration, cut.duration <= maxDuration + 0.0005 else { throw SampleError.badCut }
        let duration = min(cut.duration, probe.duration - start)
        guard duration >= minDuration else { throw SampleError.badCut }
        // The whole file asked as a cut is just a copy.
        if start == 0, duration >= probe.duration - 0.0005 { return nil }
        return (start, duration)
    }

    static func writeCut(of source: URL, start: Double, duration: Double, to destination: URL) throws {
        let input: AVAudioFile
        do { input = try AVAudioFile(forReading: source) } catch { throw SampleError.unreadable(source.lastPathComponent) }
        let format = input.processingFormat
        let first = AVAudioFramePosition((start * format.sampleRate).rounded())
        var remaining = AVAudioFrameCount(min(Double(input.length - first), (duration * format.sampleRate).rounded()))
        input.framePosition = first
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: format.sampleRate,
            AVNumberOfChannelsKey: format.channelCount,
            AVLinearPCMBitDepthKey: 24,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false,
            AVLinearPCMIsNonInterleaved: false,
        ]
        let output = try AVAudioFile(forWriting: destination, settings: settings, commonFormat: format.commonFormat, interleaved: format.isInterleaved)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 32_768) else { throw SampleError.unreadable(source.lastPathComponent) }
        while remaining > 0 {
            try input.read(into: buffer, frameCount: min(remaining, buffer.frameCapacity))
            guard buffer.frameLength > 0 else { break }
            try output.write(from: buffer)
            remaining -= min(remaining, buffer.frameLength)
        }
    }

    public static func sha256(of url: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var hasher = SHA256()
        while let chunk = try handle.read(upToCount: 1 << 20), !chunk.isEmpty { hasher.update(data: chunk) }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }
}

private extension String {
    var nonEmpty: String? { isEmpty ? nil : self }
}
