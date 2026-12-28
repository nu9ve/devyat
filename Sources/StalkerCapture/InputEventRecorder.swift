import AppKit
import Carbon.HIToolbox
import CoreMedia
import os
import StalkerCore

/// Listen-only keyboard/mouse/clipboard log for one session (events.ndjson).
///
/// Cost model: the tap callback runs on a dedicated thread, builds one small struct,
/// appends it under an unfair lock and returns. Once per second a utility queue
/// encodes and appends lines in time order. Moves are capped at 60 Hz, scroll is
/// coalesced in 50 ms windows. The clipboard is read only right after ⌘C/⌘X/⌘V and
/// by one changeCount comparison per second (no extra timer, no content polling).
///
/// Privacy: opt-in per preset and per signal; nothing while Secure Input is active
/// (password fields) or while an excluded app is frontmost; Stalker's own shortcut and
/// stop click are removed. In `shortcuts` mode plain text keys become content-free
/// `typing` beats. Clipboard text is never stored beyond an optional short preview,
/// and concealed or secret-looking content is withheld.
public final class InputEventRecorder: @unchecked Sendable {
    public struct Start: Sendable {
        public var keyboard: Bool
        public var mouse: Bool
        public var clipboard: Bool
        public var warning: String?
        public var anything: Bool { keyboard || mouse || clipboard }
    }

    public static var hasKeyboardPermission: Bool { CGPreflightListenEventAccess() }
    @discardableResult public static func requestKeyboardPermission() -> Bool { CGRequestListenEventAccess() }

    private let fileURL: URL
    private let settings: InputCaptureSettings
    private let epoch: CMTime
    private let ownHotKey: (code: Int, mods: Set<String>)
    private let ownPID = ProcessInfo.processInfo.processIdentifier
    private static let pointerKinds: Set<CGEventType> = [.leftMouseDown, .leftMouseUp, .rightMouseDown, .rightMouseUp,
        .otherMouseDown, .otherMouseUp, .leftMouseDragged, .rightMouseDragged, .otherMouseDragged, .scrollWheel]
    private let lock = OSAllocatedUnfairLock()
    private let flushQueue = DispatchQueue(label: "app.stalker.events", qos: .utility)
    private let encoder = InputEventLog.encoder()
    private let layout: KeyboardLayout?
    private var header: InputEventsHeader

    // Guarded by `lock` (written from the tap thread, main thread and flush queue).
    private var pending: [InputEvent] = []
    private var screens: [InputScreen]
    private var frontmost: (bundle: String, name: String?, pid: Int32?)?
    private var secureGapStart: Int64?
    private var excludedGapStart: Int64?
    private var modifierState = ModifierEventState()
    private var lastMove: (t: Int64, x: Double, y: Double)?
    private var scroll: (t: Int64, dx: Double, dy: Double, pt: CGPoint)?
    private var count = 0
    private var lastWritten: Int64 = 0
    /// Whether key events are logged, or the key tap only watches ⌘C/⌘X/⌘V for the clipboard.
    private var logKeys = false
    // Main-thread only: NSPasteboard is read on the main queue.
    private var pasteboardChangeCount = 0
    private var currentClip: (id: Int, fingerprint: UInt64)?
    private var nextClip = 1
    private var pendingCopyChecks = 0

    // Owned by the tap thread / start-stop on main.
    private var tap: CFMachPort?
    private var runLoop: CFRunLoop?
    private var thread: Thread?
    private var file: FileHandle?
    private var timer: DispatchSourceTimer?
    private var observer: NSObjectProtocol?
    private var stopped = false

    /// Events younger than this stay in memory so a stop click on the menu bar item can be removed.
    private static let holdBack: Int64 = 1_500_000
    private static let moveInterval: Int64 = 16_666
    private static let scrollInterval: Int64 = 50_000

