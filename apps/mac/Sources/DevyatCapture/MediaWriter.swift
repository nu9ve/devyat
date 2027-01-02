import Foundation
import Accelerate
import AVFoundation
import ScreenCaptureKit
import VideoToolbox
import DevyatCore

public struct CaptureProgress: Sendable {
    public var elapsedSeconds: Double
    public var videoSamples: Int
    public var droppedVideoSamples: Int
    public var microphoneReceived: Bool
    public var systemAudioReceived: Bool
    /// Peak 0...1 since the previous poll; computed from buffers already being written.
    public var microphoneLevel: Float
    public var systemLevel: Float
    /// Degradations so far. None of them stopped the screen recording.
    public var issues: [String]
}

/// Format of the computer audio embedded in screen.mov, known before capture starts
/// (ScreenCaptureKit is configured for it; a Core Audio tap reports it on creation).
public struct EmbeddedAudioFormat: Sendable, Equatable {
    public var sampleRate: Double
    public var channels: Int
    public init(sampleRate: Double, channels: Int) { self.sampleRate = sampleRate; self.channels = channels }
}

public struct EventsSummary: Sendable {
    public var relativePath: String
    public var count: Int
    public init(relativePath: String, count: Int) { self.relativePath = relativePath; self.count = count }
}

extension MediaTime {
    init(_ time: CMTime) { self.init(value: time.value, timescale: time.timescale) }
}

/// Every mutable field and every writer is confined to `queue`, which only appends
/// samples. Manifest writes and disk checks run on `ioQueue`. Framework callbacks use
/// `queue` directly; no Task or unbounded async queue is created per sample.
///
/// Failure policy: only the screen can interrupt a session. Audio problems close or
/// roll that track, are reported as issues, and the recording continues.
public final class MediaWriter: NSObject, SCStreamOutput, @unchecked Sendable {
    public let queue = DispatchQueue(label: "app.devyat.media", qos: .userInitiated)
    private let ioQueue = DispatchQueue(label: "app.devyat.io", qos: .utility)
    private let urlLock = NSLock()
    private var currentURL: URL
    /// The bundle folder. It changes once, when a session with a project is completed
    /// and takes its contract name; read it again after `finish`.
    public var sessionURL: URL { urlLock.withLock { currentURL } }
    private let timeZone: TimeZone
    private var manifest: SessionManifest
    private let embeddedAudio: EmbeddedAudioFormat?
    private let systemAudioIsContinuous: Bool
    private var screens: [String: ScreenWriter] = [:]
    private var audio: [TrackKind: AudioWriter] = [:]
    private var closedAudio: [AudioWriter] = []
    private var disabledAudio: Set<TrackKind> = []
    private var routes: [ObjectIdentifier: String] = [:]
    private var epoch: CMTime = .invalid
    private var accepting = false
    private var fatalError: String?
    private var issues: [String] = []
    private var reportedDetach = false
    private var peaks: [TrackKind: Float] = [:]
    private var lastAudioHost: [TrackKind: CMTime] = [:]
    private var silenceReported: Set<TrackKind> = []
    private var lastScreenRects: [String: CGRect] = [:]
    private var lastCheckpoint = 0.0
    private var lastDiskCheck = 0.0
    private var diskCheckInFlight = false
    private var errorHandler: (@Sendable (String) -> Void)?
    private var issueHandler: (@Sendable (String) -> Void)?
    private var screenRectHandler: (@Sendable (String, CGRect) -> Void)?
    private var microphoneTap: (@Sendable (CMSampleBuffer, CMTime) -> Void)?
    private let voiceLock = NSLock()
    private var voice: (level: Float, at: Double) = (-120, 0)
    /// Used on `queue`.
    private let voiceReader = FloatReader()
    private let availableCapacity: @Sendable (URL) throws -> Int64?
    private let now: @Sendable () -> CMTime
    private var finishWaiters: [CheckedContinuation<SessionManifest, Error>] = []
    private var finalResult: Result<SessionManifest, Error>?
    private var finishing = false

    public static let maximumAudioSegments = 20

