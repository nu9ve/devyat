import Foundation
import Nu9veNotify
import Testing
@testable import StalkerCore

@Suite struct SessionNoticeTests {
    @Test func planNamesTheFolderAndPassesTheContractCheck() {
        let folder = URL(fileURLWithPath: "/Users/x/Movies/Stalker/2026-12-08 Demo", isDirectory: true)
        let plan = SessionNotice.plan(for: folder, failed: false, detail: "12:03 · screen.mov + mic.mov")
        #expect(plan.id == "session:/Users/x/Movies/Stalker/2026-12-08 Demo")
        #expect(plan.title == "Grabación guardada")
        #expect(plan.body == "2026-12-08 Demo\n12:03 · screen.mov + mic.mov")
        #expect(!plan.sound)
        #expect(plan.check() == nil)
    }

    @Test func failureTextIsCleanedAndBounded() {
        let folder = URL(fileURLWithPath: "/tmp/s", isDirectory: true)
        let detail = "Falló \u{202E}al escribir /Users/x/Movies/Stalker/s/screen.mov\n\t" + String(repeating: "x", count: 400)
        let plan = SessionNotice.plan(for: folder, failed: true, detail: detail)
        #expect(plan.title == "Sesión guardada con problemas")
        #expect(plan.check() == nil)
        #expect(plan.body.unicodeScalars.count <= NotificationPlan.bodyLimit)
        #expect(plan.body.hasPrefix("s\nFalló al escribir screen.mov x"))
        #expect(plan.body.hasSuffix("…"))
    }

    @Test func aClickRevealsOnlyAnExistingFolderOfStalker() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-notice-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let id = SessionNotice.plan(for: folder, failed: false, detail: "").id
        #expect(SessionNotice.folder(clicked: id)?.path == folder.path)
        #expect(SessionNotice.folder(clicked: "session:relative/path") == nil)
        #expect(SessionNotice.folder(clicked: "other:" + folder.path) == nil)
        #expect(SessionNotice.folder(clicked: "session:" + folder.appendingPathComponent("missing").path) == nil)
    }
}
