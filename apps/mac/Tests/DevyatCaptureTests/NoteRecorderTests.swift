import AVFoundation
import CoreMedia
import Foundation
import Nu9veItems
import Nu9veJSON
import Nu9veSpeech
import Nu9veTranscript
import Testing
@testable import DevyatCapture
@testable import DevyatCore

private func temporaryFolder() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("devyat-note-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

/// A sample buffer as a session's microphone hands it over, from a PCM buffer of any format.
private func sampleBuffer(_ buffer: AVAudioPCMBuffer, at pts: CMTime) throws -> CMSampleBuffer {
    var timing = CMSampleTimingInfo(duration: CMTime(value: 1, timescale: CMTimeScale(buffer.format.sampleRate)),
                                    presentationTimeStamp: pts, decodeTimeStamp: .invalid)
    var sample: CMSampleBuffer?
    #expect(CMSampleBufferCreate(allocator: kCFAllocatorDefault, dataBuffer: nil, dataReady: false, makeDataReadyCallback: nil,
                                 refcon: nil, formatDescription: buffer.format.formatDescription,
                                 sampleCount: CMItemCount(buffer.frameLength), sampleTimingEntryCount: 1, sampleTimingArray: &timing,
                                 sampleSizeEntryCount: 0, sampleSizeArray: nil, sampleBufferOut: &sample) == noErr)
    let made = try #require(sample)
    #expect(CMSampleBufferSetDataBufferFromAudioBufferList(made, blockBufferAllocator: kCFAllocatorDefault,
                                                           blockBufferMemoryAllocator: kCFAllocatorDefault, flags: 0,
                                                           bufferList: buffer.audioBufferList) == noErr)
    return made
}

/// 100 ms of a stereo Int16 tone, the right channel silent, as an interface may deliver it.
private func toneBuffer(sampleRate: Double = 48_000, frequency: Double = 440) throws -> AVAudioPCMBuffer {
    let format = try #require(AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: sampleRate, channels: 2, interleaved: true))
    let frames = AVAudioFrameCount(sampleRate / 10)
    let buffer = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames))
    buffer.frameLength = frames
    let data = try #require(buffer.int16ChannelData)
    for index in 0..<Int(frames) {
        data[0][index * 2] = Int16(sin(2 * .pi * frequency * Double(index) / sampleRate) * 0.4 * 32767)
        data[0][index * 2 + 1] = 0
    }
    return buffer
}

/// 100 ms of six Int32 inputs, the tone on input 3 alone: a Komplete Audio 6 in a session.
private func sixInputBuffer(sampleRate: Double = 48_000) throws -> AVAudioPCMBuffer {
    let layout = try #require(AVAudioChannelLayout(layoutTag: kAudioChannelLayoutTag_DiscreteInOrder | 6))
    let format = AVAudioFormat(commonFormat: .pcmFormatInt32, sampleRate: sampleRate, interleaved: true, channelLayout: layout)
    let frames = AVAudioFrameCount(sampleRate / 10)
    let buffer = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames))
    buffer.frameLength = frames
    let data = try #require(buffer.int32ChannelData)
    for index in 0..<Int(frames) {
        for channel in 0..<6 { data[0][index * 6 + channel] = 0 }
        data[0][index * 6 + 2] = Int32(sin(2 * .pi * 440 * Double(index) / sampleRate) * 0.4 * Double(Int32.max))
    }
    return buffer
}

@Suite struct NoteRecorderTests {
    @Test func aNoteFromTheSessionMicrophoneKeepsTheInputItsPresetChoseAndBecomesAAC() async throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        // Input 1 alone, as mic.wav would take it.
        let recorder = NoteRecorder(folder: folder, voice: VoiceProcessing(channel: 0, level: .manual, gainDB: 3))
        let first = FirstHostBox()
        recorder.onFirstHost = { first.set($0) }
        for index in 0..<10 {
            recorder.consume(try sampleBuffer(try toneBuffer(), at: CMTime(value: Int64(1_000 + index * 100), timescale: 1_000)),
                             hostPTS: CMTime(value: Int64(1_000 + index * 100), timescale: 1_000))
        }
        let taken = await recorder.finish()
        #expect(taken.frames == 48_000 && taken.sampleRate == 48_000 && taken.failure == nil)
        #expect(taken.firstHostNS == 1_000_000_000 && first.value == 1_000_000_000)
        #expect(NoteAudio.hasCapture(folder))