    /// - Parameter systemAudioIsContinuous: true for Core Audio taps, which deliver
    ///   buffers even in silence, so a stall means the source died.
    public init(sessionURL: URL, manifest: SessionManifest, embeddedAudio: EmbeddedAudioFormat? = nil,
                systemAudioIsContinuous: Bool = false,
                availableCapacity: (@Sendable (URL) throws -> Int64?)? = nil,
                clock: (@Sendable () -> CMTime)? = nil,
                timeZone: TimeZone = .current,
                onIssue: (@Sendable (String) -> Void)? = nil,
                onError: @escaping @Sendable (String) -> Void) {
        currentURL = sessionURL; self.manifest = manifest; self.timeZone = timeZone
        self.embeddedAudio = manifest.preset.systemAudioEnabled ? embeddedAudio : nil
        self.systemAudioIsContinuous = systemAudioIsContinuous
        errorHandler = onError; issueHandler = onIssue
        now = clock ?? { CMClockGetTime(CMClockGetHostTimeClock()) }
        self.availableCapacity = availableCapacity ?? { url in
            if let available = try url.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]).volumeAvailableCapacityForImportantUsage {
                return available
            }
            return (try FileManager.default.attributesOfFileSystem(forPath: url.path)[.systemFreeSize] as? NSNumber)?.int64Value
        }
    }

    /// The voice's level in dBFS as it arrives: RMS of the last buffer on the chosen input, before the gain, the same
    /// measure as a note's waveform (`NoteRecorder.level`). −120 when the microphone has gone quiet for half a second
    /// because nothing arrives. Any thread; reading it does not disturb `health`.
    public var voiceLevel: Float { voiceLevel(at: ProcessInfo.processInfo.systemUptime) }

    func voiceLevel(at uptime: TimeInterval) -> Float {
        voiceLock.withLock { uptime - voice.at < 0.5 ? voice.level : -120 }
    }

    private func measureVoice(_ sample: CMSampleBuffer, channel: Int?) {
        guard let copy = AudioMonitor.copy(sample), let buffer = voiceReader.float(copy) else { return }
        let level = NoteRecorder.rmsDB(VoiceProcessor.mono(buffer, channel: channel))
        voiceLock.withLock { voice = (level, ProcessInfo.processInfo.systemUptime) }
    }

    /// Hands every microphone buffer the session accepts, with its host time, to `tap` (a voice note taken while
    /// recording), on `queue`. nil takes it away. The session's own tracks do not change.
    public func tapMicrophone(_ tap: (@Sendable (CMSampleBuffer, CMTime) -> Void)?) {
        queue.async { self.microphoneTap = tap }
    }

    /// Routes frames of an additional screen stream to its track. Call before capture starts.
    public func route(_ stream: SCStream, toScreen trackID: String) {
        let identifier = ObjectIdentifier(stream)
        queue.sync { routes[identifier] = trackID }
    }

    /// Window captures move; the input log needs the content's on-screen rect.
    public func observeScreenRects(_ handler: @escaping @Sendable (String, CGRect) -> Void) {
        queue.sync { screenRectHandler = handler }
    }

    /// The project may be typed while recording; the value at stop is the one kept.
    public func setProject(_ project: SessionProject?) {
        queue.sync { manifest.project = project }
    }

    public func begin(epoch: CMTime, wallClock: Date? = nil) async throws {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            queue.async {
                do {
                    guard !self.epoch.isNumeric, !self.finishing else {
                        throw RecorderError.capture("El writer sólo puede iniciar una sesión.")
                    }
                    guard epoch.isNumeric else { throw RecorderError.capture("Reloj de captura inválido.") }
                    self.epoch = epoch; self.manifest.epoch = MediaTime(epoch)
                    if let wallClock {
                        let formatter = ISO8601DateFormatter()
                        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
                        self.manifest.epochWallClock = formatter.string(from: wallClock)
                    }
                    self.manifest.captureTimeZone = self.timeZone.identifier
                    self.manifest.status = .recording
                    try self.checkDisk(minimumBytes: 1_073_741_824)
                    // Screen writers start eagerly so computer audio arriving before the
                    // first frame still lands in screen.mov, all on the session epoch.
                    for track in self.manifest.tracks(of: .screen) {
                        self.screens[track.id] = try ScreenWriter(trackID: track.id,
                            url: self.sessionURL.appendingPathComponent(track.relativePath), preset: self.manifest.preset,
                            width: track.width ?? self.manifest.width, height: track.height ?? self.manifest.height,
                            embeddedAudio: track.id == "screen" ? self.embeddedAudio : nil, epoch: epoch)
                    }
                    try self.writeManifestNow()
                    self.accepting = true
                    continuation.resume()
                } catch {
                    for writer in self.screens.values { writer.cancel() }
                    self.screens.removeAll()
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    public func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        dispatchPrecondition(condition: .onQueue(queue))
        guard sampleBuffer.isValid, CMSampleBufferDataIsReady(sampleBuffer) else { return }
        guard accepting else {
            // The session is closed and its microphone still on: a note that outlives it, until it has its own.
            if type == .microphone, let microphoneTap, let clock = stream.synchronizationClock {
                microphoneTap(sampleBuffer, Self.hostTime(sampleBuffer, on: clock))
            }
            return
        }
        let kind: TrackKind
        var screenID = "screen"
        switch type {
        case .screen:
            guard let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
                  let info = attachments.first, let rawStatus = info[.status] as? Int,
                  let status = SCFrameStatus(rawValue: rawStatus) else { return }
            // Idle frames preserve the previous picture through timestamps. Never compress time.
            guard status == .complete, sampleBuffer.imageBuffer != nil else { return }
            kind = .screen
            screenID = routes[ObjectIdentifier(stream)] ?? "screen"
            if let handler = screenRectHandler, let value = info[.screenRect] as? NSDictionary,
               let rect = CGRect(dictionaryRepresentation: value), rect != lastScreenRects[screenID] {
                lastScreenRects[screenID] = rect
                handler(screenID, rect)
            }
        case .audio: kind = .systemAudio
        case .microphone: kind = .microphone
        @unknown default: return
        }
        guard let clock = stream.synchronizationClock else {
            if kind == .screen { fail("ScreenCaptureKit no entregó su reloj de sincronización.") }
            return
        }
        ingest(sampleBuffer, kind: kind, screenID: screenID, hostPTS: Self.hostTime(sampleBuffer, on: clock))
    }

    static func hostTime(_ sample: CMSampleBuffer, on clock: CMClock) -> CMTime {
        CMSyncConvertTime(CMSampleBufferGetPresentationTimeStamp(sample), from: clock, to: CMClockGetHostTimeClock())
    }

    /// Entry point for sources already on the host clock (Core Audio taps).
    public func appendHostClockAudio(_ sample: CMSampleBuffer, kind: TrackKind, hostPTS: CMTime) {
        let box = SampleBox(sample)
        queue.async { self.ingest(box.sample, kind: kind, screenID: "screen", hostPTS: hostPTS) }
    }

    /// Also used by deterministic media integration tests. The supplied timestamp
    /// must already be in the CoreMedia host clock domain.
    public func append(_ sample: CMSampleBuffer, kind: TrackKind, screen: String = "screen", hostPTS: CMTime) async throws {
        let box = SampleBox(sample)
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            queue.async {
                guard self.accepting else {
                    continuation.resume(throwing: RecorderError.capture(self.fatalError ?? "La sesión no está aceptando muestras.")); return
                }
                self.ingest(box.sample, kind: kind, screenID: screen, hostPTS: hostPTS)
                if let fatal = self.fatalError { continuation.resume(throwing: RecorderError.capture(fatal)) }
                else { continuation.resume() }
            }
        }
    }

    public func health() async -> CaptureProgress {
        await withCheckedContinuation { continuation in
            queue.async {
                let now = self.now()
                let elapsed = self.epoch.isNumeric ? max(0, CMTimeGetSeconds(now - self.epoch)) : 0
                if self.accepting {
                    self.watchSilence(.microphone, after: 8, now: now,
                        message: "El micrófono no entrega audio desde hace 8 s. La grabación de pantalla continúa.")
                    if self.systemAudioIsContinuous {
                        self.watchSilence(.systemAudio, after: 3, now: now,
                            message: "El audio de la computadora dejó de llegar (¿cambió la salida de audio?). La pantalla sigue grabando.")
                    }
                    if elapsed - self.lastCheckpoint >= 5 {
                        self.lastCheckpoint = elapsed
                        self.refreshManifest()
                        self.scheduleManifestWrite()
                    }
                    if elapsed - self.lastDiskCheck >= 2, !self.diskCheckInFlight {
                        self.lastDiskCheck = elapsed
                        self.scheduleDiskCheck()
                    }
                }
                let primary = self.screens["screen"]
                let progress = CaptureProgress(elapsedSeconds: elapsed,
                    videoSamples: primary?.acceptedSamples ?? 0, droppedVideoSamples: self.screens.values.reduce(0) { $0 + $1.droppedSamples },
                    microphoneReceived: self.received(.microphone), systemAudioReceived: self.received(.systemAudio),
                    microphoneLevel: self.peaks[.microphone] ?? 0, systemLevel: self.peaks[.systemAudio] ?? 0,
                    issues: self.issues)
                self.peaks.removeAll(keepingCapacity: true)
                continuation.resume(returning: progress)
            }
        }
    }

    public func seal() async {
        await withCheckedContinuation { continuation in
            queue.async { self.accepting = false; continuation.resume() }
        }
    }

    public func finish(at hostEnd: CMTime, failure: String? = nil, events: EventsSummary? = nil) async throws -> SessionManifest {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<SessionManifest, Error>) in
            queue.async {
                if let result = self.finalResult { continuation.resume(with: result); return }
                self.finishWaiters.append(continuation)
                guard !self.finishing else { return }
                self.finishing = true
                self.accepting = false
                self.errorHandler = nil; self.issueHandler = nil; self.screenRectHandler = nil
                self.manifest.status = .finalizing
                self.manifest.endedAt = Date()
                if self.epoch.isNumeric { self.manifest.duration = MediaTime(CMTimeMaximum(.zero, hostEnd - self.epoch)) }
                let outcome = FinishOutcome(failure ?? self.fatalError)
                self.refreshManifest()
                do { try self.writeManifestNow() } catch { outcome.problem = outcome.problem ?? error.localizedDescription }
                let group = DispatchGroup()
                // finishWriting callbacks may arrive on arbitrary queues. All mutations return to queue.
                for writer in self.screens.values {
                    group.enter()
                    writer.finish(at: hostEnd) { problem in
                        self.queue.async {
                            if let problem { outcome.problem = outcome.problem ?? problem }
                            group.leave()
                        }
                    }
                }
                for kind in Array(self.audio.keys) { self.closeAudio(kind, at: hostEnd) }
                for writer in self.closedAudio {
                    group.enter()
                    writer.closed.notify(queue: self.queue) { group.leave() }
                }
                group.notify(queue: self.queue) { self.completeRecording(outcome: outcome, events: events) }
            }
        }
    }

    // MARK: - Sample path (queue only)

    private func ingest(_ sample: CMSampleBuffer, kind: TrackKind, screenID: String, hostPTS: CMTime) {
        dispatchPrecondition(condition: .onQueue(queue))
        guard accepting, epoch.isNumeric, hostPTS.isNumeric else { return }
        // Startup buffers may precede the requested epoch. Do not shift their audio into the future.
        guard hostPTS >= epoch else { return }
        if kind == .screen {
            guard let writer = screens[screenID] else { return }
            do { try writer.appendVideo(sample, hostPTS: hostPTS) } catch { fail(error.localizedDescription) }
            reportDetachIfNeeded()
            return
        }
        guard manifest.tracks.contains(where: { $0.kind == kind }), !disabledAudio.contains(kind) else { return }
        if kind == .microphone { microphoneTap?(sample, hostPTS) }
        let voice = manifest.preset.voice
        if kind == .microphone { measureVoice(sample, channel: voice.channel) }
        let rawPeak = AudioLevel.peak(of: sample, channel: kind == .microphone ? voice.channel : nil)
        // The meter shows what mic.wav will contain: selected input, gain, limiter.
        let meter = kind == .microphone ? VoiceProcessor.meteredPeak(rawPeak, settings: voice) : rawPeak
        peaks[kind] = max(peaks[kind] ?? 0, meter)
        lastAudioHost[kind] = hostPTS
        silenceReported.remove(kind)
        if kind == .systemAudio, let primary = screens["screen"] {
            primary.appendAudio(sample, hostPTS: hostPTS)
            reportDetachIfNeeded()
        }
        appendIndependent(sample, kind: kind, hostPTS: hostPTS, peak: rawPeak)
    }

    /// Raw-signal thresholds for the activity spans: voice is louder than room noise
    /// on a close mic; computer audio counts anything clearly above digital silence.
    static func activityThreshold(_ kind: TrackKind) -> Double { kind == .microphone ? -45 : -50 }

    private func appendIndependent(_ sample: CMSampleBuffer, kind: TrackKind, hostPTS: CMTime, peak: Float) {
        do {
            if audio[kind] == nil {
                guard let track = manifest.tracks(of: kind).last else { return }
                audio[kind] = try AudioWriter(kind: kind, trackID: track.id,
                    url: sessionURL.appendingPathComponent(track.relativePath), firstSample: sample, epoch: epoch, queue: queue,
                    keepInput: kind == .microphone ? manifest.preset.microphoneBackupInput : nil)
            }
            try audio[kind]!.append(sample, hostPTS: hostPTS, peak: peak)
        } catch AudioWriter.Failure.formatChanged {
            rollSegment(kind, with: sample, hostPTS: hostPTS, peak: peak)
        } catch {
            degrade(kind, reason: error.localizedDescription)
        }
    }

    private func rollSegment(_ kind: TrackKind, with sample: CMSampleBuffer, hostPTS: CMTime, peak: Float) {
        let segments = manifest.tracks(of: kind).count
        guard segments < Self.maximumAudioSegments else {
            degrade(kind, reason: "Cambió demasiadas veces el formato \(Self.of(kind)); se cerró la pista."); return
        }
        // The same rate and channels in another packing is the same device: macOS may hand the first packet over as the
        // interface stores it and the rest packed. The file still needs its own segment, but nobody has to look at it.
        let sameDevice = audio[kind]?.matchesDevice(of: sample) ?? false
        if let previous = audio[kind] { closeAudio(kind, at: previous.lastEndPTS ?? hostPTS) }
        let track = manifest.addSegment(of: kind)
        if !sameDevice { report("Cambió el formato \(Self.of(kind)) (¿otro dispositivo?). Continúa en \(track.relativePath).") }
        do {
            audio[kind] = try AudioWriter(kind: kind, trackID: track.id,
                url: sessionURL.appendingPathComponent(track.relativePath), firstSample: sample, epoch: epoch, queue: queue,
                    keepInput: kind == .microphone ? manifest.preset.microphoneBackupInput : nil)
            try audio[kind]!.append(sample, hostPTS: hostPTS, peak: peak)
        } catch {
            degrade(kind, reason: error.localizedDescription)
        }
    }

    private func degrade(_ kind: TrackKind, reason: String) {
        guard !disabledAudio.contains(kind) else { return }
        disabledAudio.insert(kind)
        let id = audio[kind]?.trackID ?? manifest.tracks(of: kind).last?.id
        if let writer = audio[kind] { closeAudio(kind, at: writer.lastEndPTS ?? epoch) }
        if let id, let index = manifest.tracks.firstIndex(where: { $0.id == id }) { manifest.tracks[index].issue = reason }
        report("Se cerró \(Self.label(kind)): \(reason) La pantalla sigue grabando.")
    }

    private func closeAudio(_ kind: TrackKind, at end: CMTime) {
        guard let writer = audio.removeValue(forKey: kind) else { return }
        writer.close(at: end)
        closedAudio.append(writer)
    }

    private func reportDetachIfNeeded() {
        guard !reportedDetach, let reason = screens["screen"]?.audioDetachReason else { return }
        reportedDetach = true
        report("El audio dentro de screen.mov se pausó (\(reason)). Al detener se reconstruye desde sources/system.mov.")
    }

    private func watchSilence(_ kind: TrackKind, after seconds: Double, now: CMTime, message: String) {
        guard manifest.tracks.contains(where: { $0.kind == kind }), !disabledAudio.contains(kind),
              !silenceReported.contains(kind) else { return }
        let last = lastAudioHost[kind] ?? epoch
        if CMTimeGetSeconds(now - last) > seconds {
            silenceReported.insert(kind)
            report(message)
        }
    }

    private func received(_ kind: TrackKind) -> Bool {
        manifest.tracks(of: kind).contains { $0.acceptedSamples > 0 } || (audio[kind]?.acceptedSamples ?? 0) > 0
    }

    // MARK: - Finalization

    private func completeRecording(outcome: FinishOutcome, events: EventsSummary?) {
        dispatchPrecondition(condition: .onQueue(queue))
        refreshManifest()
        for writer in closedAudio {
            if let problem = writer.closeError, let index = manifest.tracks.firstIndex(where: { $0.id == writer.trackID }) {
                manifest.tracks[index].issue = manifest.tracks[index].issue ?? problem
                report("No se pudo cerrar \(writer.trackID): \(problem)")
            }
        }
        let preset = manifest.preset
        let screenTracks = manifest.tracks(of: .screen)
        if screenTracks.first?.acceptedSamples ?? 0 == 0 {
            outcome.problem = outcome.problem ?? "La captura no recibió cuadros de pantalla."
        }
        for track in screenTracks.dropFirst() where track.acceptedSamples == 0 {
            manifest.warnings.append("\(track.relativePath) no recibió cuadros; no se creó el archivo.")
        }
        let micSamples = manifest.tracks(of: .microphone).reduce(0) { $0 + $1.acceptedSamples }
        let systemSamples = manifest.tracks(of: .systemAudio).reduce(0) { $0 + $1.acceptedSamples }
        if preset.microphoneEnabled, micSamples == 0 {
            manifest.warnings.append("No se recibió audio del micrófono; no hay referencia de voz ni de sync.")
        }
        if preset.systemAudioEnabled, systemSamples == 0 {
            manifest.warnings.append("No se recibió audio de la computadora; el track no tiene archivo. No se fabricó silencio.")
        }
        if screenTracks.contains(where: { $0.droppedSamples > 0 }) {
            manifest.warnings.append("Se descartaron cuadros por saturación del codificador; consulta droppedSamples.")
        }
        for issue in issues where !manifest.warnings.contains(issue) { manifest.warnings.append(issue) }

        let primary = screens["screen"]
        let plan: SessionFinalizer.Plan
        if !preset.systemAudioEnabled { plan = .init(screenAudio: .notRequested) }
        else if systemSamples == 0 { plan = .init(screenAudio: .noSamples) }
        else if let primary, primary.audioDetachReason == nil, primary.embeddedAudioSamples > 0, primary.completed {
            plan = .init(screenAudio: .embedded)
        } else { plan = .init(screenAudio: .pending, rebuildScreenAudio: true) }
        if let events {
            var outputs = manifest.outputs ?? SessionOutputs()
            outputs.events = events.relativePath; outputs.eventCount = events.count
            manifest.outputs = outputs
        }
        do { try writeManifestNow() } catch { outcome.problem = outcome.problem ?? error.localizedDescription }
        let snapshot = manifest
        let problem = outcome.problem
        screens.removeAll(); audio.removeAll(); closedAudio.removeAll() // release frames, inputs, codec sessions
        let directory = sessionURL
        Task.detached(priority: .utility) {
            let result = await SessionFinalizer.run(directory: directory, manifest: snapshot, plan: plan, recordingFailed: problem != nil)
            self.queue.async {
                do {
                    for index in self.manifest.tracks.indices where result.compressedPaths.contains(self.manifest.tracks[index].relativePath) {
                        self.manifest.tracks[index].audioEncoding = "alac"
                    }
                    self.manifest.screenAudio = result.screenAudio
                    var outputs = self.manifest.outputs ?? SessionOutputs()
                    outputs.voice = result.voice; outputs.voiceRendering = result.voiceRendering
                    outputs.highlights = result.highlights
                    self.manifest.outputs = outputs
                    self.manifest.warnings.append(contentsOf: result.warnings)
                    self.manifest.failure = problem
                    if problem == nil {
                        // Last write: flush, rename to the contract name, then `completed` atomically.
                        let (url, final) = try self.ioQueue.sync {
                            try SessionFiles.complete(self.manifest, at: self.sessionURL, timeZone: self.timeZone)
                        }
                        self.manifest = final
                        self.urlLock.withLock { self.currentURL = url }
                    } else {
                        self.manifest.status = .interrupted
                        try self.manifest.validate()
                        try self.writeManifestNow()
                    }
                    self.complete(.success(self.manifest))
                } catch { self.complete(.failure(error)) }
            }
        }
    }

    private func complete(_ result: Result<SessionManifest, Error>) {
        finalResult = result
        let waiters = finishWaiters
        finishWaiters.removeAll()
        for waiter in waiters { waiter.resume(with: result) }
    }

    // MARK: - Manifest and storage

    private func refreshManifest() {
        for index in manifest.tracks.indices {
            let id = manifest.tracks[index].id
            let stats: TrackStats?
            if let writer = screens[id] {
                stats = writer.stats
                manifest.tracks[index].firstFrameHeld = writer.firstFrameHeld ? true : nil
            } else {
                stats = (audio.values.first { $0.trackID == id } ?? closedAudio.first { $0.trackID == id })?.stats
            }
            guard let stats else { continue }
            manifest.tracks[index].acceptedSamples = stats.accepted
            manifest.tracks[index].droppedSamples = stats.dropped
            if let first = stats.firstPTS { manifest.tracks[index].firstPTS = MediaTime(first - epoch) }
            if let end = stats.lastEndPTS { manifest.tracks[index].lastEndPTS = MediaTime(end - epoch) }
            if let rate = stats.sampleRate { manifest.tracks[index].sampleRate = rate }
            if let channels = stats.channels { manifest.tracks[index].channels = channels }
            manifest.tracks[index].inputs = stats.inputs
            manifest.tracks[index].deviceChannels = stats.deviceChannels
            manifest.tracks[index].gaps = stats.gaps.isEmpty ? nil : stats.gaps.map {
                TimeGap(start: MediaTime($0.start - epoch), end: MediaTime($0.end - epoch))
            }
            if let tracker = stats.activity {
                let ms = { (time: CMTime) in MediaTime(CMTimeConvertScale(time - self.epoch, timescale: 1000, method: .roundHalfAwayFromZero)) }
                manifest.tracks[index].activity = tracker.spans.map { TimeGap(start: ms($0.start), end: ms($0.end)) }
                    .filter { $0.end.value > $0.start.value }
                manifest.tracks[index].activityThresholdDB = tracker.thresholdDB
            }
        }
    }

    /// Serialized on ioQueue so later writes never overtake earlier ones.
    private func writeManifestNow() throws {
        let data = try AtomicJSON.encode(manifest)
        let url = sessionURL.appendingPathComponent("manifest.json")
        try ioQueue.sync { try AtomicJSON.write(data: data, to: url) }
    }

    private func scheduleManifestWrite() {
        let snapshot = manifest
        let url = sessionURL.appendingPathComponent("manifest.json")
        ioQueue.async {
            do { try AtomicJSON.write(snapshot, to: url) }
            catch {
                let message = "No se pudo actualizar el manifest: \(error.localizedDescription)"
                self.queue.async { self.fail(message) }
            }
        }
    }

    private func scheduleDiskCheck() {
        diskCheckInFlight = true
        ioQueue.async {
            let problem: String?
            do { try self.checkDisk(minimumBytes: 209_715_200); problem = nil } catch { problem = error.localizedDescription }
            self.queue.async {
                self.diskCheckInFlight = false
                if let problem { self.fail(problem) }
            }
        }
    }

    private func report(_ message: String) {
        issues.append(message)
        issueHandler?(message)
    }

    private func fail(_ message: String) {
        guard fatalError == nil else { return }
        fatalError = message; accepting = false
        errorHandler?(message)
    }

    private func checkDisk(minimumBytes: Int64) throws {
        if let available = try availableCapacity(sessionURL), available < minimumBytes {
            throw RecorderError.storage("Espacio insuficiente en el destino. Se necesita al menos \(minimumBytes / 1_048_576) MiB libres.")
        }
    }

    static func of(_ kind: TrackKind) -> String {
        switch kind {
        case .screen: "de la pantalla"
        case .systemAudio: "del audio de la computadora"
        case .microphone: "del micrófono"
        }
    }

    static func label(_ kind: TrackKind) -> String {
        switch kind {
        case .screen: "la pantalla"
        case .systemAudio: "el audio de la computadora"
        case .microphone: "el micrófono"
        }
    }
}

