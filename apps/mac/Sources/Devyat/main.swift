import AppKit
import DevyatCore
import OSLog

// AppKit lifecycle: the app is a menu bar item plus an on-demand settings window.
MainActor.assumeIsolated {
    // A capture of the screens catalog (Screens.swift): before anything else, so nothing of it reaches the person.
    DevyatScreens.prepare()
    // From its disk image, the app only installs itself (Installer/DevyatInstaller.swift): nothing below runs.
    if let install = DevyatInstaller.offered(), let assets = DevyatInstaller.assets {
        DevyatInstaller.run(install, assets: assets)
        return
    }
    for problem in FormerData.adoptAtLaunch() {
        Logger(subsystem: "app.nu9ve.devyat", category: "launch").error("datos anteriores: \(problem, privacy: .public)")
    }
    let application = NSApplication.shared
    let delegate = AppDelegate()
    application.delegate = delegate
    withExtendedLifetime(delegate) { application.run() }
}
