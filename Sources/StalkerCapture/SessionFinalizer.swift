import Accelerate
import AVFoundation
import Foundation
import StalkerCore

/// Work done after every writer is closed. Each step only adds derived files; the
/// sources remain PCM unless optional lossless compression verifies a smaller replacement
/// before completion. A failed derived/optimization step is a warning.
public enum SessionFinalizer {
    public struct Plan: Sendable {
        /// `embedded`: live audio in screen.mov is complete. `pending`: rebuild it.
        public var screenAudio: ScreenAudioAttachment.State
        public var rebuildScreenAudio: Bool
        public init(screenAudio: ScreenAudioAttachment.State, rebuildScreenAudio: Bool = false) {
            self.screenAudio = screenAudio; self.rebuildScreenAudio = rebuildScreenAudio
        }
    }

    public struct Result: Sendable {
        public var screenAudio: ScreenAudioAttachment
        public var voice: String?
        public var voiceRendering: VoiceRendering?
        public var compressedPaths: [String] = []
        public var highlights: String?
        public var warnings: [String] = []
    }

    public static func run(directory: URL, manifest: SessionManifest, plan: Plan, recordingFailed: Bool) async -> Result {
        var result = Result(screenAudio: ScreenAudioAttachment(state: plan.screenAudio))
        if plan.screenAudio == .embedded {
            result.screenAudio = ScreenAudioAttachment(state: .embedded, method: .live)
        } else if plan.rebuildScreenAudio {
            if recordingFailed {
                // A full-video copy after a failure (often a full disk) could make things worse.
                result.screenAudio = ScreenAudioAttachment(state: .failed)
                result.warnings.append("La sesión se interrumpió: screen.mov conserva el audio que alcanzó a escribirse. `stalker-session backup` lo reconstruye desde sources/system.mov.")
            } else {
                do {
                    result.screenAudio = try await ScreenBackupMuxer.attach(in: directory, manifest: manifest)
                    if result.screenAudio.state == .noOverlap {
                        result.warnings.append("El audio de la computadora no se solapa con el video; se conservó aparte.")
                    }
                } catch {
                    result.screenAudio = ScreenAudioAttachment(state: .failed)
                    result.warnings.append("No se pudo reconstruir el audio de screen.mov; sources/system.mov está intacto. \(error.localizedDescription)")
                }
            }
        }

        let microphone = manifest.tracks(of: .microphone).filter { $0.acceptedSamples > 0 }
        if !microphone.isEmpty, let duration = manifest.duration {
            do {
                let export = try await VoiceExporter.export(directory: directory, manifest: manifest, tracks: microphone, duration: duration)
                result.voice = export.name; result.voiceRendering = export.rendering
            }
            catch { result.warnings.append("No se generó el archivo de voz; las fuentes de sources/ siguen intactas. \(error.localizedDescription)") }
        }

        if let events = manifest.outputs?.events {
            do {
                let contents = try InputEventLog.read(directory.appendingPathComponent(events))
                let end = manifest.duration.map { Int64(($0.seconds * 1_000_000).rounded()) }
                try AtomicJSON.write(HighlightDeriver.derive(contents.events, end: end),
                    to: directory.appendingPathComponent(SessionLayout.highlights))
                result.highlights = SessionLayout.highlights
                if contents.skippedLines > 0 {
                    result.warnings.append("events.ndjson tenía \(contents.skippedLines) líneas ilegibles; se ignoraron.")
                }
            } catch { result.warnings.append("No se generó highlights.json: \(error.localizedDescription)") }
        }
        if manifest.preset.compressAudioBackups, manifest.status == .finalizing, !recordingFailed {
            for track in manifest.tracks where track.kind != .screen && track.acceptedSamples > 0 && track.issue == nil {
                do {
                    if try await BackupAudioCompressor.compress(directory.appendingPathComponent(track.relativePath)) {
                        result.compressedPaths.append(track.relativePath)
                    }
                } catch {
                    result.warnings.append("Se conservó PCM en \(track.relativePath): \(error.localizedDescription)")
                }
            }
        }
        return result
    }
}

/// Builds the voice file aligned to screen.mov: frame 0 is the session epoch, gaps
/// and segment boundaries become silence, and the length equals the session.
/// Segments are converted to the first segment's sample rate. With voice
/// processing active the result is mono (selected input or a downmix) with gain
/// and limiter; otherwise the recorded channels are kept as they are. It is a
/// derived convenience: sources/mic*.mov stay untouched and remain the authority.
public enum VoiceExporter {
    public struct Export: Sendable {
        public var name: String
        public var rendering: VoiceRendering
    }