private final class SampleBox: @unchecked Sendable {
    let sample: CMSampleBuffer
    init(_ sample: CMSampleBuffer) { self.sample = sample }
}

/// Only read or mutated on MediaWriter.queue, including completion handlers.
private final class FinishOutcome: @unchecked Sendable {
    var problem: String?
    init(_ problem: String?) { self.problem = problem }
}

private struct TrackStats {
    var accepted = 0
    var dropped = 0
    var firstPTS: CMTime?
    var lastEndPTS: CMTime?
    var sampleRate: Double?
    var channels: UInt32?
    var inputs: [Int]?
    var deviceChannels: UInt32?
    var gaps: [(start: CMTime, end: CMTime)] = []
    var activity: ActivityTracker?
}

/// Spans where an audio track carries signal, from the per-buffer peaks the writer
/// already computes. A span closes after 300 ms below the threshold; blips under
/// 50 ms are dropped. Bounded so a pathological session cannot grow the manifest.
struct ActivityTracker {
    let thresholdDB: Double
    private let threshold: Float
    private static let hangover = CMTime(value: 3, timescale: 10)
    private static let minimum = CMTime(value: 5, timescale: 100)
    private static let maximumSpans = 20_000
    private var closed: [(start: CMTime, end: CMTime)] = []
    private var open: (start: CMTime, end: CMTime)?