        // The live buffers for the engine: mono Float32, all of them, then the end.
        var live = 0
        for await audio in recorder.speech {
            #expect(audio.buffer.format.channelCount == 1 && audio.buffer.format.commonFormat == .pcmFormatFloat32)
            live += Int(audio.buffer.frameLength)
        }
        #expect(live == 48_000)

        let duration = try NoteAudio.render(folder)
        #expect(abs(duration - 1) < 0.001)
        #expect(!NoteAudio.hasCapture(folder), "the raw capture goes once the audio is written")
        let file = try AVAudioFile(forReading: folder.appendingPathComponent("audio.m4a"))
        #expect(file.fileFormat.settings[AVFormatIDKey] as? UInt32 == kAudioFormatMPEG4AAC)
        #expect(file.fileFormat.channelCount == 1 && file.fileFormat.sampleRate == 48_000)
        #expect(abs(Double(file.length) / file.fileFormat.sampleRate - 1) < 0.05)
        let mode = try FileManager.default.attributesOfItem(atPath: folder.appendingPathComponent("audio.m4a").path)[.posixPermissions] as? Int
        #expect(mode == 0o600)
    }

    /// Mono Float32 that counts its own samples from `start` (s), so a cut or a repeat shows; one step is 2⁻²⁰.
    private func counting(from start: Double, seconds: Double = 0.1) throws -> AVAudioPCMBuffer {
        let format = try #require(AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 1, interleaved: false))
        let frames = Int((seconds * 48_000).rounded()), base = Int((start * 48_000).rounded())
        let buffer = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames)))
        buffer.frameLength = AVAudioFrameCount(frames)
        for index in 0..<frames { buffer.floatChannelData![0][index] = Float(base + index) / 1_048_576 }
        return buffer
    }

    /// A recording that ends in the middle of a note: `session` and `own` are the starts of the 100 ms each microphone
    /// gives, in the order they arrive.
    private func note(_ arrivals: [(own: Bool, start: Double)], sessionDies: Bool = false) async throws -> [Int] {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        let recorder = NoteRecorder(folder: folder, voice: VoiceProcessing(channel: nil, level: .manual, gainDB: 0))
        func session(_ start: Double) throws {
            let at = CMTime(value: Int64((start * 48_000).rounded()), timescale: 48_000)
            recorder.consume(try sampleBuffer(try counting(from: start), at: at), hostPTS: at)
        }
        for index in 0..<5 { try session(Double(index) / 10) }
        #expect(recorder.awaitOwn() == 48_000)
        for (own, start) in arrivals {
            if own { recorder.deliverOwn(try counting(from: start), hostNS: Int64((start * 1e9).rounded())) } else { try session(start) }
        }
        if sessionDies { recorder.stopWaiting() }
        let taken = await recorder.finish()
        #expect(taken.failure == nil)
        let data = try Data(contentsOf: folder.appendingPathComponent(VoiceNotes.captureName))
        return data.withUnsafeBytes { $0.bindMemory(to: Float.self).map { Int(($0 * 1_048_576).rounded()) } }
    }

    @Test func aNoteOutlivesItsRecordingWithoutACutOrARepeat() async throws {
        // Its own microphone starts behind the session's last sample: only the new part counts.
        let behind = try await note([(true, 0.42), (true, 0.52), (true, 0.62)])
        #expect(behind.count == Int(0.72 * 48_000))
        #expect(behind.elementsEqual(0..<behind.count))
        // Ahead of it: it waits for the session to get there, and what the session gives after that is not heard twice.
        let ahead = try await note([(true, 0.55), (false, 0.5), (false, 0.6), (true, 0.65)])
        #expect(ahead.count == Int(0.75 * 48_000))
        #expect(ahead.elementsEqual(0..<ahead.count))
    }

    @Test func aRecordingThatDiesLeavesSilenceAndNotAShorterNote() async throws {
        let heard = try await note([(true, 0.7)], sessionDies: true)
        #expect(heard.count == Int(0.8 * 48_000))
        #expect(heard[..<24_000].elementsEqual(0..<24_000) && heard[24_000..<33_600].allSatisfy { $0 == 0 })
        #expect(heard[33_600...].elementsEqual(33_600..<38_400))
    }

    @Test func aNoteFromASixInputInterfaceTakesTheChosenInput() async throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        let recorder = NoteRecorder(folder: folder, voice: VoiceProcessing(channel: 2, level: .manual, gainDB: 0))
        for index in 0..<5 {
            let pts = CMTime(value: Int64(index * 100), timescale: 1_000)
            recorder.consume(try sampleBuffer(try sixInputBuffer(), at: pts), hostPTS: pts)
        }
        let taken = await recorder.finish()
        var peak: Float = 0
        for await audio in recorder.speech {
            let samples = UnsafeBufferPointer(start: audio.buffer.floatChannelData![0], count: Int(audio.buffer.frameLength))
            peak = max(peak, samples.map(abs).max() ?? 0)
        }
        #expect(taken.failure == nil && taken.frames == 24_000)
        #expect(abs(peak - 0.4) < 0.01, "input 3 carries the tone")
    }

    @Test func aCaptureCutByACrashIsFinishedWithWhatReachedTheDisk() throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        try NoteAudio.writeInfo(.init(sampleRate: 96_000, voice: VoiceProcessing(level: .auto)), to: folder)
        var samples = [Float](repeating: 0, count: 96_000 * 2)
        for index in samples.indices { samples[index] = Float(sin(2 * .pi * 220 * Double(index) / 96_000) * 0.05) }
        var raw = samples.withUnsafeBufferPointer { Data(buffer: $0) }
        raw.append(contentsOf: [0x01, 0x02])   // half a sample: the write the crash cut
        try raw.write(to: folder.appendingPathComponent(VoiceNotes.captureName))
        let duration = try NoteAudio.render(folder)
        #expect(duration == 2)
        // A 96 kHz device is resampled to the 48 kHz of the note's AAC.
        let file = try AVAudioFile(forReading: folder.appendingPathComponent("audio.m4a"))
        #expect(file.fileFormat.sampleRate == 48_000)
        #expect(abs(Double(file.length) / 48_000 - 2) < 0.05)
    }

    @Test func anEmptyCaptureIsAnError() throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        try NoteAudio.writeInfo(.init(sampleRate: 48_000, voice: VoiceProcessing()), to: folder)
        try Data().write(to: folder.appendingPathComponent(VoiceNotes.captureName))
        #expect(throws: (any Error).self) { try NoteAudio.render(folder) }
    }

    /// A raw capture of `lead` s of room noise (−70 dBFS), `voice` s of a tone (−23 dBFS) and `tail` s of noise.
    private func capture(in folder: URL, rate: Double = 48_000, lead: Double, voice: Double, tail: Double,
                         noise: Float = 0.0003) throws {
        try NoteAudio.writeInfo(.init(sampleRate: rate, voice: VoiceProcessing(level: .manual, gainDB: 0)), to: folder)
        var generator = SystemRandomNumberGenerator()
        var samples: [Float] = []
        for index in 0..<Int(rate * (lead + voice + tail)) {
            let t = Double(index) / rate
            let inVoice = t >= lead && t < lead + voice
            samples.append(inVoice ? Float(sin(2 * .pi * 220 * t) * 0.1) : Float.random(in: -noise...noise, using: &generator))
        }
        try samples.withUnsafeBufferPointer { Data(buffer: $0) }.write(to: folder.appendingPathComponent(VoiceNotes.captureName))
    }

    @Test func theSilenceOfTheEndsIsCutFromTheAudioWithAMargin() throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        try capture(in: folder, lead: 2, voice: 3, tail: 1.5)
        let analysis = try NoteAudio.analyze(folder)
        #expect(analysis.frames == 312_000 && analysis.activity)
        #expect(analysis.peakDB > -25 && analysis.peakDB < -21)
        let keep = try #require(analysis.trimmed)
        #expect(keep == (96_000 - 9_600)..<(240_000 + 9_600))
        let rendered = try NoteAudio.render(folder, analysis: analysis, trimming: keep)
        #expect(abs(rendered.offset - 1.8) < 0.001 && abs(rendered.duration - 3.4) < 0.001 && rendered.trimmed)
        let file = try AVAudioFile(forReading: folder.appendingPathComponent("audio.m4a"))
        #expect(abs(Double(file.length) / 48_000 - 3.4) < 0.05)
        #expect(!NoteAudio.hasCapture(folder))
    }

    @Test func aCutThatCannotBeMadeSavesTheNoteWhole() throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        try capture(in: folder, lead: 1, voice: 1, tail: 1)
        let analysis = try NoteAudio.analyze(folder)
        // An empty range fails the cut: the capture is still there and the note is written whole.
        let rendered = try NoteAudio.render(folder, analysis: analysis, trimming: 500_000..<600_000)
        #expect(rendered.offset == 0 && !rendered.trimmed && abs(rendered.duration - 3) < 0.001)
    }

    @Test func roomNoiseAloneHasNoVoiceAndDigitalSilenceNoSignal() throws {
        let room = try temporaryFolder(), zero = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: room); try? FileManager.default.removeItem(at: zero) }
        try capture(in: room, lead: 3, voice: 0, tail: 0)
        let noise = try NoteAudio.analyze(room)
        #expect(!noise.activity && noise.trimmed == nil && noise.peakDB > NoteSignal.silentDB)
        try capture(in: zero, lead: 2, voice: 0, tail: 0, noise: 0)
        let silent = try NoteAudio.analyze(zero)
        #expect(silent.peakDB <= NoteSignal.silentDB)
        #expect(NoteSignal.discard(duration: silent.duration, peakDB: silent.peakDB, activity: silent.activity,
                                   heard: "", transcribes: false) == .noSignal)
    }

    @Test func theRecorderKeepsItsLoudestBufferForTheMicrophoneCheck() async throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        let recorder = NoteRecorder(folder: folder, voice: VoiceProcessing(channel: 0))
        #expect(recorder.peakLevel == -120)
        for index in 0..<3 {
            let pts = CMTime(value: Int64(index * 100), timescale: 1_000)
            recorder.consume(try sampleBuffer(try toneBuffer(), at: pts), hostPTS: pts)
        }
        let taken = await recorder.finish()
        // A 0.4 sine: −11 dBFS RMS.
        #expect(abs(taken.peakDB - -10.97) < 0.1 && abs(recorder.peakLevel - taken.peakDB) < 0.001)
    }

    @Test func theLanguageSettingIsPassedThroughTheEngineCandidates() {
        // `speech.language` resolves to `es` by default; the engine tries the region of the system first.
        #expect(SpeechLanguage.candidates(setting: "es", current: "es-MX") == ["es-MX", "es"])
        #expect(SpeechLanguage.candidates(setting: "es", current: "en-US") == ["es-US", "es"])
        #expect(SpeechLanguage.candidates(setting: "auto", current: "pt-BR") == ["pt-BR"])
        #expect(SpeechLanguage.candidates(setting: "en-GB", current: "es-MX") == ["en-GB"])
    }
}

