import AVFoundation
import CoreMedia
import Foundation
import Nu9veJSON
import Nu9veSpeech
import DevyatCore

/// Takes the microphone of one voice note (N0). The voice is the preset's selected input (or its downmix), kept raw
/// in `capture.f32` while the note runs: every buffer reaches the disk at once, so a note cut by a quit or a crash
/// is finished at the next launch (`NoteAudio.render`). The same buffers go, live, to the speech engine.
///
/// Two sources: its own `AVCaptureSession` on the preset's microphone, or the microphone of the session being
/// recorded (`CaptureEngine.tapMicrophone`), so a note never opens a second capture while devyat records.
public final class NoteRecorder: NSObject, AVCaptureAudioDataOutputSampleBufferDelegate, @unchecked Sendable {
    public let folder: URL
    /// Mono Float32 buffers of the voice, for `NoteTranscriber`. Ends with the note.
    public let speech: AsyncStream<SpeechAudio>
    /// Called once, on the note's queue, with the host time (ns) of the first sample of a note taken from the
    /// session. Set it before the note starts.
    public var onFirstHost: (@Sendable (Int64) -> Void)?

    // Everything below is confined to `queue`, except `session`, owned by start/stop on the main actor.
    private let queue = DispatchQueue(label: "app.devyat.note", qos: .userInitiated)
    private let reader = FloatReader()
    private let voice: VoiceProcessing
    private let live: AsyncStream<SpeechAudio>.Continuation
    private var handle: FileHandle?
    private var rate: Double = 0
    private var frames: Int64 = 0
    private var firstHostNS: Int64?
    private var failure: String?
    private var finished = false
    private var session: AVCaptureSession?
    /// Host time (ns) where the audio taken from the session ends.
    private var takenUntilNS: Int64?
    private var handover = Handover.none
    /// The clock of the note's own microphone.
    private var ownClock: CMClock?
    private let levelLock = NSLock()
    private var lastLevel: Float = -120
    private var loudest: Float = -120

    /// The voice's level in dBFS (RMS of the last buffer, before the gain), for the note's waveform. Any thread.
    public var level: Float { levelLock.withLock { lastLevel } }
    /// The loudest buffer so far (RMS in dBFS, before the gain); −120 before the first. For the microphone check
    /// (`NoteSignal.check`). Any thread.
    public var peakLevel: Float { levelLock.withLock { loudest } }

    public init(folder: URL, voice: VoiceProcessing) {
        self.folder = folder
        self.voice = voice
        (speech, live) = AsyncStream<SpeechAudio>.makeStream(bufferingPolicy: .unbounded)
    }

    /// The input a note records with: its name, and whether it is the system's because the preset's is not there.
    public struct Input: Sendable, Equatable {
        public var name: String
        public var fellBack: Bool
    }

    /// The passage from the session's microphone to the note's own.
    private enum Handover {
        case none
        /// Its own microphone is opening: what it hears waits until it meets what the session gave. `forced`: the
        /// session gives no more, and what is missing in between is silence.
        case waiting([Heard], forced: Bool)
        case done
    }

    private struct Heard {
        var samples: [Float]
        let rate: Double
        let hostNS: Int64
    }

    /// The session is ending and the note is not: opens its own microphone and goes on from the last sample the session
    /// gave, with nothing missing nor twice. Keep the session's coming (`consume`) until this returns.
    @MainActor
    @discardableResult
    public func takeOver(deviceID: String?, patience: Duration = .seconds(2)) async throws -> Input {
        let rate = awaitOwn()
        let input: Input
        do { input = try await startOwn(deviceID: deviceID, rate: rate > 0 ? rate : nil) } catch {
            queue.sync { handover = .none }
            throw error
        }
        let deadline = ContinuousClock.now + patience
        while ContinuousClock.now < deadline {
            if queue.sync(execute: { if case .done = handover { true } else { finished } }) { return input }
            try? await Task.sleep(for: .milliseconds(10))
        }
        stopWaiting()
        return input
    }

    /// Its own microphone is about to open; the rate of the note so far, 0 without one.
    func awaitOwn() -> Double { queue.sync { handover = .waiting([], forced: false); return rate } }

    /// The session gives no more.
    func stopWaiting() {
        queue.sync {
            if case .waiting(let heard, _) = handover { handover = .waiting(heard, forced: true); meet() }
        }
    }