    init(thresholdDB: Double) {
        self.thresholdDB = thresholdDB
        threshold = Float(pow(10, thresholdDB / 20))
    }

    mutating func add(start: CMTime, end: CMTime, peak: Float) {
        if let current = open, start - current.end > Self.hangover { close() }
        guard peak >= threshold else { return }
        if open == nil { open = (start, end) } else { open?.end = end }
    }

    mutating func close() {
        guard let current = open else { return }
        open = nil
        if current.end - current.start >= Self.minimum, closed.count < Self.maximumSpans { closed.append(current) }
    }

    var spans: [(start: CMTime, end: CMTime)] {
        guard let current = open, current.end - current.start >= Self.minimum else { return closed }
        return closed + [current]
    }
}

/// One screen movie: hardware video plus, for the primary screen, the computer audio
/// written live. All inputs share the session epoch as t=0.
private final class ScreenWriter: @unchecked Sendable {
    let trackID: String
    private let writer: AVAssetWriter
    private let video: AVAssetWriterInput
    private let audioInput: AVAssetWriterInput?
    private let url: URL
    private let epoch: CMTime
    private let frameDuration: CMTime
    private var lastSample: CMSampleBuffer?
    private var lastPTS: CMTime?
    private var lastAudioPTS: CMTime?
    private(set) var stats = TrackStats()
    private(set) var embeddedAudioSamples = 0
    private(set) var audioDetachReason: String?
    private(set) var firstFrameHeld = false
    private(set) var completed = false

