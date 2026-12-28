import Foundation

/// UI and CLI share the same durable intent and coordinator call. Tags never enter here.
public enum RetitleClient {
    private struct Intent: Codable {
        var operation: String
        var path: String
        var session: String
        var sha: String
        var project: SessionProject
        var script: String
    }
    public static func run(script: String, directory inputDirectory: URL, project: SessionProject,
                           environment: [String: String] = [:], state: URL = CoordinatedRetitle.home) async throws -> (URL, SessionManifest) {
        let directory = try CoordinatedRetitle.canonicalBundleURL(inputDirectory)
        try project.validate()
        try CoordinatedRetitle.require(project.version == 1, "unsupported_version", "Proyecto incompatible.")
        try Durable.makeDirectory(state)
        // One outstanding client intent at a time: retries retain ID, old path and CAS.
        let lock = try MutationLock(state.appendingPathComponent("client.lock")); defer { lock.closeLock() }
        let intentURL = state.appendingPathComponent("client-intent.json")
        var intent: Intent
        if FileManager.default.fileExists(atPath: intentURL.path) {
            intent = try JSONDecoder().decode(Intent.self, from: Data(contentsOf: intentURL))
            try CoordinatedRetitle.require(intent.path == directory.path && intent.project == project && intent.script == script,
                "retitle_pending", "Hay un intento pendiente. Repite el proyecto/ruta originales y consulta nüün media retitle-operations antes de iniciar otro.")
        } else {
            let raw = try CoordinatedRetitle.rawManifest(directory)
            let decoder = JSONDecoder(); decoder.dateDecodingStrategy = .iso8601
            let manifest = try decoder.decode(SessionManifest.self, from: raw)
            try manifest.validate()
            try CoordinatedRetitle.require(manifest.status == .completed, "invalid_request", "Sólo sesiones completed.")
            intent = Intent(operation: UUID().uuidString.lowercased(), path: directory.path,
                            session: manifest.sessionID.uuidString.lowercased(), sha: CoordinatedRetitle.sha256(raw), project: project, script: script)
            try Durable.replace(intentURL, with: JSONEncoder().encode(intent))
        }
        let projectJSON = String(decoding: try JSONEncoder().encode(intent.project), as: UTF8.self)
        let output = try await ArchivedSessions.run(script: script,
            arguments: ["retitle-capture", intent.operation, intent.path, intent.session, intent.sha, "--project", projectJSON],
            environment: environment, timeout: 60)
        let envelope = try CoordinatedRetitle.json(output)
        if envelope["ok"] as? Bool != true {
            let error = envelope["error"] as? [String: Any] ?? [:]
            let code = error["code"] as? String ?? "coordinator_unknown"
            // Only absence in the coordinator's durable list proves no intent started.
            if let listing = try? await ArchivedSessions.run(script: script, arguments: ["retitle-operations"], environment: environment, timeout: 20),
               let report = try? CoordinatedRetitle.json(listing), report["ok"] as? Bool == true,
               let operations = report["data"] as? [[String: Any]],
               !operations.contains(where: { ($0["request"] as? [String: Any])?["operation_id"] as? String == intent.operation }) {
                try FileManager.default.removeItem(at: intentURL)
                try Durable.sync(state, full: false)
            }
            throw CoordinatedRetitle.Failure(code: code, detail: (error["message"] as? String ?? "Estado desconocido; se conserva el intento.") + " Operación: \(intent.operation).")
        }
        guard let data = envelope["data"] as? [String: Any], data["schema"] as? String == "nuun-retitle-operation/1",
              data["state"] as? String == "applied", let resultObject = data["result"] as? [String: Any] else {
            throw CoordinatedRetitle.Failure(code: "coordinator_unknown", detail: "Sin ACK aplicado; conserva el intento \(intent.operation).")
        }
        let result = try JSONDecoder().decode(CoordinatedRetitle.Result.self, from: CoordinatedRetitle.encode(resultObject))
        try CoordinatedRetitle.require(result.schema == "stalker-retitle-result/1" && result.status == "applied" && result.operation_id == intent.operation && result.session_id == intent.session && result.project == project && result.previous_manifest_sha256 == intent.sha,
            "coordinator_unknown", "ACK no coincide; conserva el intento.")
        guard let path = result.path else { throw CoordinatedRetitle.Failure(code: "coordinator_unknown", detail: "Falta ruta final.") }
        let target = URL(fileURLWithPath: path)
        try CoordinatedRetitle.require(target.deletingLastPathComponent() == directory.deletingLastPathComponent(), "unsafe_path", "Destino ajeno a la biblioteca.")
        let raw = try CoordinatedRetitle.rawManifest(target)
        try CoordinatedRetitle.require(CoordinatedRetitle.sha256(raw) == result.manifest_sha256, "revision_mismatch", "El resultado ya cambió.")
        let decoder = JSONDecoder(); decoder.dateDecodingStrategy = .iso8601
        let manifest = try decoder.decode(SessionManifest.self, from: raw)
        try manifest.validate()
        try CoordinatedRetitle.require(manifest.sessionID.uuidString.lowercased() == intent.session && manifest.project == project && manifest.status == .completed, "revision_mismatch", "Manifest final inconsistente.")
        try FileManager.default.removeItem(at: intentURL)
        try Durable.sync(state, full: false)
        return (target, manifest)
    }
}