private final class FirstHostBox: @unchecked Sendable {
    private let lock = NSLock()
    private var stored: Int64?
    var value: Int64? { lock.withLock { stored } }
    func set(_ value: Int64) { lock.withLock { stored = value } }
}

/// A whole note with a real voice: `say` in Spanish, handed over as a session's microphone, transcribed live,
/// encoded and written as an element. Only with `NU9VE_SPEECH_LIVE=1`, like the core's.
@Test(.enabled(if: ProcessInfo.processInfo.environment["NU9VE_SPEECH_LIVE"] == "1" && NoteTranscriber.isAvailable))
func aSpokenNoteIsTranscribedLiveAndSaved() async throws {
    let root = try temporaryFolder()
    defer { try? FileManager.default.removeItem(at: root) }
    let spoken = root.appendingPathComponent("voz.aiff")
    let say = Process()
    say.executableURL = URL(fileURLWithPath: "/usr/bin/say")
    say.arguments = ["-v", "Eddy (Spanish (Mexico))", "-o", spoken.path,
                     "Claude, en devyat revisa por qué la escena tarda en abrir. Mañana probamos las luces."]
    try say.run()
    say.waitUntilExit()
    #expect(say.terminationStatus == 0)

    let paths = DevyatPaths(environment: [DevyatPaths.qaVariable: root.path])
    let notes = try #require(VoiceNotes(paths: paths, library: paths.defaultLibrary, environment: [:]))
    let language = SpeechLanguageSetting(paths: paths, environment: [:]).resolve()
    #expect(language.value == "es")
    let id = try notes.begin(trigger: "midi", during: .init(session: "ded6fcd1-7019-42e1-835e-c25896147a7f", tUS: 5_000_000))
    let recorder = NoteRecorder(folder: notes.folder(id), voice: VoiceProcessing())
    let transcriber = NoteTranscriber()
    let heard = FirstHostBox()
    transcriber.start(.buffers(recorder.speech), setting: language.value,
                      epochUS: { 5_000_000 }) { _ in heard.set(1) }

    // The voice as the session's microphone would hand it: buffers of 100 ms, in real time order.
    let file = try AVAudioFile(forReading: spoken)
    var host: Int64 = 10_000_000_000
    while file.framePosition < file.length {
        let buffer = try #require(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.processingFormat.sampleRate / 10)))
        try file.read(into: buffer)
        let pts = CMTime(value: host, timescale: 1_000_000_000)
        recorder.consume(try sampleBuffer(buffer, at: pts), hostPTS: pts)
        host += Int64(Double(buffer.frameLength) / file.processingFormat.sampleRate * 1_000_000_000)
    }
    let taken = await recorder.finish()
    #expect(taken.frames > 0)
    let duration = try NoteAudio.render(notes.folder(id))
    try notes.attachAudio(id: id, duration: duration)
    let outcome = try #require(await transcriber.finish(duration: duration, timeout: .seconds(120)))
    let transcript = try outcome.get()
    #expect(Transcript.problem(of: transcript) == nil)
    #expect(transcript["epoch_us"]?.numberValue?.int64 == 5_000_000)
    #expect(heard.value == 1, "the partials reached the menu")
    let item = try notes.attachTranscript(id: id, transcript: transcript)
    let text = item["text"]?.stringValue?.lowercased() ?? ""
    #expect(text.contains("escena"), "\(text)")
    #expect(text.contains("luces"), "\(text)")
    #expect(item["language"]?.stringValue?.hasPrefix("es") == true)
    #expect(Items.problem(of: item) == nil)
    #expect((item["files"]?.arrayValue ?? []).count == 2)
    print("nota transcrita: \(text)")
}

