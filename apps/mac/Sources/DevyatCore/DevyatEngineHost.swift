import Foundation
import Nu9veEngine
import Nu9veRegistry

/// devyat's engine while the app runs: `EngineServer` on a Unix socket in its support folder, and its record in
/// `engines/devyat.json` so `nu9ve mcp` finds devyat open (nu9ve-registry-v1 §5: written once it accepts
/// connections, removed when it stops). The record and the host are `Nu9veRegistry`'s (`EngineRegistration`,
/// `EngineHost`); devyat only says where its socket goes and whether it runs in QA.
public enum DevyatEngineHost {
    /// `support/engine/ipc`. Nil when the path does not fit a socket address (a long QA root).
    public static func socketPath(paths: DevyatPaths = .current) -> URL? {
        let url = paths.support.appendingPathComponent("engine", isDirectory: true).appendingPathComponent("ipc")
        return url.path.utf8.count < 104 ? url : nil
    }

    /// The folder of registry §1: `NU9VE_ENGINES_DIR` (absolute) or the person's `engines/`. Nil when the variable is
    /// not absolute, and in QA without the variable: a QA run never registers in the person's folder.
    public static func enginesDirectory(environment: [String: String] = ProcessInfo.processInfo.environment,
                                        paths: DevyatPaths = .current) -> URL? {
        EngineRegistration.directory(environment: environment, home: paths.home, isQA: paths.isQA)
    }

    /// Serves `server` and registers it as `devyat` in `enginesDirectory` (nil: serve without registering).
    public static func start(server: EngineServer, socket: URL, enginesDirectory: URL?, appVersion: String) throws -> EngineHost {
        try EngineHost(app: DevyatInstalled.app, server: server, socket: socket, enginesDirectory: enginesDirectory, appVersion: appVersion)
    }
}