    /// For the tests, what the own microphone delivers.
    func deliverOwn(_ given: AVAudioPCMBuffer, hostNS: Int64) { queue.sync { hearOwn(given, hostNS: hostNS) } }

    /// A buffer of the note's own microphone; while it takes over, it waits. On `queue`.
    private func hearOwn(_ given: AVAudioPCMBuffer, hostNS: Int64?) {
        guard case .waiting(var heard, let forced) = handover else { take(given, hostNS: nil); return }
        guard let hostNS, let mono = mono(given) else { return }
        heard.append(Heard(samples: mono, rate: given.format.sampleRate, hostNS: hostNS))
        handover = .waiting(heard, forced: forced)
        meet()
    }

    /// Joins both microphones as soon as one reaches the other.
    private func meet() {
        guard case .waiting(let heard, let forced) = handover, let first = heard.first else { return }
        if let until = takenUntilNS {
            guard first.hostNS <= until || forced else { return }
            let last = heard[heard.count - 1]
            guard last.hostNS + Int64(Double(last.samples.count) / last.rate * 1e9) > until else { return }
            if first.hostNS > until {
                write([Float](repeating: 0, count: Int((Double(first.hostNS - until) / 1e9 * first.rate).rounded())), rate: first.rate, hostNS: nil)
            }
        }
        handover = .done
        for piece in heard {
            let repeated = takenUntilNS.map { Int((Double($0 - piece.hostNS) / 1e9 * piece.rate).rounded()) } ?? 0
            guard repeated < piece.samples.count else { continue }
            write(Array(piece.samples.dropFirst(max(0, repeated))), rate: piece.rate, hostNS: nil)
        }
    }

