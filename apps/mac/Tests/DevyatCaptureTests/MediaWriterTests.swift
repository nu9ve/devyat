import AVFoundation
import Testing
import DevyatCore
@testable import DevyatCapture

private func time(_ seconds: Double) -> CMTime { CMTime(seconds: seconds, preferredTimescale: 48_000) }

private func videoSample(at pts: CMTime) throws -> CMSampleBuffer {
    var pixel: CVPixelBuffer?
    let status = CVPixelBufferCreate(kCFAllocatorDefault, 64, 64, kCVPixelFormatType_32BGRA,
        [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary, &pixel)
    #expect(status == kCVReturnSuccess)
    let buffer = try #require(pixel)
    CVPixelBufferLockBaseAddress(buffer, [])
    memset(CVPixelBufferGetBaseAddress(buffer), 80, CVPixelBufferGetDataSize(buffer))
    CVPixelBufferUnlockBaseAddress(buffer, [])
    var format: CMVideoFormatDescription?
    #expect(CMVideoFormatDescriptionCreateForImageBuffer(allocator: kCFAllocatorDefault, imageBuffer: buffer, formatDescriptionOut: &format) == noErr)
    var timing = CMSampleTimingInfo(duration: time(1.0 / 30), presentationTimeStamp: pts, decodeTimeStamp: .invalid)
    var sample: CMSampleBuffer?
    let result = CMSampleBufferCreateReadyWithImageBuffer(allocator: kCFAllocatorDefault, imageBuffer: buffer,
        formatDescription: try #require(format), sampleTiming: &timing, sampleBufferOut: &sample)
    #expect(result == noErr)
    return try #require(sample)
}

/// 0.1 s of a sine tone, Int16 interleaved. `tones` gives each channel its own (frequency, peak); `wide` stores each
/// Int16 high in 4 bytes, as some interfaces do.
private func audioSample(at pts: CMTime, frequency: Double, sampleRate: Double = 48_000, channels: UInt32 = 2,
                         tones: [(Double, Double)]? = nil, wide: Bool = false) throws -> CMSampleBuffer {
    let frames = Int(sampleRate / 10)
    let bytesPerFrame = Int(channels) * (wide ? 4 : 2)
    var description = AudioStreamBasicDescription(mSampleRate: sampleRate, mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kLinearPCMFormatFlagIsSignedInteger | (wide ? kAudioFormatFlagIsAlignedHigh : kAudioFormatFlagIsPacked),
        mBytesPerPacket: UInt32(bytesPerFrame), mFramesPerPacket: 1, mBytesPerFrame: UInt32(bytesPerFrame), mChannelsPerFrame: channels,
        mBitsPerChannel: 16, mReserved: 0)
    var format: CMAudioFormatDescription?
    #expect(CMAudioFormatDescriptionCreate(allocator: kCFAllocatorDefault, asbd: &description,
        layoutSize: 0, layout: nil, magicCookieSize: 0, magicCookie: nil, extensions: nil, formatDescriptionOut: &format) == noErr)
    var block: CMBlockBuffer?
    #expect(CMBlockBufferCreateWithMemoryBlock(allocator: kCFAllocatorDefault, memoryBlock: nil, blockLength: frames * bytesPerFrame,
        blockAllocator: kCFAllocatorDefault, customBlockSource: nil, offsetToData: 0, dataLength: frames * bytesPerFrame,
        flags: 0, blockBufferOut: &block) == noErr)
    var samples = [Int16](repeating: 0, count: frames * Int(channels))
    for index in 0..<frames {
        for channel in 0..<Int(channels) {
            let (tone, peak) = tones?[channel] ?? (frequency, 12000.0 / 32767)
            samples[index * Int(channels) + channel] = Int16(sin(2 * .pi * tone * Double(index) / sampleRate) * peak * 32767)
        }
    }
    let data = try #require(block)
    func fill(_ bytes: UnsafeRawBufferPointer) {
        #expect(CMBlockBufferReplaceDataBytes(with: bytes.baseAddress!, blockBuffer: data, offsetIntoDestination: 0, dataLength: bytes.count) == noErr)
    }
    if wide { samples.map { Int32($0) << 16 }.withUnsafeBytes(fill) } else { samples.withUnsafeBytes(fill) }
    var timing = CMSampleTimingInfo(duration: CMTime(value: 1, timescale: CMTimeScale(sampleRate)), presentationTimeStamp: pts, decodeTimeStamp: .invalid)
    var size = bytesPerFrame
    var sample: CMSampleBuffer?
    let audioFormat = try #require(format)
    #expect(CMSampleBufferCreateReady(allocator: kCFAllocatorDefault, dataBuffer: data,
        formatDescription: audioFormat, sampleCount: frames, sampleTimingEntryCount: 1,
        sampleTimingArray: &timing, sampleSizeEntryCount: 1, sampleSizeArray: &size, sampleBufferOut: &sample) == noErr)
    return try #require(sample)
}

/// Fixtures for Clipper: DEVYAT_KEEP_DIR=/path keeps a copy of selected synthetic sessions.
private func keepFixture(_ session: URL, as name: String) {
    guard let directory = ProcessInfo.processInfo.environment["DEVYAT_KEEP_DIR"] else { return }
    let destination = URL(fileURLWithPath: directory).appendingPathComponent("\(name).devyat")
    try? FileManager.default.createDirectory(atPath: directory, withIntermediateDirectories: true)
    try? FileManager.default.removeItem(at: destination)
    try? FileManager.default.copyItem(at: session, to: destination)
}

private func target(_ index: Int = 1) -> ScreenTarget {
    ScreenTarget(label: "synthetic", width: 64, height: 64,
        geometry: ScreenGeometry(displayUUID: nil, x: Double(index - 1) * 64, y: 0, width: 64, height: 64, pointPixelScale: 1), index: index)
}

private func context(microphone: Bool = true, system: Bool = true, screens: Int = 1,
                     embedded: EmbeddedAudioFormat? = EmbeddedAudioFormat(sampleRate: 48_000, channels: 2),
                     project: SessionProject? = nil,
                     configure: (inout RecordingPreset) -> Void = { _ in }) throws -> (URL, MediaWriter) {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent("devyat-media-test-\(UUID().uuidString)")
    var preset = RecordingPreset(name: "Test")
    preset.microphoneEnabled = microphone; preset.systemAudioEnabled = system
    preset.microphonePurpose = .syncReference
    configure(&preset)
    var manifest = SessionManifest(preset: preset, screens: (1...screens).map(target), source: "synthetic")
    manifest.project = project
    let session = try SessionFiles.create(in: root, manifest: manifest)
    // Synthetic samples live around host time 100 s; a matching clock keeps watchdogs honest.
    return (root, MediaWriter(sessionURL: session, manifest: manifest, embeddedAudio: embedded, clock: { time(100.5) },
                              timeZone: TimeZone(identifier: "America/Hermosillo")!, onError: { _ in }))
}

