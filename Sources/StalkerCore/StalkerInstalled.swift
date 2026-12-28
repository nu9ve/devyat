import Foundation
import Nu9veEngine
import Nu9veRegistry

/// Stalker as an installed app (nu9ve-registry-v1 §10): the agent finds its bundle in
/// `installed/stalker.json` to open it from the suite page (nu9ve-surface-v1 §12), and a client finds its
/// engine there. The app writes it each time it starts from `/Applications` or `~/Applications`.
public enum StalkerInstalled {
    public static let app = "stalker"
    /// Inside the bundle: `stalker-session serve` speaks lines (`StalkerEngine`).
    public static let engine = "Contents/MacOS/stalker-session"
    /// §10.1: Stalker's own color on the suite page, `left-8` of the nine apps (decision of 2026-12-14).
    public static let color = "red"

    /// §10.2: a QA run writes only to an explicit `NU9VE_INSTALLED_DIR`, like a development build, so it never
    /// takes the installed app's place.
    @discardableResult
    public static func publish(paths: StalkerPaths = .current, bundle: Bundle = .main,
                               environment: [String: String] = ProcessInfo.processInfo.environment) throws -> InstalledApps.PublishResult {
        if paths.isQA, environment[InstalledApps.environmentKey] == nil { return .skipped }
        return try InstalledApps.publish(app: app, engine: engine, serve: .lines, profileArgument: false, color: color,
                                         bundle: bundle, environment: environment)
    }
}

/// Stalker's engine (nu9ve-engine-v1) on the core's `EngineServer`: by lines for `stalker-session serve` (the command
/// the installed record names) and, while the app runs, on its socket, registered in `engines/` for `nu9ve mcp`
/// (`StalkerEngineHost`). Besides `engine_info` it reads the notes and writes a written one, and publishes the
/// catalog of `mcp_tools_v1` (`StalkerNotesEngine`).
public enum StalkerEngine {
    public static let protocolName = "stalker-engine/1"

    public static func info(version: String) -> EngineServer.Info {
        EngineServer.Info(protocol: protocolName, version: version, capabilities: StalkerNotesEngine.capabilities,
                          native: ["engine_info"] + StalkerNotesEngine.methods)
    }

    public static func server(version: String, context: StalkerEngineContext = .standard()) -> EngineServer {
        let notes = StalkerNotesEngine(context: context)
        return EngineServer(info: info(version: version)) { request in try await notes.handle(request) }
    }
}