    /// Opens the preset's microphone (or the default one) for this note, at `rate` when the note already has one.
    @MainActor
    @discardableResult
    public func startOwn(deviceID: String?, rate: Double? = nil) async throws -> Input {
        var authorized = AVCaptureDevice.authorizationStatus(for: .audio) == .authorized
        if AVCaptureDevice.authorizationStatus(for: .audio) == .notDetermined {
            authorized = await AVCaptureDevice.requestAccess(for: .audio)
        }
        guard authorized else { throw RecorderError.capture("Falta el permiso del micrófono.") }
        let chosen = deviceID.flatMap(AVCaptureDevice.init(uniqueID:))
        guard let device = chosen ?? AVCaptureDevice.default(for: .audio) else {
            throw RecorderError.capture("No hay micrófono conectado.")
        }
        let input = try AVCaptureDeviceInput(device: device)
        let session = AVCaptureSession()
        let output = AVCaptureAudioDataOutput()
        // Float32 planar at the device's own rate and channels, as the Settings monitor.
        var settings: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM, AVLinearPCMBitDepthKey: 32,
                                       AVLinearPCMIsFloatKey: true, AVLinearPCMIsNonInterleaved: true]
        if let rate { settings[AVSampleRateKey] = rate }
        output.audioSettings = settings
        output.setSampleBufferDelegate(self, queue: queue)
        guard session.canAddInput(input), session.canAddOutput(output) else {
            throw RecorderError.capture("No se pudo abrir el micrófono para la nota.")
        }
        session.addInput(input); session.addOutput(output)
        self.session = session
        let clock = session.synchronizationClock
        queue.async { self.ownClock = clock }
        let box = SessionBox(session)
        queue.async { box.session.startRunning() }
        return Input(name: device.localizedName, fellBack: deviceID != nil && chosen == nil)
    }

    /// Whether the machine has any input at all.
    public static var hasInput: Bool { AVCaptureDevice.default(for: .audio) != nil }

    public func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        dispatchPrecondition(condition: .onQueue(queue))
        // Only a note during a session is placed on the session's clock; this one stands alone.
        guard let buffer = AudioMonitor.copy(sampleBuffer) else { return }
        hearOwn(buffer, hostNS: Self.nanoseconds(MediaWriter.hostTime(sampleBuffer, on: ownClock ?? CMClockGetHostTimeClock())))
    }

    /// A microphone buffer of the session being recorded, with its host time. Any thread: copied here, then
    /// written on the note's own queue.
    public func consume(_ sample: CMSampleBuffer, hostPTS: CMTime) {
        guard let buffer = AudioMonitor.copy(sample) else { return }
        let box = BufferBox(buffer)
        let hostNS = Self.nanoseconds(hostPTS)
        queue.async {
            // Its own microphone already took over.
            if case .done = self.handover { return }
            self.take(box.buffer, hostNS: hostNS)
            if let hostNS, !self.finished {
                self.takenUntilNS = hostNS + Int64(Double(box.buffer.frameLength) / box.buffer.format.sampleRate * 1e9)
            }
            self.meet()
        }
    }

    private func mono(_ given: AVAudioPCMBuffer) -> [Float]? {
        guard let buffer = reader.float(given) else {
            failure = "El micrófono entrega un formato que la nota no sabe leer (\(given.format.channelCount) canales)."
            return nil
        }
        return VoiceProcessor.mono(buffer, channel: voice.channel)
    }

    private func take(_ given: AVAudioPCMBuffer, hostNS: Int64?) {
        guard !finished, failure == nil, let samples = mono(given) else { return }
        write(samples, rate: given.format.sampleRate, hostNS: hostNS)
    }

    private func write(_ samples: [Float], rate given: Double, hostNS: Int64?) {
        guard !finished, failure == nil, !samples.isEmpty else { return }
        let rms = Self.rmsDB(samples)
        levelLock.withLock { lastLevel = rms; loudest = max(loudest, rms) }
        do {
            if handle == nil {
                rate = given
                firstHostNS = hostNS
                if let hostNS { onFirstHost?(hostNS) }
                try NoteAudio.writeInfo(NoteAudio.Info(sampleRate: rate, voice: voice), to: folder)
                let url = folder.appendingPathComponent(VoiceNotes.captureName)
                FileManager.default.createFile(atPath: url.path, contents: nil, attributes: [.posixPermissions: 0o600])
                handle = try FileHandle(forWritingTo: url)
            }
            // One rate per note: a device that changes rate mid-note ends what is kept there.
            guard given == rate else { failure = "El micrófono cambió de formato."; return }
            try samples.withUnsafeBufferPointer { try handle?.write(contentsOf: Data(buffer: $0)) }
            frames += Int64(samples.count)
        } catch {
            failure = error.localizedDescription
            return
        }
        guard let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1, interleaved: false),
              let mono = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)) else { return }
        mono.frameLength = AVAudioFrameCount(samples.count)
        samples.withUnsafeBufferPointer { mono.floatChannelData![0].update(from: $0.baseAddress!, count: samples.count) }
        live.yield(SpeechAudio(mono))
    }

    /// RMS of the samples in dBFS; silence is -120.
    public static func rmsDB(_ samples: [Float]) -> Float {
        guard !samples.isEmpty else { return -120 }
        var sum: Float = 0
        for sample in samples { sum += sample * sample }
        let rms = (sum / Float(samples.count)).squareRoot()
        return rms > 0 ? max(-120, 20 * log10(rms)) : -120
    }

    /// What the note captured.
    public struct Taken: Sendable {
        public var frames: Int64
        public var sampleRate: Double
        /// Host time of the first sample, in ns (the recording clock of nu9ve-recording-v1 §5).
        public var firstHostNS: Int64?
        public var failure: String?
        /// The loudest buffer (RMS in dBFS, before the gain); −120 without audio.
        public var peakDB: Float = -120
        public var duration: Double { sampleRate > 0 ? Double(frames) / sampleRate : 0 }
    }

    /// Stops the microphone, closes the raw file and ends the live buffers.
    @MainActor
    public func finish() async -> Taken {
        if let session {
            let box = SessionBox(session)
            await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
                queue.async { box.session.stopRunning(); done.resume() }
            }
        }
        session = nil
        return await withCheckedContinuation { (done: CheckedContinuation<Taken, Never>) in
            queue.async {
                // Stopped while its own microphone was taking over: what it had heard counts.
                if case .waiting(let heard, _) = self.handover { self.handover = .waiting(heard, forced: true); self.meet() }
                self.finished = true
                try? self.handle?.synchronize()
                try? self.handle?.close()
                self.handle = nil
                self.live.finish()
                done.resume(returning: Taken(frames: self.frames, sampleRate: self.rate, firstHostNS: self.firstHostNS,
                                             failure: self.failure, peakDB: self.peakLevel))
            }
        }
    }

    static func nanoseconds(_ time: CMTime) -> Int64? {
        guard time.isNumeric else { return nil }
        return time.convertScale(1_000_000_000, method: .roundTowardZero).value
    }
}

