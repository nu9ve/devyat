import Foundation

/// Read-only archive status. `archived` is evidence of a backup, not authorization
/// to release: nüün owns dependency checks, relink and the reviewed release plan.
public enum ArchivedSessions {
    /// Discovery is advisory UI state, never permission to mutate or release.
    public struct IntegrationCapabilities: Decodable, Equatable, Sendable {
        public struct App: Decodable, Equatable, Sendable {
            public var available: Bool
            public var capabilities: [String]?
        }
        public var stalker: App
        public var clipper: App
        public var canRetitle: Bool {
            stalker.available && (stalker.capabilities ?? []).contains(CoordinatedRetitle.capability)
        }
    }

    public static func parseCapabilities(_ data: Data) throws -> IntegrationCapabilities {
        struct Report: Decodable { var ok: Bool; var data: IntegrationCapabilities? }
        let report = try JSONDecoder().decode(Report.self, from: data)
        guard report.ok, let capabilities = report.data else {
            throw RecorderError.storage("Capacidades de nüün no disponibles; estado desconocido.")
        }
        return capabilities
    }

    public static func capabilities(script: String, environment: [String: String] = [:]) async throws -> IntegrationCapabilities {
        try parseCapabilities(await run(script: script, arguments: ["integration-capabilities"], environment: environment, timeout: 10))
    }

    /// One row of `data.sessions`. Unknown fields are ignored.
    public struct Status: Decodable, Equatable, Sendable {
        public var path: String
        public var session_id: String?
        public var status: String?
        public var archived: Bool?
    }

    public struct Candidate: Identifiable, Equatable, Sendable {
        public var id: String { url.path }
        public var url: URL
        public var sessionID: UUID
        public var createdAt: Date
        public var duration: Double?
        public var project: SessionProject?
        public var bytes: Int64
    }

    private struct Envelope: Decodable {
        struct Failure: Decodable { var code: String?; var message: String? }
        struct Payload: Decodable { var sessions: [Status] }
        var ok: Bool
        var data: Payload?
        var error: Failure?
    }

    /// `{ok, data: {sessions: [...]}}`; anything else is an error, never an empty list.
    public static func parse(_ data: Data) throws -> [Status] {
        guard let envelope = try? JSONDecoder().decode(Envelope.self, from: data) else {
            throw RecorderError.storage("nüün respondió algo que no es el JSON esperado.")
        }
        guard envelope.ok, let payload = envelope.data else {
            throw RecorderError.storage("nüün: \(envelope.error?.message ?? envelope.error?.code ?? "error sin detalle").")
        }
        return payload.sessions
    }

