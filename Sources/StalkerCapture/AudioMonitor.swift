import AVFoundation
import ScreenCaptureKit
import StalkerCore

/// Levels, a short listening test and optional live listening for Settings. It runs
/// only while the Settings window is visible and never while recording. The voice
/// goes through the same `VoiceProcessor` as mic.wav, so the preview is the result.
public final class AudioMonitor: NSObject, AVCaptureAudioDataOutputSampleBufferDelegate, SCStreamOutput, @unchecked Sendable {
    public struct Levels: Sendable {
        public var microphone: Float?
        public var system: Float?
        public init(microphone: Float?, system: Float?) { self.microphone = microphone; self.system = system }
    }

    public struct TestResult: Sendable {
        /// Peak of the processed voice that was played back.
        public var microphonePeak: Float?
        public var systemPeak: Float?
        /// Speech level of the selected input before gain.
        public var speechDB: Double?
        /// Gain that would bring that speech to the preset's target level.
        public var suggestedGainDB: Double?
        /// Gain applied to the playback (manual value or, in auto, the suggestion).
        public var appliedGainDB: Double
    }

    // Everything below is confined to `queue`, except the capture objects owned by start/stop on main.
    private let queue = DispatchQueue(label: "app.stalker.monitor", qos: .userInitiated)
    private let onLevels: @Sendable (Levels) -> Void
    private var session: AVCaptureSession?
    private var stream: SCStream?
    private var tap: SystemAudioTap?
    private var voice = VoiceProcessing()
    private var processor: VoiceProcessor?
    private var micRate: Double = 0
    private var micPeak: Float = 0
    private var systemPeak: Float = 0
    private var micActive = false
    private var systemActive = false
    private var lastPublish = 0.0
    private var capture: Capture?
    private var listener: LiveListener?
    private var listening = false

    private struct Capture {
        var rawVoice: [Float] = []
        var voiceRate: Double = 48_000
        var system: [AVAudioPCMBuffer] = []
        var systemPeak: Float = 0
    }

    public init(onLevels: @escaping @Sendable (Levels) -> Void) { self.onLevels = onLevels }

    /// Returns human-readable reasons for sources that could not be monitored.
    @MainActor
    public func start(preset: RecordingPreset) async -> [String] {
        stop()
        var notes: [String] = []
        let voice = preset.voice
        queue.sync { self.voice = voice; processor = nil; micRate = 0 }
        if preset.microphoneEnabled {
            var authorized = AVCaptureDevice.authorizationStatus(for: .audio) == .authorized
            if AVCaptureDevice.authorizationStatus(for: .audio) == .notDetermined {
                authorized = await AVCaptureDevice.requestAccess(for: .audio)
            }
            let device = preset.microphoneDeviceID.flatMap(AVCaptureDevice.init(uniqueID:)) ?? AVCaptureDevice.default(for: .audio)
            if !authorized { notes.append("Sin permiso de micrófono.") }
            else if let device, let input = try? AVCaptureDeviceInput(device: device) {
                let session = AVCaptureSession()
                let output = AVCaptureAudioDataOutput()
                // Float32 planar with the device's own rate and channels: one buffer per input.
                output.audioSettings = [AVFormatIDKey: kAudioFormatLinearPCM, AVLinearPCMBitDepthKey: 32,
                                        AVLinearPCMIsFloatKey: true, AVLinearPCMIsNonInterleaved: true]
                output.setSampleBufferDelegate(self, queue: queue)
                if session.canAddInput(input), session.canAddOutput(output) {
                    session.addInput(input); session.addOutput(output)
                    queue.sync { micActive = true }
                    self.session = session
                    let box = SessionBox(session)
                    queue.async { box.session.startRunning() }
                }
            } else { notes.append("El micrófono elegido no está conectado.") }
        }
        if preset.systemAudioEnabled {
            if preset.systemAudioScope == .all {
                if CGPreflightScreenCaptureAccess() {
                    do { try await startSystemStream() } catch { notes.append("Audio de la computadora: \(error.localizedDescription)") }
                } else { notes.append("Autoriza Grabación de pantalla para medir el audio de la computadora.") }
            } else {
                do {
                    let tap = try SystemAudioTap(scope: preset.systemAudioScope, bundleIDs: preset.systemAudioBundleIDs) { [weak self] sample, _ in
                        guard let self else { return }
                        let box = MonitorSample(sample)
                        self.queue.async { self.consume(box.sample, system: true) }
                    }
                    try tap.start()
                    self.tap = tap
                    queue.sync { systemActive = true }
                } catch { notes.append("Audio por app: \(error.localizedDescription)") }
            }
        }
        return notes
    }

    @MainActor
    public func stop() {
        if let session { let box = SessionBox(session); queue.async { box.session.stopRunning() } }
        session = nil
        if let stream { Task { try? await stream.stopCapture() } }
        stream = nil
        tap?.stop(); tap = nil
        queue.sync {
            micActive = false; systemActive = false; capture = nil; micPeak = 0; systemPeak = 0
            listener?.stop(); listener = nil; listening = false
        }
    }