/// The one buffer of a `convert` call and whether the converter took it.
private final class Given: @unchecked Sendable {
    let buffer: AVAudioPCMBuffer
    var done = false
    init(_ buffer: AVAudioPCMBuffer) { self.buffer = buffer }
}

private struct BufferBox: @unchecked Sendable {
    let buffer: AVAudioPCMBuffer
    init(_ buffer: AVAudioPCMBuffer) { self.buffer = buffer }
}

/// From the raw capture of a note to its `audio.m4a`: the same `VoiceProcessor` as mic.wav (auto level measured
/// over the whole note first, then gain and limiter), encoded as AAC.
public enum NoteAudio {
    /// What `capture.f32` needs to be read back: its rate and the voice settings of the note.
    public struct Info: Codable, Equatable, Sendable {
        public var sampleRate: Double
        public var voice: VoiceProcessing
    }

    static func writeInfo(_ info: Info, to folder: URL) throws {
        let url = folder.appendingPathComponent(VoiceNotes.captureInfoName)
        try JSONEncoder().encode(info).write(to: url, options: .atomic)
    }

    /// Whether `folder` has a capture to render.
    public static func hasCapture(_ folder: URL) -> Bool {
        FileManager.default.fileExists(atPath: folder.appendingPathComponent(VoiceNotes.captureInfoName).path)
            && FileManager.default.fileExists(atPath: folder.appendingPathComponent(VoiceNotes.captureName).path)
    }

    /// What the first pass over a capture finds: its length, the gain of auto level, and the RMS of every 50 ms window
    /// for the silence at its ends (`SilenceTrim`).
    public struct Analysis: Sendable {
        public var frames: Int64
        public var sampleRate: Double
        public var gainDB: Double
        public var windowsDB: [Float]
        public var duration: Double { sampleRate > 0 ? Double(frames) / sampleRate : 0 }
        /// The loudest window, in dBFS.
        public var peakDB: Float { windowsDB.max() ?? -120 }
        /// Whether the note rose over its own noise anywhere: a voice, or something like it.
        public var activity: Bool { SilenceTrim.activity(windowsDB) }
        /// The frames to keep with the silence of the ends cut, or nil to keep them all.
        public var trimmed: Range<Int64>? { SilenceTrim.plan(windowsDB: windowsDB, sampleRate: sampleRate, frames: frames) }
    }

    /// What `audio.m4a` became: its length and how much of the start was cut (0 when nothing was).
    public struct Rendered: Sendable, Equatable {
        public var duration: Double
        public var offset: Double
        public var trimmed: Bool { offset > 0 || cutEnd }
        public var cutEnd = false
    }

    /// Reads the capture once: length, auto level and the windows' levels.
    public static func analyze(_ folder: URL) throws -> Analysis {
        let info = try JSONDecoder().decode(Info.self, from: Data(contentsOf: folder.appendingPathComponent(VoiceNotes.captureInfoName)))
        let rate = info.sampleRate
        guard rate > 0 else { throw RecorderError.capture("La nota no tiene formato de audio.") }
        let voice = info.voice
        // Auto level needs the whole note first: one constant gain, no pumping (as mic.wav).
        var total: Int64 = 0
        var analyzer = VoiceLevelAnalyzer(sampleRate: rate)
        let window = max(1, Int((rate * SilenceTrim.window).rounded()))
        var windows: [Float] = []
        var sum: Float = 0
        var count = 0
        try forEachChunk(folder.appendingPathComponent(VoiceNotes.captureName)) { samples in
            total += Int64(samples.count)
            if voice.level == .auto { analyzer.add(samples) }
            for sample in samples {
                sum += sample * sample; count += 1
                if count == window {
                    let rms = (sum / Float(count)).squareRoot()
                    windows.append(rms > 0 ? max(-120, 20 * log10(rms)) : -120)
                    sum = 0; count = 0
                }
            }
        }
        if count > 0 {
            let rms = (sum / Float(count)).squareRoot()
            windows.append(rms > 0 ? max(-120, 20 * log10(rms)) : -120)
        }
        let gainDB = voice.level == .auto
            ? VoiceLevelAnalyzer.gain(speechDB: analyzer.speechLevelDB, targetDB: voice.targetDB)
            : (voice.level == .manual ? voice.gainDB : 0)
        return Analysis(frames: total, sampleRate: rate, gainDB: gainDB, windowsDB: windows)
    }