    /// Sessions that may be freed: `archived: true` and `completed` per the archiver,
    /// directly inside `library`, and whose own manifest still says `completed` with
    /// the same sessionID (compared as UUIDs: devyat writes it uppercase).
    public static func releasable(_ statuses: [Status], library: URL) -> [Candidate] {
        let root = library.resolvingSymlinksInPath().standardizedFileURL
        return statuses.compactMap { row in
            guard row.archived == true, row.status == "completed",
                  let reported = row.session_id.flatMap(UUID.init(uuidString:)) else { return nil }
            let url = URL(fileURLWithPath: row.path, isDirectory: true).standardizedFileURL
            guard CaptureNames.isBundle(url.lastPathComponent),
                  url.deletingLastPathComponent().resolvingSymlinksInPath().standardizedFileURL == root,
                  let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey]),
                  values.isDirectory == true, values.isSymbolicLink != true,
                  let manifest = try? AtomicJSON.read(SessionManifest.self, from: url.appendingPathComponent("manifest.json")),
                  CaptureNames.isProducer(manifest.producer), manifest.status == .completed, manifest.sessionID == reported else { return nil }
            return Candidate(url: url, sessionID: reported, createdAt: manifest.createdAt,
                             duration: manifest.duration?.seconds, project: manifest.project, bytes: size(of: url))
        }.sorted { $0.createdAt < $1.createdAt }
    }

    /// Legacy injectable helper. The default rejects removal: use nüün release plans.
    public static func free(_ selection: [Candidate], current: [Candidate],
                            remove: (URL) throws -> Void = { _ in throw RecorderError.storage("Libera desde nüün con un plan y revisión de dependencias de Clipper.") }) throws -> [URL] {
        let confirmed = Dictionary(current.map { ($0.url.path, $0.sessionID) }, uniquingKeysWith: { first, _ in first })
        var freed: [URL] = []
        for candidate in selection where confirmed[candidate.url.path] == candidate.sessionID {
            try remove(candidate.url)
            freed.append(candidate.url)
        }
        return freed
    }

    /// How devyat reaches nüün when the user has not chosen one (see `NuunBackend`).
    public static var defaultScript: String { NuunBackend.locate() }

    /// nüün `captures` for `library`: which sessions have a verified archive copy.
    /// `environment` adds variables (tests pass an isolated `NU9VE_MEDIA_HOME`).
    public static func query(script: String, library: URL, environment: [String: String] = [:],
                             timeout: TimeInterval = 60) async throws -> [Status] {
        try parse(await run(script: script, arguments: ["captures", library.path], environment: environment, timeout: timeout))
    }

    /// Project names of the archive (nüün `projects`, newest first), as suggestions.
    public static func projects(script: String, environment: [String: String] = [:], timeout: TimeInterval = 20) async throws -> [String] {
        struct Row: Decodable { var project: String }
        struct Envelope: Decodable { var ok: Bool; var data: [Row]? }
        let data = try await run(script: script, arguments: ["projects"], environment: environment, timeout: timeout)
        guard let envelope = try? JSONDecoder().decode(Envelope.self, from: data), envelope.ok, let rows = envelope.data else {
            throw RecorderError.storage("nüün no devolvió proyectos.")
        }
        return rows.map(\.project)
    }

    /// The `{ok, data|error}` answer of one nüün call. `script` is the engine (`NuunBackend`), reached through its
    /// `serve`; or, for the bridge tests, a `nu9ve.py` run as `python3 SCRIPT media ARGUMENTS…`. `""` means no
    /// nüün was found.
    static func run(script: String, arguments: [String], environment: [String: String], timeout: TimeInterval) async throws -> Data {
        guard !script.isEmpty else {
            throw RecorderError.storage(NuunBackend.unavailableReason() ?? "No se encontró nüün. Instálala o elige su motor.")
        }
        guard script.hasPrefix("/"), FileManager.default.isReadableFile(atPath: script) else {
            throw RecorderError.storage("No se encontró nüün en \(script). Instala nüün o elige su motor.")
        }
        if NuunBackend.isLegacyScript(script) {
            return try runLegacy(script: script, arguments: arguments, environment: environment, timeout: timeout)
        }
        return try await NuunBackend.serve(engine: script, arguments: arguments, environment: environment, timeout: timeout)
    }

    /// stdout of the legacy CLI (`python3 nu9ve.py media …`), only for the bridge tests. stderr is kept for the error.
    static func runLegacy(script: String, arguments: [String], environment: [String: String], timeout: TimeInterval) throws -> Data {
        let process = Process()
        var env = ProcessInfo.processInfo.environment
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["python3", script, "media"] + arguments
        // Apps opened from Finder get a minimal PATH.
        env["PATH"] = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin" + (env["PATH"].map { ":" + $0 } ?? "")
        env.merge(environment) { _, new in new }
        process.environment = env
        let output = Pipe(), errors = Pipe()
        process.standardOutput = output; process.standardError = errors
        process.standardInput = FileHandle.nullDevice
        try process.run()
        let deadline = DispatchWorkItem { if process.isRunning { process.terminate() } }
        DispatchQueue.global().asyncAfter(deadline: .now() + timeout, execute: deadline)
        // Drain stderr concurrently so a chatty child cannot block on a full pipe.
        let stderrBox = DataBox()
        let drained = DispatchGroup()
        drained.enter()
        DispatchQueue.global().async { stderrBox.data = errors.fileHandleForReading.readDataToEndOfFile(); drained.leave() }
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit(); drained.wait(); deadline.cancel()
        if process.terminationReason == .uncaughtSignal {
            throw RecorderError.storage("nüün no respondió a tiempo.")
        }
        if data.isEmpty, process.terminationStatus != 0 {
            let detail = String(decoding: stderrBox.data.suffix(300), as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            throw RecorderError.storage("nüün falló: \(detail.isEmpty ? "código \(process.terminationStatus)" : detail)")
        }
        return data
    }

    static func size(of directory: URL) -> Int64 {
        guard let walker = FileManager.default.enumerator(at: directory, includingPropertiesForKeys: [.totalFileAllocatedSizeKey]) else { return 0 }
        var total: Int64 = 0
        for case let url as URL in walker {
            total += Int64((try? url.resourceValues(forKeys: [.totalFileAllocatedSizeKey]).totalFileAllocatedSize) ?? 0)
        }
        return total
    }
}

