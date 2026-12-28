import Foundation
import Testing
@testable import StalkerCore

private let realHome = URL(fileURLWithPath: "/Users/someone", isDirectory: true)

@Test func productionPathsLiveUnderTheHomeFolder() {
    let paths = StalkerPaths(environment: [:], realHome: realHome)
    #expect(!paths.isQA)
    #expect(paths.presets.path == "/Users/someone/Library/Application Support/Stalker/presets.json")
    #expect(paths.libraryPointer.path == "/Users/someone/Library/Application Support/Stalker/library.json")
    #expect(paths.retitleState.path == "/Users/someone/Library/Application Support/Stalker/retitle")
    #expect(paths.defaultLibrary.path == "/Users/someone/Movies/Stalker")
    #expect(paths.legacyDownloads.path == "/Users/someone/Downloads")
}

@Test func qaRootReplacesEveryProductionPath() {
    let paths = StalkerPaths(environment: [StalkerPaths.qaVariable: "/tmp/stalker-qa/"], realHome: realHome)
    #expect(paths.isQA)
    #expect(paths.qaRoot?.path == "/tmp/stalker-qa")
    for url in [paths.presets, paths.libraryPointer, paths.retitleState, paths.defaultLibrary, paths.legacyDownloads] {
        #expect(url.path.hasPrefix("/tmp/stalker-qa/"))
        #expect(!url.path.hasPrefix(realHome.path))
    }
}

@Test func emptyOrRelativeQARootIsIgnored() {
    for value in ["", "  ", "relative/qa"] {
        let paths = StalkerPaths(environment: [StalkerPaths.qaVariable: value], realHome: realHome)
        #expect(!paths.isQA)
        #expect(paths.home == realHome)
    }
}