    /// Writes `audio.m4a` from the capture and removes the capture. Returns the duration in seconds.
    @discardableResult
    public static func render(_ folder: URL) throws -> Double {
        try render(folder, analysis: analyze(folder), keep: nil).duration
    }

    /// `render` with the silence of the ends cut, or whole when the cut fails: the capture is still there then.
    public static func render(_ folder: URL, analysis: Analysis, trimming keep: Range<Int64>?) throws -> Rendered {
        if let keep, let done = try? render(folder, analysis: analysis, keep: keep) { return done }
        return try render(folder, analysis: analysis, keep: nil)
    }

    /// Writes `audio.m4a` from the capture, only the frames of `keep` when given, and removes the capture.
    @discardableResult
    public static func render(_ folder: URL, analysis: Analysis, keep: Range<Int64>?) throws -> Rendered {
        let info = try JSONDecoder().decode(Info.self, from: Data(contentsOf: folder.appendingPathComponent(VoiceNotes.captureInfoName)))
        let raw = folder.appendingPathComponent(VoiceNotes.captureName)
        let rate = info.sampleRate
        guard rate > 0 else { throw RecorderError.capture("La nota no tiene formato de audio.") }
        guard analysis.frames > 0 else { throw RecorderError.capture("La nota no tiene audio.") }
        let voice = info.voice
        let processor = voice.isActive ? VoiceProcessor(settings: voice, sampleRate: rate, gainDB: analysis.gainDB) : nil
        let lower = min(max(0, keep?.lowerBound ?? 0), analysis.frames)
        let range = lower..<max(lower, min(analysis.frames, keep?.upperBound ?? analysis.frames))
        guard !range.isEmpty else { throw RecorderError.capture("La parte de la nota que se guarda está vacía.") }

        // AAC at 48 kHz and 96 kbit/s, whatever the device's rate (a headset's 16 or 24 kHz, an interface's 96 kHz):
        // resampled once, with state across chunks.
        let outputRate = 48_000.0
        guard let input = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1, interleaved: false),
              let output = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: outputRate, channels: 1, interleaved: false)
        else { throw RecorderError.capture("Formato de audio no válido.") }
        let converter = outputRate == rate ? nil : AVAudioConverter(from: input, to: output)
        let temporary = folder.appendingPathComponent("audio.part.m4a")
        try? FileManager.default.removeItem(at: temporary)
        do {
            let file = try AVAudioFile(forWriting: temporary, settings: [
                AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: outputRate, AVNumberOfChannelsKey: 1,
                AVEncoderBitRateKey: 96_000,
            ], commonFormat: .pcmFormatFloat32, interleaved: false)
            var position: Int64 = 0
            try forEachChunk(raw) { chunk in
                let from = position, to = position + Int64(chunk.count)
                position = to
                let lower = max(from, range.lowerBound), upper = min(to, range.upperBound)
                guard upper > lower else { return }
                var samples = lower == from && upper == to ? chunk : Array(chunk[Int(lower - from)..<Int(upper - from)])
                processor?.process(&samples)
                guard let buffer = AVAudioPCMBuffer(pcmFormat: input, frameCapacity: AVAudioFrameCount(samples.count)) else { return }
                buffer.frameLength = AVAudioFrameCount(samples.count)
                samples.withUnsafeBufferPointer { buffer.floatChannelData![0].update(from: $0.baseAddress!, count: samples.count) }
                if let converter {
                    if let converted = convert(buffer, with: converter, to: output) { try file.write(from: converted) }
                } else {
                    try file.write(from: buffer)
                }
            }
        }
        let audio = folder.appendingPathComponent(VoiceNotes.audioName)
        try? FileManager.default.removeItem(at: audio)
        try FileManager.default.moveItem(at: temporary, to: audio)
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: audio.path)
        try? FileManager.default.removeItem(at: raw)
        try? FileManager.default.removeItem(at: folder.appendingPathComponent(VoiceNotes.captureInfoName))
        return Rendered(duration: Double(range.count) / rate, offset: Double(range.lowerBound) / rate,
                        cutEnd: range.upperBound < analysis.frames)
    }

    /// One buffer through `converter`, which keeps its state between buffers so the resampling has no seams.
    static func convert(_ buffer: AVAudioPCMBuffer, with converter: AVAudioConverter, to format: AVAudioFormat) -> AVAudioPCMBuffer? {
        let capacity = AVAudioFrameCount((Double(buffer.frameLength) * format.sampleRate / buffer.format.sampleRate).rounded(.up)) + 1
        guard let output = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: capacity) else { return nil }
        // The converter calls back synchronously, within `convert`: the buffer never leaves this call.
        let given = Given(buffer)
        var error: NSError?
        let status = converter.convert(to: output, error: &error) { _, status in
            if given.done { status.pointee = .noDataNow; return nil }
            given.done = true
            status.pointee = .haveData
            return given.buffer
        }
        return status == .error || output.frameLength == 0 ? nil : output
    }

    /// The raw capture in chunks of about a second at 48 kHz. A last partial sample (a write cut by a crash) is left out.
    static func forEachChunk(_ url: URL, _ body: ([Float]) throws -> Void) throws {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        let size = MemoryLayout<Float>.size
        var pending = Data()
        while let data = try handle.read(upToCount: 48_000 * size), !data.isEmpty {
            pending.append(data)
            let whole = pending.count / size * size
            guard whole > 0 else { continue }
            let samples = pending.prefix(whole).withUnsafeBytes { Array($0.bindMemory(to: Float.self)) }
            pending = Data(pending.dropFirst(whole))
            try body(samples)
        }
    }
}

