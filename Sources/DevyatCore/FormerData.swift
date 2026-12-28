import Foundation
import Nu9veRegistry

/// What the app left when it was called Stalker, brought to its new name once, before anything reads it: settings,
/// scenes, the library pointer, the controller map, its settings and looks in the suite, its samples and its preferences.
/// Everything is copied and the original stays; sessions and notes are read where they are (`CaptureNames`,
/// `VoiceNotes`).
public enum FormerData {
    /// The bundle identifier of then, whose preferences macOS keeps apart.
    public static let bundleID = "app.nu9ve.stalker"
    static let app = "stalker"
    /// Marks the preferences as brought over, so one the person removes later does not come back.
    static let defaultsKey = "formerData.adopted"
    /// Not settings: an old copy of the app, a socket and locks.
    private static let skipped: Set<String> = ["app-backups", "engine", ".DS_Store"]

    /// Brings over what is missing under the new name. Never throws: each piece fails alone and is told in the answer.
    @discardableResult
    public static func adopt(paths: DevyatPaths = .current, defaults: UserDefaults? = nil,
                             formerDefaults: [String: Any]? = nil,
                             environment: [String: String] = ProcessInfo.processInfo.environment) -> [String] {
        var problems: [String] = []
        func step(_ name: String, _ body: () throws -> Void) {
            do { try body() } catch { problems.append("\(name): \(error.localizedDescription)") }
        }
        step("ajustes") { try adoptSupport(paths) }
        step("samples") { try copy(paths.formerLibrary.appendingPathComponent(SampleLibrary.folderName),
                                   to: paths.defaultLibrary.appendingPathComponent(SampleLibrary.folderName)) }
        let suite = suiteFolders(paths, environment)
        step("controles") { try copy(suite.controllers.appendingPathComponent("_/\(app).json"),
                                     to: suite.controllers.appendingPathComponent("_/\(DevyatInstalled.app).json")) }
        step("voz") { try copy(suite.settings.appendingPathComponent("apps/\(app).json"),
                               to: suite.settings.appendingPathComponent("apps/\(DevyatInstalled.app).json")) }
        step("luces") { try adoptLooks(suite.lights.appendingPathComponent("\(app).json"),
                                       to: suite.lights.appendingPathComponent("\(DevyatInstalled.app).json")) }
        if let defaults, let formerDefaults { adoptDefaults(formerDefaults, into: defaults) }
        return problems
    }

    /// The support folder, whole or not at all: it is built beside and renamed.
    private static func adoptSupport(_ paths: DevyatPaths) throws {
        let files = FileManager.default
        guard files.fileExists(atPath: paths.formerSupport.path), !files.fileExists(atPath: paths.support.path) else { return }
        let parent = paths.support.deletingLastPathComponent()
        let building = parent.appendingPathComponent(".devyat-\(UUID().uuidString)", isDirectory: true)
        try files.createDirectory(at: building, withIntermediateDirectories: false)
        do {
            for name in try files.contentsOfDirectory(atPath: paths.formerSupport.path)
            where !skipped.contains(name) && !name.hasSuffix(".lock") {
                try files.copyItem(at: paths.formerSupport.appendingPathComponent(name), to: building.appendingPathComponent(name))
            }
            let pointer = building.appendingPathComponent(paths.libraryPointer.lastPathComponent)
            if var library = try? AtomicJSON.read(LibraryPointer.self, from: pointer) {
                library.schema = LibraryPointer.schema
                try AtomicJSON.write(library, to: pointer)
            }
            _ = try Durable.renameExclusive(building, to: paths.support)
        } catch {
            try? files.removeItem(at: building)
            throw error
        }
        try? files.removeItem(at: building)
    }

    private static func copy(_ source: URL, to target: URL) throws {
        let files = FileManager.default
        guard files.fileExists(atPath: source.path), !files.fileExists(atPath: target.path) else { return }
        try files.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
        try files.copyItem(at: source, to: target)
    }

    /// The app's own looks (nu9ve-lights-v1 §5) say inside whose they are.
    private static func adoptLooks(_ source: URL, to target: URL) throws {
        let files = FileManager.default
        guard files.fileExists(atPath: source.path), !files.fileExists(atPath: target.path),
              var looks = try JSONSerialization.jsonObject(with: Data(contentsOf: source)) as? [String: Any] else { return }
        looks["app"] = DevyatInstalled.app
        try AtomicJSON.write(data: JSONSerialization.data(withJSONObject: looks, options: [.sortedKeys, .withoutEscapingSlashes]), to: target)
    }

    private static func suiteFolders(_ paths: DevyatPaths, _ environment: [String: String]) -> (controllers: URL, settings: URL, lights: URL) {
        let root = paths.home.appendingPathComponent("Library/Application Support/nu9ve", isDirectory: true)
        func folder(_ variable: String, _ name: String) -> URL {
            guard let over = environment[variable], over.hasPrefix("/") else { return root.appendingPathComponent(name, isDirectory: true) }
            return URL(fileURLWithPath: over, isDirectory: true)
        }
        return (folder("NU9VE_CONTROLLERS_DIR", "controllers"), folder("NU9VE_SETTINGS_DIR", "settings"),
                folder("NU9VE_LIGHTS_DIR", "lights"))
    }

    /// The preferences that are not there yet. Window positions are keyed by the window's name, which had the app's.
    static func adoptDefaults(_ former: [String: Any], into defaults: UserDefaults) {
        guard !defaults.bool(forKey: defaultsKey) else { return }
        for (key, value) in former {
            let name = key.replacingOccurrences(of: "NSWindow Frame Stalker", with: "NSWindow Frame Devyat")
            if defaults.object(forKey: name) == nil { defaults.set(value, forKey: name) }
        }
        defaults.set(true, forKey: defaultsKey)
    }

    /// Removes the registry record of the former app once its bundle is gone, or is devyat in the same place: the
    /// suite page would show two apps. One still installed keeps its record.
    public static func retireRecord(environment: [String: String] = ProcessInfo.processInfo.environment) {
        guard let folder = InstalledApps.directory(environment: environment) else { return }
        let record = folder.appendingPathComponent("\(app).json")
        guard let data = try? Data(contentsOf: record),
              let bundle = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["bundle"] as? String else { return }
        let info = NSDictionary(contentsOf: URL(fileURLWithPath: bundle).appendingPathComponent("Contents/Info.plist"))
        if info?["CFBundleIdentifier"] as? String != bundleID { try? FileManager.default.removeItem(at: record) }
    }
}
