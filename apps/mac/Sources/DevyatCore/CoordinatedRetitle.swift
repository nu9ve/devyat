import Foundation
import CryptoKit
import Darwin

/// Completed-session writer for the exact nüün handoff. No media is opened for writing.
public enum CoordinatedRetitle {
    public static let capability = "stalker-coordinated-retitle/1"
    public static let home = DevyatPaths.current.retitleState
    public static let registry = DevyatPaths.current.libraryPointer

    public struct Request: Codable, Equatable, Sendable {
        public var schema: String
        public var operation_id: String
        public var path: String
        public var session_id: String
        public var expected_manifest_sha256: String
        public var project: SessionProject
        public var catalog_id: String
    }
    public struct Result: Codable, Equatable, Sendable {
        public var schema = "stalker-retitle-result/1"
        public var operation_id: String
        public var session_id: String
        public var status: String
        public var path: String?
        public var project: SessionProject?
        public var previous_manifest_sha256: String?
        public var manifest_sha256: String?
    }
    struct Journal: Codable {
        var request: Data  // canonical complete request, including optional unknown keys
        var request_sha256: String
        var target: String
        var oldManifest: Data
        var newManifest: Data
        var result: Result
    }
    public struct Failure: LocalizedError {
        public var code: String
        public var detail: String
        public var errorDescription: String? { "\(code): \(detail)" }
    }
    static func require(_ condition: Bool, _ code: String, _ message: String) throws {
        if !condition { throw Failure(code: code, detail: message) }
    }
    public static func sha256(_ data: Data) -> String { SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined() }
    static func json(_ data: Data) throws -> [String: Any] {
        guard let value = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw Failure(code: "invalid_request", detail: "Se requiere un objeto JSON.")
        }
        return value
    }
    static func encode(_ value: [String: Any]) throws -> Data {
        try JSONSerialization.data(withJSONObject: value, options: [.sortedKeys, .withoutEscapingSlashes])
    }
    static func parse(_ data: Data) throws -> (Request, Data) {
        let r = try JSONDecoder().decode(Request.self, from: data)
        try require(r.schema == capability && r.project.version == 1, "unsupported_version", "Contrato o proyecto incompatible.")
        for id in [r.operation_id, r.session_id] {
            try require(UUID(uuidString: id)?.uuidString.lowercased() == id, "invalid_request", "UUID normalizado requerido.")
        }
        try require(r.expected_manifest_sha256.count == 64 && r.expected_manifest_sha256.allSatisfy { "0123456789abcdef".contains($0) }, "invalid_request", "SHA-256 crudo requerido.")
        try require([r.project.name, r.project.country].allSatisfy { !$0.isEmpty && $0.count <= 120 && MediaNaming.tag($0) != nil }, "invalid_request", "Proyecto/país inválido (1–120 caracteres).")
        try safe(URL(fileURLWithPath: r.path), allowMissing: true)
        try safe(URL(fileURLWithPath: r.catalog_id), allowMissing: false)
        try require(r.path.hasPrefix("/") && r.catalog_id.hasPrefix("/") && CaptureNames.isBundle(r.path), "unsafe_path", "Ruta absoluta de una sesión (.devyat o .stalker) requerida.")
        return (r, try encode(json(data)))
    }
    /// Reject symlink components, including a symlink manifest. Parent must exist.
    static func safe(_ url: URL, allowMissing: Bool = false) throws {
        try require(url.path.hasPrefix("/") && !url.pathComponents.contains("..") && !url.pathComponents.contains("."), "unsafe_path", "Ruta absoluta sin traversal requerida.")
        var component = URL(fileURLWithPath: "/")
        for part in url.pathComponents.dropFirst() {
            component.appendPathComponent(part)
            var info = stat()
            if lstat(component.path, &info) != 0 {
                try require(allowMissing && errno == ENOENT, "unsafe_path", "Ruta ausente o ilegible: \(url.path)")
                continue
            }
            // macOS public system aliases are equivalent roots, not user bundle links.
            let systemAlias = ["/var", "/tmp", "/etc"].contains(component.path)
            try require((info.st_mode & S_IFMT) != S_IFLNK || systemAlias, "unsafe_path", "No se admiten links: \(component.path)")
        }
    }

    /// POSIX canonical parent for nüün's no-symlink Tree (Foundation strips /private).
    static func canonicalBundleURL(_ directory: URL) throws -> URL {
        try safe(directory, allowMissing: true)
        guard let parent = realpath(directory.deletingLastPathComponent().path, nil) else {
            throw Failure(code: "unsafe_path", detail: "Biblioteca ausente o ilegible.")
        }
        defer { free(parent) }
        return URL(fileURLWithPath: String(cString: parent)).appendingPathComponent(directory.lastPathComponent)
    }
    static func rawManifest(_ bundle: URL) throws -> Data {
        try safe(bundle)
        let url = bundle.appendingPathComponent("manifest.json")
        try safe(url)
        let fd = open(url.path, O_RDONLY | O_NOFOLLOW)
        try require(fd >= 0, "unsafe_path", "No se pudo abrir manifest.")
        let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        var s = stat()
        try require(fstat(fd, &s) == 0 && (s.st_mode & S_IFMT) == S_IFREG && s.st_size <= 1_048_576 && s.st_nlink == 1, "unsafe_path", "Manifest irregular o demasiado grande.")
        return try handle.readToEnd() ?? Data()
    }
    static func validate(_ raw: Data, request: Request) throws -> SessionManifest {
        let decoder = JSONDecoder(); decoder.dateDecodingStrategy = .iso8601
        let manifest = try decoder.decode(SessionManifest.self, from: raw)
        try manifest.validate()
        try require(manifest.status == .completed && manifest.sessionID.uuidString.lowercased() == request.session_id,
                    "revision_mismatch", "Se requiere la misma sesión completed.")
        if let p = manifest.project { try require(p.version == 1, "unsupported_version", "Proyecto existente desconocido.") }
        return manifest
    }
    /// Validate the identities AND exclusive locks without releasing/reopening inherited FDs.
    static func authorize(_ r: Request, environment: [String: String], editorLock: URL) throws {
        let parts = (environment["NUUN_RETITLE_LOCK_FDS"] ?? "").split(separator: ",")
        let fds = parts.compactMap { Int32($0) }
        try require(fds.count == 2 && fds[0] != fds[1] && fds.allSatisfy { $0 > 2 }, "authorization_required", "Faltan los dos FDs heredados de nüün.")
        for (fd, path) in zip(fds, [editorLock, URL(fileURLWithPath: r.catalog_id).appendingPathComponent("writer.lock")]) {
            try safe(path)
            var actual = stat(), expected = stat()
            try require(fstat(fd, &actual) == 0 && lstat(path.path, &expected) == 0 && actual.st_dev == expected.st_dev && actual.st_ino == expected.st_ino && (actual.st_mode & S_IFMT) == S_IFREG && actual.st_uid == getuid(), "authorization_required", "FD ajeno al lock esperado.")
            let probe = open(path.path, O_RDONLY | O_NOFOLLOW)
            try require(probe >= 0, "authorization_required", "Lock no verificable.")
            defer { close(probe) }
            let acquired = flock(probe, LOCK_SH | LOCK_NB)
            if acquired == 0 { flock(probe, LOCK_UN) }
            try require(acquired != 0 && errno == EWOULDBLOCK, "authorization_required", "No hay exclusión vigente.")
            try require(flock(fd, LOCK_EX | LOCK_NB) == 0, "authorization_required", "El FD heredado no posee exclusión.")
        }
    }
    public static func respond(action: String, data: Data, environment: [String: String] = ProcessInfo.processInfo.environment) throws -> Data {
        if action == "capabilities" {
            return try encode(["schema": "stalker-capabilities/1", "capabilities": [capability]])
        }
        // A fixture root redirects ALL producer state; never reads a personal registry.
        let fixture = environment["STALKER_RETITLE_FIXTURE_ROOT"].map { URL(fileURLWithPath: $0).resolvingSymlinksInPath() }
        if let fixture {
            try require(fixture.path.hasPrefix("/private/tmp/") || fixture.path.hasPrefix(FileManager.default.temporaryDirectory.resolvingSymlinksInPath().path + "/"), "unsafe_path", "Fixture root debe ser temporal.")
            let (request, _) = try parse(data)
            try require((URL(fileURLWithPath: request.path).deletingLastPathComponent().resolvingSymlinksInPath().path + "/").hasPrefix(fixture.path + "/") && URL(fileURLWithPath: request.catalog_id).resolvingSymlinksInPath().path.hasPrefix(fixture.path + "/"), "unsafe_path", "Fixture fuera de su raíz.")
        }
        let base = fixture ?? FileManager.default.homeDirectoryForCurrentUser
        return try operate(action: action, data: data, state: fixture?.appendingPathComponent("producer") ?? home,
                           registry: fixture?.appendingPathComponent("library.json") ?? registry, environment: environment,
                           editorLock: base.appendingPathComponent(".cache/clipper/.media-access.lock")) { step in
            if let fixture, environment["STALKER_RETITLE_FIXTURE_PAUSE"] == step {
                try Data(step.utf8).write(to: fixture.appendingPathComponent("entered"))
                while !FileManager.default.fileExists(atPath: fixture.appendingPathComponent("resume").path) { Thread.sleep(forTimeInterval: 0.02) }
            }
            if fixture != nil, environment["STALKER_RETITLE_FIXTURE_CRASH"] == step { kill(getpid(), SIGKILL) }
        }
    }

    static func operate(action: String, data: Data, state: URL, registry: URL, environment: [String: String], editorLock: URL,
                        checkpoint: (String) throws -> Void = { _ in }) throws -> Data {
        let (r, canonical) = try parse(data)
        try require(["status", "apply"].contains(action), "invalid_request", "Acción desconocida.")
        let journalURL = state.appendingPathComponent(r.operation_id + ".json")
        func readJournal() throws -> Journal? {
            var info = stat()
            if lstat(journalURL.path, &info) != 0 {
                try require(errno == ENOENT, "retitle_recovery_required", "No se pudo consultar el journal; estado desconocido.")
                return nil
            }
            try safe(journalURL)
            try require(info.st_size <= 4_194_304 && (info.st_mode & S_IFMT) == S_IFREG, "retitle_recovery_required", "Journal irregular o demasiado grande.")
            let j = try JSONDecoder().decode(Journal.self, from: Data(contentsOf: journalURL))
            try require(j.request == canonical && j.request_sha256 == sha256(canonical), "operation_conflict", "El ID ya tiene otro request. Conserva el journal.")
            return j
        }
        func verified(_ j: Journal) throws -> Result {
            if j.result.status == "applied" {
                try require(try rawManifest(URL(fileURLWithPath: j.target)) == j.newManifest, "revision_mismatch", "El resultado durable ya cambió o no está disponible.")
            }
            return j.result
        }
        if action == "status" {
            let result = try readJournal().map(verified) ?? Result(operation_id: r.operation_id, session_id: r.session_id, status: "not_found")
            return try JSONEncoder().encode(result)
        }
        try authorize(r, environment: environment, editorLock: editorLock)
        try safe(state, allowMissing: true)
        try Durable.makeDirectory(state)
        try safe(state)
        let lock = try MutationLock(sessionLock(URL(fileURLWithPath: r.path), id: r.session_id))
        defer { lock.closeLock() }
        let opLock = try MutationLock(state.appendingPathComponent("operation-" + r.operation_id + ".lock"))
        defer { opLock.closeLock() }
        var journal: Journal
        if let prior = try readJournal() {
            if prior.result.status == "applied" { return try JSONEncoder().encode(verified(prior)) }
            journal = prior
        } else {
            // A different incomplete operation for this session must be reconciled first.
            for file in try FileManager.default.contentsOfDirectory(at: state, includingPropertiesForKeys: nil) where UUID(uuidString: file.deletingPathExtension().lastPathComponent) != nil && file.pathExtension == "json" {
                let prior = try JSONDecoder().decode(Journal.self, from: Data(contentsOf: file))
                try require(prior.result.session_id != r.session_id || prior.result.status == "applied", "retitle_pending", "Hay otro journal pendiente para esta sesión.")
            }
            let source = URL(fileURLWithPath: r.path)
            let raw = try rawManifest(source)
            let manifest = try validate(raw, request: r)
            try require(sha256(raw) == r.expected_manifest_sha256, "revision_mismatch", "Cambió el hash del manifest; revisa la sesión.")
            let updated = try ManifestProjectPatch.apply(r.project, to: raw)
            let zone = manifest.captureTimeZone.flatMap(TimeZone.init(identifier:)) ?? .current
            var target: URL?
            for attempt in 1...99 {
                guard let name = MediaNaming.bundleName(createdAt: manifest.createdAt, duration: manifest.duration, project: r.project, timeZone: zone, attempt: attempt, producer: manifest.producer) else { break }
                let candidate = source.deletingLastPathComponent().appendingPathComponent(name)
                if candidate == source || !FileManager.default.fileExists(atPath: candidate.path) { target = candidate; break }
            }
            guard let target else { throw Failure(code: "name_collision", detail: "No hay nombre libre. No se modificó la sesión.") }
            let result = Result(operation_id: r.operation_id, session_id: r.session_id, status: "pending", path: target.path,
                                project: r.project, previous_manifest_sha256: sha256(raw), manifest_sha256: sha256(updated))
            journal = Journal(request: canonical, request_sha256: sha256(canonical), target: target.path, oldManifest: raw, newManifest: updated, result: result)
            try checkpoint("before_intent")
            try Durable.replace(journalURL, with: JSONEncoder().encode(journal))
            try Durable.sync(state.deletingLastPathComponent(), full: false)
        }
        try checkpoint("intent")
        let source = URL(fileURLWithPath: r.path), target = URL(fileURLWithPath: journal.target)
        // Recover forward only after proving the actual bytes are one of our two revisions.
        let current = FileManager.default.fileExists(atPath: source.path) ? source : target
        let raw = try rawManifest(current)
        _ = try validate(raw, request: r)
        try require(raw == journal.oldManifest || raw == journal.newManifest, "revision_mismatch", "La sesión cambió durante la interrupción; conserva el journal.")
        try checkpoint("before_rename")
        if current != target {
            try require(try Durable.renameExclusive(source, to: target), "name_collision", "El destino apareció; recuperación pendiente, no se sobrescribió.")
        }
        try Durable.sync(target.deletingLastPathComponent(), full: false)
        try checkpoint("rename")
        try checkpoint("before_manifest")
        try Durable.replace(target.appendingPathComponent("manifest.json"), with: journal.newManifest)
        try checkpoint("manifest")
        try checkpoint("before_registry")
        try updateRegistry(registry, request: r, target: target)
        try checkpoint("registry")
        try require(try rawManifest(target) == journal.newManifest, "revision_mismatch", "No se pudo verificar la publicación.")
        try checkpoint("before_applied")
        journal.result.status = "applied"
        try Durable.replace(journalURL, with: JSONEncoder().encode(journal))
        try checkpoint("applied")
        return try JSONEncoder().encode(journal.result)
    }
    static func sessionLock(_ bundle: URL, id: String) -> URL {
        bundle.deletingLastPathComponent().appendingPathComponent(".devyat-mutations").appendingPathComponent(id + ".lock")
    }
    static func updateRegistry(_ url: URL, request: Request, target: URL) throws {
        let lock = try MutationLock(url.appendingPathExtension("lock")); defer { lock.closeLock() }
        var value: [String: Any]
        if FileManager.default.fileExists(atPath: url.path) {
            try safe(url)
            value = try json(Data(contentsOf: url))
        } else {
            value = ["schema": LibraryPointer.schema, "path": target.deletingLastPathComponent().path, "previous": []]
        }
        try require(CaptureNames.isSchema(value["schema"] as? String, "library/1"), "unsupported_version", "Registro de biblioteca incompatible.")
        var recent = value["recentSession"] as? [String: Any]
        let manifest = try json(rawManifest(target))
        if let existing = recent, (existing["sessionID"] as? String)?.lowercased() != request.session_id {
            func date(_ value: Any?) -> Date? {
                guard let text = value as? String else { return nil }
                let formatter = ISO8601DateFormatter()
                if let date = formatter.date(from: text) { return date }
                formatter.formatOptions.insert(.withFractionalSeconds)
                return formatter.date(from: text)
            }
            guard let existingDate = date(existing["createdAt"]),
                  let newDate = date(manifest["createdAt"]) else {
                throw Failure(code: "retitle_recovery_required", detail: "Registro recentSession sin fecha; revisar antes de recuperar.")
            }
            if existingDate > newDate { return }
            recent = nil
        }
        if recent == nil {
            recent = ["sessionID": manifest["sessionID"]!, "createdAt": manifest["createdAt"]!]
            recent?["endedAt"] = manifest["endedAt"]
        }
        recent?["path"] = target.path; recent?["project"] = request.project.name; recent?["country"] = request.project.country
        value["recentSession"] = recent
        value["updatedAt"] = ISO8601DateFormatter().string(from: Date())
        try Durable.replace(url, with: encode(value))
    }
}

/// Stable flock path outside a renamed bundle. Closing is the only unlock operation.
final class MutationLock {
    private var fd: Int32
    init(_ url: URL) throws {
        try Durable.makeDirectory(url.deletingLastPathComponent())
        fd = open(url.path, O_CREAT | O_RDWR | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard fd >= 0 else { throw CoordinatedRetitle.Failure(code: "session_busy", detail: "No se pudo abrir exclusión devyat.") }
        guard flock(fd, LOCK_EX | LOCK_NB) == 0 else {
            close(fd); fd = -1
            throw CoordinatedRetitle.Failure(code: "session_busy", detail: "Otra operación devyat usa esta sesión/registro.")
        }
    }
    func closeLock() { if fd >= 0 { close(fd); fd = -1 } }
    deinit { closeLock() }
}