    /// Applies new channel/gain/limiter settings without reopening devices,
    /// so the meter and live listening follow the slider immediately.
    public func update(voice: VoiceProcessing) {
        queue.async { self.voice = voice; self.processor = nil }
    }

    /// Plays the processed voice live (use headphones). Never available while recording.
    public func setListening(_ enabled: Bool) {
        queue.async {
            self.listening = enabled
            if !enabled { self.listener?.stop(); self.listener = nil }
        }
    }

    /// Records `seconds` of each active source in memory, then plays the processed
    /// voice followed by the computer audio. Temporary files are deleted afterwards.
    public func test(seconds: Double = 3) async -> TestResult {
        queue.sync { capture = Capture() }
        try? await Task.sleep(for: .seconds(seconds))
        let (taken, voice, micOn, systemOn) = queue.sync { () -> (Capture?, VoiceProcessing, Bool, Bool) in
            defer { capture = nil }
            return (capture, self.voice, micActive, systemActive)
        }
        guard let taken else { return TestResult(appliedGainDB: 0) }
        var analyzer = VoiceLevelAnalyzer(sampleRate: taken.voiceRate)
        analyzer.add(taken.rawVoice)
        let speech = analyzer.speechLevelDB
        let suggested = speech.map { _ in VoiceLevelAnalyzer.gain(speechDB: speech, targetDB: voice.targetDB) }
        let applied: Double = switch voice.level {
        case .off: 0
        case .manual: voice.gainDB
        case .auto: suggested ?? 0
        }
        var processed = taken.rawVoice
        if voice.isActive { VoiceProcessor(settings: voice, sampleRate: taken.voiceRate, gainDB: applied).process(&processed) }
        let voicePeak = processed.reduce(Float(0)) { max($0, abs($1)) }
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-test-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        var files: [URL] = []
        if micOn, !processed.isEmpty, let url = try? Self.writeMono(processed, rate: taken.voiceRate, to: directory.appendingPathComponent("voice.caf")) {
            files.append(url)
        }
        let systemURL = directory.appendingPathComponent("system.caf")
        if systemOn, !taken.system.isEmpty, (try? Self.write(taken.system, to: systemURL)) == true { files.append(systemURL) }
        for url in files {
            guard let player = try? AVAudioPlayer(contentsOf: url) else { continue }
            player.play()
            try? await Task.sleep(for: .seconds(player.duration + 0.2))
            player.stop()
        }
        return TestResult(microphonePeak: micOn ? voicePeak : nil, systemPeak: systemOn ? taken.systemPeak : nil,
                          speechDB: speech, suggestedGainDB: suggested, appliedGainDB: applied)
    }

    // MARK: - Callbacks (queue)

