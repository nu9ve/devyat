import Darwin
import Foundation

/// Optional production metadata of a session (manifest key `project`, version 1).
/// Owned by devyat; the archiver reads it as a suggestion and never writes it.
public struct SessionProject: Codable, Equatable, Sendable {
    public static let currentVersion = 1
    public var version = SessionProject.currentVersion
    /// As typed by the user, e.g. "debloateando mi tele". Consumers slug it themselves.
    public var name: String
    /// Usually ISO 3166-1 alpha-2, e.g. "MX". Any value that slugs is accepted.
    public var country: String

    public init(name: String, country: String) {
        self.name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        self.country = country.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    public func validate() throws {
        guard version >= 1 else { throw RecorderError.invalidConfiguration("Versión de proyecto inválida.") }
        // Future versions may carry other fields; only v1 is checked here.
        guard version > Self.currentVersion || (MediaNaming.tag(name) != nil && MediaNaming.tag(country) != nil) else {
            throw RecorderError.invalidConfiguration("El proyecto y el país deben tener letras o números (máx. 160 caracteres).")
        }
    }
}

/// Folder names of the media naming contract v1 (n-creator-utils `docs/contracts/media-naming-v1.md`):
/// `YYMONDD-HHMMSS_DEVYAT_MM-SS_PAIS-PROYECTO[].devyat`, `-N[]` on collision. The source and the extension are
/// the producer's: a session of Stalker keeps `_STALKER_` and `.stalker` when its project changes.
/// `_` separates the parts, so inside PAIS or PROYECTO it is written `-` (since 2026-11-26).
/// Mirrors `media/layout.py` so the archive keeps the same name. Names are for
/// people and ordering; identity is always `manifest.sessionID`.
public enum MediaNaming {
    private static let months = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]

    /// `slug()` of the producer: NFC, trim, runs of anything but letters, digits, `_`
    /// and `-` become `-`, then `-`/`_` trimmed at both ends. `nil` when empty or > 160.
    public static func slug(_ value: String) -> String? {
        guard value.count <= 160 else { return nil }
        let trimmed = value.precomposedStringWithCanonicalMapping.trimmingCharacters(in: .whitespacesAndNewlines)
        var result = "", pendingDash = false
        for scalar in trimmed.unicodeScalars {
            let word: Bool = switch scalar.properties.generalCategory {
            case .uppercaseLetter, .lowercaseLetter, .titlecaseLetter, .modifierLetter, .otherLetter,
                 .decimalNumber, .letterNumber, .otherNumber: true
            default: scalar == "_" || scalar == "-"
            }
            if word {
                if pendingDash { result.append("-"); pendingDash = false }
                result.unicodeScalars.append(scalar)
            } else { pendingDash = true }
        }
        if pendingDash { result.append("-") }
        let cleaned = result.trimmingCharacters(in: CharacterSet(charactersIn: "-_"))
        return cleaned.isEmpty || cleaned == "." || cleaned == ".." ? nil : cleaned
    }

    /// Upper-case `slug()` for a name part. `_` separates the parts of a name, so inside a part it
    /// becomes `-` (decided 2026-11-26, `layout.tag` in nüün `eac3ce7`): `mi_proyecto` names
    /// `MX-MI-PROYECTO`. Only new names; `slug()`, the manifest and names already given stay as they are.
    public static func tag(_ value: String) -> String? {
        slug(value)?.uppercased().replacingOccurrences(of: "_", with: "-")
    }

    /// Capture start as local wall clock: `26OCT24-195850`.
    public static func stamp(_ date: Date, timeZone: TimeZone) -> String {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        let c = calendar.dateComponents([.year, .month, .day, .hour, .minute, .second], from: date)
        return String(format: "%02d%@%02d-%02d%02d%02d", c.year! % 100, months[c.month! - 1], c.day!, c.hour!, c.minute!, c.second!)
    }

    /// `MM-SS`, rounded half to even like Python's `round()`; minutes may exceed 59.
    public static func duration(seconds: Double?) -> String {
        let total = seconds.flatMap { $0.isFinite && $0 > 0 ? Int($0.rounded(.toNearestOrEven)) : nil } ?? 0
        return String(format: "%02d-%02d", total / 60, total % 60)
    }

    /// `nil` when the project or country does not slug.
    public static func bundleName(createdAt: Date, duration: MediaTime?, project: SessionProject,
                                  timeZone: TimeZone, attempt: Int = 1,
                                  producer: String = CaptureNames.producer) -> String? {
        guard let country = tag(project.country), let name = tag(project.name) else { return nil }
        let collision = attempt > 1 ? "-\(attempt)" : ""
        let seconds = duration.flatMap { $0.isValid ? $0.seconds : nil }
        return "\(stamp(createdAt, timeZone: timeZone))_\(producer.uppercased())_\(Self.duration(seconds: seconds))_\(country)-\(name)\(collision)[].\(producer)"
    }
}

