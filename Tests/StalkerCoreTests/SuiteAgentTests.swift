import Foundation
import Testing
@testable import StalkerCore

/// nu9ve-agent-v1 §3 to §5 from Stalker's side. Temporary folders only: every order names `NU9VE_AGENT_DIR`, which
/// also keeps the real agent from registering its startup (§1).
@Suite(.serialized) struct SuiteAgentOrders {
    let root = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("stalker-agent-\(UUID().uuidString.prefix(8))")

    private func script(_ body: String) throws -> URL {
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let url = root.appendingPathComponent("nu9ve")
        try Data("#!/bin/sh\n\(body)\n".utf8).write(to: url)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path)
        return url
    }

    @Test func theStateItPrintsIsWhatSettingsShows() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        let fake = try script(#"echo '{"state":"outdated","installed":{"version":"0.7.1","build":"public"},"bundled":{"version":"0.8.0","build":"public"},"action":"offer_update"}'"#)
        let status = await SuiteAgent.state(binary: fake, environment: [:])
        #expect(status.state == "outdated" && status.installedVersion == "0.7.1" && status.bundledVersion == "0.8.0")
        #expect(status.offersUpdate && !status.offersInstall && !status.isRunning)

        // «Arrancar» only for an agent that is installed and not running, and a bundled binary with `agent start`.
        let stopped = SuiteAgentStatus(state: "installed", installedVersion: "0.9.0", bundledVersion: "0.10.0", action: "keep", problem: "")
        #expect(stopped.offersStart)
        #expect(!SuiteAgentStatus(state: "installed", installedVersion: "0.8.0", bundledVersion: "0.8.0", action: "keep", problem: "").offersStart)
        #expect(!SuiteAgentStatus(state: "running", installedVersion: "0.10.0", bundledVersion: "0.10.0", action: "keep", problem: "").offersStart)
        #expect(SuiteAgent.knowsStart("1.0.0") && !SuiteAgent.knowsStart("") && !SuiteAgent.knowsStart("0.8.3"))

        let broken = try script("echo nope >&2; exit 3")
        let failed = await SuiteAgent.state(binary: broken, environment: [:])
        #expect(failed.state == "unavailable" && failed.problem == "nope")
        #expect(await SuiteAgent.state(binary: nil) == .unavailable, "a build without the binary")
        #expect(SuiteAgent.binary(bundle: Bundle(for: Marker.self)) == nil)
    }

    @Test func aQARunAlwaysNamesItsOwnFolders() {
        let qa = StalkerPaths(environment: [StalkerPaths.qaVariable: "/tmp/stalker-qa"], realHome: URL(fileURLWithPath: "/Users/someone"))
        let suite = "/tmp/stalker-qa/Library/Application Support/nu9ve"
        #expect(SuiteAgent.environment(paths: qa, base: ["HOME": "/Users/someone"])
                == ["HOME": "/Users/someone", "NU9VE_AGENT_DIR": suite + "/agent", "NU9VE_ENGINES_DIR": suite + "/engines",
                    "NU9VE_INSTALLED_DIR": suite + "/installed", "NU9VE_DEVICE_FILE": suite + "/device.json"])
        #expect(SuiteAgent.environment(paths: qa, base: [SuiteAgent.folderVariable: "/tmp/x"])[SuiteAgent.folderVariable] == "/tmp/x")
        let production = StalkerPaths(environment: [:], realHome: URL(fileURLWithPath: "/Users/someone"))
        #expect(SuiteAgent.environment(paths: production, base: [:]).isEmpty)
    }

    /// The real binary, built by scripts/build-app.sh into agent/target (skipped when it is not there): absent, then
    /// installed by Stalker in a QA folder, without a startup in the system.
    @Test func theBundledAgentInstallsInAQAFolder() async throws {
        let built = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("agent/target/release/nu9ve")
        guard FileManager.default.isExecutableFile(atPath: built.path) else { return }
        defer { try? FileManager.default.removeItem(at: root) }
        let qa = StalkerPaths(environment: [StalkerPaths.qaVariable: root.path])
        let environment = SuiteAgent.environment(paths: qa, base: ["HOME": root.path])
        let folder = URL(fileURLWithPath: try #require(environment[SuiteAgent.folderVariable]))

        let before = await SuiteAgent.state(binary: built, environment: environment)
        #expect(before.state == "absent" && before.offersInstall && !before.bundledVersion.isEmpty)
        let result = try await SuiteAgent.install(binary: built, environment: environment)
        #expect(result["action"] as? String == "install" && result["installed_by"] as? String == "stalker")
        #expect(result["startup"] as? String == "none", "QA never registers the startup (§1)")
        let after = await SuiteAgent.state(binary: built, environment: environment)
        #expect(after.state == "installed" && after.installedVersion == before.bundledVersion && after.action == "keep")
        #expect(after.offersStart)
        let started = try await SuiteAgent.start(binary: built, environment: environment)
        #expect(started["started"] as? Bool == false && started["reason"] as? String == "qa", "QA has no startup (§1)")
        let record = try JSONSerialization.jsonObject(with: Data(contentsOf: folder.appendingPathComponent("agent.json"))) as? [String: Any]
        #expect(record?["installed_by"] as? String == "stalker")
    }
}

private final class Marker {}