/// AVAssetReader blocks; never park cooperative threads on it (parallel tests would starve).
private func offPool<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
    try await withCheckedThrowingContinuation { continuation in
        DispatchQueue.global().async { continuation.resume(with: Result { try work() }) }
    }
}

private struct Track: @unchecked Sendable { let asset: AVURLAsset; let track: AVAssetTrack }

private func pcm(in url: URL, sampleRate: Double = 48_000, channels: Int = 2) async throws -> (samples: [Int16], start: Double) {
    let asset = AVURLAsset(url: url)
    let source = Track(asset: asset, track: try #require(try await asset.loadTracks(withMediaType: .audio).first))
    return try await offPool {
        let reader = try AVAssetReader(asset: source.asset)
        let output = AVAssetReaderTrackOutput(track: source.track, outputSettings: [AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: sampleRate, AVNumberOfChannelsKey: channels,
            AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsNonInterleaved: false])
        reader.add(output)
        guard reader.startReading() else { throw reader.error! }
        var all: [Int16] = []
        var start: Double?
        while let sample = output.copyNextSampleBuffer() {
            guard let block = sample.dataBuffer else { continue }
            if start == nil { start = sample.presentationTimeStamp.seconds }
            let length = CMBlockBufferGetDataLength(block)
            var data = [Int16](repeating: 0, count: length / 2)
            _ = data.withUnsafeMutableBytes { CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: length, destination: $0.baseAddress!) }
            all.append(contentsOf: data)
        }
        guard reader.status == .completed else { throw reader.error ?? CocoaError(.fileReadUnknown) }
        return (all, start ?? 0)
    }
}

/// Positive zero crossings of channel 0: distinct tones prove sources were not mixed.
private func positiveCrossings(in url: URL, channels: Int = 2) async throws -> Int {
    let (samples, _) = try await pcm(in: url, channels: channels)
    var previous: Int16 = 0
    var crossings = 0
    for index in stride(from: 0, to: samples.count, by: channels) {
        if previous <= 0, samples[index] > 0 { crossings += 1 }
        previous = samples[index]
    }
    return crossings
}

/// Session time of the first audible sample, decoded through edit lists.
private func firstAudibleTime(in url: URL, sampleRate: Double = 48_000, channels: Int = 2) async throws -> Double? {
    let (samples, start) = try await pcm(in: url, sampleRate: sampleRate, channels: channels)
    for index in stride(from: 0, to: samples.count, by: channels) where abs(Int(samples[index])) > 100 {
        return start + Double(index / channels) / sampleRate
    }
    return nil
}

private func compressedVideoPackets(in url: URL) async throws -> [Data] {
    let asset = AVURLAsset(url: url)
    let source = Track(asset: asset, track: try #require(try await asset.loadTracks(withMediaType: .video).first))
    return try await offPool {
        let reader = try AVAssetReader(asset: source.asset)
        let output = AVAssetReaderTrackOutput(track: source.track, outputSettings: nil)
        reader.add(output)
        guard reader.startReading() else { throw reader.error! }
        var packets: [Data] = []
        while let sample = output.copyNextSampleBuffer() {
            guard let block = sample.dataBuffer else { continue }
            let length = CMBlockBufferGetDataLength(block)
            var data = Data(count: length)
            _ = data.withUnsafeMutableBytes { CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: length, destination: $0.baseAddress!) }
            packets.append(data)
        }
        guard reader.status == .completed else { throw reader.error ?? CocoaError(.fileReadUnknown) }
        return packets
    }
}

private func firstVideoPTS(in url: URL) async throws -> Double {
    let asset = AVURLAsset(url: url)
    let source = Track(asset: asset, track: try #require(try await asset.loadTracks(withMediaType: .video).first))
    return try await offPool {
        let reader = try AVAssetReader(asset: source.asset)
        let output = AVAssetReaderTrackOutput(track: source.track, outputSettings: nil)
        reader.add(output)
        guard reader.startReading() else { throw reader.error! }
        defer { reader.cancelReading() }
        while let sample = output.copyNextSampleBuffer() {
            if sample.numSamples > 0 { return sample.presentationTimeStamp.seconds }
        }
        return .nan
    }
}

@Test func everyFileSharesTheSessionOriginAndScreenCarriesLiveComputerAudio() async throws {
    let (root, writer) = try context()
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100.2)), kind: .screen, hostPTS: time(100.2))
    for index in 0..<10 {
        let offset = Double(index) / 10
        try await writer.append(audioSample(at: time(100.1 + offset), frequency: 440), kind: .microphone, hostPTS: time(100.1 + offset))
        try await writer.append(audioSample(at: time(100.3006875 + offset), frequency: 880), kind: .systemAudio, hostPTS: time(100.3006875 + offset))
    }
    try await writer.append(videoSample(at: time(101.2)), kind: .screen, hostPTS: time(101.2))
    let result = try await writer.finish(at: time(103))
    #expect(result.status == .completed && result.failure == nil)
    #expect(result.timeOrigin == "sessionEpoch")
    #expect(result.screenAudio == ScreenAudioAttachment(state: .embedded, method: .live))
    let screen = try #require(result.tracks.first { $0.kind == .screen })
    let mic = try #require(result.tracks.first { $0.kind == .microphone })
    let system = try #require(result.tracks.first { $0.kind == .systemAudio })
    #expect(mic.relativePath == "sources/mic.mov" && system.relativePath == "sources/system.mov")
    #expect(abs(try #require(screen.firstPTS).seconds - 0.2) < 0.00001)
    #expect(screen.firstFrameHeld == true)
    #expect(abs(try #require(mic.firstPTS).seconds - 0.1) < 0.00001)
    #expect(!mic.includeInMix && mic.useForSync && mic.sampleRate == 48000 && mic.channels == 2)
    let session = writer.sessionURL
    let screenURL = session.appendingPathComponent("screen.mov")
    // t=0 of every file is the epoch: the same session instant reads the same file time everywhere.
    #expect(abs(try await AVURLAsset(url: screenURL).load(.duration).seconds - 3.0) < 0.04)
    #expect(abs(try await firstVideoPTS(in: screenURL)) < 0.001)
    #expect(abs(try #require(try await firstAudibleTime(in: screenURL)) - 0.3006875) < 2.0 / 48000)
    #expect(abs(try #require(try await firstAudibleTime(in: session.appendingPathComponent("sources/system.mov"))) - 0.3006875) < 2.0 / 48000)
    #expect(abs(try #require(try await firstAudibleTime(in: session.appendingPathComponent("sources/mic.mov"))) - 0.1) < 2.0 / 48000)
    #expect(try await positiveCrossings(in: screenURL) == 880)
    #expect(try await positiveCrossings(in: session.appendingPathComponent("sources/mic.mov")) == 440)
    #expect(try await positiveCrossings(in: session.appendingPathComponent("sources/system.mov")) == 880)
    // Voice file: aligned to screen.mov, padded to the session length, never mixed.
    #expect(result.outputs?.voice == "mic.wav")
    let voice = session.appendingPathComponent("mic.wav")
    let file = try AVAudioFile(forReading: voice)
    #expect(file.length == 3 * 48000)
    #expect(abs(try #require(try await firstAudibleTime(in: voice)) - 0.1) < 2.0 / 48000)
    #expect(try await positiveCrossings(in: voice) == 440)
    let saved = try AtomicJSON.read(SessionManifest.self, from: session.appendingPathComponent("manifest.json"))
    #expect(saved.status == .completed && saved.tracks == result.tracks)
    try saved.validate()
    keepFixture(session, as: "origin")
}