    @MainActor
    public init(fileURL: URL, sessionID: UUID, settings: InputCaptureSettings, epoch: CMTime, screens: [InputScreen],
                ownHotKey: (code: Int, mods: Set<String>)) {
        self.fileURL = fileURL; self.settings = settings; self.epoch = epoch; self.screens = screens
        self.ownHotKey = ownHotKey
        // Text Input Sources must be read on the main thread; translation later is pure.
        layout = settings.keyboard == .off && settings.clipboard == .off ? nil : KeyboardLayout.current()
        header = InputEventsHeader(sessionID: sessionID, settings: settings, keyboard: settings.keyboard,
            keyboardLayout: layout?.identifier, screens: screens)
        if let app = NSWorkspace.shared.frontmostApplication, let bundle = app.bundleIdentifier {
            frontmost = (bundle, app.localizedName, app.processIdentifier)
        }
        pending.reserveCapacity(1024)
    }

    @MainActor
    public func start() throws -> Start {
        let clipboard = settings.clipboard != .off
        // The key tap also serves the clipboard: ⌘C/⌘X/⌘V give the gesture's exact time.
        var keyTap = settings.keyboard != .off || clipboard
        var warning: String?
        if keyTap && !Self.hasKeyboardPermission {
            Self.requestKeyboardPermission()
            if !Self.hasKeyboardPermission {
                keyTap = false
                warning = clipboard
                    ? "Falta el permiso de Monitoreo de entrada: no se registra el teclado y del portapapeles sólo se ven copias (sin ⌘V ni hora exacta). Actívalo en Privacidad y vuelve a grabar."
                    : "Falta el permiso de Monitoreo de entrada: no se registra el teclado. Actívalo en Privacidad y vuelve a grabar."
            }
        }
        logKeys = keyTap && settings.keyboard != .off
        header.keyboard = logKeys ? settings.keyboard : .off
        header.modifierTracking = logKeys ? "physical-fn/1" : nil
        var types: [CGEventType] = []
        if keyTap { types += [.keyDown, .keyUp, .flagsChanged] }
        if settings.clicks { types += [.leftMouseDown, .leftMouseUp, .rightMouseDown, .rightMouseUp, .otherMouseDown, .otherMouseUp] }
        if settings.cursor { types += [.mouseMoved, .leftMouseDragged, .rightMouseDragged, .otherMouseDragged] }
        if settings.scroll { types.append(.scrollWheel) }
        let mask = types.reduce(CGEventMask(0)) { $0 | (CGEventMask(1) << $1.rawValue) }
        guard mask != 0 || clipboard else { return Start(keyboard: false, mouse: false, clipboard: false, warning: warning) }

        FileManager.default.createFile(atPath: fileURL.path, contents: nil)
        let handle = try FileHandle(forWritingTo: fileURL)
        try handle.write(contentsOf: encoder.encode(header) + Data([0x0A]))
        file = handle

        if clipboard { pasteboardChangeCount = NSPasteboard.general.changeCount }
        if mask != 0 { try startTap(mask: mask, handle: handle) }

        observer = NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification,
                                                                     object: nil, queue: .main) { @Sendable [weak self] note in
            let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
            self?.appActivated(bundle: app?.bundleIdentifier, name: app?.localizedName, pid: app?.processIdentifier)
        }
        if let current = frontmost { appActivated(bundle: current.bundle, name: current.name, pid: current.pid) }

