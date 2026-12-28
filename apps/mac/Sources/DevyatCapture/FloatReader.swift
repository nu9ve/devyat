import AVFoundation

/// Buffers as Float32, non-interleaved (a session's microphone may deliver integers). It keeps its converter while the
/// format stays the same: a microphone hands over a hundred buffers a second. Used from one queue.
final class FloatReader {
    private var converter: AVAudioConverter?
    /// How many converters it has made, for the tests.
    private(set) var made = 0

    func float(_ buffer: AVAudioPCMBuffer) -> AVAudioPCMBuffer? {
        if buffer.floatChannelData != nil { return buffer }
        if converter?.inputFormat != buffer.format {
            converter = Self.format(for: buffer.format).flatMap { AVAudioConverter(from: buffer.format, to: $0) }
            made += 1
        }
        guard let converter, let output = AVAudioPCMBuffer(pcmFormat: converter.outputFormat, frameCapacity: buffer.frameLength) else { return nil }
        do { try converter.convert(to: output, from: buffer) } catch { return nil }
        return output
    }

    private static func format(for given: AVAudioFormat) -> AVAudioFormat? {
        let channels = given.channelCount
        // More than two channels (a Komplete Audio 6) need a layout, or the format is nil: discrete, as AudioMonitor.
        guard channels > 2 else {
            return AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: given.sampleRate, channels: channels, interleaved: false)
        }
        return AVAudioChannelLayout(layoutTag: kAudioChannelLayoutTag_DiscreteInOrder | channels).map {
            AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: given.sampleRate, interleaved: false, channelLayout: $0)
        }
    }
}