@Test func noVideoCannotBeReportedAsSuccessfulRecording() async throws {
    let (root, writer) = try context(microphone: false, system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    let result = try await writer.finish(at: time(101))
    #expect(result.status == .interrupted)
    #expect(result.failure != nil)
    #expect(!FileManager.default.fileExists(atPath: writer.sessionURL.appendingPathComponent("screen.mov").path))
}

@Test func failurePreservesPlayableAcceptedVideoAndManifest() async throws {
    let (root, writer) = try context(microphone: false, system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    let result = try await writer.finish(at: time(101), failure: "dispositivo desconectado")
    #expect(result.status == .interrupted)
    #expect(result.failure == "dispositivo desconectado")
    #expect(try await AVURLAsset(url: writer.sessionURL.appendingPathComponent("screen.mov")).load(.isPlayable))
    #expect(try SessionFiles.unfinished(in: root).count == 1)
}

@Test func brokenAudioDegradesThatTrackWhileTheScreenKeepsRecording() async throws {
    let (root, writer) = try context(system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    try await writer.append(audioSample(at: time(100.2), frequency: 440), kind: .microphone, hostPTS: time(100.2))
    // Out-of-order audio no longer interrupts the session.
    try await writer.append(audioSample(at: time(100.1), frequency: 440), kind: .microphone, hostPTS: time(100.1))
    try await writer.append(videoSample(at: time(100.5)), kind: .screen, hostPTS: time(100.5))
    let progress = await writer.health()
    #expect(progress.issues.count == 1)
    let result = try await writer.finish(at: time(101))
    #expect(result.status == .completed)
    let mic = try #require(result.tracks.first { $0.kind == .microphone })
    #expect(mic.acceptedSamples == 1 && mic.issue != nil)
    #expect(result.tracks.first { $0.kind == .screen }?.acceptedSamples == 2)
    #expect(result.warnings.contains { $0.contains("micrófono") })
}

/// Seen with a Komplete Audio 6: the first packet with each sample in 4 bytes, and the rest packed.
@Test func theSameMicrophoneInAnotherPackingIsNotAWarning() async throws {
    let (root, writer) = try context(system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    for index in 0..<6 {
        let pts = time(100.1 + Double(index) / 10)
        try await writer.append(audioSample(at: pts, frequency: 440, wide: index == 0), kind: .microphone, hostPTS: pts)
    }
    #expect(await writer.health().issues.isEmpty)
    let result = try await writer.finish(at: time(101))
    #expect(result.status == .completed && result.warnings.isEmpty)
    #expect(result.tracks(of: .microphone).map(\.acceptedSamples) == [1, 5])
    // Nothing is lost: the voice is whole from the first packet on.
    let (samples, _) = try await pcm(in: writer.sessionURL.appendingPathComponent("mic.wav"))
    for seconds in [0.12, 0.17, 0.22, 0.65] {
        let base = Int(seconds * 48000) * 2
        #expect(samples[base..<(base + 960)].contains { abs(Int($0)) > 100 }, "\(seconds) s")
    }
}

@Test func microphoneFormatChangeRollsIntoANewSegmentAndVoiceStaysContinuous() async throws {
    let (root, writer) = try context(system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    for index in 0..<5 {
        let pts = time(100.1 + Double(index) / 10)
        try await writer.append(audioSample(at: pts, frequency: 440), kind: .microphone, hostPTS: pts)
    }
    // A different device (44.1 kHz mono) appears after a 0.4 s gap.
    for index in 0..<5 {
        let pts = time(101.0 + Double(index) / 10)
        try await writer.append(audioSample(at: pts, frequency: 440, sampleRate: 44_100, channels: 1), kind: .microphone, hostPTS: pts)
    }
    let result = try await writer.finish(at: time(102))
    #expect(result.status == .completed)
    #expect(result.warnings.contains { $0.contains("otro dispositivo") })
    let segments = result.tracks(of: .microphone)
    #expect(segments.map(\.relativePath) == ["sources/mic.mov", "sources/mic-2.mov"])
    #expect(segments.map(\.id) == ["microphone", "microphone-2"])
    #expect(segments[1].sampleRate == 44_100 && segments[1].channels == 1 && segments[1].segment == 2)
    #expect(abs(try #require(segments[1].firstPTS).seconds - 1.0) < 0.0001)
    let voice = writer.sessionURL.appendingPathComponent("mic.wav")
    let file = try AVAudioFile(forReading: voice)
    #expect(file.fileFormat.sampleRate == 48000 && file.length == 2 * 48000)
    let (samples, _) = try await pcm(in: voice)
    func audible(at seconds: Double) -> Bool {
        let base = Int(seconds * 48000) * 2
        return samples[base..<(base + 2000)].contains { abs(Int($0)) > 100 }
    }
    #expect(audible(at: 0.2) && !audible(at: 0.8) && audible(at: 1.2) && !audible(at: 1.7))
    keepFixture(writer.sessionURL, as: "segments")
}

@Test func gapsInsideAnAudioTrackAreRecordedInSessionTime() async throws {
    let (root, writer) = try context(system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    try await writer.append(audioSample(at: time(100.0), frequency: 440), kind: .microphone, hostPTS: time(100.0))
    try await writer.append(audioSample(at: time(100.6), frequency: 440), kind: .microphone, hostPTS: time(100.6))
    let result = try await writer.finish(at: time(101))
    let gap = try #require(result.tracks.first { $0.kind == .microphone }?.gaps?.first)
    #expect(abs(gap.start.seconds - 0.1) < 0.0001 && abs(gap.end.seconds - 0.6) < 0.0001)
}

@Test func silentSystemAudioIsExplicitAndDoesNotProduceAnInventedFile() async throws {
    let (root, writer) = try context(microphone: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    let result = try await writer.finish(at: time(101))
    #expect(result.status == .completed)
    #expect(result.screenAudio?.state == .noSamples)
    #expect(!result.warnings.isEmpty)
    #expect(result.tracks.first { $0.kind == .systemAudio }?.acceptedSamples == 0)
    #expect(!FileManager.default.fileExists(atPath: writer.sessionURL.appendingPathComponent("sources/system.mov").path))
    #expect(try await AVURLAsset(url: writer.sessionURL.appendingPathComponent("screen.mov")).load(.isPlayable))
}

@Test func missingLiveScreenAudioIsRebuiltFromTheIndependentTrack() async throws {
    // No embedded input: the finalizer must fall back to the passthrough remux.
    let (root, writer) = try context(microphone: false, embedded: nil)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100.4)), kind: .screen, hostPTS: time(100.4))
    for index in 0..<10 {
        let pts = time(100.2 + Double(index) / 10)
        try await writer.append(audioSample(at: pts, frequency: 880), kind: .systemAudio, hostPTS: pts)
    }
    let result = try await writer.finish(at: time(102))
    #expect(result.status == .completed)
    #expect(result.screenAudio == ScreenAudioAttachment(state: .embedded, method: .remux))
    let screenURL = writer.sessionURL.appendingPathComponent("screen.mov")
    #expect(abs(try #require(try await firstAudibleTime(in: screenURL)) - 0.2) < 2.0 / 48000)
    #expect(try await positiveCrossings(in: screenURL) == 880)
    #expect(try await positiveCrossings(in: writer.sessionURL.appendingPathComponent("sources/system.mov")) == 880)
}

@Test func insufficientSpacePreventsCaptureAndPreservesFailureManifest() async throws {
    let (root, original) = try context(microphone: false, system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let manifest = try AtomicJSON.read(SessionManifest.self, from: original.sessionURL.appendingPathComponent("manifest.json"))
    let writer = MediaWriter(sessionURL: original.sessionURL, manifest: manifest, availableCapacity: { _ in 0 }, onError: { _ in })
    await #expect(throws: (any Error).self) { try await writer.begin(epoch: time(100)) }
    let result = try await writer.finish(at: time(101), failure: "espacio insuficiente")
    #expect(result.status == .interrupted)
    #expect(result.failure == "espacio insuficiente")
    #expect(!FileManager.default.fileExists(atPath: writer.sessionURL.appendingPathComponent("screen.mov").path))
}

@Test func simultaneousStopsFinalizeExactlyOnce() async throws {
    let (root, writer) = try context(microphone: false, system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    async let first = writer.finish(at: time(101))
    async let second = writer.finish(at: time(102))
    let (a, b) = try await (first, second)
    #expect(a.status == .completed && b.status == .completed)
    #expect(a.duration == b.duration)
    let repeated = try await writer.finish(at: time(103))
    #expect(repeated.duration == a.duration)
}

@Test func microphoneNeverBecomesScreenAudioWhenSystemCaptureIsOff() async throws {
    let (root, writer) = try context(system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    try await writer.append(audioSample(at: time(100), frequency: 440), kind: .microphone, hostPTS: time(100))
    let result = try await writer.finish(at: time(101))
    #expect(result.status == .completed && result.screenAudio?.state == .notRequested)
    #expect(try await AVURLAsset(url: writer.sessionURL.appendingPathComponent("screen.mov")).loadTracks(withMediaType: .audio).isEmpty)
    #expect(try await positiveCrossings(in: writer.sessionURL.appendingPathComponent("sources/mic.mov")) == 44)
}

@Test func additionalScreensWriteTheirOwnMoviesOnTheSameClock() async throws {
    let (root, writer) = try context(microphone: false, system: false, screens: 2)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100.1)), kind: .screen, hostPTS: time(100.1))
    try await writer.append(videoSample(at: time(100.3)), kind: .screen, screen: "screen-2", hostPTS: time(100.3))
    let result = try await writer.finish(at: time(102))
    #expect(result.status == .completed)
    #expect(result.tracks(of: .screen).map(\.relativePath) == ["screen.mov", "screen-2.mov"])
    for name in ["screen.mov", "screen-2.mov"] {
        let duration = try await AVURLAsset(url: writer.sessionURL.appendingPathComponent(name)).load(.duration)
        #expect(abs(duration.seconds - 2.0) < 0.04)
    }
}

@Test func aSessionWithAProjectIsRenamedBeforeItIsMarkedCompleted() async throws {
    let project = SessionProject(name: "debloateando mi tele", country: "MX")
    let (root, writer) = try context(microphone: true, system: false, project: project)
    defer { try? FileManager.default.removeItem(at: root) }
    let original = writer.sessionURL
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100.1)), kind: .screen, hostPTS: time(100.1))
    try await writer.append(audioSample(at: time(100.1), frequency: 440), kind: .microphone, hostPTS: time(100.1))
    let result = try await writer.finish(at: time(102.4))
    #expect(result.status == .completed && result.project == project)
    let session = writer.sessionURL
    let expected = MediaNaming.stamp(result.createdAt, timeZone: TimeZone(identifier: "America/Hermosillo")!) + "_DEVYAT_00-02_MX-DEBLOATEANDO-MI-TELE[].devyat"
    #expect(session.lastPathComponent == expected)
    #expect(!FileManager.default.fileExists(atPath: original.path))
    let stored = try AtomicJSON.read(SessionManifest.self, from: session.appendingPathComponent("manifest.json"))
    #expect(stored.status == .completed && stored.sessionID == result.sessionID)
    for name in ["screen.mov", "mic.wav", "sources/mic.mov"] {
        #expect(FileManager.default.fileExists(atPath: session.appendingPathComponent(name).path))
    }
    #expect(try SessionFiles.unfinished(in: root).isEmpty)
}

@Test func theProjectTypedWhileRecordingIsTheOneKeptAtStop() async throws {
    let (root, writer) = try context(microphone: false, system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100.1)), kind: .screen, hostPTS: time(100.1))
    writer.setProject(SessionProject(name: "decidido al final", country: "MX"))
    let result = try await writer.finish(at: time(101))
    #expect(result.status == .completed && result.project?.name == "decidido al final")
    #expect(writer.sessionURL.lastPathComponent.hasSuffix("_DEVYAT_00-01_MX-DECIDIDO-AL-FINAL[].devyat"))
}

