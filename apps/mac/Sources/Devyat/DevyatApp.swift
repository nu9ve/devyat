import AppKit
import Combine
import NuMacShell
import DevyatCore
import SwiftUI
import Carbon.HIToolbox
import Nu9veNotify
import Nu9veRegistry
import OSLog

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let model = AppModel()
    private var hotKey: GlobalHotKey?
    private var noteKey: GlobalHotKey?
    private var statusItem: StatusItemController?
    /// The camera guide (or the clock) on the recorded screen and the voice note's bubble (Overlays.swift).
    private var recordingOverlay: RecordingOverlay?
    private var noteBubble: NoteBubble?
    private lazy var settings = SettingsWindowController(model: model)
    /// devyat's engine on its socket, registered for `nu9ve mcp` while the app runs (notes for assistants).
    private var engine: EngineHost?
    private let about = AboutWindowController()

    /// nu9ve-icon-v1 §6: the chosen icon before the first window, so the change is never seen.
    func applicationWillFinishLaunching(_ notification: Notification) {
        DevyatIcon.apply(ThemeStore.icon)
        // The open event says whether the system opened devyat at login (Inicio → «Abrir al iniciar sesión").
        let event = NSAppleEventManager.shared().currentAppleEvent
        launchedAtLogin = event?.eventID == kAEOpenApplication
            && event?.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem
    }

    private var launchedAtLogin = false
    private let launchLog = Logger(subsystem: "app.nu9ve.devyat", category: "launch")

    /// devyat lives in the menu bar and has no window of its own to come back to. Opened in front, as from Finder,
    /// Spotlight or the suite page's `suite.app.open` (surface §12.2: «as when opened from the Dock»), it shows
    /// Settings; before anything was recorded, its panel. Opened hidden (`open -g -j`, to receive an action, §12.3) or at login, nothing.
    /// - Launching, macOS does not activate a menu bar app even in front: what tells them apart is that `-j` launches
    ///   it hidden (`isHidden`, measured on macOS 26.5).
    /// - Opened again while it runs, LaunchServices activates it in front and not with `-g`.
    /// The check waits a moment: both settle after the launch or reopen event.
    private func showIfOpenedInFront(_ reason: String, needsActive: Bool) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in
            guard let self else { return }
            let front = !NSApp.isHidden && (!needsActive || NSApp.isActive)
            self.launchLog.info("\(reason, privacy: .public): \(front ? "al frente" : "oculta, nada", privacy: .public) (activa \(NSApp.isActive), escondida \(NSApp.isHidden))")
            if front, !NSApp.windows.contains(where: { $0.isVisible && $0.styleMask.contains(.titled) }) {
                // The first time, the panel with the first steps; Settings would be a wall of options.
                if self.model.isNew { self.statusItem?.present() } else { self.settings.show() }
            }
            // Opened hidden (by the suite page, for an action): it tells the agent and leaves the page (surface §12.3).
            if !front, !needsActive, NSApp.isHidden { self.model.controller.startedHidden() }
        }
    }

    /// Opened again while it runs (Finder, Spotlight, `open -a`, the suite page).
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        showIfOpenedInFront("reabierta", needsActive: true)
        return false
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)
        if DevyatScreens.start(model: model) { return }
        // Registry §10: where devyat is installed, so the agent can open it from the suite page. Off the main
        // thread: it reads the app's own signature.
        Task.detached(priority: .utility) {
            do { try DevyatInstalled.publish() } catch {
                Logger(subsystem: "app.nu9ve.devyat", category: "registry").error("installed/devyat.json: \(error.localizedDescription, privacy: .public)")
            }
        }
        startEngine()
        // nu9ve-sound-v1: the interface sounds, never in QA.
        DevyatSounds.attach()
        AppMenu.install(about: #selector(showAbout), updates: #selector(checkUpdates), settings: #selector(showSettings), scene: #selector(toggleScene), target: self)
        statusItem = StatusItemController(model: model,
                                          openSettings: { [weak self] page in
                                              if let page { ThemeStore.defaults.set(page, forKey: "settingsSection") }
                                              self?.settings.show()
                                          },
                                          openAbout: { [weak self] in self?.showAbout() },
                                          checkUpdates: { [weak self] in self?.checkUpdates() })
        recordingOverlay = RecordingOverlay(model: model)
        noteBubble = NoteBubble(notes: model.notes) { [weak self] in self?.model.state == .recording }
        noteBubble?.coversScreen = { [weak self] covered in self?.recordingOverlay?.stayAbove(covered) }
        noteBubble?.showInVideo = { [weak self] windows in await self?.model.showInVideo(windows: windows) }
        hotKey = GlobalHotKey(id: 1, key: kVK_ANSI_9) { [weak self] _ in self?.model.toggleRecording() }
        if hotKey?.registered == false { model.notice = "No se pudo registrar ⌘⇧9; puedes grabar desde la barra de menú." }
        // Voice notes: a tap toggles, holding records until the key goes up.
        noteKey = GlobalHotKey(id: 2, key: kVK_ANSI_8, onPress: { [weak self] in self?.model.notes.hotKeyDown(at: $0) },
                               onRelease: { [weak self] in self?.model.notes.hotKeyUp(at: $0) })
        if noteKey?.registered == false { model.notes.keyProblem = "No se pudo registrar ⌘⇧8; toma notas desde la barra de menú." }
        model.lookForUpdates()
        // A plain launch (not to open a URL, which shows its own page) in front, not at login.
        if notification.userInfo?[NSApplication.launchIsDefaultUserInfoKey] as? Bool ?? true, !launchedAtLogin,
           ProcessInfo.processInfo.environment["DEVYAT_QA_OPEN"] == nil {
            showIfOpenedInFront("abierta", needsActive: false)
        }
        // QA only (macos-app-v1 §10): `DEVYAT_QA_OPEN=settings|panel|about|scene` opens that window at launch, `note|record` starts one,
        // so a QA run can be inspected without clicking the menu bar item.
        if DevyatPaths.current.qaRoot != nil {
            switch ProcessInfo.processInfo.environment["DEVYAT_QA_OPEN"] {
            case "settings": settings.show()
            case "about": showAbout()
            case "panel": statusItem?.present()
            case "scene": model.scene.openWindow()
            // To see the overlays without pressing a key: a note (its bubble) or a recording (its clock).
            case "note": model.notes.perform(argument: NoteMode.toggle.rawValue, value: nil, trigger: "hotkey")
            case "record": model.toggleRecording()
            // Five seconds and the session saved, to see the panel tell it.
            case "record-short":
                model.toggleRecording()
                Task { @MainActor [weak self] in
                    for _ in 0..<60 where self?.model.state != .recording { try? await Task.sleep(for: .milliseconds(250)) }
                    try? await Task.sleep(for: .seconds(5))
                    if self?.model.state == .recording { self?.model.toggleRecording() }
                }
            // A note in the middle of a recording, and the recording stopped after it (to see a note in the video).
            // `record-note-after`: the recording stops first, and the note goes on alone.
            case let option? where option.hasPrefix("record-note"):
                let after = option == "record-note-after"
                model.toggleRecording()
                Task { @MainActor [weak self] in
                    while let model = self?.model, model.state != .recording { try? await Task.sleep(for: .milliseconds(200)) }
                    try? await Task.sleep(for: .seconds(1))
                    self?.model.notes.perform(argument: NoteMode.toggle.rawValue, value: nil, trigger: "hotkey")
                    try? await Task.sleep(for: .seconds(4))
                    if after { self?.model.toggleRecording() } else { self?.model.notes.stop() }
                    try? await Task.sleep(for: .seconds(3))
                    if after { self?.model.notes.stop() } else { self?.model.toggleRecording() }
                }
            default: break
            }
        }
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        model.flushPreferences()
        if model.state == .countdown { model.cancelCountdown() }
        if model.state == .preparing {
            model.errorMessage = "Espera a que termine la preparación antes de salir."
            return .terminateCancel
        }
        // Practices §7: the recording saved first, then the controller left switched off (actions `off`,
        // effects out, a moment, `bye`), and only then quit. No app inherits devyat's lights.
        let controller = model.controller
        let leave: @MainActor () -> Void = { controller.leave { sender.reply(toApplicationShouldTerminate: true) } }
        // A note being taken is saved before anything else: nothing of it is lost.
        let notes = model.notes
        if model.isBusy {
            Task {
                await notes.finishBeforeQuit()
                await model.stop()
                leave()
            }
            return .terminateLater
        }
        Task {
            await notes.finishBeforeQuit()
            leave()
        }
        return .terminateLater
    }

    /// The engine of `devyat-session serve`, here on a Unix socket, with its record in `engines/devyat.json` so
    /// `nu9ve mcp` shows the notes' tools (nu9ve-registry-v1 §5). A QA run registers only with `NU9VE_ENGINES_DIR`.
    private func startEngine() {
        let log = Logger(subsystem: "app.nu9ve.devyat", category: "engine")
        guard let socket = DevyatEngineHost.socketPath() else { log.error("engine: socket path too long"); return }
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
        let notes = model.notes
        let context = DevyatEngineContext.standard(onChange: { Task { @MainActor in notes.reload(); notes.reloadChanges() } })
        do {
            engine = try DevyatEngineHost.start(server: DevyatEngine.server(version: version, context: context), socket: socket,
                                                enginesDirectory: DevyatEngineHost.enginesDirectory(), appVersion: version)
            log.info("engine: live on its socket\(self.engine?.registration == nil ? " (sin registrar)" : "", privacy: .public)")
        } catch {
            log.error("engine: \(String(describing: error), privacy: .public)")
        }
    }

    /// Surface §5: the controller's page follows the app in front, told by the app itself.
    func applicationDidBecomeActive(_ notification: Notification) {
        model.controller.focus()
        model.lookForUpdates()
    }

    func applicationWillTerminate(_ notification: Notification) {
        engine?.stop()
        model.scene.closeWindow()
        model.controller.shutdown()
        hotKey?.unregister()
        noteKey?.unregister()
        model.signal.withdraw()
    }

    /// `devyat://controls` (surface §12.2): Settings on that page, in front. Any other URL does nothing.
    func application(_ application: NSApplication, open urls: [URL]) {
        guard let page = urls.lazy.compactMap(SettingsPage.page(for:)).first else { return }
        ThemeStore.defaults.set(page, forKey: "settingsSection")
        settings.show()
    }

    @objc func showAbout() { about.show(updates: model.updates) }
    /// The answer shows in Acerca de, whatever it is. Not during a recording, where the window would appear.
    @objc func checkUpdates() {
        guard !model.isBusy else { return }
        showAbout()
        Task { await model.updates.check() }
    }
    @objc func showSettings() { settings.show() }
    @objc func toggleScene() { model.perform(DevyatAction.sceneWindow.id, source: .menu) }
}

