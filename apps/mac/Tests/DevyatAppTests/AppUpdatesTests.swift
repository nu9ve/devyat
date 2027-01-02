import DevyatCore
import Foundation
import Nu9veUpdates
import Testing
@testable import Devyat

@MainActor @Suite("Aviso de versiones nuevas")
struct AppUpdatesTests {
    private static let release = AvailableRelease(version: "9.9.9", buildDate: "2027-02-01")

    @Test func onlyTheAppAsksAlone() {
        let real = DevyatPaths(environment: [:]), qa = DevyatPaths(environment: [DevyatPaths.qaVariable: "/tmp/qa"])
        #expect(AppUpdates.asksAlone(bundle: "app.nu9ve.devyat", paths: real, showsScreens: false))
        #expect(!AppUpdates.asksAlone(bundle: nil, paths: real, showsScreens: false))
        #expect(!AppUpdates.asksAlone(bundle: "app.nu9ve.devyat", paths: qa, showsScreens: false))
        #expect(!AppUpdates.asksAlone(bundle: "app.nu9ve.devyat", paths: real, showsScreens: true))
    }

    @Test func itReadsItsOwnReleasesAndOpensTheirPage() {
        #expect(AppUpdates.feed.owner == "nu9ve" && AppUpdates.feed.repo == "devyat" && AppUpdates.feed.product == "devyat")
        #expect(AppUpdates.downloads.absoluteString == "https://github.com/nu9ve/devyat/releases")
    }

    @Test func theNoticeWaitsAndIsSkippedForGood() async {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("devyat-updates-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent(AppUpdates.fileName), release = Self.release
        nonisolated(unsafe) var now = 1_800_000_000.0
        func checker() -> UpdateChecker { UpdateChecker(installed: "0.6.0", file: file, now: { now }) { .newest(release) } }
        let first = checker()
        await first.checkIfDue()
        #expect(first.notice == release && AppUpdates.title(release) == "devyat 9.9.9 está lista.")
        first.later()
        #expect(first.notice == nil && first.available == release)
        now += 2 * 86400
        #expect(checker().notice == nil)
        now += 86400 + 1
        let again = checker()
        #expect(again.notice == release)
        again.skip()
        now += 30 * 86400
        #expect(checker().notice == nil && checker().available == release)
    }

    @Test func turnedOffItAsksOnlyWhenThePersonDoes() async {
        let checker = UpdateChecker(installed: "0.6.0", file: nil) { .failed }
        checker.automatic = false
        await checker.checkIfDue()
        #expect(checker.phase == .idle && AppUpdates.said(checker.phase, installed: "0.6.0") == nil)
        await checker.check()
        #expect(checker.phase == .failed && AppUpdates.said(checker.phase, installed: "0.6.0") != nil)
    }
}
