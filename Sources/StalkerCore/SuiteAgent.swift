import Foundation

/// The suite agent as Stalker sees it (nu9ve-agent-v1 §5), from the `nu9ve` binary Stalker carries in its bundle
/// (`Contents/MacOS/nu9ve`, scripts/build-app.sh), as nüün does.
///
/// Stalker runs three orders of that binary here: `agent state`, a query, at launch and whenever Settings opens;
/// `agent install --by stalker`, only after «Actualizar»; and `agent start`, only after «Arrancar». Updating by itself
/// at launch (§3.1) and offering the agent when there is none (§3.2) are the core's `AgentOffer`.
/// It never runs `serve`: without an installed agent there is no agent (§5).
public struct SuiteAgentStatus: Equatable, Sendable {
    /// `absent`, `installed`, `running` or `outdated`; `unavailable` when the bundle has no binary or it failed.
    public var state: String
    public var installedVersion: String
    public var bundledVersion: String
    /// §3 for the bundled binary: `install`, `offer_update` or `keep`.
    public var action: String
    public var problem: String

    public static let unavailable = SuiteAgentStatus(state: "unavailable", installedVersion: "", bundledVersion: "", action: "", problem: "")

    public init(state: String, installedVersion: String, bundledVersion: String, action: String, problem: String) {
        self.state = state; self.installedVersion = installedVersion; self.bundledVersion = bundledVersion
        self.action = action; self.problem = problem
    }

    /// The JSON `nu9ve agent state` prints.
    public init(state value: [String: Any]) {
        let state = value["state"] as? String ?? ""
        self.init(state: ["absent", "installed", "running", "outdated"].contains(state) ? state : "unavailable",
                  installedVersion: (value["installed"] as? [String: Any])?["version"] as? String ?? "",
                  bundledVersion: (value["bundled"] as? [String: Any])?["version"] as? String ?? "",
                  action: value["action"] as? String ?? "", problem: "")
    }

    /// Settings offers to install it, without interrupting (§5).
    public var offersInstall: Bool { state == "absent" && action == "install" }
    /// «Actualizar» when the bundled binary is newer (§3), never in silence.
    public var offersUpdate: Bool { state == "outdated" && action == "offer_update" }
    public var isRunning: Bool { state == "running" }
    /// «Arrancar» (§5): installed but not running, and the bundled binary knows `agent start` (0.9.0 and later).
    public var offersStart: Bool { state == "installed" && SuiteAgent.knowsStart(bundledVersion) }
}

public enum SuiteAgent {
    public static let app = "stalker"
    public static let folderVariable = "NU9VE_AGENT_DIR"

    /// The binary in the bundle, or nil (a build from `swift build` carries none).
    public static func binary(bundle: Bundle = .main) -> URL? {
        let url = bundle.bundleURL.appendingPathComponent("Contents/MacOS/nu9ve")
        return FileManager.default.isExecutableFile(atPath: url.path) ? url : nil
    }

    /// The environment of each order. A QA run always names its own agent, engines, installed apps and device file
    /// under its root (§1, registry §1 and §10.1), where `SurfaceClient` and `LightsModel` also look, so it never reads
    /// or touches the person's. A folder given from outside stays.
    public static func environment(paths: StalkerPaths = .current,
                                   base: [String: String] = ProcessInfo.processInfo.environment) -> [String: String] {
        guard let root = paths.qaRoot else { return base }
        let suite = root.appendingPathComponent("Library/Application Support/nu9ve").path
        return base.merging([folderVariable: suite + "/agent", "NU9VE_ENGINES_DIR": suite + "/engines",
                             "NU9VE_INSTALLED_DIR": suite + "/installed", "NU9VE_DEVICE_FILE": suite + "/device.json"]) { given, _ in given }
    }

    /// `nu9ve agent state`: what Settings shows. Never fails: a missing binary or an error is `unavailable`.
    public static func state(binary: URL?, environment: [String: String] = environment()) async -> SuiteAgentStatus {
        guard let binary else { return .unavailable }
        do { return SuiteAgentStatus(state: try await run(binary, ["agent", "state"], environment: environment)) } catch {
            var status = SuiteAgentStatus.unavailable
            status.problem = error.localizedDescription
            return status
        }
    }

    /// `nu9ve agent install --by stalker`. Only after «Actualizar».
    public static func install(binary: URL, environment: [String: String] = environment()) async throws -> [String: Any] {
        try await run(binary, ["agent", "install", "--by", app], environment: environment)
    }

    /// `nu9ve agent start` (§5, «Arrancar»): starts the installed agent through the system (its LaunchAgent), never
    /// the bundled copy. `{"started": true}`, or false with `reason` `absent`, `running` or `qa`.
    public static func start(binary: URL, environment: [String: String] = environment()) async throws -> [String: Any] {
        try await run(binary, ["agent", "start"], environment: environment)
    }

    /// `agent start` exists from the agent 0.9.0.
    static func knowsStart(_ version: String) -> Bool {
        let parts = version.split(separator: ".").prefix(2).map { Int($0) ?? -1 }
        guard parts.count == 2 else { return false }
        return parts[0] > 0 || parts[1] >= 9
    }

    public struct Failure: Error, LocalizedError, Equatable {
        public let code: String, message: String
        public var errorDescription: String? { message }
    }

    /// One order of the binary: its JSON object on stdout (at most 64 KiB), a bounded wait, stderr only for the message.
    static func run(_ binary: URL, _ arguments: [String], environment: [String: String],
                    timeout: TimeInterval = 30) async throws -> [String: Any] {
        guard FileManager.default.isExecutableFile(atPath: binary.path) else {
            throw Failure(code: "agent_binary_missing", message: "Esta build no trae el binario nu9ve.")
        }
        return try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .utility).async {
                let process = Process(), output = Pipe(), errors = Pipe()
                process.executableURL = binary
                process.arguments = arguments
                process.environment = environment
                process.standardInput = FileHandle.nullDevice
                process.standardOutput = output; process.standardError = errors
                let out = Collected(), err = Collected(), group = DispatchGroup()
                do { try process.run() } catch { continuation.resume(throwing: error); return }
                group.enter()
                DispatchQueue.global(qos: .utility).async { out.store(output.fileHandleForReading.readDataToEndOfFile()); group.leave() }
                group.enter()
                DispatchQueue.global(qos: .utility).async { err.store(errors.fileHandleForReading.readDataToEndOfFile()); group.leave() }
                if group.wait(timeout: .now() + timeout) == .timedOut {
                    process.terminate()
                    continuation.resume(throwing: Failure(code: "agent_timeout", message: "nu9ve no respondió a tiempo."))
                    return
                }
                process.waitUntilExit()
                let data = out.read()
                guard process.terminationStatus == 0, data.count <= 64 * 1024,
                      let value = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                    let message = String(decoding: err.read().prefix(2048), as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                    continuation.resume(throwing: Failure(code: "agent_failed", message: message.isEmpty ? "nu9ve terminó con error." : message))
                    return
                }
                continuation.resume(returning: value)
            }
        }
    }

    private final class Collected: @unchecked Sendable {
        private let lock = NSLock()
        private var data = Data()
        func store(_ value: Data) { lock.withLock { data = value } }
        func read() -> Data { lock.withLock { data } }
    }
}