/// The bubble's waveform: RMS in dBFS, silence at the floor.
@Test func voiceLevelIsRMSInDecibels() {
    #expect(NoteRecorder.rmsDB([]) == -120)
    #expect(NoteRecorder.rmsDB([0, 0, 0]) == -120)
    #expect(abs(NoteRecorder.rmsDB([1, -1, 1, -1])) < 0.001)
    #expect(abs(NoteRecorder.rmsDB([0.1, -0.1]) - -20) < 0.01)
}

/// A microphone that delivers integers is read with one converter, not one per buffer, and hears the same; another only
/// when its format changes. Six channels are the inputs of a Komplete Audio 6.
@Test(arguments: [AVAudioChannelCount(1), 2, 6]) func integerBuffersShareOneConverter(channels: AVAudioChannelCount) throws {
    func buffer(rate: Double, value: Int16) throws -> AVAudioPCMBuffer {
        let layout = try #require(AVAudioChannelLayout(layoutTag: kAudioChannelLayoutTag_DiscreteInOrder | channels))
        let format = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: rate, interleaved: true, channelLayout: layout)
        let buffer = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 480))
        buffer.frameLength = 480
        let data = try #require(buffer.int16ChannelData)
        for index in 0..<(480 * Int(channels)) { data[0][index] = value }
        return buffer
    }
    let reader = FloatReader()
    for step in 1...50 {
        let value = Int16(step * 300)
        let samples = VoiceProcessor.mono(try #require(reader.float(buffer(rate: 48_000, value: value))), channel: 0)
        #expect(samples.count == 480 && samples.allSatisfy { abs($0 - Float(value) / 32_768) < 0.0001 })
    }
    #expect(reader.made == 1)
    _ = try #require(reader.float(buffer(rate: 44_100, value: 1)))
    #expect(reader.made == 2)
}