/// Live transcription of a note (N1): `AppleSpeechEngine` with `SpeechSession` of `Nu9veSpeech`, fed by the
/// note's buffers. In macOS 15 the engine is not there and the note is saved without a transcript.
public final class NoteTranscriber: @unchecked Sendable {
    public static var isAvailable: Bool { AppleSpeechEngine.isAvailable }

    private let engine = AppleSpeechEngine()
    private var task: Task<SpeechSession, any Error>?
    private let lock = NSLock()
    private var partialText = ""

    public init() {}

    /// The text heard so far: the finals and the utterance in progress.
    public var partial: String { lock.withLock { partialText } }

    /// Starts listening to `input` in the language of the `speech.language` setting (`es`, `auto`, `en-US`); the
    /// engine passes it through `SpeechLanguage.candidates`.
    public func start(_ input: SpeechInput, setting: String, epochUS: @escaping @Sendable () -> Int64? = { nil },
                      onPartial: (@Sendable (String) -> Void)? = nil) {
        let engine = engine
        task = Task { [weak self] in
            let language = try await engine.prepare(language: setting)
            var session = SpeechSession(provider: engine.provider, model: engine.model, revision: engine.revision,
                                        language: language, epochUS: nil)
            var finals: [String] = []
            var current = ""
            for try await event in engine.transcribe(input, language: language) {
                _ = session.apply(event)
                switch event {
                case .partial(_, let text, _): current = text
                case .final(_, let text, _, _, _): finals.append(text); current = ""
                }
                let shown = (finals + [current]).filter { !$0.isEmpty }.joined(separator: " ")
                self?.lock.withLock { self?.partialText = shown }
                onPartial?(shown)
            }
            return SpeechSession(provider: session.provider, model: session.model, revision: session.revision,
                                 language: session.language, epochUS: epochUS()).replaying(session)
        }
    }

    /// The transcript in normal form once the input has ended, or the error; nil past `timeout`.
    public func finish(duration: Double, timeout: Duration = .seconds(45)) async -> Result<JSONValue, any Error>? {
        guard let task else { return nil }
        let outcome = await withTaskGroup(of: Result<SpeechSession, any Error>?.self) { group in
            group.addTask { await task.result }
            group.addTask { try? await Task.sleep(for: timeout); return nil }
            let first = await group.next() ?? nil
            group.cancelAll()
            return first
        }
        guard let outcome else { task.cancel(); return nil }
        return outcome.map { $0.transcript(duration: duration) }
    }

    public func cancel() { task?.cancel() }
}

extension SpeechSession {
    /// This session with the finals of `other`, for a session whose `epochUS` is known only at the end.
    func replaying(_ other: SpeechSession) -> SpeechSession {
        var copy = self
        for final in other.finals {
            _ = copy.apply(.final(u: final.u, text: final.text, start: final.start, end: final.end, words: final.words))
        }
        return copy
    }
}