private final class DataBox: @unchecked Sendable { var data = Data() }

/// Free space where new sessions go, and how long the selected preset could record.
public struct LibrarySpace: Equatable, Sendable {
    public var availableBytes: Int64
    public var estimatedMinutes: Int?

    public init(availableBytes: Int64, estimatedMinutes: Int?) {
        self.availableBytes = availableBytes; self.estimatedMinutes = estimatedMinutes
    }

    /// Below this many minutes (or 2 GiB) devyat asks before recording.
    public static let warningMinutes = 30
    public var isLow: Bool { (estimatedMinutes.map { $0 < Self.warningMinutes } ?? false) || availableBytes < 2_147_483_648 }

    /// Measures the nearest existing folder, so a library not yet created still reports its volume.
    public static func measure(_ directory: URL, preset: RecordingPreset, microphoneChannels: Int = 2, microphoneSampleRate: Double = 48_000) -> LibrarySpace? {
        guard (try? LibraryDestination.validate(directory)) != nil else { return nil }
        var url = directory.standardizedFileURL
        while !FileManager.default.fileExists(atPath: url.path), url.pathComponents.count > 1 { url.deleteLastPathComponent() }
        guard let values = try? url.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]),
              let available = values.volumeAvailableCapacityForImportantUsage else { return nil }
        let perMinute = bytesPerMinute(preset, microphoneChannels: microphoneChannels, microphoneSampleRate: microphoneSampleRate)
        return LibrarySpace(availableBytes: available, estimatedMinutes: perMinute > 0 ? Int(available / perMinute) : nil)
    }

    /// Estimate at the configured video target plus live PCM copies and derived voice.
    /// Not a hard upper bound: VBR, device changes and temporary finalization space vary.
    public static func bytesPerMinute(_ preset: RecordingPreset, microphoneChannels: Int = 2,
                                      microphoneSampleRate: Double = 48_000) -> Int64 {
        let screens = Int64(1 + preset.activeAdditionalDisplays.count)
        let video = Int64(preset.videoBitrateMbps) * 1_000_000 / 8 * 60 * screens
        let stereo: Int64 = 48_000 * 2 * 2 * 60
        let rate = microphoneSampleRate.isFinite ? min(384_000, max(8_000, microphoneSampleRate)) : 48_000
        // The backup keeps the voice input alone unless every input is asked for.
        let backupChannels = preset.microphoneBackupInput != nil && microphoneChannels > 1 ? 1 : min(64, max(1, microphoneChannels))
        let rawMic = Int64(rate) * Int64(backupChannels) * 2 * 60
        let voice = Int64(rate) * Int64(preset.voice.isActive ? 1 : min(64, max(1, microphoneChannels))) * 2 * 60
        let audio = (preset.systemAudioEnabled ? 2 * stereo : 0) + (preset.microphoneEnabled ? rawMic + voice : 0)
        return video + audio
    }
}

/// Never create a phantom external-volume folder on the system disk when an SSD is offline.
public enum LibraryDestination {
    public static func validate(_ directory: URL) throws {
        let path = directory.standardizedFileURL.pathComponents
        guard path.count >= 3, path[1] == "Volumes" else { return }
        let mount = URL(fileURLWithPath: "/Volumes").appendingPathComponent(path[2]).standardizedFileURL
        let mounted = FileManager.default.mountedVolumeURLs(includingResourceValuesForKeys: nil, options: []) ?? []
        guard mounted.contains(where: { $0.standardizedFileURL.path == mount.path }) else {
            throw RecorderError.storage("El volumen \(path[2]) no está montado. Conéctalo o elige otra biblioteca.")
        }
    }
}