    var acceptedSamples: Int { stats.accepted }
    var droppedSamples: Int { stats.dropped }

    init(trackID: String, url: URL, preset: RecordingPreset, width: Int, height: Int,
         embeddedAudio: EmbeddedAudioFormat?, epoch: CMTime) throws {
        self.trackID = trackID; self.url = url; self.epoch = epoch
        frameDuration = CMTime(value: 1, timescale: Int32(preset.framesPerSecond))
        writer = try AVAssetWriter(outputURL: url, fileType: .mov)
        writer.movieFragmentInterval = CMTime(seconds: 10, preferredTimescale: 600)
        writer.initialMovieFragmentInterval = CMTime(seconds: 1, preferredTimescale: 600)
        let settings: [String: Any] = [
            AVVideoCodecKey: preset.codec == .h264 ? AVVideoCodecType.h264 : AVVideoCodecType.hevc,
            AVVideoWidthKey: width, AVVideoHeightKey: height,
            // Require the media engine: a silent software fallback would burn CPU and drop frames.
            AVVideoEncoderSpecificationKey: [kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder as String: true],
            AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: preset.videoBitrateMbps * 1_000_000,
                AVVideoExpectedSourceFrameRateKey: preset.framesPerSecond,
                AVVideoMaxKeyFrameIntervalDurationKey: 2, AVVideoAllowFrameReorderingKey: false],
            AVVideoColorPropertiesKey: [AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
                AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2,
                AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2]
        ]
        guard writer.canApply(outputSettings: settings, forMediaType: .video) else {
            throw RecorderError.capture("El equipo no soporta \(preset.codec.rawValue.uppercased()) por hardware a \(width) × \(height).")
        }
        video = AVAssetWriterInput(mediaType: .video, outputSettings: settings)
        video.expectsMediaDataInRealTime = true
        guard writer.canAdd(video) else { throw RecorderError.capture("No se pudo crear el track de video.") }
        writer.add(video)
        if let embeddedAudio {
            let audioSettings: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: embeddedAudio.sampleRate,
                AVNumberOfChannelsKey: embeddedAudio.channels, AVLinearPCMBitDepthKey: 16,
                AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false]
            guard writer.canApply(outputSettings: audioSettings, forMediaType: .audio) else {
                throw RecorderError.capture("Formato de audio no soportado para screen.mov.")
            }
            let input = AVAssetWriterInput(mediaType: .audio, outputSettings: audioSettings)
            input.expectsMediaDataInRealTime = true
            guard writer.canAdd(input) else { throw RecorderError.capture("No se pudo crear la pista de audio de screen.mov.") }
            writer.add(input)
            audioInput = input
        } else { audioInput = nil }
        guard writer.startWriting() else {
            throw RecorderError.capture("No se pudo iniciar el codificador por hardware: \(writer.error?.localizedDescription ?? "error desconocido").")
        }
        writer.startSession(atSourceTime: epoch)
    }

    func appendVideo(_ sample: CMSampleBuffer, hostPTS: CMTime) throws {
        if let previous = lastPTS, hostPTS <= previous { stats.dropped += 1; return }
        guard writer.status == .writing else { throw writer.error ?? RecorderError.capture("El archivo de pantalla dejó de aceptar cuadros.") }
        guard video.isReadyForMoreMediaData else {
            stats.dropped += 1
            detachAudioIfStalling(now: hostPTS)
            return
        }
        var pts = hostPTS
        if stats.firstPTS == nil {
            stats.firstPTS = hostPTS
            // Hold the first picture from t=0 so the movie never opens on an empty edit.
            if hostPTS > epoch { pts = epoch; firstFrameHeld = true }
        }
        guard video.append(try retime(sample, to: pts)) else {
            throw writer.error ?? RecorderError.capture("Falló la escritura de \(trackID).")
        }
        stats.accepted += 1; lastPTS = hostPTS
        stats.lastEndPTS = hostPTS + frameDuration
        lastSample = sample
    }

    func appendAudio(_ sample: CMSampleBuffer, hostPTS: CMTime) {
        guard let audioInput, audioDetachReason == nil else { return }
        if let last = lastAudioPTS, hostPTS <= last { return }
        guard writer.status == .writing else { detachAudio("el archivo dejó de escribir"); return }
        guard audioInput.isReadyForMoreMediaData else { detachAudio("el codificador no aceptó audio a tiempo"); return }
        guard let retimed = try? retime(sample, to: hostPTS), audioInput.append(retimed) else {
            detachAudio("formato de audio incompatible"); return
        }
        embeddedAudioSamples += 1; lastAudioPTS = hostPTS
    }

    /// AVAssetWriter interleaves inputs. If computer audio stops arriving, the writer
    /// may hold video waiting for it. Finishing the audio input releases the video;
    /// the full audio is rebuilt from the independent track at stop.
    private func detachAudioIfStalling(now: CMTime) {
        guard audioInput != nil, audioDetachReason == nil else { return }
        let last = lastAudioPTS ?? epoch
        if CMTimeGetSeconds(now - last) > 1 { detachAudio("no llegaba audio y retenía el video") }
    }

    private func detachAudio(_ reason: String) {
        guard let audioInput, audioDetachReason == nil else { return }
        audioDetachReason = reason
        if writer.status == .writing { audioInput.markAsFinished() }
    }

    func finish(at end: CMTime, completion: @escaping @Sendable (String?) -> Void) {
        guard stats.accepted > 0 else {
            // No frame ever arrived: an empty movie is noise. The caller reports the failure.
            cancel(); completion(nil); return
        }
        guard writer.status == .writing else {
            completion(writer.error?.localizedDescription ?? "El archivo de pantalla dejó de aceptar cuadros."); return
        }
        var problem: String?
        if let audioInput, audioDetachReason == nil {
            if embeddedAudioSamples == 0 { audioDetachReason = "no llegó audio" }
            audioInput.markAsFinished()
        }
        // Sparse screen streams can go seconds without a new frame. Add a final
        // reference to the retained image; never renumber frames or collapse gaps.
        if let sample = lastSample, let lastPTS, end > lastPTS + frameDuration {
            let deadline = ProcessInfo.processInfo.systemUptime + 2
            while !video.isReadyForMoreMediaData && writer.status == .writing && ProcessInfo.processInfo.systemUptime < deadline {
                Thread.sleep(forTimeInterval: 0.005)
            }
            if video.isReadyForMoreMediaData, let tail = try? retime(sample, to: end - frameDuration), video.append(tail) {
                stats.lastEndPTS = end
            } else { problem = "El codificador no pudo guardar el cuadro final." }
        }
        lastSample = nil
        writer.endSession(atSourceTime: end)
        video.markAsFinished()
        let tailProblem = problem
        writer.finishWriting { [self] in
            if writer.status == .completed { completed = true; completion(tailProblem) }
            else { completion(writer.error?.localizedDescription ?? "No se pudo cerrar \(trackID).") }
        }
    }

    func cancel() {
        if writer.status == .writing { writer.cancelWriting() }
        try? FileManager.default.removeItem(at: url)
    }
}

