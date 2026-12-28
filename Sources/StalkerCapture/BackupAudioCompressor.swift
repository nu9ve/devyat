import AVFoundation
import CryptoKit
import Darwin
import StalkerCore

/// Optional post-capture optimization. Never runs on completed or interrupted bundles.
/// PCM stays authoritative until the candidate decodes byte-for-byte with the same
/// sample timeline. Only a smaller, verified candidate replaces the original atomically.
enum BackupAudioCompressor {
    private struct Source: @unchecked Sendable {
        let asset: AVURLAsset
        let track: AVAssetTrack
        let rate: Double
        let channels: Int
        let end: CMTime
    }

    static func compress(_ url: URL) async throws -> Bool {
        let asset = AVURLAsset(url: url)
        guard let track = try await asset.loadTracks(withMediaType: .audio).first,
              let description = try await track.load(.formatDescriptions).first,
              let format = CMAudioFormatDescriptionGetStreamBasicDescription(description)?.pointee,
              format.mFormatID == kAudioFormatLinearPCM, format.mBitsPerChannel == 16 else { return false }
        guard format.mSampleRate.isFinite, (8_000...384_000).contains(format.mSampleRate),
              (1...64).contains(format.mChannelsPerFrame) else {
            throw RecorderError.storage("Formato fuera del rango de compresión; se conservó PCM.")
        }
        let values = try url.resourceValues(forKeys: [.fileSizeKey, .volumeAvailableCapacityForImportantUsageKey])
        if let available = values.volumeAvailableCapacityForImportantUsage,
           available < Int64(values.fileSize ?? 0) + 536_870_912 {
            throw RecorderError.storage("No hay espacio temporal suficiente para verificar ALAC; se conservó PCM.")
        }
        let range = try await track.load(.timeRange)
        let source = Source(asset: asset, track: track, rate: format.mSampleRate,
                            channels: Int(format.mChannelsPerFrame), end: range.end)
        let temporary = url.deletingLastPathComponent().appendingPathComponent(".alac-\(UUID().uuidString).mov")
        defer { try? FileManager.default.removeItem(at: temporary) }
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            DispatchQueue.global(qos: .utility).async {
                continuation.resume(with: Result { try encode(source, to: temporary) })
            }
        }
        let candidate = AVURLAsset(url: temporary)
        guard let candidateTrack = try await candidate.loadTracks(withMediaType: .audio).first else {
            throw RecorderError.storage("ALAC no produjo una pista de audio.")
        }
        let compressed = Source(asset: candidate, track: candidateTrack, rate: source.rate, channels: source.channels, end: source.end)
        return try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .utility).async {
                continuation.resume(with: Result {
                    let original = try fingerprint(source)
                    let replacement = try fingerprint(compressed)
                    guard original == replacement else {
                        throw RecorderError.storage("ALAC no pasó la verificación de muestras y tiempos; se conservó PCM.")
                    }
                    let keys: Set<URLResourceKey> = [.fileSizeKey]
                    let oldSize = try url.resourceValues(forKeys: keys).fileSize ?? 0
                    let newSize = try temporary.resourceValues(forKeys: keys).fileSize ?? oldSize
                    guard newSize < oldSize else { return false }
                    // Persist the candidate before an atomic same-directory replacement.
                    let handle = try FileHandle(forWritingTo: temporary)
                    defer { try? handle.close() }
                    try handle.synchronize()
                    guard fcntl(handle.fileDescriptor, F_FULLFSYNC) == 0 else {
                        throw RecorderError.storage("No se pudo sincronizar ALAC; se conservó PCM.")
                    }
                    guard rename(temporary.path, url.path) == 0 else {
                        throw RecorderError.storage("No se pudo sustituir el respaldo PCM.")
                    }
                    return true
                })
            }
        }
    }

    private static func reader(_ source: Source) throws -> (AVAssetReader, AVAssetReaderTrackOutput) {
        let reader = try AVAssetReader(asset: source.asset)
        let output = AVAssetReaderTrackOutput(track: source.track, outputSettings: [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: source.rate,
            AVNumberOfChannelsKey: source.channels, AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false])
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { throw RecorderError.storage("No se pudo leer el respaldo.") }
        reader.add(output)
        return (reader, output)
    }

    private static func encode(_ source: Source, to url: URL) throws {
        let (reader, output) = try reader(source)
        let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
        var settings: [String: Any] = [AVFormatIDKey: kAudioFormatAppleLossless,
            AVSampleRateKey: source.rate, AVNumberOfChannelsKey: source.channels,
            AVEncoderBitDepthHintKey: 16]
        if let layout = discreteChannelLayout(source.channels) { settings[AVChannelLayoutKey] = layout }
        guard writer.canApply(outputSettings: settings, forMediaType: .audio) else {
            throw RecorderError.storage("ALAC no admite este formato; se conservó PCM.")
        }
        let input = AVAssetWriterInput(mediaType: .audio, outputSettings: settings)
        guard writer.canAdd(input) else { throw RecorderError.storage("No se pudo crear ALAC.") }
        writer.add(input)
        guard writer.startWriting(), reader.startReading() else {
            throw writer.error ?? reader.error ?? RecorderError.storage("No se pudo iniciar ALAC.")
        }
        defer { if writer.status == .writing { writer.cancelWriting() }; reader.cancelReading() }
        writer.startSession(atSourceTime: .zero)
        while let buffer = output.copyNextSampleBuffer() {
            let deadline = Date().addingTimeInterval(30)
            while !input.isReadyForMoreMediaData {
                guard writer.status == .writing, Date() < deadline else {
                    throw writer.error ?? RecorderError.storage("ALAC dejó de responder.")
                }
                Thread.sleep(forTimeInterval: 0.005)
            }
            guard input.append(buffer) else { throw writer.error ?? RecorderError.storage("ALAC rechazó audio.") }
        }
        guard reader.status == .completed else { throw reader.error ?? RecorderError.storage("Lectura PCM incompleta.") }
        writer.endSession(atSourceTime: source.end)
        input.markAsFinished()
        let finished = DispatchSemaphore(value: 0)
        writer.finishWriting { finished.signal() }
        guard finished.wait(timeout: .now() + 60) == .success, writer.status == .completed else {
            throw writer.error ?? RecorderError.storage("No terminó la escritura ALAC.")
        }
    }

    private struct Fingerprint: Equatable {
        var digest: SHA256.Digest
        // Merge contiguous buffers: codec packet sizes must not affect verification.
        var spans: [[Int64]]
    }

    private static func fingerprint(_ source: Source) throws -> Fingerprint {
        let (reader, output) = try reader(source)
        guard reader.startReading() else { throw reader.error ?? RecorderError.storage("No se pudo verificar audio.") }
        defer { reader.cancelReading() }
        var hash = SHA256(), spans: [[Int64]] = []
        while let buffer = output.copyNextSampleBuffer() {
            guard let block = buffer.dataBuffer else { throw RecorderError.storage("Audio sin muestras al verificar.") }
            var bytes = Data(count: CMBlockBufferGetDataLength(block))
            let status = bytes.withUnsafeMutableBytes {
                CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: $0.count, destination: $0.baseAddress!)
            }
            guard status == noErr else { throw RecorderError.storage("No se pudieron verificar las muestras.") }
            hash.update(data: bytes)
            let start = CMTimeConvertScale(buffer.presentationTimeStamp, timescale: Int32(source.rate.rounded()), method: .roundHalfAwayFromZero).value
            let end = start + Int64(buffer.numSamples)
            if let last = spans.last, last[1] == start { spans[spans.count - 1][1] = end }
            else { spans.append([start, end]) }
        }
        guard reader.status == .completed, !spans.isEmpty else {
            throw reader.error ?? RecorderError.storage("Verificación de audio incompleta.")
        }
        return Fingerprint(digest: hash.finalize(), spans: spans)
    }
}
