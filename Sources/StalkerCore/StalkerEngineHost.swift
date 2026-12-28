import Foundation
import Nu9veEngine
import Nu9veRegistry

/// Stalker's engine while the app runs: `EngineServer` on a Unix socket in its support folder, and its record in
/// `engines/stalker.json` so `nu9ve mcp` finds Stalker open (nu9ve-registry-v1 §5: written once it accepts
/// connections, removed when it stops). The record and the host are `Nu9veRegistry`'s (`EngineRegistration`,
/// `EngineHost`); Stalker only says where its socket goes and whether it runs in QA.
public enum StalkerEngineHost {
    /// `support/engine/ipc`. Nil when the path does not fit a socket address (a long QA root).
    public static func socketPath(paths: StalkerPaths = .current) -> URL? {
        let url = paths.support.appendingPathComponent("engine", isDirectory: true).appendingPathComponent("ipc")
        return url.path.utf8.count < 104 ? url : nil
    }

    /// The folder of registry §1: `NU9VE_ENGINES_DIR` (absolute) or the person's `engines/`. Nil when the variable is
    /// not absolute, and in QA without the variable: a QA run never registers in the person's folder.
    public static func enginesDirectory(environment: [String: String] = ProcessInfo.processInfo.environment,
                                        paths: StalkerPaths = .current) -> URL? {
        EngineRegistration.directory(environment: environment, home: paths.home, isQA: paths.isQA)
    }

    /// Serves `server` and registers it as `stalker` in `enginesDirectory` (nil: serve without registering).
    public static func start(server: EngineServer, socket: URL, enginesDirectory: URL?, appVersion: String) throws -> EngineHost {
        try EngineHost(app: StalkerInstalled.app, server: server, socket: socket, enginesDirectory: enginesDirectory, appVersion: appVersion)
    }
}
