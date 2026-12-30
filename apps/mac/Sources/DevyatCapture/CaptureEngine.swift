import AppKit
import AVFoundation
import CoreAudio
import ScreenCaptureKit
import DevyatCore

public struct SourceChoice: Identifiable, Sendable {
    public var id: String
    public var label: String
    public var displayUUID: String?
    public var applicationBundleID: String?
    public var windowTitle: String?

    public init(id: String, label: String, displayUUID: String? = nil, applicationBundleID: String? = nil, windowTitle: String? = nil) {
        self.id = id; self.label = label; self.displayUUID = displayUUID
        self.applicationBundleID = applicationBundleID; self.windowTitle = windowTitle
    }
}

public struct AudioDeviceChoice: Identifiable, Sendable {
    public var id: String
    public var name: String
    /// Input channels the device exposes (0 when unknown), e.g. 6 for a Komplete Audio 6.
    public var inputChannels: Int
    public var sampleRate: Double?

    public init(id: String, name: String, inputChannels: Int = 0, sampleRate: Double? = nil) {
        self.id = id; self.name = name; self.inputChannels = inputChannels; self.sampleRate = sampleRate
    }
}

public struct AppChoice: Identifiable, Sendable, Hashable {
    public var id: String { bundleID }
    public var bundleID: String
    public var name: String
    public init(bundleID: String, name: String) { self.bundleID = bundleID; self.name = name }
}

/// One-shot picture of what the preset will record. For regions the whole display is
/// returned with `highlight` (normalized) so the UI can draw the selection.
public struct SourcePreview: @unchecked Sendable {
    public var image: CGImage
    public var sizeInPoints: CGSize
    public var highlight: CGRect?
}

/// A stopped session and its final folder (renamed when it has a project).
public struct FinishedSession: Sendable {
    public var manifest: SessionManifest
    public var url: URL
    public init(manifest: SessionManifest, url: URL) { self.manifest = manifest; self.url = url }
}

@MainActor
public final class CaptureEngine: NSObject, SCStreamDelegate {
    /// ⌘⇧9. Also filtered out of the input log.
    public static let hotKeyCode = 25
    public static let hotKeyModifiers: Set<String> = ["cmd", "shift"]

    private var streams: [SCStream] = []
    private var audioStream: SCStream?
    private var tap: SystemAudioTap?
    private var media: MediaWriter?
    private var events: InputEventRecorder?
    private var stopTask: Task<FinishedSession, Error>?
    private var captureFailure: String?
    private var activeSessionID: UUID?
    public var onFailure: (@MainActor (String) -> Void)?
    public var onIssue: (@MainActor (String) -> Void)?
    public private(set) var inputStatus: InputEventRecorder.Start?

    public var sessionURL: URL? { media?.sessionURL }

    /// A voice note during the session takes the microphone from it instead of opening another capture. False
    /// when nothing records or the session has no microphone. nil takes the tap away.
    @discardableResult
    public func tapMicrophone(_ tap: (@Sendable (CMSampleBuffer, CMTime) -> Void)?) -> Bool {
        guard let media else { return false }
        guard tap == nil || recordsMicrophone else { return false }
        media.tapMicrophone(tap)
        return true
    }

    private var recordsMicrophone = false

    /// The voice's level now (dBFS), for the recording overlay; nil when the session has no microphone.
    public var voiceLevel: Float? { recordsMicrophone ? media?.voiceLevel : nil }

    /// The streams that record a display (not a window), each with its display, and devyat's own application,
    /// which they leave out: to let some of its windows in while they record.
    private var displayStreams: [(stream: SCStream, display: SCDisplay)] = []
    private var ownApplications: [SCRunningApplication] = []
    private var shownGeneration = 0

