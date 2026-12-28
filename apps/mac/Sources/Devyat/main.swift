import AppKit
import DevyatCore
import OSLog

// AppKit lifecycle: the app is a menu bar item plus an on-demand settings window.
MainActor.assumeIsolated {
    // Before anything reads its settings: what the app left when it was called Stalker.
    let isQA = DevyatPaths.current.isQA
    for problem in FormerData.adopt(defaults: isQA ? nil : .standard,
                                    formerDefaults: UserDefaults.standard.persistentDomain(forName: FormerData.bundleID)) {
        Logger(subsystem: "app.nu9ve.devyat", category: "launch").error("datos anteriores: \(problem, privacy: .public)")
    }
    let application = NSApplication.shared
    let delegate = AppDelegate()
    application.delegate = delegate
    withExtendedLifetime(delegate) { application.run() }
}