@Test func levelsComeFromBuffersAlreadyBeingWritten() async throws {
    let (root, writer) = try context(system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(audioSample(at: time(100.1), frequency: 440), kind: .microphone, hostPTS: time(100.1))
    let progress = await writer.health()
    #expect(progress.microphoneReceived && progress.microphoneLevel > 0.3 && progress.microphoneLevel < 0.4)
    #expect(await writer.health().microphoneLevel == 0)
    _ = try await writer.finish(at: time(101))
}

/// A microphone that stops delivering must not leave the last word drawn on the overlay.
@Test func voiceLevelFallsWhenTheMicrophoneStopsArriving() async throws {
    let (root, writer) = try context(system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    #expect(writer.voiceLevel == -120)
    try await writer.begin(epoch: time(100))
    // At moments chosen around the buffer, so a busy Mac does not change the answer.
    let before = ProcessInfo.processInfo.systemUptime
    try await writer.append(audioSample(at: time(100.1), frequency: 440), kind: .microphone, hostPTS: time(100.1))
    let after = ProcessInfo.processInfo.systemUptime
    #expect(writer.voiceLevel(at: before) > -20 && writer.voiceLevel(at: before + 0.49) > -20)
    #expect(writer.voiceLevel(at: after + 0.5) == -120)
    _ = try await writer.finish(at: time(101))
}

@Test func inputLogProducesHighlightsAtStop() async throws {
    let (root, writer) = try context(microphone: false, system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    let header = InputEventsHeader(sessionID: UUID(), keyboard: .all, mouse: true, keyboardLayout: nil, screens: [])
    var lines = [try JSONEncoder().encode(header)]
    var app = InputEvent(t: 0, type: .app); app.bundle = "com.apple.Terminal"; app.name = "Terminal"
    lines.append(try JSONEncoder().encode(app))
    var key = InputEvent(t: 200_000, type: .key); key.phase = "down"; key.code = 40; key.key = "k"; key.mods = ["cmd"]
    lines.append(try JSONEncoder().encode(key))
    for (index, character) in ["l", "s"].enumerated() {
        var typed = InputEvent(t: 300_000 + Int64(index) * 120_000, type: .key)
        typed.phase = "down"; typed.code = index == 0 ? 37 : 1; typed.key = character; typed.chars = character; typed.mods = []
        lines.append(try JSONEncoder().encode(typed))
    }
    var enter = InputEvent(t: 600_000, type: .key); enter.phase = "down"; enter.code = 36; enter.key = "Return"; enter.mods = []
    lines.append(try JSONEncoder().encode(enter))
    var click = InputEvent(t: 800_000, type: .mouse)
    click.phase = "down"; click.button = "left"; click.clicks = 1; click.mods = ["cmd"]; click.pt = [32, 16]; click.n = [0.5, 0.25]; click.track = "screen"
    lines.append(try JSONEncoder().encode(click))
    // Finder: a nervous triple ⌘C of a video and a folder, then two pastes.
    for t in [850_000, 870_000, 890_000] {
        var copy = InputEvent(t: Int64(t), type: .clipboard)
        copy.op = "copy"; copy.clip = 1; copy.kinds = ["files"]; copy.fileCount = 2
        copy.files = [ClipboardFile(name: "demo.mov", ext: "mov", dir: nil), ClipboardFile(name: "Clips", ext: nil, dir: true)]
        lines.append(try JSONEncoder().encode(copy))
    }
    for t in [920_000, 960_000] {
        var paste = InputEvent(t: Int64(t), type: .clipboard)
        paste.op = "paste"; paste.clip = 1; paste.kinds = ["files"]; paste.fileCount = 2
        lines.append(try JSONEncoder().encode(paste))
    }
    lines.append(Data("{\"t\":3".utf8)) // a line cut by a crash
    try lines.map { $0 + Data([0x0A]) }.reduce(Data(), +).write(to: writer.sessionURL.appendingPathComponent("events.ndjson"))
    let result = try await writer.finish(at: time(101), events: EventsSummary(relativePath: "events.ndjson", count: 1))
    #expect(result.outputs?.events == "events.ndjson" && result.outputs?.highlights == "highlights.json")
    let highlights = try AtomicJSON.read(InputHighlights.self, from: writer.sessionURL.appendingPathComponent("highlights.json"))
    #expect(highlights.shortcuts.map(\.combo) == ["⌘K"])
    #expect(highlights.typingRuns.first?.text == "ls" && highlights.typingRuns.first?.submitted == true)
    #expect(highlights.modifiedClicks.first?.n == [0.5, 0.25])
    #expect(highlights.clipboard.count == 1 && highlights.clipboard.first?.repeats == 3 && highlights.clipboard.first?.pastes.count == 2)
    #expect(result.warnings.contains { $0.contains("ilegibles") })
    keepFixture(writer.sessionURL, as: "events")
}

@Test func insertionRespectsBothBoundsAndRejectsAudioOutsideScreenCoverage() throws {
    let range = CMTimeRange(start: .zero, duration: time(2))
    let clipped = try #require(ScreenBackupMuxer.audioInsertion(audioRange: range, offset: time(-0.5), videoEnd: time(1)))
    #expect(clipped.source.start == time(0.5))
    #expect(clipped.source.duration == time(1))
    #expect(clipped.destination == .zero)
    #expect(ScreenBackupMuxer.audioInsertion(audioRange: range, offset: time(1.5), videoEnd: time(1)) == nil)
}

@Test func backupCopiesCompressedVideoAndRefusesToOverwriteAnExistingOutput() async throws {
    let (root, writer) = try context(microphone: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    try await writer.append(audioSample(at: time(100), frequency: 880), kind: .systemAudio, hostPTS: time(100))
    let manifest = try await writer.finish(at: time(101))
    #expect(manifest.status == .completed)
    let screenURL = writer.sessionURL.appendingPathComponent("screen.mov")
    let audioURL = writer.sessionURL.appendingPathComponent("sources/system.mov")
    let output = root.appendingPathComponent("another-backup.mov")
    #expect(try await ScreenBackupMuxer.export(screenURL: screenURL, systemAudioURL: audioURL,
        videoOrigin: .zero, audioOrigin: .zero, to: output))
    #expect(try await compressedVideoPackets(in: output) == compressedVideoPackets(in: screenURL))
    let original = try Data(contentsOf: output)
    await #expect(throws: (any Error).self) {
        try await ScreenBackupMuxer.export(screenURL: screenURL, systemAudioURL: audioURL,
            videoOrigin: .zero, audioOrigin: .zero, to: output)
    }
    #expect(try Data(contentsOf: output) == original)
}


private func dBFS(_ value: Float) -> Double { 20 * log10(Double(value)) }

@Test func limiterNeverExceedsTheCeilingAndGainIsExact() {
    func tone(_ peak: Double) -> [Float] {
        (0..<4800).map { (index: Int) -> Float in Float(sin(2 * Double.pi * 440 * Double(index) / 48000) * peak) }
    }
    var loud = tone(0.5)
    let limiter = VoiceProcessor(settings: VoiceProcessing(channel: 0, level: .manual, gainDB: 12, limiter: true), sampleRate: 48000)
    limiter.process(&loud)
    let ceiling = Float(pow(10, -1.0 / 20))
    #expect(loud.allSatisfy { abs($0) <= ceiling + 1e-6 } && limiter.limitedSamples > 0)
    var quiet = tone(0.01)
    VoiceProcessor(settings: VoiceProcessing(level: .manual, gainDB: 20, limiter: true), sampleRate: 48000).process(&quiet)
    #expect(abs(dBFS(quiet.map(abs).max()!) - (-20)) < 0.1)
    // The meter formula matches what the processor outputs.
    #expect(abs(VoiceProcessor.meteredPeak(0.01, settings: VoiceProcessing(level: .manual, gainDB: 20)) - 0.1) < 1e-5)
    #expect(VoiceProcessor.meteredPeak(0.9, settings: VoiceProcessing(level: .manual, gainDB: 12)) <= ceiling)
}

@Test func inputSelectionPicksOneChannelOrDownmixes() {
    let interleaved: [Float] = [0.1, 0.9, 0.2, 0.8, 0.3, 0.7]
    #expect(VoiceProcessor.mono(interleaved: interleaved, channels: 2, channel: 0) == [0.1, 0.2, 0.3])
    #expect(VoiceProcessor.mono(interleaved: interleaved, channels: 2, channel: 1) == [0.9, 0.8, 0.7])
    #expect(VoiceProcessor.mono(interleaved: interleaved, channels: 2, channel: 5) == [0.9, 0.8, 0.7])
    #expect(VoiceProcessor.mono(interleaved: interleaved, channels: 2, channel: nil).map { ($0 * 100).rounded() } == [50, 50, 50])
}

@Test func speechLevelIgnoresSilenceAndSuggestsTheGainToTarget() {
    var analyzer = VoiceLevelAnalyzer(sampleRate: 48000)
    let peak = pow(10, -30.0 / 20)
    analyzer.add([Float](repeating: 0, count: 48000))
    let speech: [Float] = (0..<96000).map { (index: Int) -> Float in Float(sin(2 * Double.pi * 220 * Double(index) / 48000) * peak) }
    analyzer.add(speech)
    let level = analyzer.speechLevelDB
    #expect(abs((level ?? 0) - (-30)) < 0.3)
    #expect(abs(VoiceLevelAnalyzer.gain(speechDB: level, targetDB: -12) - 18) < 0.3)
    #expect(VoiceLevelAnalyzer.gain(speechDB: nil, targetDB: -12) == 0)
    #expect(VoiceLevelAnalyzer.gain(speechDB: -90, targetDB: -12) == VoiceProcessing.gainRange.upperBound)
}

/// Quiet voice on input 1 of a multi-input interface, something loud on input 2.
@Test func voiceFileUsesInput1AndAutoLevelsItToTheTarget() async throws {
    let (root, writer) = try context(system: false) { preset in
        preset.voice = VoiceProcessing(channel: 0, level: .auto, targetDB: -12, limiter: true)
    }
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    let quiet = pow(10, -30.0 / 20)
    for index in 0..<20 {
        let pts = time(100.1 + Double(index) / 10)
        try await writer.append(audioSample(at: pts, frequency: 440, tones: [(440, quiet), (880, 0.5)]), kind: .microphone, hostPTS: pts)
    }
    let progress = await writer.health()
    // Live meter: input 1 only (auto previews unity gain), not the loud input 2.
    #expect(abs(dBFS(progress.microphoneLevel) - (-30)) < 0.5)
    // The overlay's waveform hears the same input, as RMS: 3 dB under the peak of a tone.
    #expect(abs(writer.voiceLevel - (-33)) < 0.5)
    let result = try await writer.finish(at: time(103))
    #expect(result.status == .completed)
    let rendering = try #require(result.outputs?.voiceRendering)
    #expect(rendering.channel == 0 && rendering.channels == 1 && rendering.level == .auto)
    #expect(abs((rendering.measuredSpeechDB ?? 0) - (-30)) < 0.5 && abs(rendering.appliedGainDB - 18) < 0.5)
    let voice = writer.sessionURL.appendingPathComponent("mic.wav")
    let file = try AVAudioFile(forReading: voice)
    #expect(file.fileFormat.channelCount == 1 && file.length == 3 * 48000)
    let (samples, _) = try await pcm(in: voice, channels: 1)
    let peak = Float(samples.map { abs(Int($0)) }.max() ?? 0) / 32768
    #expect(abs(dBFS(peak) - (-12)) < 0.6)
    #expect(try await positiveCrossings(in: voice, channels: 1) == 880) // 2 s of 440 Hz; the 880 Hz input is absent
    // The backup keeps input 1 only, untouched (all inputs only when asked for).
    let source = try #require(result.tracks.first { $0.kind == .microphone })
    #expect(source.channels == 1 && source.inputs == [0] && source.deviceChannels == 2)
    keepFixture(writer.sessionURL, as: "voice-input1")
}

@Test func fixedGainWithLimiterKeepsPeaksUnderTheCeiling() async throws {
    let (root, writer) = try context(system: false) { preset in
        preset.voice = VoiceProcessing(channel: 0, level: .manual, gainDB: 12, limiter: true)
    }
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    for index in 0..<5 {
        let pts = time(100 + Double(index) / 10)
        try await writer.append(audioSample(at: pts, frequency: 440, tones: [(440, 0.5), (880, 0.5)]), kind: .microphone, hostPTS: pts)
    }
    #expect(abs(dBFS(await writer.health().microphoneLevel) - (-1)) < 0.05)
    let result = try await writer.finish(at: time(101))
    #expect(result.outputs?.voiceRendering?.limitedSamples ?? 0 > 0)
    let (samples, _) = try await pcm(in: writer.sessionURL.appendingPathComponent("mic.wav"), channels: 1)
    let peak = Float(samples.map { abs(Int($0)) }.max() ?? 0) / 32768
    #expect(dBFS(peak) <= -0.95 && dBFS(peak) > -1.5)
}


/// Regression: a 6-input interface (Komplete Audio 6) crashed the Settings monitor.
@Test func monitorHandlesSixChannelInterfaces() throws {
    let tones: [(Double, Double)] = [(440, 0.1), (880, 0.5), (0, 0), (0, 0), (0, 0), (0, 0)]
    let sample = try audioSample(at: time(1), frequency: 440, channels: 6, tones: tones)
    let buffer = try #require(AudioMonitor.copy(sample))
    #expect(buffer.format.channelCount == 6 && buffer.frameLength == 4800)
    let layout = try #require(AVAudioChannelLayout(layoutTag: kAudioChannelLayoutTag_DiscreteInOrder | 6))
    let planar = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48000, interleaved: false, channelLayout: layout)
    let float = try #require(AVAudioConverter(from: buffer.format, to: planar))
    let output = try #require(AVAudioPCMBuffer(pcmFormat: planar, frameCapacity: 4800))
    try float.convert(to: output, from: buffer)
    let input1 = VoiceProcessor.mono(output, channel: 0)
    #expect(abs((input1.map(abs).max() ?? 0) - 0.1) < 0.01)
    #expect(AudioLevel.peak(of: sample, channel: 1) > 0.45)
}