/// One independent audio file segment (PCM 16-bit, device-native rate; every channel, or only
/// `keepInput` as mono when the microphone backup keeps just the voice input).
private final class AudioWriter: @unchecked Sendable {
    enum Failure: LocalizedError {
        case formatChanged, outOfOrder, saturated, writer(String)
        var errorDescription: String? {
            switch self {
            case .formatChanged: "El formato de audio cambió."
            case .outOfOrder: "Timestamps de audio fuera de orden."
            case .saturated: "Saturación al escribir audio; no se descartó audio en silencio."
            case .writer(let message): message
            }
        }
    }

    let kind: TrackKind
    let trackID: String
    let closed = DispatchGroup()
    private(set) var closeError: String?
    private let writer: AVAssetWriter
    private let input: AVAssetWriterInput
    /// The device's format: a change still rolls a new segment, even when only one input is kept.
    private let format: CMFormatDescription
    private let extractor: ChannelExtractor?
    private let url: URL
    private let queue: DispatchQueue
    private var lastPTS: CMTime?
    private(set) var stats = TrackStats()

    var acceptedSamples: Int { stats.accepted }
    var lastEndPTS: CMTime? { stats.lastEndPTS }
    /// Gaps shorter than this are buffer jitter, not missing audio.
    private static let gapThreshold = CMTime(value: 1, timescale: 10)