/// Crash-safe writes for the end of a session. `completed` must only reach the disk
/// after every other byte of the bundle is durable.
enum Durable {
    /// Make newly created journal/lock ancestors durable before publishing an intent.
    static func makeDirectory(_ directory: URL) throws {
        var missing: [URL] = [], ancestor = directory
        while !FileManager.default.fileExists(atPath: ancestor.path), ancestor.path != "/" {
            missing.append(ancestor); ancestor.deleteLastPathComponent()
        }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        for folder in missing.reversed() {
            try sync(folder, full: false)
            try sync(folder.deletingLastPathComponent(), full: false)
        }
    }

    /// fsync every regular file below `directory`, then flush the drive cache once.
    static func syncTree(_ directory: URL) throws {
        guard let walker = FileManager.default.enumerator(at: directory, includingPropertiesForKeys: [.isRegularFileKey]) else { return }
        var last: URL?
        for case let url as URL in walker where (try? url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true {
            try sync(url, full: false); last = url
        }
        if let last { try sync(last, full: true) }
    }

    static func sync(_ url: URL, full: Bool) throws {
        let fd = open(url.path, O_RDONLY)
        guard fd >= 0 else { throw error("abrir \(url.lastPathComponent)") }
        defer { close(fd) }
        try sync(descriptor: fd, full: full, name: url.lastPathComponent)
    }

    /// `full`: F_FULLFSYNC, which also flushes the drive's cache, falling back to fsync where the
    /// file system does not support it. fsync is retried on EINTR (nu9ve-fs-v1 §3).
    static func sync(descriptor fd: Int32, full: Bool, name: String) throws {
        if full, fcntl(fd, F_FULLFSYNC) == 0 { return }
        while fsync(fd) != 0 {
            guard errno == EINTR else { throw error("sincronizar \(name)") }
        }
    }

    /// Replaces `url` atomically (nu9ve-fs-v1 §1): a sibling `.<name>.<UUID>.tmp` is created new
    /// with mode 0600, written whole, synced and closed, then renamed over `url`, and the folder
    /// is synced. Before the rename an error keeps `url` as it was and removes the temporary;
    /// after it, a folder sync failure is `RecorderError.renamedNotDurable`. `full: false` is the
    /// contract's explicit `Plain` mode: fsync without flushing the drive cache, for small files
    /// written while a capture may be writing to the same drive.
    static func replace(_ url: URL, with data: Data, full: Bool = true) throws {
        let folder = url.deletingLastPathComponent()
        let temporary = folder.appendingPathComponent(".\(url.lastPathComponent).\(UUID().uuidString).tmp")
        do {
            let fd = open(temporary.path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0o600)
            guard fd >= 0 else { throw error("crear el temporal de \(url.lastPathComponent)") }
            do {
                try data.withUnsafeBytes { buffer in
                    var offset = 0
                    while offset < buffer.count {
                        let written = write(fd, buffer.baseAddress!.advanced(by: offset), buffer.count - offset)
                        if written < 0 {
                            if errno == EINTR { continue }
                            throw error("escribir \(url.lastPathComponent)")
                        }
                        offset += written
                    }
                }
                try sync(descriptor: fd, full: full, name: url.lastPathComponent)
            } catch {
                close(fd)
                throw error
            }
            guard close(fd) == 0 else { throw error("cerrar \(url.lastPathComponent)") }
            guard rename(temporary.path, url.path) == 0 else { throw error("reemplazar \(url.lastPathComponent)") }
        } catch {
            try? FileManager.default.removeItem(at: temporary)
            throw error
        }
        do {
            try sync(folder, full: false)
        } catch {
            throw RecorderError.renamedNotDurable("\(url.lastPathComponent) ya se reemplazó, pero no se pudo confirmar en disco: \(error.localizedDescription)")
        }
    }

    /// Atomic rename that never replaces anything. `false` when `destination` exists.
    static func renameExclusive(_ source: URL, to destination: URL) throws -> Bool {
        if renamex_np(source.path, destination.path, UInt32(RENAME_EXCL)) == 0 { return true }
        if errno == EEXIST { return false }
        throw error("renombrar \(source.lastPathComponent)")
    }

    private static func error(_ action: String) -> RecorderError {
        RecorderError.storage("No se pudo \(action): \(String(cString: strerror(errno))).")
    }
}
