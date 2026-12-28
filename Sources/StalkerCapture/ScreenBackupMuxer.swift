import AVFoundation
import Foundation
import StalkerCore

/// Container assembly only: never re-encode screen frames or include microphone.
public enum ScreenBackupMuxer {
    public static func export(screenURL: URL, systemAudioURL: URL, videoOrigin: MediaTime,
                              audioOrigin: MediaTime, to outputURL: URL) async throws -> Bool {
        guard !FileManager.default.fileExists(atPath: outputURL.path) else {
            throw RecorderError.storage("El archivo de respaldo ya existe; no se sobreescribió.")
        }
        guard videoOrigin.timescale > 0, audioOrigin.timescale > 0 else {
            throw RecorderError.storage("No hay tiempos válidos para alinear el audio del respaldo.")
        }
        let videoAsset = AVURLAsset(url: screenURL)
        let audioAsset = AVURLAsset(url: systemAudioURL)
        let videos = try await videoAsset.loadTracks(withMediaType: .video)
        let audios = try await audioAsset.loadTracks(withMediaType: .audio)
        guard videos.count == 1, audios.count == 1, let video = videos.first, let audio = audios.first else {
            throw RecorderError.storage("Se esperaba un video de pantalla y una pista independiente del sistema.")
        }
        let videoRange = try await video.load(.timeRange)
        let audioRange = try await audio.load(.timeRange)
        let offset = CMTime(value: audioOrigin.value, timescale: audioOrigin.timescale)
            - CMTime(value: videoOrigin.value, timescale: videoOrigin.timescale)
        let insertion = audioInsertion(audioRange: audioRange, offset: offset, videoEnd: videoRange.end)
        guard let insertion else { return false }
        let composition = AVMutableComposition()
        guard let videoTrack = composition.addMutableTrack(withMediaType: .video, preferredTrackID: kCMPersistentTrackID_Invalid),
              let audioTrack = composition.addMutableTrack(withMediaType: .audio, preferredTrackID: kCMPersistentTrackID_Invalid) else {
            throw RecorderError.capture("No se pudieron crear las pistas del respaldo.")
        }
        videoTrack.naturalTimeScale = try await video.load(.naturalTimeScale)
        audioTrack.naturalTimeScale = try await audio.load(.naturalTimeScale)
        // Preserve local file time, including leading gaps, rather than rebasing
        // every stream's first sample to zero and losing the capture offset.
        try videoTrack.insertTimeRange(videoRange, of: video, at: videoRange.start)
        videoTrack.preferredTransform = try await video.load(.preferredTransform)
        try audioTrack.insertTimeRange(insertion.source, of: audio, at: insertion.destination)
        do {
            guard let videoFormat = try await video.load(.formatDescriptions).first,
                  let audioFormat = try await audio.load(.formatDescriptions).first else {
                throw RecorderError.capture("No se pudieron leer los formatos del respaldo.")
            }
            // AVAssetExportSession can quantize MOV edit-list offsets to milliseconds.
            // A passthrough reader/writer lets us preserve sample-level offsets by
            // explicitly setting the movie timescale. No codec settings means copy.
            let copier = try PassthroughCopy(composition: composition, videoTrack: videoTrack, audioTrack: audioTrack,
                videoFormat: videoFormat, audioFormat: audioFormat, end: videoRange.end, outputURL: outputURL)
            try await copier.run()
            let result = AVURLAsset(url: outputURL)
            guard try await result.loadTracks(withMediaType: .video).count == 1,
                  try await result.loadTracks(withMediaType: .audio).count == 1 else {
                throw RecorderError.capture("El respaldo generado no contiene las dos pistas esperadas.")
            }
            let duration = try await result.load(.duration)
            guard duration.isNumeric, abs(duration.seconds - videoRange.end.seconds) <= 0.05 else {
                throw RecorderError.capture("El respaldo no conservó la duración de pantalla.")
            }
            return true
        } catch {
            // The new output is disposable. Original screen and audio are never removed here.
            try? FileManager.default.removeItem(at: outputURL)
            throw error
        }
    }

    static func audioInsertion(audioRange: CMTimeRange, offset: CMTime, videoEnd: CMTime)
        -> (source: CMTimeRange, destination: CMTime)? {
        let start = CMTimeMaximum(.zero, audioRange.start + offset)
        let end = CMTimeMinimum(videoEnd, audioRange.end + offset)
        guard start.isNumeric, end.isNumeric, end > start else { return nil }
        return (CMTimeRange(start: start - offset, end: end - offset), start)
    }

    /// Rebuilds the computer audio inside screen.mov from the independent system track.
    /// Used only when the live embedded audio could not continue.
    static func attach(in directory: URL, manifest: SessionManifest) async throws -> ScreenAudioAttachment {
        guard manifest.preset.systemAudioEnabled else { return ScreenAudioAttachment(state: .notRequested) }
        guard let audio = manifest.tracks(of: .systemAudio).first(where: { $0.acceptedSamples > 0 }),
              let audioOrigin = manifest.fileOrigin(of: audio) else { return ScreenAudioAttachment(state: .noSamples) }
        guard let video = manifest.tracks(of: .screen).first, video.acceptedSamples > 0,
              let videoOrigin = manifest.fileOrigin(of: video) else {
            throw RecorderError.capture("No hay pantalla para el respaldo con audio.")
        }
        let screenURL = directory.appendingPathComponent(video.relativePath)
        let temporary = directory.appendingPathComponent(".screen-mux-\(UUID().uuidString).mov")
        let embedded = try await export(screenURL: screenURL, systemAudioURL: directory.appendingPathComponent(audio.relativePath),
            videoOrigin: videoOrigin, audioOrigin: audioOrigin, to: temporary)
        guard embedded else { return ScreenAudioAttachment(state: .noOverlap) }
        // Atomic replacement only after successful export and validation. Preserve
        // the independent system track and every microphone byte unchanged.
        do { _ = try FileManager.default.replaceItemAt(screenURL, withItemAt: temporary) }
        catch { try? FileManager.default.removeItem(at: temporary); throw error }
        return ScreenAudioAttachment(state: .embedded, method: .remux)
    }
}