/// A 6-input interface: with input 1 chosen the backup keeps it alone; with none, all 6 raw. mic.wav follows.
@Test(arguments: [true, false]) func sixInputInterfaceRecordsAndRendersVoice(processing: Bool) async throws {
    let (root, writer) = try context(system: false) { preset in
        preset.voice = processing ? VoiceProcessing(channel: 0, level: .manual, gainDB: 6) : VoiceProcessing()
    }
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    let tones: [(Double, Double)] = [(440, 0.1), (880, 0.5), (0, 0), (0, 0), (0, 0), (0, 0)]
    for index in 0..<5 {
        let pts = time(100.1 + Double(index) / 10)
        try await writer.append(audioSample(at: pts, frequency: 440, channels: 6, tones: tones), kind: .microphone, hostPTS: pts)
    }
    let result = try await writer.finish(at: time(101))
    let mic = try #require(result.tracks.first { $0.kind == .microphone })
    #expect(result.status == .completed && mic.issue == nil && mic.channels == (processing ? 1 : 6) && mic.acceptedSamples == 5)
    let file = try AVAudioFile(forReading: writer.sessionURL.appendingPathComponent("mic.wav"))
    #expect(file.fileFormat.channelCount == (processing ? 1 : 6) && file.length == 48000)
    if processing {
        let (samples, _) = try await pcm(in: writer.sessionURL.appendingPathComponent("mic.wav"), channels: 1)
        let peak = Float(samples.map { abs(Int($0)) }.max() ?? 0) / 32768
        #expect(abs(dBFS(peak) - (-14)) < 0.3) // input 1 at -20 dBFS + 6 dB; input 2 absent
    }
}