    init(kind: TrackKind, trackID: String, url: URL, firstSample: CMSampleBuffer, epoch: CMTime, queue: DispatchQueue,
         keepInput: Int? = nil) throws {
        self.kind = kind; self.trackID = trackID; self.url = url; self.queue = queue
        guard let format = firstSample.formatDescription,
              let device = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee,
              device.mSampleRate > 0, device.mChannelsPerFrame > 0 else {
            throw RecorderError.capture("Formato de audio inválido.")
        }
        self.format = format
        // Keep one input only when there is more than one and the layout is one we can split;
        // otherwise the file keeps everything, as before.
        extractor = keepInput.flatMap { device.mChannelsPerFrame > 1 ? ChannelExtractor(device, channel: $0) : nil }
        let asbd = extractor?.output ?? device
        stats.sampleRate = asbd.mSampleRate; stats.channels = asbd.mChannelsPerFrame
        if let extractor { stats.inputs = [extractor.channel]; stats.deviceChannels = device.mChannelsPerFrame }
        stats.activity = ActivityTracker(thresholdDB: MediaWriter.activityThreshold(kind))
        writer = try AVAssetWriter(outputURL: url, fileType: .mov)
        writer.movieFragmentInterval = CMTime(seconds: 10, preferredTimescale: 600)
        writer.initialMovieFragmentInterval = CMTime(seconds: 1, preferredTimescale: 600)
        var settings: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: asbd.mSampleRate,
            AVNumberOfChannelsKey: Int(asbd.mChannelsPerFrame), AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false]
        // More than two channels (multi-input interfaces) must declare a layout.
        if let layout = discreteChannelLayout(Int(asbd.mChannelsPerFrame)) { settings[AVChannelLayoutKey] = layout }
        guard writer.canApply(outputSettings: settings, forMediaType: .audio) else {
            throw RecorderError.capture("El equipo no soporta la configuración de \(trackID) (\(asbd.mChannelsPerFrame) canales).")
        }
        input = AVAssetWriterInput(mediaType: .audio, outputSettings: settings, sourceFormatHint: extractor?.format ?? format)
        input.expectsMediaDataInRealTime = true
        guard writer.canAdd(input) else { throw RecorderError.capture("No se pudo crear el track \(trackID).") }
        writer.add(input)
        guard writer.startWriting() else { throw writer.error ?? RecorderError.capture("No se pudo iniciar \(trackID).") }
        writer.startSession(atSourceTime: epoch)
    }

    /// Whether `sample` has the rate and the channels of this file's device, however its bytes are packed.
    func matchesDevice(of sample: CMSampleBuffer) -> Bool {
        guard let mine = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee,
              let other = sample.formatDescription.flatMap({ CMAudioFormatDescriptionGetStreamBasicDescription($0)?.pointee }) else { return false }
        return mine.mSampleRate == other.mSampleRate && mine.mChannelsPerFrame == other.mChannelsPerFrame
    }

    func append(_ sample: CMSampleBuffer, hostPTS: CMTime, peak: Float) throws {
        guard let current = sample.formatDescription, CMFormatDescriptionEqual(format, otherFormatDescription: current) else {
            throw Failure.formatChanged
        }
        if let previous = lastPTS, hostPTS <= previous { throw Failure.outOfOrder }
        guard writer.status == .writing else { throw Failure.writer(writer.error?.localizedDescription ?? "El archivo dejó de aceptar audio.") }
        guard input.isReadyForMoreMediaData else { throw Failure.saturated }
        if let end = stats.lastEndPTS, hostPTS - end > Self.gapThreshold { stats.gaps.append((end, hostPTS)) }
        let written = try extractor?.extract(sample) ?? sample
        guard input.append(try retime(written, to: hostPTS)) else {
            throw Failure.writer(writer.error?.localizedDescription ?? "Falló la escritura de \(trackID).")
        }
        if stats.firstPTS == nil { stats.firstPTS = hostPTS }
        stats.accepted += 1; lastPTS = hostPTS
        let duration = CMSampleBufferGetDuration(sample)
        let end = hostPTS + (duration.isNumeric && duration > .zero ? duration : .zero)
        stats.lastEndPTS = end
        stats.activity?.add(start: hostPTS, end: end, peak: peak)
    }

    func close(at end: CMTime) {
        stats.activity?.close()
        closed.enter()
        guard stats.accepted > 0, writer.status == .writing else {
            if stats.accepted == 0 { if writer.status == .writing { writer.cancelWriting() }; try? FileManager.default.removeItem(at: url) }
            else { closeError = writer.error?.localizedDescription ?? "El archivo dejó de aceptar audio." }
            closed.leave(); return
        }
        writer.endSession(atSourceTime: max(end, stats.firstPTS ?? end))
        input.markAsFinished()
        writer.finishWriting { [self] in
            queue.async { [self] in
                if writer.status != .completed { closeError = writer.error?.localizedDescription ?? "No se pudo cerrar \(trackID)." }
                closed.leave()
            }
        }
    }
}

/// Copies one input of a multi-channel PCM buffer into a mono buffer of the same sample type
/// and timing. Float32 and Int16, interleaved or not; anything else is not split (nil).
struct ChannelExtractor {
    let channel: Int
    let output: AudioStreamBasicDescription
    let format: CMAudioFormatDescription
    private let channels: Int
    private let bytes: Int

    init?(_ device: AudioStreamBasicDescription, channel requested: Int) {
        let isFloat = device.mFormatFlags & kAudioFormatFlagIsFloat != 0
        guard device.mFormatID == kAudioFormatLinearPCM, device.mChannelsPerFrame > 1, requested >= 0,
              device.mFormatFlags & kAudioFormatFlagIsBigEndian == 0,
              (isFloat && device.mBitsPerChannel == 32) || (!isFloat && device.mBitsPerChannel == 16) else { return nil }
        channels = Int(device.mChannelsPerFrame)
        channel = min(requested, channels - 1)
        bytes = Int(device.mBitsPerChannel / 8)
        var mono = AudioStreamBasicDescription(mSampleRate: device.mSampleRate, mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: (isFloat ? kAudioFormatFlagIsFloat : kAudioFormatFlagIsSignedInteger) | kAudioFormatFlagIsPacked,
            mBytesPerPacket: UInt32(bytes), mFramesPerPacket: 1, mBytesPerFrame: UInt32(bytes), mChannelsPerFrame: 1,
            mBitsPerChannel: device.mBitsPerChannel, mReserved: 0)
        var description: CMAudioFormatDescription?
        guard CMAudioFormatDescriptionCreate(allocator: kCFAllocatorDefault, asbd: &mono, layoutSize: 0, layout: nil,
            magicCookieSize: 0, magicCookie: nil, extensions: nil, formatDescriptionOut: &description) == noErr,
              let description else { return nil }
        output = mono; format = description
    }