/// Menu bar item. Idle: a click opens the panel. Recording: a click stops and saves,
/// like QuickTime. Right click (or ⌃-click) always shows a small menu.
@MainActor
final class StatusItemController: NSObject {
    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private lazy var panel: MenuPanel = {
        let panel = MenuPanel(content: RecorderMenu(model: model, openSettings: { [weak self] page in
            self?.panel.dismiss()
            self?.openSettings(page)
        }, close: { [weak self] in self?.panel.dismiss() }, pickRegion: { [weak self] in
            self?.panel.dismiss()
            self?.model.pickRegion { self?.present() }
        }))
        // The permissions send the person to System Settings and back: the panel waits there.
        panel.staysOpen = { [weak self] in self?.model.panelFace == .setup }
        panel.onDismiss = { [weak self] in self?.model.panelClosed() }
        return panel
    }()
    private let model: AppModel
    private let openSettings: (String?) -> Void
    private let openAbout: () -> Void
    private let checkUpdates: () -> Void
    private var observation: AnyCancellable?
    private var wasBusy = false

    init(model: AppModel, openSettings: @escaping (String?) -> Void, openAbout: @escaping () -> Void,
         checkUpdates: @escaping () -> Void) {
        self.model = model; self.openSettings = openSettings; self.openAbout = openAbout; self.checkUpdates = checkUpdates
        super.init()
        if let button = item.button {
            button.target = self
            button.action = #selector(clicked(_:))
            button.sendAction(on: [.leftMouseUp, .rightMouseUp])
            button.imagePosition = .imageLeading
        }
        model.statusItemFrame = { [weak self] in self?.globalFrame() }
        model.presentPanel = { [weak self] in self?.present(takingKeyboard: false) }
        // objectWillChange fires before the value changes; refresh on the next turn.
        observation = model.objectWillChange.sink { [weak self] _ in
            DispatchQueue.main.async { self?.refresh() }
        }
        refresh()
    }