@Test func audioActivitySpansComeFromBuffersAlreadyWritten() async throws {
    let (root, writer) = try context(microphone: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    // 0.5 s of sound, 1 s of digital silence, 0.3 s of sound.
    for index in 0..<18 {
        let start = 100.1 + Double(index) / 10
        let loud = index < 5 || index >= 15
        try await writer.append(audioSample(at: time(start), frequency: 440, tones: loud ? nil : [(440, 0), (440, 0)]),
                                kind: .systemAudio, hostPTS: time(start))
    }
    let result = try await writer.finish(at: time(102.5))
    let system = try #require(result.tracks.first { $0.kind == .systemAudio })
    let spans = try #require(system.activity)
    #expect(system.activityThresholdDB == -50)
    #expect(spans.count == 2)
    #expect(spans.map { [$0.start.seconds, $0.end.seconds] } == [[0.1, 0.6], [1.6, 1.9]])
}

@Test(arguments: [1, 2, 6]) func losslessBackupsKeepSamplesChannelsAndSessionTime(channels: UInt32) async throws {
    let (root, writer) = try context(configure: { $0.compressAudioBackups = true; $0.voice.channel = 0; $0.backupAllInputs = true })
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    for index in 0..<30 {
        let pts = time(100.3 + Double(index) / 10)
        try await writer.append(audioSample(at: pts, frequency: 440, channels: channels), kind: .microphone, hostPTS: pts)
        try await writer.append(audioSample(at: pts, frequency: 880), kind: .systemAudio, hostPTS: pts)
    }
    try await writer.append(videoSample(at: time(103.5)), kind: .screen, hostPTS: time(103.5))
    let result = try await writer.finish(at: time(104))
    #expect(result.status == .completed)
    if channels <= 2 { #expect(result.warnings.isEmpty) }
    else { #expect(result.warnings.contains { $0.contains("Se conservó PCM en sources/mic.mov") }) }
    for kind in [TrackKind.microphone, .systemAudio] {
        let track = try #require(result.tracks(of: kind).first)
        let supported = kind == .systemAudio || channels <= 2
        #expect(track.audioEncoding == (supported ? "alac" : nil))
        let url = writer.sessionURL.appendingPathComponent(track.relativePath)
        let audio = try await pcm(in: url, channels: Int(track.channels ?? 2))
        #expect(abs(try #require(try await firstAudibleTime(in: url, channels: Int(track.channels ?? 2))) - 0.3) < 2.0 / 48_000)
        #expect(audio.samples.count == 33 * 4800 * Int(track.channels ?? 2))
        let bytes = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        if supported { #expect(bytes < 30 * 4800 * Int(track.channels ?? 2) * 2) }
        print("ALAC fixture \(track.relativePath): \(bytes) bytes; PCM payload \(audio.samples.count * 2) bytes")
    }
    #expect(try AVAudioFile(forReading: writer.sessionURL.appendingPathComponent("mic.wav")).length == 4 * 48000)
    keepFixture(writer.sessionURL, as: "alac-\(channels)")
}

@Test(arguments: [false, true]) func microphoneBackupKeepsOnlyTheVoiceInputUnlessAskedForAll(all: Bool) async throws {
    let (root, writer) = try context(system: false, configure: { $0.voice.channel = 1; $0.backupAllInputs = all; $0.compressAudioBackups = true })
    defer { try? FileManager.default.removeItem(at: root) }
    let tones: [(Double, Double)] = [(440, 0.5), (880, 0.5), (0, 0), (0, 0), (0, 0), (0, 0)]
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    for index in 0..<10 {
        let pts = time(100.1 + Double(index) / 10)
        try await writer.append(audioSample(at: pts, frequency: 440, channels: 6, tones: tones), kind: .microphone, hostPTS: pts)
    }
    try await writer.append(videoSample(at: time(101.5)), kind: .screen, hostPTS: time(101.5))
    let result = try await writer.finish(at: time(102))
    #expect(result.status == .completed)
    let track = try #require(result.tracks(of: .microphone).first)
    let url = writer.sessionURL.appendingPathComponent(track.relativePath)
    if all {
        #expect(track.channels == 6 && track.inputs == nil && track.deviceChannels == nil)
        #expect(try await positiveCrossings(in: url, channels: 6) == 44 * 10)
    } else {
        // Input 2 only (880 Hz), as mono; small enough that ALAC also applies.
        #expect(track.channels == 1 && track.inputs == [1] && track.deviceChannels == 6)
        #expect(track.audioEncoding == "alac")
        #expect(try await positiveCrossings(in: url, channels: 1) == 88 * 10)
    }
    #expect(try AVAudioFile(forReading: writer.sessionURL.appendingPathComponent("mic.wav")).processingFormat.channelCount == 1)
}

@Test func microphoneBackupKeepsEveryInputWhenNoneIsChosen() async throws {
    let (root, writer) = try context(system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    try await writer.append(audioSample(at: time(100.1), frequency: 440, channels: 6), kind: .microphone, hostPTS: time(100.1))
    let result = try await writer.finish(at: time(101))
    let track = try #require(result.tracks(of: .microphone).first)
    #expect(track.channels == 6 && track.inputs == nil)
}

@Test func interruptedCaptureSkipsOptionalCompressionAndKeepsItsSources() async throws {
    let (root, writer) = try context(system: false, configure: { $0.compressAudioBackups = true })
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    try await writer.append(audioSample(at: time(100.1), frequency: 440), kind: .microphone, hostPTS: time(100.1))
    let result = try await writer.finish(at: time(101), failure: "corte de prueba")
    #expect(result.status == .interrupted)
    #expect(result.tracks(of: .microphone).first?.audioEncoding == nil)
    let source = writer.sessionURL.appendingPathComponent("sources/mic.mov")
    #expect(try await positiveCrossings(in: source) == 44)
}

@Test func losslessCompressionPreservesInternalGapsAndDoesNotLeaveTemporaryFiles() async throws {
    let (root, writer) = try context(microphone: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try await writer.begin(epoch: time(100))
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    for offset in [0.2, 0.3, 0.9, 1.0] {
        let pts = time(100 + offset)
        try await writer.append(audioSample(at: pts, frequency: 880), kind: .systemAudio, hostPTS: pts)
    }
    _ = try await writer.finish(at: time(102))
    // Work on a disposable copy, never mutate a completed fixture in place.
    let source = root.appendingPathComponent("scratch.mov")
    try FileManager.default.copyItem(at: writer.sessionURL.appendingPathComponent("sources/system.mov"), to: source)
    let original = try Data(contentsOf: source)
    let before = try await pcm(in: source)
    do {
        _ = try await BackupAudioCompressor.compress(source)
        let after = try await pcm(in: source)
        #expect(before.samples == after.samples && before.start == after.start)
    } catch {
        // A codec unable to preserve discontinuities must leave the PCM byte-for-byte.
        #expect(try Data(contentsOf: source) == original)
    }
    #expect(try FileManager.default.contentsOfDirectory(atPath: root.path).allSatisfy { !$0.hasPrefix(".alac-") })
}

@Test func epochWallClockCarriesMillisecondsWithoutChangingTheMediaClock() async throws {
    let (root, writer) = try context(microphone: false, system: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let date = Date(timeIntervalSince1970: 1_700_000_000.123)
    try await writer.begin(epoch: time(100), wallClock: date)
    try await writer.append(videoSample(at: time(100)), kind: .screen, hostPTS: time(100))
    let manifest = try await writer.finish(at: time(101))
    #expect(manifest.epochWallClock == "2023-11-14T22:13:20.123Z")
    #expect(manifest.captureTimeZone == "America/Hermosillo")
    #expect(manifest.epoch?.seconds == 100 && manifest.timeOrigin == "sessionEpoch")
}

/// ScreenCaptureKit delivers the microphone as planar Float32: one buffer per input.
@Test func channelExtractorSplitsPlanarFloatInputs() throws {
    let layout = try #require(AVAudioChannelLayout(layoutTag: kAudioChannelLayoutTag_DiscreteInOrder | 6))
    let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, interleaved: false, channelLayout: layout)
    let buffer = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 480))
    buffer.frameLength = 480
    for channel in 0..<6 { for frame in 0..<480 { buffer.floatChannelData![channel][frame] = Float(channel) / 10 + Float(frame) / 100_000 } }
    var sample: CMSampleBuffer?
    var timing = CMSampleTimingInfo(duration: CMTime(value: 1, timescale: 48_000), presentationTimeStamp: time(5), decodeTimeStamp: .invalid)
    #expect(CMSampleBufferCreate(allocator: kCFAllocatorDefault, dataBuffer: nil, dataReady: false, makeDataReadyCallback: nil,
        refcon: nil, formatDescription: format.formatDescription, sampleCount: 480, sampleTimingEntryCount: 1,
        sampleTimingArray: &timing, sampleSizeEntryCount: 0, sampleSizeArray: nil, sampleBufferOut: &sample) == noErr)
    let source = try #require(sample)
    #expect(CMSampleBufferSetDataBufferFromAudioBufferList(source, blockBufferAllocator: kCFAllocatorDefault,
        blockBufferMemoryAllocator: kCFAllocatorDefault, flags: 0, bufferList: buffer.audioBufferList) == noErr)
    let extractor = try #require(ChannelExtractor(format.streamDescription.pointee, channel: 3))
    let mono = try extractor.extract(source)
    #expect(CMSampleBufferGetNumSamples(mono) == 480 && mono.presentationTimeStamp == time(5))
    let copy = try #require(AudioMonitor.copy(mono))
    #expect(copy.format.channelCount == 1)
    #expect(abs(copy.floatChannelData![0][0] - 0.3) < 1e-6 && abs(copy.floatChannelData![0][479] - (0.3 + 479 / 100_000)) < 1e-6)
    // Past the last input, it keeps the last one rather than failing.
    #expect(ChannelExtractor(format.streamDescription.pointee, channel: 9)?.channel == 5)
}