    public static func export(directory: URL, manifest: SessionManifest, tracks: [TrackManifest],
                              duration: MediaTime, destinationName: String? = nil) async throws -> Export {
        guard let first = tracks.first, let sampleRate = first.sampleRate, sampleRate > 0,
              let channelCount = first.channels, channelCount > 0 else {
            throw RecorderError.storage("El micrófono no tiene formato conocido.")
        }
        let voice = manifest.preset.voice
        let outputChannels = voice.isActive ? 1 : Int(channelCount)
        let totalFrames = Int64((duration.seconds * sampleRate).rounded())
        // WAV headers are 32-bit; beyond ~4 GB use CAF, which has no such limit.
        let name = destinationName ?? (totalFrames * Int64(outputChannels * 2) > 4_000_000_000 ? SessionLayout.voiceCAF : SessionLayout.voiceWAV)
        let destination = directory.appendingPathComponent(name)
        let temporary = directory.appendingPathComponent(".voice-\(UUID().uuidString).\(destination.pathExtension)")
        var readable: [ReaderSource] = []
        for track in tracks {
            let asset = AVURLAsset(url: directory.appendingPathComponent(track.relativePath))
            guard let audio = try await asset.loadTracks(withMediaType: .audio).first else { continue }
            let origin = manifest.fileOrigin(of: track) ?? .zero
            readable.append(ReaderSource(asset: asset, track: audio, origin: CMTime(value: origin.value, timescale: origin.timescale), path: track.relativePath))
        }
        let sources = readable
        let job = Job(sources: sources, sampleRate: sampleRate, outputChannels: outputChannels, totalFrames: totalFrames, voice: voice)
        // AVAssetReader blocks; keep it off the Swift cooperative pool so it cannot starve other tasks.
        let rendering = try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<VoiceRendering, Error>) in
            DispatchQueue.global(qos: .utility).async {
                continuation.resume(with: Result { try job.run(temporary: temporary, destination: destination) })
            }
        }
        return Export(name: name, rendering: rendering)
    }

    private struct ReaderSource: @unchecked Sendable {
        let asset: AVURLAsset
        let track: AVAssetTrack
        let origin: CMTime
        let path: String
    }

    private struct Job: Sendable {
        let sources: [ReaderSource]
        let sampleRate: Double
        let outputChannels: Int
        let totalFrames: Int64
        let voice: VoiceProcessing

        /// Interleaved Float32 at the output rate, each segment with its own channel count.
        private func forEachBuffer(_ body: (_ position: Int64, _ samples: [Float], _ channels: Int) throws -> Void) throws {
            let settings: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: sampleRate,
                AVLinearPCMBitDepthKey: 32, AVLinearPCMIsFloatKey: true, AVLinearPCMIsBigEndianKey: false,
                AVLinearPCMIsNonInterleaved: false]
            for source in sources {
                let reader = try AVAssetReader(asset: source.asset)
                let output = AVAssetReaderTrackOutput(track: source.track, outputSettings: settings)
                output.alwaysCopiesSampleData = false
                guard reader.canAdd(output) else { throw RecorderError.storage("No se pudo leer \(source.path).") }
                reader.add(output)
                guard reader.startReading() else { throw reader.error ?? RecorderError.storage("No se pudo leer \(source.path).") }
                while let buffer = output.copyNextSampleBuffer() {
                    let frames = CMSampleBufferGetNumSamples(buffer)
                    guard frames > 0, let block = buffer.dataBuffer, let format = buffer.formatDescription,
                          let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee, asbd.mChannelsPerFrame > 0 else { continue }
                    let channels = Int(asbd.mChannelsPerFrame)
                    var samples = [Float](repeating: 0, count: frames * channels)
                    let copied = samples.withUnsafeMutableBytes {
                        CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: $0.count, destination: $0.baseAddress!)
                    }
                    guard copied == kCMBlockBufferNoErr else { throw RecorderError.storage("No se pudo copiar audio de \(source.path).") }
                    let pts = CMSampleBufferGetPresentationTimeStamp(buffer) + source.origin
                    let position = CMTimeConvertScale(pts, timescale: Int32(sampleRate.rounded()), method: .roundHalfAwayFromZero).value
                    try body(position, samples, channels)
                }
                if reader.status == .failed { throw reader.error ?? RecorderError.storage("Error al leer \(source.path).") }
            }
        }

        func run(temporary: URL, destination: URL) throws -> VoiceRendering {
            // Auto level needs the whole take first: one constant gain, no pumping.
            var gainDB = voice.level == .manual ? voice.gainDB : 0
            var measured: Double?
            if voice.level == .auto {
                var analyzer = VoiceLevelAnalyzer(sampleRate: sampleRate)
                try forEachBuffer { _, samples, channels in
                    analyzer.add(VoiceProcessor.mono(interleaved: samples, channels: channels, channel: voice.channel))
                }
                measured = analyzer.speechLevelDB
                gainDB = VoiceLevelAnalyzer.gain(speechDB: measured, targetDB: voice.targetDB)
            }
            let processor = voice.isActive ? VoiceProcessor(settings: voice, sampleRate: sampleRate, gainDB: gainDB) : nil
            var analyzer = VoiceLevelAnalyzer(sampleRate: sampleRate)
            var fileSettings: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: sampleRate,
                AVNumberOfChannelsKey: outputChannels, AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false,
                AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false]
            if let layout = discreteChannelLayout(outputChannels) { fileSettings[AVChannelLayoutKey] = layout }
            do {
                var file: AVAudioFile? = try AVAudioFile(forWriting: temporary, settings: fileSettings, commonFormat: .pcmFormatInt16, interleaved: true)
                let format = file!.processingFormat
                var written: Int64 = 0

                func write(_ samples: [Float]) throws {
                    let frames = samples.count / outputChannels
                    guard frames > 0, let pcm = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames)),
                          let data = pcm.int16ChannelData else { throw RecorderError.storage("No se pudo reservar memoria para el audio.") }
                    pcm.frameLength = AVAudioFrameCount(frames)
                    var scaled = [Float](repeating: 0, count: samples.count)
                    var scale: Float = 32767, low: Float = -32768, high: Float = 32767
                    vDSP_vsmul(samples, 1, &scale, &scaled, 1, vDSP_Length(samples.count))
                    vDSP_vclip(scaled, 1, &low, &high, &scaled, 1, vDSP_Length(samples.count))
                    vDSP_vfixr16(scaled, 1, data[0], 1, vDSP_Length(samples.count))
                    try file!.write(from: pcm)
                    written += Int64(frames)
                }
                func writeSilence(_ frames: Int64) throws {
                    var remaining = frames
                    while remaining > 0 {
                        let chunk = min(remaining, Int64(sampleRate))
                        try write([Float](repeating: 0, count: Int(chunk) * outputChannels))
                        remaining -= chunk
                    }
                }

                try forEachBuffer { position, samples, channels in
                    if position > written { try writeSilence(min(position, totalFrames) - written) }
                    let frames = Int64(samples.count / channels)
                    let skip = max(0, written - position)
                    let count = min(frames - skip, totalFrames - written)
                    guard count > 0 else { return }
                    let slice = Array(samples[Int(skip) * channels ..< Int(skip + count) * channels])
                    if let processor {
                        var mono = VoiceProcessor.mono(interleaved: slice, channels: channels, channel: voice.channel)
                        analyzer.add(mono)
                        processor.process(&mono)
                        try write(mono)
                    } else {
                        let mapped = Self.map(slice, from: channels, to: outputChannels)
                        analyzer.add(VoiceProcessor.mono(interleaved: mapped, channels: outputChannels, channel: nil))
                        try write(mapped)
                    }
                }
                if totalFrames > written { try writeSilence(totalFrames - written) }
                file?.close()
                file = nil
                if FileManager.default.fileExists(atPath: destination.path) {
                    _ = try FileManager.default.replaceItemAt(destination, withItemAt: temporary)
                } else {
                    try FileManager.default.moveItem(at: temporary, to: destination)
                }
            } catch {
                try? FileManager.default.removeItem(at: temporary)
                throw error
            }
            return VoiceRendering(channel: voice.channel, channels: outputChannels, level: voice.level,
                appliedGainDB: processor == nil ? 0 : gainDB, targetDB: voice.level == .auto ? voice.targetDB : nil,
                measuredSpeechDB: measured ?? analyzer.speechLevelDB,
                limiterCeilingDB: processor != nil && voice.limiter ? VoiceProcessing.ceilingDB : nil,
                limitedSamples: processor?.limitedSamples ?? 0)
        }

        /// Keeps the first segment's layout when a later segment has another channel count.
        private static func map(_ samples: [Float], from input: Int, to output: Int) -> [Float] {
            guard input != output else { return samples }
            let frames = samples.count / input
            var result = [Float](repeating: 0, count: frames * output)
            for frame in 0..<frames {
                for channel in 0..<output {
                    result[frame * output + channel] = input == 1 ? samples[frame] : samples[frame * input + min(channel, input - 1)]
                }
            }
            return result
        }
    }
}