        let timer = DispatchSource.makeTimerSource(queue: flushQueue)
        timer.schedule(deadline: .now() + 1, repeating: 1, leeway: .milliseconds(250))
        timer.setEventHandler { @Sendable [weak self] in
            guard let self else { return }
            if clipboard { DispatchQueue.main.async { self.noticeClipboardChange(at: nil) } }
            self.flush(final: false, trim: nil)
        }
        timer.resume()
        self.timer = timer
        return Start(keyboard: logKeys, mouse: settings.mouse, clipboard: clipboard, warning: warning)
    }

    @MainActor
    private func startTap(mask: CGEventMask, handle: FileHandle) throws {
        let refcon = Unmanaged.passUnretained(self).toOpaque()
        guard let port = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: .listenOnly,
                                           eventsOfInterest: mask, callback: inputTapCallback, userInfo: refcon) else {
            try? handle.close(); file = nil
            try? FileManager.default.removeItem(at: fileURL)
            throw RecorderError.capture("macOS no permitió registrar teclado/mouse. Revisa Privacidad → Monitoreo de entrada.")
        }
        tap = port
        let handles = TapHandles(port: port, source: CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port, 0))
        let ready = DispatchSemaphore(value: 0)
        // Closures created in this @MainActor method inherit main-actor isolation unless
        // marked @Sendable; Swift 6 traps if such a closure then runs on another thread.
        let thread = Thread { @Sendable [weak self] in
            guard let self else { ready.signal(); return }
            self.runLoop = CFRunLoopGetCurrent()
            CFRunLoopAddSource(CFRunLoopGetCurrent(), handles.source, .commonModes)
            CGEvent.tapEnable(tap: handles.port, enable: true)
            ready.signal()
            CFRunLoopRun()
        }
        thread.name = "app.stalker.input-tap"
        thread.qualityOfService = .userInteractive
        thread.start()
        ready.wait()
        self.thread = thread
    }

    /// Window captures move: re-anchor normalized coordinates and log the new rect.
    public func updateScreen(_ track: String, rect: CGRect) {
        let t = now()
        lock.withLockUnchecked {
            guard let index = screens.firstIndex(where: { $0.track == track }) else { return }
            screens[index].rect = [rect.origin.x, rect.origin.y, rect.width, rect.height]
            var event = InputEvent(t: t, type: .canvas)
            event.track = track; event.rect = screens[index].rect
            append(event)
        }
    }

    /// Stops the tap and writes everything. `trim` is the menu bar item's global rect:
    /// trailing clicks inside it (the stop click itself) are dropped.
    @MainActor
    public func stop(trim: CGRect?) -> EventsSummary? {
        guard !stopped else { return nil }
        // A copy made just before stopping is still worth keeping.
        if settings.clipboard != .off, file != nil { noticeClipboardChange(at: nil) }
        stopped = true
        if let observer { NSWorkspace.shared.notificationCenter.removeObserver(observer) }
        observer = nil
        if let tap { CGEvent.tapEnable(tap: tap, enable: false); CFMachPortInvalidate(tap) }
        if let runLoop { CFRunLoopStop(runLoop) }
        tap = nil; runLoop = nil; thread = nil
        timer?.cancel(); timer = nil
        guard file != nil else { return nil }
        let t = now()
        lock.withLockUnchecked {
            if let start = secureGapStart { appendGap(start: start, end: t, reason: "secureInput") }
            if let start = excludedGapStart { appendGap(start: start, end: t, reason: "excludedApp") }
            secureGapStart = nil; excludedGapStart = nil
            flushScrollLocked()
        }
        flushQueue.sync { flush(final: true, trim: trim) }
        try? file?.synchronize()
        try? file?.close()
        file = nil
        return EventsSummary(relativePath: SessionLayout.events, count: lock.withLockUnchecked { count })
    }

    // MARK: - Tap thread

    fileprivate func handle(type: CGEventType, event: CGEvent) {
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            if let tap { CGEvent.tapEnable(tap: tap, enable: true) }
            let t = now()
            lock.withLockUnchecked { appendGap(start: t, end: t, reason: "tapDisabled") }
            return
        }
        let t = hostMicroseconds(event.timestamp)
        guard t >= 0 else { return }
        let mods = Self.modifiers(event.flags)
        // Clicks, drags and scrolls on Stalker's own windows (its overlays, Settings, the menu) are not in the video
        // (the capture leaves Stalker out), so they are not in the log either.
        if Self.pointerKinds.contains(type), event.getIntegerValueField(.eventTargetUnixProcessID) == Int64(ownPID) { return }
        lock.withLockUnchecked {
            if excludedGapStart != nil { return }
            guard !secureInputActive(t: t) else { return }
            // Any other event closes an open scroll window, so lines stay in time order.
            if type != .scrollWheel { flushScrollLocked() }
            switch type {
            case .keyDown, .keyUp:
                handleKey(event, t: t, down: type == .keyDown, mods: mods)
            case .flagsChanged:
                guard logKeys, var record = modifierState.update(t: t,
                    code: Int(event.getIntegerValueField(.keyboardEventKeycode)), mods: mods) else { return }
                if settings.cursor { locate(&record, event.location) }
                append(record)
            case .leftMouseDown, .rightMouseDown, .otherMouseDown, .leftMouseUp, .rightMouseUp, .otherMouseUp:
                var record = InputEvent(t: t, type: .mouse)
                record.phase = [.leftMouseDown, .rightMouseDown, .otherMouseDown].contains(type) ? "down" : "up"
                record.button = type == .leftMouseDown || type == .leftMouseUp ? "left"
                    : (type == .rightMouseDown || type == .rightMouseUp ? "right" : "other")
                record.clicks = Int(event.getIntegerValueField(.mouseEventClickState))
                record.mods = mods.isEmpty ? nil : mods
                locate(&record, event.location)
                append(record)
            case .mouseMoved, .leftMouseDragged, .rightMouseDragged, .otherMouseDragged:
                let point = event.location
                if let last = lastMove, t - last.t < Self.moveInterval || (abs(point.x - last.x) < 1 && abs(point.y - last.y) < 1) { return }
                lastMove = (t, Double(point.x), Double(point.y))
                var record = InputEvent(t: t, type: .move)
                if type != .mouseMoved { record.drag = true }
                locate(&record, point)
                append(record)
            case .scrollWheel:
                let dx = event.getDoubleValueField(.scrollWheelEventPointDeltaAxis2)
                let dy = event.getDoubleValueField(.scrollWheelEventPointDeltaAxis1)
                if var pending = scroll {
                    pending.dx += dx; pending.dy += dy; scroll = pending
                    if t - pending.t >= Self.scrollInterval { flushScrollLocked() }
                } else { scroll = (t, dx, dy, event.location) }
            default:
                break
            }
        }
    }

    private func handleKey(_ event: CGEvent, t: Int64, down: Bool, mods rawMods: [String]) {
        guard !secureInputActive(t: t) else { return }
        let code = Int(event.getIntegerValueField(.keyboardEventKeycode))
        guard !KeyNames.modifierCodes.contains(code) else { return }
        if code == ownHotKey.code, Set(rawMods.filter { $0 != "fn" }) == ownHotKey.mods { return }
        let special = KeyNames.special[code]
        // Arrows, F-keys, Home/End… carry the Fn flag even when Fn is not pressed.
        let mods = special.map(KeyNames.implicitFunctionKeys.contains) == true ? rawMods.filter { $0 != "fn" } : rawMods
        let commandLike = KeyNames.isCommandLike(mods)
        if down, settings.clipboard != .off, event.getIntegerValueField(.keyboardEventAutorepeat) == 0,
           mods.contains("cmd"), !mods.contains("ctrl"), !mods.contains("opt") {
            let base = (layout?.baseCharacter(code) ?? [8: "c", 7: "x", 9: "v"][code] ?? "").lowercased()
            if let op = ["c": "copy", "x": "cut", "v": "paste"][base] {
                DispatchQueue.main.async { [weak self] in self?.clipboardGesture(op, at: t) }
            }
        }
        guard logKeys else { return }
        if settings.keyboard == .shortcuts && special == nil && !commandLike {
            // Content-free rhythm: no key code, no character.
            guard down else { return }
            append(InputEvent(t: t, type: .typing))
            return
        }
        var record = InputEvent(t: t, type: .key)
        record.phase = down ? "down" : "up"
        record.code = code
        record.key = special ?? layout?.baseCharacter(code) ?? "key\(code)"
        record.mods = mods
        if down { record.isRepeat = event.getIntegerValueField(.keyboardEventAutorepeat) != 0 }
        if down, settings.keyboard == .all, !commandLike, special == nil || special == "Space" {
            var length = 0
            var buffer = [UniChar](repeating: 0, count: 8)
            event.keyboardGetUnicodeString(maxStringLength: buffer.count, actualStringLength: &length, unicodeString: &buffer)
            if length > 0 { record.chars = String(utf16CodeUnits: buffer, count: length) }
        }
        append(record)
    }

    /// Secure Input (password fields) suppresses key logging and records the span.
    private func secureInputActive(t: Int64) -> Bool {
        if IsSecureEventInputEnabled() {
            if secureGapStart == nil { flushScrollLocked(); secureGapStart = t }
            return true
        }
        if let start = secureGapStart {
            appendGap(start: start, end: t, reason: "secureInput"); secureGapStart = nil
            // An activation may have been suppressed inside Secure Input. Restore
            // context at the first visible event, without exposing the hidden span.
            if let current = frontmost {
                var app = InputEvent(t: t, type: .app)
                app.bundle = current.bundle; app.name = current.name; app.pid = current.pid
                append(app)
            }
        }
        return false
    }

    private func appActivated(bundle: String?, name: String?, pid: Int32?) {
        let t = now()
        lock.withLockUnchecked {
            frontmost = bundle.map { ($0, name, pid) }
            let excluded = bundle.map { settings.excludedBundleIDs.contains($0) } ?? false
            if excluded {
                if excludedGapStart == nil { flushScrollLocked(); excludedGapStart = t }
                return
            }
            if let start = excludedGapStart { appendGap(start: start, end: t, reason: "excludedApp"); excludedGapStart = nil }
            guard !secureInputActive(t: t) else { return }
            guard let bundle else { return }
            var record = InputEvent(t: t, type: .app)
            record.bundle = bundle; record.name = name; record.pid = pid
            append(record)
        }
    }

    // MARK: - Clipboard (main thread)

    /// ⌘C/⌘X: the target app writes the pasteboard shortly after the key; check a few
    /// times. If nothing changes, nothing was copied and nothing is logged.
    private func clipboardGesture(_ op: String, at t: Int64) {
        guard !stopped else { return }
        if op == "paste" {
            noticeClipboardChange(at: t)
            record(op: "paste", at: t, approx: false)
            return
        }
        pendingCopyChecks += 1
        checkCopy(op, at: t, remaining: [0.15, 0.35, 0.7])
    }

    private func checkCopy(_ op: String, at t: Int64, remaining: [Double]) {
        let count = NSPasteboard.general.changeCount
        if count != pasteboardChangeCount {
            pasteboardChangeCount = count
            pendingCopyChecks -= 1
            record(op: op, at: t, approx: false)
        } else if let delay = remaining.first {
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
                self?.checkCopy(op, at: t, remaining: Array(remaining.dropFirst()))
            }
        } else {
            pendingCopyChecks -= 1
        }
    }

    /// Copies made without a shortcut (menu, drag, other tools). `t` nil means "now".
    private func noticeClipboardChange(at t: Int64?) {
        guard !stopped, pendingCopyChecks == 0 else { return }
        let count = NSPasteboard.general.changeCount
        guard count != pasteboardChangeCount else { return }
        pasteboardChangeCount = count
        record(op: "change", at: t ?? now(), approx: true)
    }

    private func record(op: String, at t: Int64, approx: Bool) {
        guard !stopped, t >= 0 else { return }
        let blocked = lock.withLockUnchecked { excludedGapStart != nil || secureGapStart != nil }
        guard !blocked, !IsSecureEventInputEnabled() else { return }
        let description = ClipboardSummary.describe(Self.snapshot(NSPasteboard.general), level: settings.clipboard)
        let id: Int
        if let current = currentClip, current.fingerprint == description.fingerprint {
            id = current.id
        } else {
            id = nextClip; nextClip += 1
            currentClip = (id, description.fingerprint)
        }
        var event = InputEvent(t: t, type: .clipboard)
        event.op = op; event.clip = id; event.kinds = description.kinds
        event.files = description.files; event.fileCount = description.fileCount
        event.textChars = description.textChars; event.textLines = description.textLines
        event.preview = description.preview; event.redacted = description.redacted
        if approx { event.approx = true }
        lock.withLockUnchecked { append(event) }
    }

    /// Plain values only; concealed content is not even read as text.
    private static func snapshot(_ pasteboard: NSPasteboard) -> ClipboardSummary.Snapshot {
        let types = pasteboard.types?.map(\.rawValue) ?? []
        let concealed = !Set(types).isDisjoint(with: ClipboardSummary.concealedTypes)
        let urls = concealed ? [] : (pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? [])
        let files = urls.map { (name: $0.lastPathComponent, directory: $0.hasDirectoryPath) }
        let text = concealed || !files.isEmpty ? nil : pasteboard.string(forType: .string)
        return ClipboardSummary.Snapshot(types: types, text: text, files: files)
    }

    // MARK: - Helpers (lock held)

    private func append(_ event: InputEvent) {
        pending.append(event)
        count += 1
    }

    private func appendGap(start: Int64, end: Int64, reason: String) {
        flushScrollLocked()
        modifierState = ModifierEventState()
        lastMove = nil
        var gap = InputEvent(t: start, type: .gap)
        gap.until = end; gap.reason = reason
        append(gap)
    }

    private func flushScrollLocked() {
        guard let pending = scroll else { return }
        scroll = nil
        guard pending.dx != 0 || pending.dy != 0 else { return }
        var record = InputEvent(t: pending.t, type: .scroll)
        record.dx = pending.dx; record.dy = pending.dy
        locate(&record, pending.pt)
        append(record)
    }

    private func locate(_ record: inout InputEvent, _ point: CGPoint) {
        record.pt = [Self.round(point.x, 1), Self.round(point.y, 1)]
        for screen in screens where screen.rect.count == 4 {
            let rect = CGRect(x: screen.rect[0], y: screen.rect[1], width: screen.rect[2], height: screen.rect[3])
            if rect.width > 0, rect.height > 0, rect.contains(point) {
                record.track = screen.track
                record.n = [Self.round((point.x - rect.minX) / rect.width, 4), Self.round((point.y - rect.minY) / rect.height, 4)]
                return
            }
        }
    }

    private func flush(final: Bool, trim: CGRect?) {
        let current = now()
        let cutoff = final ? Int64.max : current - Self.holdBack
        var batch: [InputEvent] = lock.withLockUnchecked {
            if let open = scroll, current - open.t >= Self.scrollInterval { flushScrollLocked() }
            let split = pending.partition { $0.t > cutoff }
            let ready = Array(pending[..<split])
            pending.removeFirst(split)
            return ready
        }
        guard !batch.isEmpty else { return }
        batch.sort { $0.t < $1.t }
        if final, let trim {
            let area = trim.insetBy(dx: -8, dy: -8)
            let horizon = (batch.last?.t ?? 0) - Self.holdBack
            while let last = batch.last, last.t >= horizon, [.mouse, .move].contains(last.type),
                  let pt = last.pt, area.contains(CGPoint(x: pt[0], y: pt[1])) {
                batch.removeLast()
                lock.withLockUnchecked { count -= 1 }
            }
        }
        var data = Data()
        for var event in batch {
            // A record later than the hold-back window (rare) is clamped so the file stays ordered.
            if event.t < lastWritten { event.t = lastWritten }
            lastWritten = event.t
            guard let line = try? encoder.encode(event) else { continue }
            data.append(line); data.append(0x0A)
        }
        try? file?.write(contentsOf: data)
    }

    private func now() -> Int64 { hostMicroseconds(nil) }

    /// CGEventTimestamp is documented as nanoseconds but is mach ticks on some systems.
    /// Pick whichever reading is consistent with "just happened"; else use now.
    private func hostMicroseconds(_ timestamp: CGEventTimestamp?) -> Int64 {
        let nowTicks = mach_absolute_time()
        var ticks = nowTicks
        if let timestamp, timestamp > 0 {
            var info = mach_timebase_info_data_t()
            mach_timebase_info(&info)
            let nowNanos = nowTicks &* UInt64(info.numer) / UInt64(info.denom)
            let window: UInt64 = 2_000_000_000
            if timestamp <= nowTicks, nowTicks - timestamp < window &* UInt64(info.denom) / UInt64(info.numer) {
                ticks = timestamp
            } else if timestamp <= nowNanos, nowNanos - timestamp < window {
                ticks = timestamp &* UInt64(info.denom) / UInt64(info.numer)
            }
        }
        let host = CMClockMakeHostTimeFromSystemUnits(ticks)
        return CMTimeConvertScale(host - epoch, timescale: 1_000_000, method: .roundTowardZero).value
    }

    private static func modifiers(_ flags: CGEventFlags) -> [String] {
        var mods: [String] = []
        if flags.contains(.maskControl) { mods.append("ctrl") }
        if flags.contains(.maskAlternate) { mods.append("opt") }
        if flags.contains(.maskShift) { mods.append("shift") }
        if flags.contains(.maskCommand) { mods.append("cmd") }
        if flags.contains(.maskSecondaryFn) { mods.append("fn") }
        return mods
    }

    private static func round(_ value: Double, _ places: Int) -> Double {
        let factor = pow(10, Double(places))
        return (value * factor).rounded() / factor
    }
}

