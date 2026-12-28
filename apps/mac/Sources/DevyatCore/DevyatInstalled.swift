import Foundation
import Nu9veEngine
import Nu9veRegistry

/// devyat as an installed app (nu9ve-registry-v1 §10): the agent finds its bundle in
/// `installed/devyat.json` to open it from the suite page (nu9ve-surface-v1 §12), and a client finds its
/// engine there. The app writes it each time it starts from `/Applications` or `~/Applications`.
public enum DevyatInstalled {
    public static let app = "devyat"
    /// Inside the bundle: `devyat-session serve` speaks lines (`DevyatEngine`).
    public static let engine = "Contents/MacOS/devyat-session"
    /// §10.1: devyat's own color on the suite page, `left-8` of the nine apps (decision of 2026-12-14).
    public static let color = "red"

    /// §10.2: a QA run writes only to an explicit `NU9VE_INSTALLED_DIR`, like a development build, so it never
    /// takes the installed app's place.
    @discardableResult
    public static func publish(paths: DevyatPaths = .current, bundle: Bundle = .main,
                               environment: [String: String] = ProcessInfo.processInfo.environment) throws -> InstalledApps.PublishResult {
        if paths.isQA, environment[InstalledApps.environmentKey] == nil { return .skipped }
        let result = try InstalledApps.publish(app: app, engine: engine, serve: .lines, profileArgument: false, color: color,
                                               bundle: bundle, environment: environment)
        // Only the installed app takes the former record away, never a build from a checkout.
        if result != .skipped { FormerData.retireRecord(environment: environment) }
        return result
    }
}

/// devyat's engine (nu9ve-engine-v1) on the core's `EngineServer`: by lines for `devyat-session serve` (the command
/// the installed record names) and, while the app runs, on its socket, registered in `engines/` for `nu9ve mcp`
/// (`DevyatEngineHost`). Besides `engine_info` it reads the notes and writes a written one, and publishes the
/// catalog of `mcp_tools_v1` (`DevyatNotesEngine`).
public enum DevyatEngine {
    public static let protocolName = "devyat-engine/1"

    public static func info(version: String) -> EngineServer.Info {
        EngineServer.Info(protocol: protocolName, version: version, capabilities: DevyatNotesEngine.capabilities,
                          native: ["engine_info"] + DevyatNotesEngine.methods)
    }

    public static func server(version: String, context: DevyatEngineContext = .standard()) -> EngineServer {
        let notes = DevyatNotesEngine(context: context)
        return EngineServer(info: info(version: version)) { request in try await notes.handle(request) }
    }
}