    @objc private func clicked(_ sender: NSStatusBarButton) {
        let event = NSApp.currentEvent
        if event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true { showMenu(); return }
        switch model.state {
        case .recording: model.stopFromStatusItem()
        case .countdown: model.cancelCountdown()
        case .idle: togglePopover()
        case .preparing, .stopping: togglePopover()
        }
    }

    private func togglePopover() {
        if panel.isVisible { panel.dismiss() } else { present() }
    }

    /// The panel under the icon; without the keyboard when devyat shows it by itself, so nobody's typing is cut.
    func present(takingKeyboard: Bool = true) {
        guard let button = item.button, let window = button.window, !panel.isVisible else { return }
        model.refreshPermissions()
        model.refreshMicrophones()
        model.lookForUpdates()
        if takingKeyboard { NSApp.activate() }
        panel.present(below: window.convertToScreen(button.convert(button.bounds, to: nil)), takingKeyboard: takingKeyboard)
    }

    private func showMenu() {
        let menu = NSMenu()
        let title: String
        switch model.state {
        case .recording: title = "Detener y guardar"
        case .countdown: title = "Cancelar cuenta regresiva"
        default: title = "Grabar"
        }
        let toggle = NSMenuItem(title: title, action: #selector(toggleRecording), keyEquivalent: "9")
        toggle.keyEquivalentModifierMask = [.command, .shift]
        toggle.isEnabled = model.state == .idle || model.state == .recording || model.state == .countdown
        menu.addItem(toggle)
        if model.state == .recording {
            let count = model.markerCount
            menu.addItem(NSMenuItem(title: "Ver la grabación", action: #selector(showRecording), keyEquivalent: ""))
            menu.addItem(NSMenuItem(title: count > 0 ? "Poner marcador (\(count))" : "Poner marcador", action: #selector(addMarker), keyEquivalent: ""))
        }
        menu.addItem(.separator())
        let notes = model.notes
        let note = NSMenuItem(title: notes.isCapturing ? "Terminar nota de voz" : "Nota de voz", action: #selector(toggleNote),
                              keyEquivalent: "8")
        note.keyEquivalentModifierMask = [.command, .shift]
        note.isEnabled = notes.phase != .saving && notes.store != nil
        menu.addItem(note)
        if !notes.recent.isEmpty {
            let list = NSMenuItem(title: "Notas", action: nil, keyEquivalent: "")
            let submenu = NSMenu()
            for entry in notes.recent.prefix(8) {
                let row = NSMenuItem(title: NoteRow.title(entry), action: nil, keyEquivalent: "")
                row.toolTip = entry.text
                let actions = NSMenu()
                let reveal = NSMenuItem(title: "Mostrar en Finder", action: #selector(revealNote(_:)), keyEquivalent: "")
                reveal.representedObject = entry.id
                let delete = NSMenuItem(title: "Borrar…", action: #selector(deleteNote(_:)), keyEquivalent: "")
                delete.representedObject = entry.id
                for item in [reveal, delete] { item.target = self; actions.addItem(item) }
                row.submenu = actions
                submenu.addItem(row)
            }
            submenu.addItem(.separator())
            let folder = NSMenuItem(title: "Abrir carpeta de notas", action: #selector(revealNotes), keyEquivalent: "")
            folder.target = self
            submenu.addItem(folder)
            list.submenu = submenu
            menu.addItem(list)
        }
        menu.addItem(.separator())
        let scene = model.scene
        let window = NSMenuItem(title: scene.windowOpen ? "Cerrar ventana de escena" : "Ventana de escena",
                                action: #selector(toggleScene), keyEquivalent: "0")
        window.keyEquivalentModifierMask = [.command, .shift]
        menu.addItem(window)
        for preset in scene.document.scenes {
            let entry = NSMenuItem(title: preset.name, action: #selector(selectScene(_:)), keyEquivalent: "")
            entry.representedObject = preset.id
            entry.state = preset.id == scene.state.scene ? .on : .off
            entry.indentationLevel = 1
            menu.addItem(entry)
        }
        if scene.scene.hasPiP {
            let pip = NSMenuItem(title: "Mostrar PiP", action: #selector(togglePiP), keyEquivalent: "")
            pip.state = scene.state.pipVisible ? .on : .off
            pip.indentationLevel = 1
            menu.addItem(pip)
        }
        menu.addItem(.separator())
        menu.addItem(NSMenuItem(title: "Configuración…", action: #selector(settings), keyEquivalent: ","))
        let reveal = NSMenuItem(title: "Mostrar última sesión", action: #selector(revealSession), keyEquivalent: "")
        reveal.isEnabled = model.lastSession != nil
        menu.addItem(reveal)
        menu.addItem(.separator())
        menu.addItem(NSMenuItem(title: "Acerca de devyat", action: #selector(about), keyEquivalent: ""))
        let updates = NSMenuItem(title: "Buscar actualizaciones…", action: #selector(lookForUpdates), keyEquivalent: "")
        updates.isEnabled = !model.isBusy
        menu.addItem(updates)
        menu.addItem(NSMenuItem(title: "Salir de devyat", action: #selector(quit), keyEquivalent: "q"))
        for entry in menu.items { entry.target = self }
        item.menu = menu
        item.button?.performClick(nil)
        item.menu = nil
    }

    @objc private func toggleRecording() { model.toggleRecording() }
    @objc private func toggleNote() { model.perform(DevyatAction.captureNote.id, argument: NoteMode.toggle.rawValue, source: .menu) }
    @objc private func revealNotes() { model.notes.revealFolder() }
    @objc private func revealNote(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String, let note = model.notes.recent.first(where: { $0.id == id }) else { return }
        model.notes.reveal(note)
    }
    @objc private func deleteNote(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String, let note = model.notes.recent.first(where: { $0.id == id }) else { return }
        NoteRow.confirmDelete(note) { self.model.notes.delete(note) }
    }
    @objc private func addMarker() { model.addMarker(source: .menu) }
    @objc private func toggleScene() { model.perform(DevyatAction.sceneWindow.id, source: .menu) }
    @objc private func selectScene(_ sender: NSMenuItem) {
        model.perform(DevyatAction.selectScene.id, argument: sender.representedObject as? String, source: .menu)
    }
    @objc private func togglePiP() { model.perform(DevyatAction.togglePiP.id, source: .menu) }
    @objc private func settings() { openSettings(nil) }
    @objc private func showRecording() { present() }
    @objc private func about() { openAbout() }
    @objc private func lookForUpdates() { checkUpdates() }
    @objc private func revealSession() { model.revealSession() }
    @objc private func quit() { NSApp.terminate(nil) }

    private func refresh() {
        guard let button = item.button else { return }
        // It steps aside when a recording begins; opened during one, it stays.
        if model.isBusy, !wasBusy, panel.isVisible { panel.dismiss() }
        wasBusy = model.isBusy
        let symbol: String
        var tint: NSColor?
        var title = ""
        switch model.state {
        case .idle where model.notes.isCapturing:
            // A note alone: the microphone, red, and how long it has been going.
            symbol = "mic.circle.fill"; tint = .systemRed; title = " " + (model.notes.flash ?? "Nota")
        case .idle: symbol = "record.circle"
        case .countdown: symbol = "timer"; title = " \(model.countdownRemaining)"
        case .preparing: symbol = "record.circle"; tint = .secondaryLabelColor
        case .recording:
            symbol = model.liveIssues.isEmpty ? "stop.circle.fill" : "exclamationmark.triangle.fill"
            tint = model.liveIssues.isEmpty ? .systemRed : .systemOrange
            title = " " + model.clockText
        case .stopping: symbol = "hourglass"; title = " Guardando"
        }
        // contentTintColor only tints template images, and an attributed title without a
        // color is drawn black: both vanish on a dark menu bar. Color the symbol itself
        // and let the status bar draw the plain title with its own vibrant color.
        var image = NSImage(systemSymbolName: symbol, accessibilityDescription: model.state.rawValue)
        // nu9ve-icon-v1 §6: at rest the Bender's template, in monochrome; the states keep their symbols
        // (red while recording, orange with problems).
        var templateTint: NSColor?
        if symbol == "record.circle", let template = DevyatIcon.menuBar {
            image = template
            templateTint = tint // preparing: the template, dimmed
        } else if let tint {
            image = image?.withSymbolConfiguration(NSImage.SymbolConfiguration(paletteColors: [tint]))
            image?.isTemplate = false
        } else {
            image?.isTemplate = true
        }
        button.image = image
        button.contentTintColor = templateTint
        button.font = NSFont.monospacedDigitSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        // A note during a recording, or the notice of one just saved: a short word after the clock, nothing more.
        if model.state != .idle || !model.notes.isCapturing {
            if model.notes.isCapturing { title += " · nota" } else if let flash = model.notes.flash { title += (title.isEmpty ? " " : " · ") + flash }
        }
        // Controls §8: while the scene has a camera on, the menu bar says so with a dot.
        button.title = title + (model.scene.anyCameraOn ? " ●" : "")
        button.toolTip = model.state == .recording
            ? "Clic para detener y guardar (⌘⇧9)" + (model.liveIssues.last.map { "\n⚠︎ \($0)" } ?? "")
            : "devyat · ⌘⇧9 para grabar" + (model.scene.anyCameraOn ? "\nCámara encendida" : "")
    }

    /// The button's frame in global CoreGraphics points (top-left origin of the main display).
    private func globalFrame() -> CGRect? {
        guard let window = item.button?.window, let primary = NSScreen.screens.first else { return nil }
        let frame = window.frame
        return CGRect(x: frame.minX, y: primary.frame.height - frame.maxY, width: frame.width, height: frame.height)
    }
}

/// The menu bar panel. Unlike NSPopover it is not attached to the status button:
/// it is placed once under the icon and stays put when an auto-hiding menu bar
/// slides away or comes back. Esc, a click elsewhere or switching apps closes it.
@MainActor
final class MenuPanel: NSPanel {
    private var anchorTop: CGFloat = 0
    private var outsideClicks: Any?
    /// While it says so, only Esc, its own button or the icon close it.
    var staysOpen: () -> Bool = { false }
    var onDismiss: () -> Void = {}

    init<Content: View>(content: Content) {
        super.init(contentRect: NSRect(x: 0, y: 0, width: 360, height: 400), styleMask: [.borderless, .nonactivatingPanel],
                   backing: .buffered, defer: true)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        level = .statusBar
        isReleasedWhenClosed = false
        hidesOnDeactivate = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        // nu9ve-theme-v1 §8: devyat's own panel follows the skin; Cristal keeps the material.
        let hosting = NSHostingController(rootView: content
            .modifier(PanelSurface())
            .modifier(DevyatAppearance(themesWindow: false)))
        hosting.sizingOptions = [.preferredContentSize]
        contentViewController = hosting
        // The content grows and shrinks (notices, meters); keep the top edge fixed under the icon.
        NotificationCenter.default.addObserver(forName: NSWindow.didResizeNotification, object: self, queue: .main) { @Sendable [weak self] _ in
            MainActor.assumeIsolated { self?.pinTop() }
        }
        NotificationCenter.default.addObserver(forName: NSWindow.didResignKeyNotification, object: self, queue: .main) { @Sendable [weak self] _ in
            MainActor.assumeIsolated { if let self, !self.staysOpen() { self.dismiss() } }
        }
    }

    override var canBecomeKey: Bool { true }

    override func cancelOperation(_ sender: Any?) { dismiss() }

    func present(below buttonFrame: NSRect, takingKeyboard: Bool = true) {
        let screen = NSScreen.screens.first { $0.frame.intersects(buttonFrame) } ?? NSScreen.main
        let size = contentViewController?.preferredContentSize ?? frame.size
        var origin = NSPoint(x: buttonFrame.midX - size.width / 2, y: buttonFrame.minY - 6 - size.height)
        if let visible = screen?.visibleFrame ?? screen?.frame {
            origin.x = min(max(origin.x, visible.minX + 8), visible.maxX - size.width - 8)
        }
        anchorTop = buttonFrame.minY - 6
        setFrame(NSRect(origin: origin, size: size), display: false)
        if takingKeyboard { makeKeyAndOrderFront(nil) } else { orderFrontRegardless() }
        // No control starts with the focus ring; Tab still enters.
        DispatchQueue.main.async { [weak self] in self?.makeFirstResponder(nil) }
        outsideClicks = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            MainActor.assumeIsolated { if let self, !self.staysOpen() { self.dismiss() } }
        }
    }

    func dismiss() {
        guard isVisible else { return }
        if let outsideClicks { NSEvent.removeMonitor(outsideClicks) }
        outsideClicks = nil
        orderOut(nil)
        onDismiss()
    }

    private func pinTop() {
        guard isVisible, abs(frame.maxY - anchorTop) > 0.5 else { return }
        setFrameTopLeftPoint(NSPoint(x: frame.minX, y: anchorTop))
    }
}

/// Settings live in a window shown on demand; closing it stops monitors and previews. A
/// `ShellWindow`, so skins that draw their own window get square corners and their period bar,
/// and the title bar always wears the theme (macos-app-v1 §1–§3, nu9ve-theme-v1 §8).
@MainActor
final class SettingsWindowController: NSObject, NSWindowDelegate {
    static let title = "Configuración de devyat"
    private let model: AppModel
    private var window: ShellWindow?

    init(model: AppModel) { self.model = model }

    private func makeWindow() -> ShellWindow {
        let window = ShellWindow(contentRect: NSRect(x: 0, y: 0, width: 920, height: 620),
                                 styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                                 backing: .buffered, defer: false)
        // The title stays for Mission Control and the Window menu; the bar shows who it is (§1).
        window.title = Self.title
        window.contentViewController = NSHostingController(rootView: SkinnedWindow(title: Self.title) {
            SettingsView(model: model)
        }.modifier(DevyatAppearance()))
        window.setContentSize(NSSize(width: 920, height: 620))
        window.contentMinSize = NSSize(width: 760, height: 520)
        window.isReleasedWhenClosed = false
        window.isRestorable = false
        window.tabbingMode = .disallowed
        window.delegate = self
        window.center()
        // Restores the frame the user left (macos-app-v1 §2); the centered default stays otherwise.
        // QA keeps its own frame: it never writes production preferences (macos-app-v1 §10).
        window.setFrameAutosaveName(DevyatPaths.current.qaRoot == nil ? "DevyatSettings.v2" : "DevyatSettings.v2.qa")
        return window
    }

    func show() {
        if window == nil { window = makeWindow() }
        let wasOnScreen = window?.isVisible == true
        NSApp.activate()
        window?.makeKeyAndOrderFront(nil)
        if !wasOnScreen { DevyatSounds.shared.play(.windowOpened) }
        model.settingsBecameVisible()
    }

    func windowWillClose(_ notification: Notification) {
        model.settingsBecameHidden()
        // A closed window still draws its page again with every change of the model, once a second while recording:
        // it goes, and `show` makes another where this one was. After the close, which still uses it.
        let closed = window
        closed?.setFrameAutosaveName("")
        window = nil
        DispatchQueue.main.async { closed?.contentViewController = nil }
    }
}

/// A saved session as a system notification (nu9ve-notifications-v1, `Nu9veNotify`): the queue keeps the limits,
/// retries and expiry; clicking it reveals the folder. Nothing is sent while a devyat window is in front (§2).
@MainActor
final class SessionNotifier {
    /// Outside an app bundle (`swift run`) the adapter is the unavailable one and every copy is withheld.
    private let notifier = Notifier(adapter: UserNotificationAdapter.install(presenting: [.banner, .list], authorizing: [.alert]) { id in
        guard let folder = SessionNotice.folder(clicked: id) else { return }
        Task { @MainActor in NSWorkspace.shared.activateFileViewerSelecting([folder]) }
    })

    func sessionSaved(at url: URL, failed: Bool, detail: String) {
        let plan = SessionNotice.plan(for: url, failed: failed, detail: detail)
        let frontmost = NSApp.isActive && NSApp.windows.contains { $0.isVisible && $0.isKeyWindow }
        let gate = NotificationGate(enabled: true, wanted: true, frontmost: frontmost)
        Task { await notifier.offer(plan, kind: SessionNotice.kind, gate: gate) }
    }
}

/// Carbon's registered hot key does not require Accessibility or event monitoring permissions. Each instance
/// answers only its own id, so several keys share the application's handler chain; `onRelease`, when given, hears
/// the key going up (hold to talk).
@MainActor
private final class GlobalHotKey {
    private var reference: EventHotKeyRef?
    private var handler: EventHandlerRef?
    private let id: UInt32
    /// With when the key moved, in `systemUptime` seconds.
    private let onPress: @MainActor (TimeInterval) -> Void
    private let onRelease: (@MainActor (TimeInterval) -> Void)?
    private(set) var registered = false

    init(id: UInt32, key: Int, onPress: @escaping @MainActor (TimeInterval) -> Void, onRelease: (@MainActor (TimeInterval) -> Void)? = nil) {
        self.id = id
        self.onPress = onPress
        self.onRelease = onRelease
        var types = [EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed)),
                     EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyReleased))]
        let context = Unmanaged.passUnretained(self).toOpaque()
        let result = InstallEventHandler(GetApplicationEventTarget(), { _, event, context in
            guard let context, let event else { return OSStatus(eventNotHandledErr) }
            var hotKeyID = EventHotKeyID()
            let status = GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil,
                                           MemoryLayout<EventHotKeyID>.size, nil, &hotKeyID)
            let key = Unmanaged<GlobalHotKey>.fromOpaque(context).takeUnretainedValue()
            // Another key of devyat's: let the next handler take it.
            guard status == noErr, hotKeyID.signature == GlobalHotKey.signature, hotKeyID.id == key.id else {
                return OSStatus(eventNotHandledErr)
            }
            let released = GetEventKind(event) == UInt32(kEventHotKeyReleased)
            // The time of the key itself: `GetEventTime` says when the app got to the event, and with a busy main
            // thread a tap would count as a hold.
            let moved = CopyEventCGEvent(event).map { TimeInterval($0.takeRetainedValue().timestamp) / 1e9 }
            let time = HotKeyNoteGesture.time(of: moved, now: ProcessInfo.processInfo.systemUptime)
            Task { @MainActor in if released { key.onRelease?(time) } else { key.onPress(time) } }
            return noErr
        }, types.count, &types, context, &handler)
        guard result == noErr else { return }
        let identifier = EventHotKeyID(signature: Self.signature, id: id)
        registered = RegisterEventHotKey(UInt32(key), UInt32(cmdKey | shiftKey), identifier,
            GetApplicationEventTarget(), 0, &reference) == noErr
    }

    nonisolated static let signature: OSType = 0x53544C4B

    convenience init(id: UInt32, key: Int, action: @escaping @MainActor (TimeInterval) -> Void) {
        self.init(id: id, key: key, onPress: action)
    }

    func unregister() {
        if let reference { UnregisterEventHotKey(reference) }
        if let handler { RemoveEventHandler(handler) }
        reference = nil; handler = nil; registered = false
    }
}