private final class TapHandles: @unchecked Sendable {
    let port: CFMachPort
    let source: CFRunLoopSource?
    init(port: CFMachPort, source: CFRunLoopSource?) { self.port = port; self.source = source }
}

private func inputTapCallback(proxy: CGEventTapProxy, type: CGEventType, event: CGEvent, refcon: UnsafeMutableRawPointer?) -> Unmanaged<CGEvent>? {
    if let refcon {
        Unmanaged<InputEventRecorder>.fromOpaque(refcon).takeUnretainedValue().handle(type: type, event: event)
    }
    return Unmanaged.passUnretained(event)
}

/// Copy of the current keyboard layout, translated off the main thread with UCKeyTranslate.
struct KeyboardLayout: Sendable {
    let identifier: String?
    private let data: Data
    private let keyboardType: UInt32

    @MainActor
    static func current() -> KeyboardLayout? {
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
              let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else { return nil }
        let data = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data
        var identifier: String?
        if let id = TISGetInputSourceProperty(source, kTISPropertyInputSourceID) {
            identifier = Unmanaged<CFString>.fromOpaque(id).takeUnretainedValue() as String
        }
        return KeyboardLayout(identifier: identifier, data: data, keyboardType: UInt32(LMGetKbdType()))
    }

    /// The unmodified character printed on the key, e.g. "k" for ⌘K.
    func baseCharacter(_ code: Int) -> String? {
        data.withUnsafeBytes { bytes -> String? in
            guard let layout = bytes.baseAddress?.assumingMemoryBound(to: UCKeyboardLayout.self) else { return nil }
            var deadKeys: UInt32 = 0
            var length = 0
            var chars = [UniChar](repeating: 0, count: 4)
            let status = UCKeyTranslate(layout, UInt16(code), UInt16(kUCKeyActionDisplay), 0, keyboardType,
                                        OptionBits(kUCKeyTranslateNoDeadKeysMask), &deadKeys, chars.count, &length, &chars)
            guard status == noErr, length > 0 else { return nil }
            let value = String(utf16CodeUnits: chars, count: length)
            return value.trimmingCharacters(in: .controlCharacters).isEmpty ? nil : value
        }
    }
}
