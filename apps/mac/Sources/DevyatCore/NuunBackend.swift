import Foundation
import Nu9veEngine
import Nu9veRegistry

/// Where devyat finds nüün and how it talks to it (nu9ve-registry-v1 §10).
///
/// The engine is the one the installed app announces in `~/Library/Application Support/nu9ve/installed/nuun.json`
/// (`InstalledApps.find(app: "nuun")`): checked inside its bundle and against its signature, never searched for in
/// `/Applications`, the `PATH` or a checkout. `NUUN_ENGINE` (absolute) still wins, for QA and development, and so
/// does an engine the person picks in Settings.
///
/// Every call goes through `<engine> serve` with `EngineClient` (§10.3): the reads (`projects`,
/// `integration_capabilities`, `captures`, `retitle_operations`) and the one write nüün takes from another app,
/// `retitle_capture`, under the same lock and checks as its own (nüün `5eb2dee`, `SUITE_WRITES`). devyat no
/// longer uses `rpc`. A `.py` chosen by hand (the bridge tests) is the legacy CLI.
public enum NuunBackend {
    public static let app = "nuun"
    /// `protocol` of nüün's `engine_info`: an engine that speaks another one is not used.
    static let engineProtocol = "nuun-media/1"

    /// The engine, or why there is none in words for the person, never a path (§10.5).
    public enum Lookup: Equatable, Sendable {
        case found(String)
        case missing(String)
    }

    /// Looks for the engine. It reads and checks the signature of all of nüün, tenths of a second each time: never
    /// from the main actor, nor from a view.
    public static func look(environment: [String: String] = ProcessInfo.processInfo.environment) -> Lookup {
        if let explicit = environment["NUUN_ENGINE"], explicit.hasPrefix("/") { return .found(explicit) }
        switch InstalledApps.find(app: app, environment: environment) {
        case .success(let launch): return .found(launch.executable.path)
        case .failure(.notInstalled):
            return .missing("nüün no está instalada. Ábrela una vez desde Aplicaciones para que devyat la encuentre.")
        case .failure(let missing):
            return .missing("nüün está instalada, pero su motor no pasó la comprobación (\(missing.reason ?? missing.code)).")
        }
    }

    /// The engine to use, or `""` when there is none (`unavailableReason` says why). As slow as `look`.
    public static func locate(environment: [String: String] = ProcessInfo.processInfo.environment) -> String {
        if case .found(let engine) = look(environment: environment) { return engine }
        return ""
    }

    /// Why `locate` found nothing; nil when it found an engine. As slow as `look`.
    public static func unavailableReason(environment: [String: String] = ProcessInfo.processInfo.environment) -> String? {
        if case .missing(let reason) = look(environment: environment) { return reason }
        return nil
    }

    /// A `.py` is the legacy CLI; anything else is the engine.
    public static func isLegacyScript(_ path: String) -> Bool { path.hasSuffix(".py") }

    /// The engine method and params for the CLI arguments devyat has always used.
    static func call(for arguments: [String]) throws -> (method: String, params: [String: Any]) {
        switch arguments.first {
        case "captures" where arguments.count == 2:
            return ("captures", ["root": arguments[1]])
        case "projects" where arguments.count == 1:
            return ("projects", [:])
        case "integration-capabilities" where arguments.count == 1:
            return ("integration_capabilities", [:])
        case "retitle-operations" where arguments.count == 1:
            return ("retitle_operations", [:])
        case "retitle-capture" where arguments.count == 7 && arguments[5] == "--project":
            guard let project = try JSONSerialization.jsonObject(with: Data(arguments[6].utf8)) as? [String: Any] else {
                throw RecorderError.invalidConfiguration("Proyecto inválido para nüün.")
            }
            return ("retitle_capture", ["operation_id": arguments[1], "path": arguments[2], "session_id": arguments[3],
                                        "expected_manifest_sha256": arguments[4], "project": project])
        default:
            throw RecorderError.invalidConfiguration("Llamada a nüün no admitida: \(arguments.first ?? "").")
        }
    }

    /// One call through `<engine> serve`, answered as the `{ok, data|error}` envelope, so the parsers stay the
    /// same as with the legacy CLI. The child lives for this call only: nothing of nüün runs while devyat is idle.
    static func serve(engine: String, arguments: [String], environment: [String: String], timeout: TimeInterval) async throws -> Data {
        let (method, params) = try call(for: arguments)
        var env = ProcessInfo.processInfo.environment
        env.merge(environment) { _, new in new }
        var configuration = EngineConfiguration(executable: URL(fileURLWithPath: engine), arguments: ["serve"],
                                                environment: env, expectedProtocol: engineProtocol)
        configuration.startupTimeout = .seconds(5)
        configuration.requestTimeout = .seconds(max(1, timeout))
        let client = EngineClient(configuration)
        defer { client.stop() }
        let encoded = try JSONSerialization.data(withJSONObject: params, options: [.sortedKeys])
        guard case .object(let object) = try EngineValue(parsing: encoded) else {
            throw RecorderError.invalidConfiguration("Parámetros inválidos para nüün.")
        }
        do {
            switch try await client.call(method, object) {
            case .value(let reply):
                return Data(#"{"ok":true,"data":"#.utf8) + reply.bytes + Data("}".utf8)
            case .notPorted(let missing):
                throw RecorderError.storage("nüün no ofrece \(method) (\(missing.reason)).")
            }
        } catch let error as EngineError where error.origin == .engine {
            // The method's own error, as the same `{ok: false, error}` envelope.
            return EngineValue.object(["ok": .bool(false), "error": .object(error.details)]).jsonData
        } catch let error as EngineError {
            throw RecorderError.storage("nüün no respondió (\(error.code)): \(error.message)")
        }
    }
}