    /// devyat's own windows that go into the video while it records the screen (a voice note's bubble and
    /// wave, each if its switch is on); [] leaves all of devyat out again. A window recording is left as it is.
    public func showInVideo(windows numbers: [Int]) async {
        shownGeneration += 1
        let generation = shownGeneration
        let targets = displayStreams, own = ownApplications
        guard !targets.isEmpty else { return }
        let wanted = Set(numbers.map(CGWindowID.init))
        var windows: [SCWindow] = []
        if !wanted.isEmpty {
            // Every window: one ordered front a moment ago may not be on the list of those on screen yet.
            let content = try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
            windows = content?.windows.filter { wanted.contains($0.windowID) } ?? []
            // A later call (the note ended) wins over this one.
            guard generation == shownGeneration else { return }
        }
        for (stream, display) in targets {
            try? await stream.updateContentFilter(SCContentFilter(display: display, excludingApplications: own, exceptingWindows: windows))
        }
    }

    public static var hasScreenPermission: Bool { CGPreflightScreenCaptureAccess() }

    public static func requestScreenPermission() -> Bool { CGRequestScreenCaptureAccess() }

    /// Whether devyat may use the microphone; nil when macOS has not asked yet.
    public static var microphonePermission: Bool? {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: true
        case .notDetermined: nil
        default: false
        }
    }

    public static func requestMicrophonePermission() async -> Bool { await AVCaptureDevice.requestAccess(for: .audio) }

    public static func microphones() -> [AudioDeviceChoice] {
        AVCaptureDevice.DiscoverySession(deviceTypes: [.microphone, .external], mediaType: .audio, position: .unspecified)
            .devices.map { AudioDeviceChoice(id: $0.uniqueID, name: $0.localizedName, inputChannels: inputChannelCount(uid: $0.uniqueID),
                sampleRate: CMAudioFormatDescriptionGetStreamBasicDescription($0.activeFormat.formatDescription)?.pointee.mSampleRate) }
    }

    /// Core Audio input channel count for an AVCaptureDevice uniqueID (same string as the device UID).
    static func inputChannelCount(uid: String) -> Int {
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyTranslateUIDToDevice,
            mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var qualifier: CFString = uid as CFString
        var device = AudioObjectID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        let status = withUnsafeMutablePointer(to: &qualifier) {
            AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address,
                UInt32(MemoryLayout<CFString>.size), $0, &size, &device)
        }
        guard status == noErr, device != kAudioObjectUnknown else { return 0 }
        var streams = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyStreamConfiguration,
            mScope: kAudioDevicePropertyScopeInput, mElement: kAudioObjectPropertyElementMain)
        var bytes: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(device, &streams, 0, nil, &bytes) == noErr, bytes > 0 else { return 0 }
        let raw = UnsafeMutableRawPointer.allocate(byteCount: Int(bytes), alignment: 16)
        defer { raw.deallocate() }
        guard AudioObjectGetPropertyData(device, &streams, 0, nil, &bytes, raw) == noErr else { return 0 }
        return UnsafeMutableAudioBufferListPointer(raw.assumingMemoryBound(to: AudioBufferList.self)).reduce(0) { $0 + Int($1.mNumberChannels) }
    }

    /// Regular apps currently running, for the per-app audio and exclusion lists.
    public static func runningApplications() -> [AppChoice] {
        let own = Bundle.main.bundleIdentifier
        let apps = NSWorkspace.shared.runningApplications.compactMap { app -> AppChoice? in
            guard app.activationPolicy == .regular, let bundle = app.bundleIdentifier, bundle != own else { return nil }
            return AppChoice(bundleID: bundle, name: app.localizedName ?? bundle)
        }
        return Array(Set(apps)).sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    public static func sources(mode: CaptureMode) async throws -> [SourceChoice] {
        guard hasScreenPermission else { throw RecorderError.blocked(.screenPermission, "devyat necesita permiso para grabar la pantalla.") }
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        if mode == .window {
            return content.windows.compactMap { window in
                guard window.windowLayer == 0, let app = window.owningApplication,
                      app.bundleIdentifier != Bundle.main.bundleIdentifier,
                      let title = window.title, !title.isEmpty, window.frame.width >= 16, window.frame.height >= 16 else { return nil }
                return SourceChoice(id: "window:\(window.windowID)", label: "\(app.applicationName) — \(title)",
                    applicationBundleID: app.bundleIdentifier, windowTitle: title)
            }.sorted { $0.label.localizedStandardCompare($1.label) == .orderedAscending }
        }
        return content.displays.map { display in
            let uuid = displayUUID(display.displayID)
            let main = display.displayID == CGMainDisplayID() ? " · principal" : ""
            return SourceChoice(id: "display:\(uuid)", label: "\(displayName(display.displayID)) · \(display.width) × \(display.height) pt\(main)",
                displayUUID: uuid)
        }
    }

    public static func preview(preset: RecordingPreset) async throws -> SourcePreview {
        guard hasScreenPermission else { throw RecorderError.blocked(.screenPermission, "La vista previa necesita el permiso de grabación de pantalla.") }
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        let resolution = try resolve(preset: preset, content: content, forPreview: true)
        guard let primary = resolution.screens.first else { throw RecorderError.capture("No hay fuente para la vista previa.") }
        let configuration = SCStreamConfiguration()
        let size = primary.filter.contentRect.size
        let scale = min(1, 960 / max(size.width, size.height)) * Double(primary.filter.pointPixelScale)
        configuration.width = max(2, Int(size.width * scale)); configuration.height = max(2, Int(size.height * scale))
        configuration.showsCursor = preset.showsCursor
        let image = try await SCScreenshotManager.captureImage(contentFilter: primary.filter, configuration: configuration)
        var highlight: CGRect?
        if preset.captureMode == .region, size.width > 0, size.height > 0 {
            let region = preset.region
            highlight = CGRect(x: region.x / size.width, y: region.y / size.height, width: region.width / size.width, height: region.height / size.height)
        }
        return SourcePreview(image: image, sizeInPoints: size, highlight: highlight)
    }

    /// Size in points of the display the preset targets, for the region picker.
    public static func targetScreen(for preset: RecordingPreset) -> NSScreen? {
        let id = preset.displayUUID.flatMap { uuid in NSScreen.screens.first { displayUUID(displayID(of: $0)) == uuid } }
        return id ?? NSScreen.screens.first { displayID(of: $0) == CGMainDisplayID() } ?? NSScreen.main
    }

    /// nu9ve-recording-v1: the engine publishes `recording` once the epoch is fixed and `finalizing`
    /// when capture stops; the app publishes `preparing` and `idle` around it.
    public var signal: RecordingSignalPublisher?

    /// - Parameter sessionID: the one already announced as `preparing`.
    public func start(preset: RecordingPreset, directory: URL, project: SessionProject? = nil, sessionID: UUID = UUID()) async throws -> URL {
        guard media == nil else { throw RecorderError.capture("Ya existe una grabación activa.") }
        captureFailure = nil; inputStatus = nil
        try preset.validate()
        try project?.validate()
        guard Self.hasScreenPermission else {
            _ = Self.requestScreenPermission()
            throw RecorderError.blocked(.screenPermission, "devyat necesita permiso para grabar la pantalla.")
        }
        if preset.microphoneEnabled {
            let authorized: Bool
            switch AVCaptureDevice.authorizationStatus(for: .audio) {
            case .authorized: authorized = true
            case .notDetermined: authorized = await AVCaptureDevice.requestAccess(for: .audio)
            default: authorized = false
            }
            guard authorized else { throw RecorderError.blocked(.microphonePermission, "devyat no tiene permiso para usar el micrófono.") }
            if let deviceID = preset.microphoneDeviceID {
                guard Self.microphones().contains(where: { $0.id == deviceID }) else {
                    throw RecorderError.blocked(.microphoneMissing, "El micrófono elegido no está conectado.")
                }
            }
        }
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        // devyat leaves itself out of what it records (the recording clock, a note's bubble). The on-screen list
        // only names apps with a window on screen, and a menu bar app may have none yet when this runs.
        let everything = try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        let resolution = try Self.resolve(preset: preset, content: content, forPreview: false,
                                          own: everything.map(Self.ownApplications) ?? [])

        // Computer audio: ScreenCaptureKit for "everything", a Core Audio tap for app scopes.
        let tapSink = TapSink()
        var embedded: EmbeddedAudioFormat?
        var newTap: SystemAudioTap?
        if preset.systemAudioEnabled {
            if preset.systemAudioScope == .all {
                embedded = EmbeddedAudioFormat(sampleRate: 48_000, channels: 2)
            } else {
                let tap = try SystemAudioTap(scope: preset.systemAudioScope, bundleIDs: preset.systemAudioBundleIDs) { sample, pts in
                    tapSink.media?.appendHostClockAudio(sample, kind: .systemAudio, hostPTS: pts)
                }
                embedded = tap.embeddedFormat
                newTap = tap
            }
        }

        var manifest = SessionManifest(preset: preset, screens: resolution.screens.map(\.target), source: resolution.label)
        manifest.project = project
        manifest.sessionID = sessionID
        let url: URL
        do { url = try SessionFiles.create(in: directory, manifest: manifest) }
        catch { newTap?.stop(); throw error }
        activeSessionID = sessionID
        let sink = MediaWriter(sessionURL: url, manifest: manifest, embeddedAudio: embedded, systemAudioIsContinuous: newTap != nil,
            onIssue: { [weak self] message in
                Task { @MainActor in
                    guard self?.activeSessionID == sessionID else { return }
                    self?.onIssue?(message)
                }
            }, onError: { [weak self] message in
                Task { @MainActor in
                    guard self?.activeSessionID == sessionID else { return }
                    self?.handleFailure(message)
                }
            })
        tapSink.media = sink
        media = sink; tap = newTap; stopTask = nil; recordsMicrophone = preset.microphoneEnabled
        var created: [SCStream] = []
        do {
            for (index, screen) in resolution.screens.enumerated() {
                let stream = SCStream(filter: screen.filter, configuration: screen.configuration, delegate: self)
                try stream.addStreamOutput(sink, type: .screen, sampleHandlerQueue: sink.queue)
                if index == 0 {
                    if preset.microphoneEnabled { try stream.addStreamOutput(sink, type: .microphone, sampleHandlerQueue: sink.queue) }
                } else {
                    sink.route(stream, toScreen: screen.target.trackID)
                }
                created.append(stream)
            }
            streams = created
            ownApplications = resolution.ownApplications
            displayStreams = zip(created, resolution.screens).compactMap { stream, screen in
                content.displays.first { Self.displayUUID($0.displayID) == screen.target.geometry.displayUUID }.map { (stream, $0) }
            }
            if preset.systemAudioEnabled, preset.systemAudioScope == .all {
                // Computer audio in a stream of its own. A window's filter would leave only the sound of that app, and
                // changing a stream's filter (`showInVideo`) cuts its audio for 60 to 90 ms, each time a note
                // starts and ends.
                let audioFilter = SCContentFilter(display: resolution.mainDisplay, excludingApplications: resolution.ownApplications, exceptingWindows: [])
                let audioConfig = SCStreamConfiguration()
                audioConfig.width = 2; audioConfig.height = 2; audioConfig.queueDepth = 3
                audioConfig.minimumFrameInterval = CMTime(seconds: 1, preferredTimescale: 600)
                audioConfig.capturesAudio = true; audioConfig.excludesCurrentProcessAudio = true
                audioConfig.sampleRate = 48_000; audioConfig.channelCount = 2
                let stream = SCStream(filter: audioFilter, configuration: audioConfig, delegate: self)
                try stream.addStreamOutput(sink, type: .audio, sampleHandlerQueue: sink.queue)
                audioStream = stream
            }
            let epoch = CMClockGetTime(CMClockGetHostTimeClock())
            let wallClock = Date()
            try await sink.begin(epoch: epoch, wallClock: wallClock)
            // Before startCapture: no sample is accepted until the signal says `recording`.
            signal?.recording(sessionID: sessionID, epoch: RecordingSignal.Epoch(value: epoch.value, timescale: Int64(epoch.timescale)),
                              wallClock: wallClock, captures: preset.signalCaptures)
            if preset.input.isEnabled { startInputLog(preset: preset, sessionURL: url, sessionID: sessionID, epoch: epoch, sink: sink, resolution: resolution) }
            // The audio first: one more start before it would be sound missing at the beginning.
            if let audioStream { try await audioStream.startCapture() }
            for stream in streams { try await stream.startCapture() }
            try tap?.start()
            if let captureFailure { throw RecorderError.capture(captureFailure) }
            return url
        } catch {
            _ = events?.stop(trim: nil); events = nil
            tap?.stop()
            signal?.finalizing(endedAt: Date())
            await sink.seal()
            if let audioStream { _ = try? await audioStream.stopCapture() }
            for stream in created { _ = try? await stream.stopCapture() }
            _ = try? await sink.finish(at: CMClockGetTime(CMClockGetHostTimeClock()), failure: error.localizedDescription)
            media = nil; streams = []; audioStream = nil; tap = nil; activeSessionID = nil; recordsMicrophone = false; displayStreams = []
            throw error
        }
    }

    /// - Parameter trim: global rect of the menu bar item, so the stop click is not logged.
    /// - Parameter project: the project as it is when stopping (it can be typed while recording).
    /// - Parameter handOver: runs once the session took its last sample and before its microphone closes, for a note
    ///   that goes on without it. The session ends when `stop` was called, however long this takes.
    public func stop(failure: String? = nil, trim: CGRect? = nil, project: SessionProject?? = .none,
                     handOver: (@MainActor () async -> Void)? = nil) async throws -> FinishedSession {
        if let stopTask { return try await stopTask.value }
        guard let media else { throw RecorderError.capture("No hay grabación activa.") }
        let end = CMClockGetTime(CMClockGetHostTimeClock())
        signal?.finalizing(endedAt: Date())
        let summary = events?.stop(trim: trim)
        events = nil
        let captureStreams = streams + (audioStream.map { [$0] } ?? [])
        let activeTap = tap
        if case .some(let project) = project { media.setProject(project) }
        let task = Task { @MainActor in
            var issue = failure
            await media.seal()
            activeTap?.stop()
            await handOver?()
            for stream in captureStreams {
                do { try await stream.stopCapture() } catch { issue = issue ?? error.localizedDescription }
            }
            let manifest = try await media.finish(at: end, failure: issue, events: summary)
            return FinishedSession(manifest: manifest, url: media.sessionURL)
        }
        stopTask = task
        defer { self.media = nil; streams = []; audioStream = nil; tap = nil; stopTask = nil; activeSessionID = nil; recordsMicrophone = false; displayStreams = [] }
        return try await task.value
    }

    public func health() async -> CaptureProgress? { await media?.health() }

    nonisolated public func stream(_ stream: SCStream, didStopWithError error: any Error) {
        let message = error.localizedDescription
        let identifier = ObjectIdentifier(stream)
        Task { @MainActor [weak self] in
            guard let self else { return }
            let known = self.streams.contains { ObjectIdentifier($0) == identifier }
                || self.audioStream.map(ObjectIdentifier.init) == identifier
            guard known else { return }
            self.handleFailure(message)
        }
    }

    private func startInputLog(preset: RecordingPreset, sessionURL: URL, sessionID: UUID, epoch: CMTime, sink: MediaWriter, resolution: Resolution) {
        let screens = resolution.screens.map { screen in
            let g = screen.target.geometry
            return InputScreen(track: screen.target.trackID, rect: [g.x, g.y, g.width, g.height], scale: g.pointPixelScale)
        }
        let recorder = InputEventRecorder(fileURL: sessionURL.appendingPathComponent(SessionLayout.events), sessionID: sessionID,
            settings: preset.input, epoch: epoch, screens: screens, ownHotKey: (Self.hotKeyCode, Self.hotKeyModifiers))
        do {
            let status = try recorder.start()
            inputStatus = status
            if let warning = status.warning { onIssue?(warning) }
            guard status.anything else { return }
            events = recorder
            if preset.captureMode == .window {
                sink.observeScreenRects { [weak recorder] track, rect in recorder?.updateScreen(track, rect: rect) }
            }
        } catch { onIssue?(error.localizedDescription) }
    }

    private func handleFailure(_ message: String) {
        captureFailure = captureFailure ?? message
        onFailure?(message)
    }

    // MARK: - Source resolution

    struct ResolvedScreen {
        var filter: SCContentFilter
        var configuration: SCStreamConfiguration
        var target: ScreenTarget
        var trackID: String { target.trackID }
    }

    struct Resolution {
        var screens: [ResolvedScreen]
        var label: String
        var mainDisplay: SCDisplay
        var ownApplications: [SCRunningApplication]
    }

    /// devyat's own running application in `content` (one, or none).
    static func ownApplications(in content: SCShareableContent) -> [SCRunningApplication] {
        content.applications.filter { $0.bundleIdentifier == Bundle.main.bundleIdentifier }
    }

    /// - Parameter own: devyat's own application from a fuller list, added to the one in `content`.
    static func resolve(preset: RecordingPreset, content: SCShareableContent, forPreview: Bool,
                        own extra: [SCRunningApplication] = []) throws -> Resolution {
        var own = ownApplications(in: content)
        for app in extra where !own.contains(where: { $0.processID == app.processID }) { own.append(app) }
        guard let mainDisplay = content.displays.first(where: { $0.displayID == CGMainDisplayID() }) ?? content.displays.first else {
            throw RecorderError.capture("No se encontró la pantalla principal.")
        }
        func display(for uuid: String?) throws -> SCDisplay {
            guard let uuid else { return mainDisplay }
            guard let match = content.displays.first(where: { displayUUID($0.displayID) == uuid }) else {
                throw RecorderError.blocked(.sourceMissing, "Una de las pantallas elegidas no está conectada. Elige otra.")
            }
            return match
        }
        var screens: [ResolvedScreen] = []
        let label: String
        if preset.captureMode == .window {
            let matches = content.windows.filter { $0.owningApplication?.bundleIdentifier == preset.windowApplicationBundleID && $0.title == preset.windowTitle }
            guard matches.count == 1, let window = matches.first else {
                throw RecorderError.blocked(.sourceMissing, "No se encontró la ventana elegida: se cerró, cambió de título o hay dos iguales. Elígela otra vez.")
            }
            let filter = SCContentFilter(desktopIndependentWindow: window)
            let scale = Double(filter.pointPixelScale)
            let geometry = ScreenGeometry(displayUUID: nil, x: window.frame.minX, y: window.frame.minY,
                width: window.frame.width, height: window.frame.height, pointPixelScale: scale)
            screens.append(try screen(preset: preset, filter: filter, sourceRect: nil, size: filter.contentRect.size,
                geometry: geometry, label: "\(window.owningApplication?.applicationName ?? "") — \(window.title ?? "")", index: 1, primary: true))
            label = "window:\(preset.windowApplicationBundleID ?? "") — \(preset.windowTitle ?? "")"
        } else {
            let primary = try display(for: preset.displayUUID)
            let filter = SCContentFilter(display: primary, excludingApplications: own, exceptingWindows: [])
            let bounds = CGDisplayBounds(primary.displayID)
            let scale = Double(filter.pointPixelScale)
            let uuid = displayUUID(primary.displayID)
            if preset.captureMode == .region && !forPreview {
                let region = preset.region
                let rect = filter.contentRect
                guard region.x + region.width <= rect.width, region.y + region.height <= rect.height else {
                    throw RecorderError.invalidConfiguration("La región está fuera de los límites de la pantalla elegida.")
                }
                let geometry = ScreenGeometry(displayUUID: uuid, x: bounds.minX + region.x, y: bounds.minY + region.y,
                    width: region.width, height: region.height, pointPixelScale: scale)
                screens.append(try screen(preset: preset, filter: filter,
                    sourceRect: CGRect(x: region.x, y: region.y, width: region.width, height: region.height),
                    size: CGSize(width: region.width, height: region.height), geometry: geometry,
                    label: "\(displayName(primary.displayID)) · región", index: 1, primary: true))
            } else {
                let geometry = ScreenGeometry(displayUUID: uuid, x: bounds.minX, y: bounds.minY,
                    width: bounds.width, height: bounds.height, pointPixelScale: scale)
                screens.append(try screen(preset: preset, filter: filter, sourceRect: nil, size: filter.contentRect.size,
                    geometry: geometry, label: displayName(primary.displayID), index: 1, primary: true))
            }
            label = "display:\(uuid)"
            if !forPreview {
                var used: Set<CGDirectDisplayID> = [primary.displayID]
                for extra in preset.activeAdditionalDisplays {
                    let other = try display(for: extra)
                    guard used.insert(other.displayID).inserted else { continue }
                    let extraFilter = SCContentFilter(display: other, excludingApplications: own, exceptingWindows: [])
                    let extraBounds = CGDisplayBounds(other.displayID)
                    let geometry = ScreenGeometry(displayUUID: extra, x: extraBounds.minX, y: extraBounds.minY,
                        width: extraBounds.width, height: extraBounds.height, pointPixelScale: Double(extraFilter.pointPixelScale))
                    screens.append(try screen(preset: preset, filter: extraFilter, sourceRect: nil, size: extraFilter.contentRect.size,
                        geometry: geometry, label: displayName(other.displayID), index: screens.count + 1, primary: false))
                }
            }
        }
        return Resolution(screens: screens, label: label, mainDisplay: mainDisplay, ownApplications: own)
    }

    private static func screen(preset: RecordingPreset, filter: SCContentFilter, sourceRect: CGRect?, size: CGSize,
                               geometry: ScreenGeometry, label: String, index: Int, primary: Bool) throws -> ResolvedScreen {
        let scale = Double(filter.pointPixelScale)
        let dimensions = try VideoGeometry.dimensions(width: size.width * scale, height: size.height * scale, maximum: preset.maximumDimension)
        let configuration = SCStreamConfiguration()
        if let sourceRect { configuration.sourceRect = sourceRect }
        configuration.width = dimensions.width; configuration.height = dimensions.height
        configuration.minimumFrameInterval = CMTime(value: 1, timescale: Int32(preset.framesPerSecond))
        configuration.queueDepth = 5
        // 420v halves memory bandwidth versus BGRA and feeds the encoder without conversion.
        // Baked click marks are the only reason to pay for BGRA.
        configuration.pixelFormat = preset.showsMouseClicks ? kCVPixelFormatType_32BGRA : kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        configuration.colorSpaceName = CGColorSpace.itur_709
        configuration.colorMatrix = CGDisplayStream.yCbCrMatrix_ITU_R_709_2
        configuration.captureDynamicRange = .SDR
        configuration.showsCursor = preset.showsCursor
        configuration.showMouseClicks = preset.showsMouseClicks
        if primary {
            configuration.captureMicrophone = preset.microphoneEnabled
            configuration.microphoneCaptureDeviceID = preset.microphoneDeviceID
        }
        let target = ScreenTarget(label: label, width: dimensions.width, height: dimensions.height, geometry: geometry, index: index)
        return ResolvedScreen(filter: filter, configuration: configuration, target: target)
    }

    static func displayUUID(_ id: CGDirectDisplayID) -> String {
        guard let uuid = CGDisplayCreateUUIDFromDisplayID(id)?.takeRetainedValue() else { return String(id) }
        return CFUUIDCreateString(kCFAllocatorDefault, uuid) as String
    }

    static func displayID(of screen: NSScreen) -> CGDirectDisplayID {
        (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value ?? 0
    }

    static func displayName(_ id: CGDirectDisplayID) -> String {
        NSScreen.screens.first { displayID(of: $0) == id }?.localizedName ?? "Pantalla \(id)"
    }
}

/// Lets the tap's real-time handler reach the writer created after the tap reports its format.
private final class TapSink: @unchecked Sendable {
    var media: MediaWriter?
}
