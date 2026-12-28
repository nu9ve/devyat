import Foundation
import Nu9veJSON
import Nu9veRegistry
import Testing
@testable import StalkerCore

/// Registry §10 from Stalker's side, with a fake bundle and a temporary HOME: never the real `installed/`.
@Suite struct StalkerInstalledRecord {
    let root = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("stalker-installed-\(UUID().uuidString.prefix(8))")

    private func fakeBundle(at folder: URL) throws -> Bundle {
        let app = folder.appendingPathComponent("Stalker.app")
        let macOS = app.appendingPathComponent("Contents/MacOS")
        try FileManager.default.createDirectory(at: macOS, withIntermediateDirectories: true)
        let plist: [String: Any] = ["CFBundleIdentifier": "app.nu9ve.stalker.test", "CFBundleShortVersionString": "0.5.0",
                                    "CFBundleExecutable": "Stalker", "CFBundlePackageType": "APPL"]
        try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0)
            .write(to: app.appendingPathComponent("Contents/Info.plist"))
        let engine = macOS.appendingPathComponent("stalker-session")
        try Data("#!/bin/sh\n".utf8).write(to: engine)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: engine.path)
        return try #require(Bundle(url: app))
    }

    private let production = StalkerPaths(environment: [:], realHome: URL(fileURLWithPath: "/Users/someone"))

    @Test func anInstalledStalkerWritesItsRecordForTheAgent() throws {
        defer { try? FileManager.default.removeItem(at: root) }
        let home = root.appendingPathComponent("home")
        let bundle = try fakeBundle(at: home.appendingPathComponent("Applications"))
        let environment = ["HOME": home.path]

        #expect(try StalkerInstalled.publish(paths: production, bundle: bundle, environment: environment) == .written)
        let folder = try #require(InstalledApps.directory(environment: environment))
        #expect(folder.path.hasSuffix("Library/Application Support/nu9ve/installed"))
        guard case .success(let record)? = InstalledApps.read(app: "stalker", in: folder) else {
            Issue.record("no valid installed/stalker.json"); return
        }
        #expect(record.bundle == bundle.bundleURL.standardizedFileURL.path)
        #expect(record.engine == "Contents/MacOS/stalker-session")
        #expect(record.serve == .lines && !record.profileArgument && record.appVersion == "0.5.0")
        #expect(record.color == "red", "registry §10.1: Stalker's own color on the suite page")
        // The same start again writes nothing.
        #expect(try StalkerInstalled.publish(paths: production, bundle: bundle, environment: environment) == .unchanged)
        let attributes = try FileManager.default.attributesOfItem(atPath: folder.appendingPathComponent("stalker.json").path)
        #expect((attributes[.posixPermissions] as? Int) == 0o600)
    }

    @Test func aBuildOutsideApplicationsOrAQARunNeedsAnExplicitFolder() throws {
        defer { try? FileManager.default.removeItem(at: root) }
        let home = root.appendingPathComponent("home")
        let build = try fakeBundle(at: root.appendingPathComponent(".build/debug"))
        #expect(try StalkerInstalled.publish(paths: production, bundle: build, environment: ["HOME": home.path]) == .skipped)

        let installed = try fakeBundle(at: home.appendingPathComponent("Applications"))
        let qa = StalkerPaths(environment: [StalkerPaths.qaVariable: root.appendingPathComponent("qa").path], realHome: home)
        #expect(try StalkerInstalled.publish(paths: qa, bundle: installed, environment: ["HOME": home.path]) == .skipped)
        #expect(!FileManager.default.fileExists(atPath: home.appendingPathComponent("Library").path))

        let explicit = root.appendingPathComponent("installed")
        #expect(try StalkerInstalled.publish(paths: qa, bundle: build,
                                             environment: ["HOME": home.path, InstalledApps.environmentKey: explicit.path]) == .written)
        #expect(FileManager.default.fileExists(atPath: explicit.appendingPathComponent("stalker.json").path))
    }
}

/// `stalker-session serve` on the core's `EngineServer` (nu9ve-engine-v1 §2–§4): what Stalker sets; the
/// transport and the envelope are the core's and tested there.
@Suite struct StalkerEngineServer {
    private func answer(_ line: String) async throws -> JSONValue {
        try JSONValue(parsing: await StalkerEngine.server(version: "0.5.0").respond(Data(line.utf8)))
    }

    @Test func engineInfoSaysWhatItIs() async throws {
        let reply = try await answer(#"{"id":"handshake","method":"engine_info"}"#)
        #expect(reply["ok"] == true && reply["id"] == "handshake")
        #expect(reply["data"]?["contract"] == "nu9ve-engine/1")
        #expect(reply["data"]?["protocol"] == "stalker-engine/1")
        #expect(reply["data"]?["engine"] == "swift")
        #expect(reply["data"]?["native"]?[0] == "engine_info" && reply["data"]?["ported"] == [])
        #expect(reply["data"]?["version"] == "0.5.0")
    }

    @Test func theIdComesBackExactlyAndTheRestIsAnError() async throws {
        let unknown = try await answer(#"{"id":7,"method":"notes_erase"}"#)
        #expect(unknown["id"] == 7)
        #expect(unknown["ok"] == false && unknown["error"]?["code"] == "unknown_method")
        #expect(try await answer(#"{"id":1.5,"method":"engine_info"}"#)["error"]?["code"] == "invalid_request")
        #expect(try await answer(#"{"id":2,"method":"engine_info","params":[]}"#)["error"]?["code"] == "invalid_params")
        #expect(try await answer("not json")["error"]?["code"] == "invalid_request")
    }
}