    func extract(_ sample: CMSampleBuffer) throws -> CMSampleBuffer {
        let frames = CMSampleBufferGetNumSamples(sample)
        var size = 0
        guard frames > 0, CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample, bufferListSizeNeededOut: &size,
            bufferListOut: nil, bufferListSize: 0, blockBufferAllocator: nil, blockBufferMemoryAllocator: nil, flags: 0,
            blockBufferOut: nil) == noErr, size > 0 else { throw RecorderError.capture("No se pudo leer el audio del micrófono.") }
        let raw = UnsafeMutableRawPointer.allocate(byteCount: size, alignment: 16)
        defer { raw.deallocate() }
        let list = raw.bindMemory(to: AudioBufferList.self, capacity: 1)
        var retained: CMBlockBuffer?
        guard CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample, bufferListSizeNeededOut: nil, bufferListOut: list,
            bufferListSize: size, blockBufferAllocator: nil, blockBufferMemoryAllocator: nil,
            flags: kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment, blockBufferOut: &retained) == noErr else {
            throw RecorderError.capture("No se pudo leer el audio del micrófono.")
        }
        let buffers = UnsafeMutableAudioBufferListPointer(list)
        let interleaved = buffers.count == 1
        guard interleaved || buffers.count == channels else { throw RecorderError.capture("Disposición de canales inesperada.") }
        let source = buffers[interleaved ? 0 : channel]
        let stride = interleaved ? channels : 1
        guard let data = source.mData, Int(source.mDataByteSize) >= ((frames - 1) * stride + (interleaved ? channel : 0) + 1) * bytes else {
            throw RecorderError.capture("Audio del micrófono incompleto.")
        }
        let length = frames * bytes
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(allocator: kCFAllocatorDefault, memoryBlock: nil, blockLength: length,
            blockAllocator: kCFAllocatorDefault, customBlockSource: nil, offsetToData: 0, dataLength: length,
            flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block) == noErr, let block else {
            throw RecorderError.capture("Sin memoria para el audio del micrófono.")
        }
        var destination: UnsafeMutablePointer<CChar>?
        guard CMBlockBufferGetDataPointer(block, atOffset: 0, lengthAtOffsetOut: nil, totalLengthOut: nil,
            dataPointerOut: &destination) == noErr, let destination else { throw RecorderError.capture("Sin memoria para el audio del micrófono.") }
        let offset = interleaved ? channel : 0
        if bytes == 4 {
            let input = data.assumingMemoryBound(to: Float.self), out = UnsafeMutableRawPointer(destination).assumingMemoryBound(to: Float.self)
            for frame in 0..<frames { out[frame] = input[frame * stride + offset] }
        } else {
            let input = data.assumingMemoryBound(to: Int16.self), out = UnsafeMutableRawPointer(destination).assumingMemoryBound(to: Int16.self)
            for frame in 0..<frames { out[frame] = input[frame * stride + offset] }
        }
        var result: CMSampleBuffer?
        guard CMAudioSampleBufferCreateReadyWithPacketDescriptions(allocator: kCFAllocatorDefault, dataBuffer: block,
            formatDescription: format, sampleCount: frames, presentationTimeStamp: sample.presentationTimeStamp,
            packetDescriptions: nil, sampleBufferOut: &result) == noErr, let result else {
            throw RecorderError.capture("No se pudo preparar el audio del micrófono.")
        }
        return result
    }
}

enum AudioLevel {
    /// Peak magnitude 0...1 of a PCM buffer (Float32 or Int16), optionally of one
    /// channel (clamped to the channels present). Cheap: one strided pass.
    static func peak(of sample: CMSampleBuffer, channel: Int? = nil) -> Float {
        guard let format = sample.formatDescription,
              let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee,
              asbd.mFormatID == kAudioFormatLinearPCM, asbd.mChannelsPerFrame > 0 else { return 0 }
        var size = 0
        guard CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample, bufferListSizeNeededOut: &size, bufferListOut: nil,
            bufferListSize: 0, blockBufferAllocator: nil, blockBufferMemoryAllocator: nil, flags: 0, blockBufferOut: nil) == noErr,
            size > 0 else { return 0 }
        let raw = UnsafeMutableRawPointer.allocate(byteCount: size, alignment: 16)
        defer { raw.deallocate() }
        let list = raw.bindMemory(to: AudioBufferList.self, capacity: 1)
        var block: CMBlockBuffer?
        guard CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample, bufferListSizeNeededOut: nil, bufferListOut: list,
            bufferListSize: size, blockBufferAllocator: nil, blockBufferMemoryAllocator: nil,
            flags: kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment, blockBufferOut: &block) == noErr else { return 0 }
        let isFloat = asbd.mFormatFlags & kAudioFormatFlagIsFloat != 0
        let buffers = UnsafeMutableAudioBufferListPointer(list)
        let channels = Int(asbd.mChannelsPerFrame)
        let interleaved = buffers.count == 1 && channels > 1
        var peak: Float = 0
        for (index, buffer) in buffers.enumerated() {
            if let channel, !interleaved, index != min(channel, buffers.count - 1) { continue }
            guard let data = buffer.mData else { continue }
            let stride = interleaved && channel != nil ? channels : 1
            let offset = interleaved ? min(channel ?? 0, channels - 1) : 0
            if isFloat, asbd.mBitsPerChannel == 32 {
                let count = Int(buffer.mDataByteSize) / 4
                var value: Float = 0
                vDSP_maxmgv(data.assumingMemoryBound(to: Float.self) + (stride > 1 ? offset : 0), stride,
                            &value, vDSP_Length(stride > 1 ? count / stride : count))
                peak = max(peak, value)
            } else if !isFloat, asbd.mBitsPerChannel == 16 {
                let count = Int(buffer.mDataByteSize) / 2
                let samples = data.assumingMemoryBound(to: Int16.self)
                var maximum: Int32 = 0
                var position = stride > 1 ? offset : 0
                while position < count { maximum = max(maximum, abs(Int32(samples[position]))); position += stride }
                peak = max(peak, Float(maximum) / 32768)
            }
        }
        return min(1, peak)
    }
}

/// AudioChannelLayout data for N discrete channels; nil for mono/stereo, which need none.
func discreteChannelLayout(_ channels: Int) -> Data? {
    guard channels > 2 else { return nil }
    var layout = AudioChannelLayout()
    layout.mChannelLayoutTag = kAudioChannelLayoutTag_DiscreteInOrder | UInt32(channels)
    return Data(bytes: &layout, count: MemoryLayout<AudioChannelLayout>.size)
}

func retime(_ sample: CMSampleBuffer, to pts: CMTime) throws -> CMSampleBuffer {
    var count = 0
    var status = CMSampleBufferGetSampleTimingInfoArray(sample, entryCount: 0, arrayToFill: nil, entriesNeededOut: &count)
    guard status == noErr, count > 0 else { throw RecorderError.capture("No se pudo leer el tiempo de la muestra.") }
    var timings = [CMSampleTimingInfo](repeating: CMSampleTimingInfo(), count: count)
    status = CMSampleBufferGetSampleTimingInfoArray(sample, entryCount: count, arrayToFill: &timings, entriesNeededOut: &count)
    guard status == noErr else { throw RecorderError.capture("Timing inválido.") }
    let delta = pts - CMSampleBufferGetPresentationTimeStamp(sample)
    for index in timings.indices {
        timings[index].presentationTimeStamp = timings[index].presentationTimeStamp + delta
        if timings[index].decodeTimeStamp.isNumeric { timings[index].decodeTimeStamp = timings[index].decodeTimeStamp + delta }
    }
    var result: CMSampleBuffer?
    status = CMSampleBufferCreateCopyWithNewTiming(allocator: kCFAllocatorDefault, sampleBuffer: sample,
        sampleTimingEntryCount: count, sampleTimingArray: &timings, sampleBufferOut: &result)
    guard status == noErr, let result else { throw RecorderError.capture("No se pudo convertir el timestamp de la muestra.") }
    return result
}
