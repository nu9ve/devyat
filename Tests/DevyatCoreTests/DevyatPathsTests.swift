import Foundation
import Testing
@testable import DevyatCore

private let realHome = URL(fileURLWithPath: "/Users/someone", isDirectory: true)

@Test func productionPathsLiveUnderTheHomeFolder() {
    let paths = DevyatPaths(environment: [:], realHome: realHome)
    #expect(!paths.isQA)
    #expect(paths.presets.path == "/Users/someone/Library/Application Support/devyat/presets.json")
    #expect(paths.libraryPointer.path == "/Users/someone/Library/Application Support/devyat/library.json")
    #expect(paths.retitleState.path == "/Users/someone/Library/Application Support/devyat/retitle")
    #expect(paths.defaultLibrary.path == "/Users/someone/Movies/devyat")
    #expect(paths.legacyDownloads.path == "/Users/someone/Downloads")
}

@Test func qaRootReplacesEveryProductionPath() {
    let paths = DevyatPaths(environment: [DevyatPaths.qaVariable: "/tmp/devyat-qa/"], realHome: realHome)
    #expect(paths.isQA)
    #expect(paths.qaRoot?.path == "/tmp/devyat-qa")
    for url in [paths.presets, paths.libraryPointer, paths.retitleState, paths.defaultLibrary, paths.legacyDownloads] {
        #expect(url.path.hasPrefix("/tmp/devyat-qa/"))
        #expect(!url.path.hasPrefix(realHome.path))
    }
}

@Test func emptyOrRelativeQARootIsIgnored() {
    for value in ["", "  ", "relative/qa"] {
        let paths = DevyatPaths(environment: [DevyatPaths.qaVariable: value], realHome: realHome)
        #expect(!paths.isQA)
        #expect(paths.home == realHome)
    }
}