    public func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        consume(sampleBuffer, system: false)
    }

    public func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio else { return }
        consume(sampleBuffer, system: true)
    }

    private func consume(_ sample: CMSampleBuffer, system: Bool) {
        dispatchPrecondition(condition: .onQueue(queue))
        if system {
            let peak = AudioLevel.peak(of: sample)
            systemPeak = max(systemPeak, peak)
            if var current = capture, let copy = Self.copy(sample) {
                current.system.append(copy); current.systemPeak = max(current.systemPeak, peak)
                capture = current
            }
        } else if let buffer = Self.copy(sample), buffer.floatChannelData != nil {
            let rate = buffer.format.sampleRate
            if processor == nil || rate != micRate {
                micRate = rate
                // Auto picks its gain at stop; live it previews unity gain plus limiter.
                processor = VoiceProcessor(settings: voice, sampleRate: rate, gainDB: voice.level == .manual ? voice.gainDB : 0)
            }
            let raw = VoiceProcessor.mono(buffer, channel: voice.channel)
            if capture != nil { capture?.rawVoice.append(contentsOf: raw); capture?.voiceRate = rate }
            var processed = raw
            if voice.isActive { processor?.process(&processed) }
            micPeak = max(micPeak, processed.reduce(Float(0)) { max($0, abs($1)) })
            if listening {
                if listener == nil { listener = LiveListener(sampleRate: rate) }
                listener?.play(processed)
            }
        }
        let now = ProcessInfo.processInfo.systemUptime
        guard now - lastPublish >= 1.0 / 15 else { return }
        lastPublish = now
        let levels = Levels(microphone: micActive ? micPeak : nil, system: systemActive ? systemPeak : nil)
        micPeak = 0; systemPeak = 0
        onLevels(levels)
    }

    @MainActor
    private func startSystemStream() async throws {
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        guard let display = content.displays.first(where: { $0.displayID == CGMainDisplayID() }) ?? content.displays.first else {
            throw RecorderError.capture("No hay pantalla disponible.")
        }
        let own = content.applications.filter { $0.bundleIdentifier == Bundle.main.bundleIdentifier }
        let filter = SCContentFilter(display: display, excludingApplications: own, exceptingWindows: [])
        let configuration = SCStreamConfiguration()
        configuration.width = 2; configuration.height = 2; configuration.queueDepth = 3
        configuration.minimumFrameInterval = CMTime(seconds: 1, preferredTimescale: 600)
        configuration.capturesAudio = true; configuration.excludesCurrentProcessAudio = true
        configuration.sampleRate = 48_000; configuration.channelCount = 2
        let stream = SCStream(filter: filter, configuration: configuration, delegate: nil)
        try stream.addStreamOutput(self, type: .audio, sampleHandlerQueue: queue)
        try await stream.startCapture()
        self.stream = stream
        queue.sync { systemActive = true }
    }

    /// Deep copy so capture pools are never held for the duration of the test.
    static func copy(_ sample: CMSampleBuffer) -> AVAudioPCMBuffer? {
        guard let description = sample.formatDescription, let format = pcmFormat(for: description) else { return nil }
        let frames = AVAudioFrameCount(CMSampleBufferGetNumSamples(sample))
        guard frames > 0, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames) else { return nil }
        buffer.frameLength = frames
        guard CMSampleBufferCopyPCMDataIntoAudioBufferList(sample, at: 0, frameCount: Int32(frames),
                                                           into: buffer.mutableAudioBufferList) == noErr else { return nil }
        return buffer
    }

    /// `AVAudioFormat(cmAudioFormatDescription:)` yields nil for more than two channels
    /// without a channel layout (multi-input interfaces such as a Komplete Audio 6)
    /// and Swift would pass that nil on. Declare discrete channels explicitly instead.
    static func pcmFormat(for description: CMAudioFormatDescription) -> AVAudioFormat? {
        guard var asbd = CMAudioFormatDescriptionGetStreamBasicDescription(description)?.pointee,
              asbd.mFormatID == kAudioFormatLinearPCM, asbd.mChannelsPerFrame > 0, asbd.mSampleRate > 0 else { return nil }
        if asbd.mChannelsPerFrame <= 2 { return AVAudioFormat(streamDescription: &asbd) }
        guard let layout = AVAudioChannelLayout(layoutTag: kAudioChannelLayoutTag_DiscreteInOrder | asbd.mChannelsPerFrame) else { return nil }
        return AVAudioFormat(streamDescription: &asbd, channelLayout: layout)
    }

    private static func write(_ buffers: [AVAudioPCMBuffer], to url: URL) throws -> Bool {
        guard let format = buffers.first?.format else { return false }
        let file = try AVAudioFile(forWriting: url, settings: format.settings, commonFormat: format.commonFormat, interleaved: format.isInterleaved)
        for buffer in buffers where buffer.format == format { try file.write(from: buffer) }
        file.close()
        return true
    }

    private static func writeMono(_ samples: [Float], rate: Double, to url: URL) throws -> URL {
        guard let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1),
              let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)),
              let data = buffer.floatChannelData else { throw RecorderError.capture("No se pudo preparar la prueba.") }
        buffer.frameLength = AVAudioFrameCount(samples.count)
        samples.withUnsafeBufferPointer { data[0].update(from: $0.baseAddress!, count: samples.count) }
        let file = try AVAudioFile(forWriting: url, settings: format.settings)
        try file.write(from: buffer)
        file.close()
        return url
    }
}

/// Plays processed mono buffers as they arrive. Drops audio instead of building
/// latency when more than ~10 buffers are waiting.
private final class LiveListener: @unchecked Sendable {
    private let engine = AVAudioEngine()
    private let player = AVAudioPlayerNode()
    private let format: AVAudioFormat
    private let lock = NSLock()
    private var pending = 0

    init?(sampleRate: Double) {
        guard let format = AVAudioFormat(standardFormatWithSampleRate: sampleRate, channels: 1) else { return nil }
        self.format = format
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
        do { try engine.start() } catch { return nil }
        player.play()
    }

    func play(_ samples: [Float]) {
        guard !samples.isEmpty, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)),
              let data = buffer.floatChannelData else { return }
        lock.lock(); defer { lock.unlock() }
        guard pending < 10 else { return }
        buffer.frameLength = AVAudioFrameCount(samples.count)
        samples.withUnsafeBufferPointer { data[0].update(from: $0.baseAddress!, count: samples.count) }
        pending += 1
        player.scheduleBuffer(buffer) { [weak self] in
            guard let self else { return }
            self.lock.lock(); self.pending -= 1; self.lock.unlock()
        }
    }

    func stop() {
        player.stop()
        engine.stop()
    }
}

final class SessionBox: @unchecked Sendable {
    let session: AVCaptureSession
    init(_ session: AVCaptureSession) { self.session = session }
}

private final class MonitorSample: @unchecked Sendable {
    let sample: CMSampleBuffer
    init(_ sample: CMSampleBuffer) { self.sample = sample }
}
