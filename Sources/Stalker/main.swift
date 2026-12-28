import AppKit

// AppKit lifecycle: the app is a menu bar item plus an on-demand settings window.
MainActor.assumeIsolated {
    let application = NSApplication.shared
    let delegate = AppDelegate()
    application.delegate = delegate
    withExtendedLifetime(delegate) { application.run() }
}