/// All state and callbacks are confined to queue. Reader backpressure is driven
/// by writer readiness, so long recordings are copied with bounded memory.
private final class PassthroughCopy: @unchecked Sendable {
    private let queue = DispatchQueue(label: "app.stalker.backup", qos: .utility)
    private let reader: AVAssetReader
    private let writer: AVAssetWriter
    private let inputs: [AVAssetWriterInput]
    private let outputs: [AVAssetReaderTrackOutput]
    private let end: CMTime
    private var finished = Set<Int>()
    private var continuation: CheckedContinuation<Void, Error>?
    private var completed = false

    init(composition: AVMutableComposition, videoTrack: AVMutableCompositionTrack, audioTrack: AVMutableCompositionTrack,
         videoFormat: CMFormatDescription, audioFormat: CMFormatDescription, end: CMTime, outputURL: URL) throws {
        self.end = end
        reader = try AVAssetReader(asset: composition)
        writer = try AVAssetWriter(outputURL: outputURL, fileType: .mov)
        let videoScale = max(1, videoTrack.naturalTimeScale)
        let audioScale = max(1, audioTrack.naturalTimeScale)
        var a = Int64(videoScale), b = Int64(audioScale)
        while b != 0 { (a, b) = (b, a % b) }
        let scale = Int64(videoScale) / a * Int64(audioScale)
        guard scale <= Int32.max else { throw RecorderError.capture("Timescales incompatibles para el respaldo.") }
        writer.movieTimeScale = Int32(scale)
        let videoInput = AVAssetWriterInput(mediaType: .video, outputSettings: nil, sourceFormatHint: videoFormat)
        videoInput.mediaTimeScale = videoScale
        videoInput.transform = videoTrack.preferredTransform
        let audioInput = AVAssetWriterInput(mediaType: .audio, outputSettings: nil, sourceFormatHint: audioFormat)
        inputs = [videoInput, audioInput]
        outputs = [AVAssetReaderTrackOutput(track: videoTrack, outputSettings: nil),
            AVAssetReaderTrackOutput(track: audioTrack, outputSettings: nil)]
        for input in inputs {
            guard writer.canAdd(input) else { throw RecorderError.capture("No se pudo crear una pista del respaldo.") }
            writer.add(input)
        }
        for output in outputs {
            output.alwaysCopiesSampleData = false
            guard reader.canAdd(output) else { throw RecorderError.capture("No se pudo leer una pista del respaldo.") }
            reader.add(output)
        }
    }

    func run() async throws {
        try await withCheckedThrowingContinuation { continuation in
            queue.async {
                self.continuation = continuation
                guard self.writer.startWriting() else {
                    self.fail(self.writer.error ?? RecorderError.capture("No se pudo abrir el respaldo.")); return
                }
                self.writer.startSession(atSourceTime: .zero)
                guard self.reader.startReading() else {
                    self.fail(self.reader.error ?? RecorderError.capture("No se pudieron abrir las fuentes.")); return
                }
                for index in self.inputs.indices {
                    self.inputs[index].requestMediaDataWhenReady(on: self.queue) { self.pump(index) }
                }
            }
        }
    }

    private func pump(_ index: Int) {
        guard !completed, !finished.contains(index) else { return }
        let input = inputs[index]
        while input.isReadyForMoreMediaData {
            guard let sample = outputs[index].copyNextSampleBuffer() else {
                if reader.status == .failed { fail(reader.error ?? RecorderError.capture("Error al leer media del respaldo.")); return }
                finished.insert(index)
                input.markAsFinished()
                if finished.count == inputs.count {
                    writer.endSession(atSourceTime: end)
                    writer.finishWriting {
                        self.queue.async {
                            guard !self.completed else { return }
                            if self.writer.status == .completed {
                                self.completed = true
                                self.continuation?.resume(); self.continuation = nil
                            } else { self.fail(self.writer.error ?? RecorderError.capture("Falló el cierre del respaldo.")) }
                        }
                    }
                }
                return
            }
            // Empty edit markers carry no encoded payload; preserve their gaps
            // through the timestamps of the following real samples.
            guard sample.dataBuffer != nil, sample.numSamples > 0 else { continue }
            guard input.append(sample) else {
                fail(writer.error ?? RecorderError.capture("Error al copiar una muestra del respaldo.")); return
            }
        }
    }

    private func fail(_ error: Error) {
        guard !completed else { return }
        completed = true
        reader.cancelReading()
        if writer.status == .writing { writer.cancelWriting() }
        continuation?.resume(throwing: error); continuation = nil
    }
}
