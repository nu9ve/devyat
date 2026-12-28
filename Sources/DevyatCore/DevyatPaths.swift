import Foundation

/// Where devyat keeps its own state. `DEVYAT_QA_ROOT` (an absolute folder) stands in for the
/// home folder, so a QA run never reads or writes production presets, `library.json`,
/// retitle journals or the library itself (macos-app-v1 §10).
public struct DevyatPaths: Equatable, Sendable {
    public static let qaVariable = "DEVYAT_QA_ROOT"
    public static let current = DevyatPaths(environment: ProcessInfo.processInfo.environment)

    /// Set only in QA mode.
    public let qaRoot: URL?
    /// The real home folder, or the QA root.
    public let home: URL

    public init(environment: [String: String], realHome: URL = FileManager.default.homeDirectoryForCurrentUser) {
        if let value = environment[Self.qaVariable]?.trimmingCharacters(in: .whitespaces),
           value.hasPrefix("/") {
            let root = URL(fileURLWithPath: value, isDirectory: true).standardizedFileURL
            qaRoot = root
            home = root
        } else {
            qaRoot = nil
            home = realHome
        }
    }

    public var isQA: Bool { qaRoot != nil }
    /// `~/Library/Application Support/devyat`: presets, `library.json`, retitle journals.
    public var support: URL { home.appendingPathComponent("Library/Application Support/devyat", isDirectory: true) }
    public var presets: URL { support.appendingPathComponent("presets.json") }
    public var libraryPointer: URL { support.appendingPathComponent("library.json") }
    public var retitleState: URL { support.appendingPathComponent("retitle", isDirectory: true) }
    /// Default library for new sessions.
    public var defaultLibrary: URL { home.appendingPathComponent("Movies/devyat", isDirectory: true) }
    /// What the app wrote when it was called Stalker (`FormerData` brings it over; nothing is written there).
    public var formerSupport: URL { home.appendingPathComponent("Library/Application Support/Stalker", isDirectory: true) }
    /// The default library of then. Its sessions and notes stay there.
    public var formerLibrary: URL { home.appendingPathComponent("Movies/Stalker", isDirectory: true) }
    /// Default library of 0.3, migrated when it was never chosen by hand.
    public var legacyDownloads: URL { home.appendingPathComponent("Downloads", isDirectory: true) }
}
